use super::*;

impl Panel {
    pub(super) fn toast(
        &mut self,
        text: impl Into<String>,
        undo: Option<(i64, usize)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        if !self.shown {
            self.banner = Some(text);
            return;
        }
        let ttl = Duration::from_millis(if undo.is_some() { 5500 } else { 2400 });
        let started = Instant::now();
        self.toast = Some(Toast {
            text,
            undo,
            started,
            ttl,
        });
        cx.spawn_in(window, async move |view, cx| {
            cx.background_executor()
                .timer(ttl - Duration::from_millis(160))
                .await;
            let _ = view.update_in(cx, |_, _, cx| cx.notify());
            cx.background_executor()
                .timer(Duration::from_millis(160))
                .await;
            let _ = view.update_in(cx, |this, _, cx| {
                if this
                    .toast
                    .as_ref()
                    .is_some_and(|toast| toast.started == started)
                {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn on_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Open {
                target,
                toggle,
                settings,
            } => self.open(target, toggle, settings, window, cx),
            Event::Shell(status) => {
                self.status = status;
                if !status.listening {
                    self.toast(tr::restart_listener(), None, window, cx);
                } else if self.service.settings.take_win_v && !status.win_v {
                    self.toast(
                        if status.fallback {
                            tr::use_fallback()
                        } else {
                            tr::use_tray()
                        },
                        None,
                        window,
                        cx,
                    );
                }
            }
            Event::TogglePause => self.act(Action::Pause, window, cx),
            Event::Quit => self.act(Action::Quit, window, cx),
            Event::Notice(s) => self.toast(s, None, window, cx),
            Event::Refresh => self.refresh(false),
            Event::Results(page) => {
                if page.query != self.query() {
                    return;
                }
                let previous = self.current().map(|row| row.id);
                let keep = self.index != 0 || self.screen == Screen::Detail || self.modal.is_some();
                let changed = page.query != self.page.query;
                self.page = page;
                if !changed
                    && keep
                    && let Some(id) = previous
                {
                    self.index = self
                        .page
                        .rows
                        .iter()
                        .position(|row| row.id == id)
                        .unwrap_or(self.index);
                }
                self.index = self.index.min(self.page.rows.len().saturating_sub(1));
                self.selection = Tween::at(self.index as f32);
                if self.screen == Screen::Detail && self.current().map(|r| r.id) != self.preview_id
                {
                    self.route(Screen::List, window, cx);
                }
                if changed {
                    self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
                }
                if let Some(saved) = self.saved_selection.take()
                    && let Some(index) = self.page.rows.iter().position(|r| r.id == saved)
                {
                    self.select(index, true);
                }
                if matches!(self.modal, Some(Modal::Actions(id) | Modal::PickFile(id, _)) if self.row(id).is_none())
                {
                    self.modal = None;
                    self.file_choices.clear();
                }
                self.warm_thumbnails();
            }
            Event::Removed(token, count) => {
                if count > 0 {
                    self.toast(tr::deleted(count), Some((token, count)), window, cx);
                }
            }
            Event::Preview(id, result) => {
                if self.screen == Screen::Detail && self.preview_id == Some(id) {
                    match result {
                        Ok(info) => {
                            self.preview = Some(info);
                            self.slide.from(0.25, 1., self.duration(130));
                            if self.current().is_some_and(|r| r.kind == Kind::Video) {
                                self.service.seek(id, 0.);
                            }
                        }
                        Err(e) => {
                            self.route(Screen::List, window, cx);
                            self.toast(e.to_string(), None, window, cx);
                        }
                    }
                }
            }
            Event::Frame(id, frame) => {
                if self.shown && self.screen == Screen::Detail && self.preview_id == Some(id) {
                    self.movie_frame(id, frame, window, cx);
                }
            }
            Event::Thumb(id, image) => {
                self.loading.remove(&id);
                if self.thumbs.iter().any(|item| item.0 == id) {
                    return;
                }
                self.thumbs.push_back((id, image));
                if self.thumbs.len() > 80
                    && let Some((_, Some(old))) = self.thumbs.pop_front()
                {
                    let _ = window.drop_image(old);
                }
            }
            Event::EditReady(ticket, result) => {
                if self.ticket != ticket || !self.shown {
                    return;
                }
                self.busy = false;
                match result {
                    Ok(source) => {
                        self.draft = Some(draft::Draft::new(source));
                        self.blink = true;
                        self.toast = None;
                        self.route(Screen::Edit, window, cx);
                        window.notify_text_input_changed(&self.focus);
                    }
                    Err(e) => self.toast(e.to_string(), None, window, cx),
                }
            }
            Event::Saved(id, result) => self.saved(id, result, window, cx),
            Event::Prepared(ticket, id, mode, result) => {
                if self.ticket != ticket || !self.shown {
                    return;
                }
                self.busy = false;
                match result {
                    Ok(crate::store::OpenPlan::Pick(items)) => {
                        self.file_choices = items;
                        self.prompt(Modal::PickFile(id, mode));
                    }
                    Ok(plan) => {
                        self.busy = true;
                        self.service.launch(plan, ticket);
                    }
                    Err(e) => self.toast(e.to_string(), None, window, cx),
                }
            }
            Event::Launched(ticket, result) => {
                if self.ticket != ticket {
                    return;
                }
                self.busy = false;
                match result {
                    Ok(true) if !self.pinned => self.close(false, None, window, cx),
                    Ok(false) if self.service.demo => {
                        self.toast(tr::demo_external(), None, window, cx)
                    }
                    Err(e) => self.toast(e.to_string(), None, window, cx),
                    _ => {}
                }
            }
            Event::Written(ticket, mode, result) => {
                if ticket != self.ticket {
                    return;
                }
                self.busy = false;
                match result {
                    Err(e) => self.toast(e.to_string(), None, window, cx),
                    Ok(_) if self.service.demo && self.hwnd != 0 => {
                        self.toast(tr::demo_clipboard(), None, window, cx)
                    }
                    Ok(_) if mode == PasteMode::Copy => self.toast(tr::copied(), None, window, cx),
                    Ok(publication) => self.close(true, Some(publication), window, cx),
                }
            }
            Event::PasteFailed(reason) => {
                if self.shown {
                    self.toast(reason.message(), None, window, cx);
                } else if let Some(listener) = &self.service.listener {
                    listener.copy_notification(reason);
                }
            }
            Event::Transfer(result) => {
                self.transferring = false;
                window.activate_window();
                match result {
                    Ok(Some(msg)) => self.toast(msg, None, window, cx),
                    Ok(None) => {}
                    Err(e) => {
                        self.toast(format!("{} · {e}", tr::action_failed()), None, window, cx)
                    }
                }
            }
        }
        if self.shown {
            cx.notify();
        }
    }
}
