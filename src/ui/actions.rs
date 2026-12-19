use super::*;

impl Panel {
    pub(super) fn route(&mut self, screen: Screen, window: &mut Window, cx: &mut Context<Self>) {
        if screen != Screen::Detail {
            self.clear_preview(window);
        }
        if self.screen != screen {
            self.previous = self.screen;
            self.screen = screen;
            self.slide.from(0., 1., self.duration(145));
            self.content_scroll = ScrollHandle::new();
            self.hover = None;
        }
        self.modal = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn select(&mut self, index: usize, scroll: bool) {
        self.index = index.min(self.page.rows.len().saturating_sub(1));
        if (self.selection.target() - self.index as f32).abs() > 1.5 {
            self.selection = Tween::at(self.index as f32);
        } else {
            self.selection.set(self.index as f32, self.duration(135));
        }
        if scroll {
            self.glide = None;
            self.scroll
                .scroll_to_item(self.index, ScrollStrategy::Nearest);
        }
    }
    pub(super) fn move_selection(
        &mut self,
        by: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page.rows.is_empty() || !self.ready() {
            return;
        }
        let next = self
            .index
            .saturating_add_signed(by)
            .min(self.page.rows.len() - 1);
        self.select(next, true);
        self.hover = None;
        self.input.active = false;
        if self.screen == Screen::Detail
            && let Some(row) = self.current()
        {
            self.detail(row.id, window, cx);
        }
    }

    pub(super) fn detail(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.page.rows.iter().position(|r| r.id == id) else {
            return;
        };
        self.select(index, true);
        self.clear_preview(window);
        self.preview_id = Some(id);
        self.service.preview(id, self.page.rows[index].kind);
        self.content_scroll = ScrollHandle::new();
        self.route(Screen::Detail, window, cx);
    }

    pub(super) fn prompt(&mut self, modal: Modal) {
        self.menu_index = None;
        if matches!(modal, Modal::PickFile(_, _)) {
            self.file_scroll = ScrollHandle::new();
        }
        self.modal = Some(modal);
        self.modal_fade.from(0., 1., self.duration(125));
    }

    pub(super) fn click_action(&self, id: i64) -> Action {
        match self.service.settings.click_action {
            ClickAction::Paste => Action::Apply(id, PasteMode::Paste),
            ClickAction::Copy => Action::Apply(id, PasteMode::Copy),
            ClickAction::Preview => Action::Preview(id),
        }
    }

    pub(super) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.transferring && !matches!(action, Action::Quit) {
            return;
        }
        let old = self.service.settings.clone();
        match action {
            Action::Close => self.close(true, None, window, cx),
            Action::Quit => {
                self.cancel_pending_paste();
                self.service.shutdown();
                cx.quit();
                return;
            }
            Action::Pin => self.pinned = !self.pinned,
            Action::ClickMode(mode) => self.service.settings.click_action = mode,
            Action::CloseOnPaste => {
                self.service.settings.close_after_paste = !old.close_after_paste
            }
            Action::Filters => self.prompt(Modal::Filters),
            Action::Back if self.screen == Screen::Edit => {
                self.leave_editor(window, cx);
            }
            Action::Back => {
                if self.modal.take().is_none() {
                    let target = match self.screen {
                        Screen::Exclusions | Screen::Storage => Screen::Settings,
                        Screen::Shortcuts if self.previous == Screen::Settings => Screen::Settings,
                        _ => Screen::List,
                    };
                    self.route(target, window, cx);
                }
            }
            Action::Settings => self.route(Screen::Settings, window, cx),
            Action::Storage => self.route(Screen::Storage, window, cx),
            Action::Help => self.route(Screen::Shortcuts, window, cx),
            Action::Pause => {
                self.service.settings.paused = !old.paused;
                self.toast(
                    if old.paused {
                        tr::resumed()
                    } else {
                        tr::paused()
                    },
                    None,
                    window,
                    cx,
                );
            }
            Action::Search => {
                self.input.active = true;
                self.blink = true;
                window.focus(&self.focus, cx);
            }
            Action::ClearSearch => {
                self.input.clear();
                self.input.active = false;
                self.edited(window, cx);
            }
            Action::Tab(filter) => {
                self.filter = filter;
                self.modal = None;
                self.slide.from(0.42, 1., self.duration(120));
                self.input.active = false;
                self.refresh(true);
            }
            Action::Select(id) => {
                if let Some(index) = self.page.rows.iter().position(|r| r.id == id) {
                    self.select(index, false);
                }
            }
            Action::Preview(id) => self.detail(id, window, cx),
            Action::More(id) => {
                self.menu_anchor = window.mouse_position();
                self.act(Action::Select(id), window, cx);
                self.prompt(Modal::Actions(id));
            }
            Action::Edit(id) => self.begin_edit(id, window, cx),
            Action::Save { as_copy, paste } => self.save_draft(as_copy, paste, window, cx),
            Action::History(redo) => self.edit_history(redo, window, cx),
            Action::Open(id, mode, index) => self.open_entry(id, mode, index, window, cx),
            Action::Dismiss => {
                self.file_choices.clear();
                self.modal = None;
            }
            Action::Star(id) => {
                self.modal = None;
                self.service.send(Command::Star(id));
            }
            Action::Remove(id) => {
                self.modal = None;
                if self.screen == Screen::Detail {
                    self.route(Screen::List, window, cx);
                }
                self.service.send(Command::Remove(Some(id), now()));
            }
            Action::Undo => {
                if let Some((token, _)) = self.toast.take().and_then(|toast| toast.undo) {
                    self.service.send(Command::Undo(token));
                }
            }
            Action::Apply(id, mut mode) => {
                self.modal = None;
                if self.busy || !self.ready() {
                    return;
                }
                let Some(row) = self.row(id) else {
                    return;
                };
                if mode == PasteMode::Paste
                    && old.paste_plain
                    && matches!(row.kind, Kind::Text | Kind::Link | Kind::Rich)
                {
                    mode = PasteMode::Plain;
                }
                if mode == PasteMode::Plain && !row.can_plain {
                    self.toast(tr::no_plain(), None, window, cx);
                    return;
                }
                self.cancel_pending_paste();
                self.ticket = self.ticket.wrapping_add(1);
                self.busy = true;
                self.service.recall(id, mode, self.ticket);
            }
            Action::Previous => self.move_selection(-1, window, cx),
            Action::Next => self.move_selection(1, window, cx),
            Action::ToggleWin => self.service.settings.take_win_v = !old.take_win_v,
            Action::ToggleStartup => {
                if self.service.demo {
                    self.toast(tr::demo_startup(), None, window, cx);
                } else {
                    match native::set_startup(!self.startup, &self.service.root) {
                        Ok(()) => self.startup = native::current_startup(),
                        Err(e) => self.toast(e.to_string(), None, window, cx),
                    }
                }
            }
            Action::ToggleMotion => {
                self.service.settings.motion = !old.motion;
                self.motion = !old.motion && native::animations_allowed();
            }
            Action::ToggleFollow => self.service.settings.follow_cursor = !old.follow_cursor,
            Action::PlainDefault => self.service.settings.paste_plain = !old.paste_plain,
            Action::Language(language) => self.service.settings.language = language,
            Action::Theme(theme) => self.service.settings.theme = theme,
            Action::FileLimit(limit) => self.service.settings.file_limit_mb = limit,
            Action::HistoryLimit(limit) => self.service.settings.history_limit = limit,
            Action::Folder => {
                if let Err(e) = native::reveal_folder(&self.service.root) {
                    self.toast(e.to_string(), None, window, cx);
                }
            }
            Action::Clear => self.prompt(Modal::Clear),
            Action::Merge => self.prompt(Modal::Import),
            Action::Export => self.prompt(Modal::Export),
            Action::Exclude(id) => self.prompt(Modal::Exclude(id)),
            Action::Exclusions => self.route(Screen::Exclusions, window, cx),
            Action::Allow(index) => {
                if index < old.exclude_apps.len() {
                    self.service.settings.exclude_apps.remove(index);
                }
            }
            Action::Confirm => match self.modal.take() {
                Some(Modal::Discard) => self.finish_edit(window, cx),
                Some(Modal::Clear) => self.service.send(Command::Remove(None, now())),
                Some(modal @ (Modal::Export | Modal::Import)) => {
                    self.transferring = true;
                    self.service.transfer(self.hwnd, modal == Modal::Export);
                }
                Some(Modal::Exclude(id)) => {
                    if let Some(source) = self.row(id).map(|r| r.source.to_lowercase()) {
                        if !old.exclude_apps.contains(&source) {
                            self.service.settings.exclude_apps.push(source);
                        }
                        self.toast(tr::ignored(), None, window, cx);
                    }
                }
                _ => {}
            },
        }
        if old != self.service.settings {
            self.service.apply();
            if old.language != self.service.settings.language {
                self.language_fade.from(0., 1., self.duration(135));
                if self.service.demo && self.hwnd != 0 {
                    window.set_window_title(tr::demo_title());
                }
                if let Some(toast) = &mut self.toast {
                    if let Some((_, count)) = toast.undo {
                        toast.text = tr::deleted(count);
                    } else {
                        self.toast = None;
                    }
                }
            }
        }
        self.animate_switches(self.motion);
        cx.notify();
    }
}
