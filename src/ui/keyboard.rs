use super::*;

impl Panel {
    pub(super) fn keyboard(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.shown || self.transferring {
            return;
        }
        let m = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if self.screen == Screen::Edit && self.modal.is_none() {
            self.edit_key(event, window, cx);
            return;
        }
        if self.input.marked.is_some() && !m.control {
            return;
        }
        let selected = self.current().map(|r| r.id);
        let list = self.screen == Screen::List;
        let browsing = matches!(self.screen, Screen::List | Screen::Detail);
        let mut handled = true;
        let mut action = None;
        if let Some(modal @ (Modal::Actions(_) | Modal::PickFile(_, _))) = self.modal {
            action = self.menu_key(modal, event);
        } else if let Some(modal) = self.modal {
            match key {
                "escape" => action = Some(Action::Dismiss),
                "enter"
                    if !event.is_held
                        && !matches!(
                            modal,
                            Modal::Actions(_)
                                | Modal::Filters
                                | Modal::PickFile(_, _)
                                | Modal::Discard
                        ) =>
                {
                    action = Some(Action::Confirm)
                }
                _ => {}
            }
        } else if m.control && !event.prefer_character_input {
            match key {
                "," => action = Some(Action::Settings),
                "f" if list => {
                    self.input.all();
                    action = Some(Action::Search);
                }
                "a" if list => {
                    self.input.all();
                    self.blink = true;
                    window.notify_text_selection_changed(&self.focus);
                }
                "v" if list => {
                    if !self.service.demo
                        && let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
                    {
                        self.input.replace(None, &text, false, None);
                        self.edited(window, cx);
                    }
                }
                "e" if browsing && !event.is_held => action = selected.map(Action::Edit),
                "o" if browsing && !event.is_held => {
                    let mode = if m.shift {
                        OpenMode::Choose
                    } else {
                        OpenMode::Default
                    };
                    action = selected.map(|id| Action::Open(id, mode, None));
                }
                "d" if browsing && !event.is_held => action = selected.map(Action::Star),
                "c" if browsing => action = selected.map(|id| Action::Apply(id, PasteMode::Copy)),
                "z" if self.toast.as_ref().is_some_and(|t| t.undo.is_some()) => {
                    action = Some(Action::Undo)
                }
                "p" if !event.is_held => action = Some(Action::Pin),
                "tab" if list => {
                    action = Some(Action::Tab(self.filter.cycle(if m.shift { -1 } else { 1 })))
                }
                "backspace" | "delete" if list => {
                    self.input.erase(key == "delete", true);
                    self.edited(window, cx);
                }
                "left" | "right" | "home" | "end" if list => {
                    self.input.navigate(key, m.shift, true);
                    self.blink = true;
                    window.notify_text_selection_changed(&self.focus);
                }
                _ => handled = false,
            }
        } else if m.alt && list && !event.prefer_character_input {
            if let Ok(n @ 1..=9) = key.parse::<usize>() {
                action = self
                    .page
                    .rows
                    .get(n - 1)
                    .map(|row| Action::Apply(row.id, PasteMode::Paste));
            } else {
                handled = false;
            }
        } else {
            match key {
                "escape" if !list => action = Some(Action::Back),
                "escape" if !self.input.text.is_empty() => action = Some(Action::ClearSearch),
                "escape" => action = Some(Action::Close),
                "f10" if m.shift && browsing && !event.is_held => {
                    if let Some(id) = selected {
                        self.act(Action::More(id), window, cx);
                        let y = if list {
                            px(53. + ROW * self.index as f32)
                                + self.scroll.0.borrow().base_handle.offset().y
                        } else {
                            px(76.)
                        };
                        self.menu_anchor = point(px(235.), y);
                        self.menu_index = Some(0);
                    }
                }
                "f2" if browsing && !event.is_held => action = selected.map(Action::Edit),
                "f1" => action = Some(Action::Help),
                "tab" if list => {
                    action = Some(Action::Tab(self.filter.cycle(if m.shift { -1 } else { 1 })))
                }
                "up" if browsing => action = Some(Action::Previous),
                "down" if browsing => action = Some(Action::Next),
                "pageup" if list => self.move_selection(-5, window, cx),
                "pagedown" if list => self.move_selection(5, window, cx),
                "home" if list && !self.input.active => self.select(0, true),
                "end" if list && !self.input.active => {
                    self.select(self.page.rows.len().saturating_sub(1), true)
                }
                "left" | "right" | "home" | "end"
                    if list && (self.input.active || !self.input.text.is_empty()) =>
                {
                    self.input.navigate(key, m.shift, false);
                    self.blink = true;
                    window.notify_text_selection_changed(&self.focus);
                }
                "left" if !list => action = Some(Action::Back),
                "left" if list => action = Some(Action::Tab(self.filter.cycle(-1))),
                "right" if list => action = Some(Action::Tab(self.filter.cycle(1))),
                "backspace" | "delete" if list && !self.input.text.is_empty() => {
                    self.input.erase(key == "delete", false);
                    self.edited(window, cx);
                }
                "delete" if browsing && !event.is_held => action = selected.map(Action::Remove),
                "enter" if browsing && !event.is_held => {
                    action = selected.map(|id| {
                        Action::Apply(
                            id,
                            if m.shift {
                                PasteMode::Plain
                            } else {
                                PasteMode::Paste
                            },
                        )
                    })
                }
                "space" if self.screen == Screen::Detail => action = Some(Action::Back),
                "space" if list && (!self.input.active || self.input.text.is_empty()) => {
                    action = selected.map(Action::Preview)
                }
                "/" if list && !self.input.active && self.input.text.is_empty() => {
                    action = Some(Action::Search)
                }
                _ => handled = false,
            }
        }
        if let Some(action) = action {
            self.act(action, window, cx);
        }
        if handled {
            cx.stop_propagation();
            window.prevent_default();
            cx.notify();
        }
    }
}
