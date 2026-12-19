use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

impl Panel {
    pub(super) fn cancel_pending_paste(&mut self) {
        if let Some(pending) = self.pending_paste.take() {
            pending.store(true, Ordering::Release);
        }
    }

    pub(super) fn animate_switches(&mut self, animate: bool) {
        let prefs = &self.service.settings;
        for (tween, on) in self.switches.iter_mut().zip([
            prefs.take_win_v,
            self.startup,
            prefs.follow_cursor,
            prefs.paste_plain,
            prefs.motion,
            !prefs.paused,
            prefs.close_after_paste,
        ]) {
            let to = if on { 1. } else { 0. };
            if animate {
                tween.set(to, 165);
            } else {
                *tween = Tween::at(to);
            }
        }
    }
    pub(super) fn duration(&self, ms: u64) -> u64 {
        if self.motion { ms } else { 0 }
    }
    pub(super) fn desired_height(&self) -> f32 {
        if self.screen == Screen::Edit
            && let Some(draft) = &self.draft
        {
            return draft.panel_height();
        }
        if self.screen != Screen::List {
            return HEIGHT;
        }
        let list = if self.page.rows.is_empty() {
            172.
        } else {
            60. + self.page.rows.len().min(8) as f32 * ROW
        };
        let popup = match self.modal {
            Some(Modal::Filters) => 292.,
            Some(Modal::Actions(id)) => self.row(id).map_or(0., |r| Self::menu_height(r) + 16.),
            Some(Modal::PickFile(_, _)) => {
                (self.file_choices.len().min(6) as f32 * 46. + 96.).min(HEIGHT)
            }
            Some(_) => 224.,
            None if self.toast.is_some() => 158.,
            _ => 0.,
        };
        list.max(popup).min(HEIGHT)
    }
    pub(super) fn fit_content(&mut self, window: &mut Window, cx: &Context<Self>) {
        if !self.shown {
            return;
        }
        let desired = self.desired_height();
        if self.height.target() == desired {
            return;
        }
        // The replay encoder uses a fixed offscreen viewport.
        #[cfg(all(test, feature = "render-tests"))]
        if self.hwnd == 0 && self.motion {
            self.height = Tween::at(desired);
            return;
        }
        let id = self.resize_id.get().wrapping_add(1);
        self.resize_id.set(id);
        self.height = Tween::at(desired);
        if self.hwnd == 0 {
            window.resize(size(px(WIDTH), px(desired)));
            return;
        }
        let hwnd = self.hwnd;
        let revision = self.resize_id.clone();
        let generation = self.generation.clone();
        let epoch = generation.get();
        cx.foreground_executor()
            .spawn(async move {
                if generation.get() == epoch && revision.get() == id {
                    native::resize_panel(hwnd, desired);
                }
            })
            .detach();
    }
    pub(super) fn next_generation(&self) -> u64 {
        let next = self.generation.get().wrapping_add(1);
        self.generation.set(next);
        next
    }

    pub(super) fn open(
        &mut self,
        target: Target,
        toggle: bool,
        settings: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transferring {
            return;
        }
        if toggle
            && self
                .last_toggle
                .is_some_and(|t| t.elapsed() < Duration::from_millis(75))
        {
            return;
        }
        self.last_toggle = Some(Instant::now());
        if self.shown && toggle && (window.is_window_active() || !self.pinned) {
            self.close(true, None, window, cx);
            return;
        }
        if target.valid() {
            self.target = target;
        } else if !self.shown {
            self.target = Target::default();
        }
        let first = !self.shown;
        let epoch = self.next_generation();
        self.shown = true;
        self.retaining = false;
        self.cancel_pending_paste();
        self.service.cancel_recall();
        self.busy = false;
        self.ticket = self.ticket.wrapping_add(1);
        self.modal = None;
        self.hover = None;
        self.blink = true;
        self.motion = self.service.settings.motion && native::animations_allowed();
        if first {
            self.clear_preview(window);
            self.screen = if self.draft.is_some() {
                Screen::Edit
            } else {
                Screen::List
            };
            self.input.clear();
            self.input.active = false;
            self.filter = Filter::All;
            self.toast = None;
            self.refresh(true);
            self.reveal.set(1., self.duration(145));
        }
        if settings && self.draft.is_none() {
            self.route(Screen::Settings, window, cx);
        }
        let height = self.desired_height();
        self.height = Tween::at(height);
        window.focus(&self.focus, cx);
        let hwnd = self.hwnd;
        let follow = self.service.settings.follow_cursor && !self.service.demo;
        if hwnd != 0 {
            let guard = self.generation.clone();
            cx.foreground_executor()
                .spawn(async move {
                    if guard.get() == epoch {
                        native::position_panel(hwnd, follow, height);
                    }
                })
                .detach();
            // On the first activation GPUI must drain pending_show, present
            // its first scene and initialize its platform visibility tracking.
            window.refresh();
            window.activate_window();
            let guard = self.generation.clone();
            cx.foreground_executor()
                .spawn(async move {
                    if guard.get() == epoch {
                        native::ensure_shown(hwnd);
                    }
                })
                .detach();
        }
        if let Some(message) = self.banner.take() {
            self.toast(message, None, window, cx);
        }
        self.tick(epoch, window, cx);
        cx.notify();
    }

    pub(super) fn tick(&self, epoch: u64, window: &Window, cx: &Context<Self>) {
        cx.spawn_in(window, async move |view, cx| {
            let mut n = 0;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(540))
                    .await;
                n += 1;
                let keep = view.update_in(cx, |this, _, cx| {
                    if !this.shown || this.generation.get() != epoch {
                        return false;
                    }
                    if this.input.active || this.draft.is_some() || n % 30 == 0 {
                        this.blink = !this.blink;
                        cx.notify();
                    }
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn close(
        &mut self,
        restore: bool,
        publication: Option<crate::clipboard::Publication>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.shown || self.transferring {
            return;
        }
        self.file_choices.clear();
        native::drag_band(self.hwnd, None, 1.);
        if self.draft.as_ref().is_some_and(|d| !d.dirty() && !d.saving) {
            self.draft = None;
        }
        let stay = publication.is_some() && !self.service.settings.dismiss_on_paste(self.pinned);
        self.retaining = stay;
        let ms = if stay {
            0
        } else {
            self.duration(if publication.is_some() { 68 } else { 108 })
        };
        self.modal = None;
        self.cancel_pending_paste();
        self.service.cancel_recall();
        self.busy = false;
        self.ticket = self.ticket.wrapping_add(1);
        let epoch = if stay {
            self.generation.get()
        } else {
            self.next_generation()
        };
        if !stay {
            self.shown = false;
            self.reveal.set(0., ms);
        }
        // Offscreen tests use a test window with no system handle. State
        // changes are identical, while focus and keystrokes stay virtual.
        if self.hwnd == 0 {
            cx.notify();
            return;
        }
        let hwnd = self.hwnd;
        let guard = self.generation.clone();
        let target = if restore {
            self.target
        } else {
            Target::default()
        };
        let demo = self.service.demo;
        let events = self.service.events.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        if publication.is_some() {
            self.pending_paste = Some(cancelled.clone());
        }
        cx.spawn_in(window, async move |view, cx| {
            if ms > 0 {
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
            }
            if epoch != guard.get() {
                return;
            }
            let handoff = native::hide(hwnd, target, stay);
            if demo && !stay {
                cx.update(|_, cx| cx.quit()).ok();
                return;
            }
            if !stay {
                let _ = view.update_in(cx, |this, window, _| {
                    this.clear_preview(window);
                    this.input.clear();
                    this.input.active = false;
                    this.filter = Filter::All;
                    if !this.ready() {
                        this.refresh(true);
                    }
                });
            }
            if let Some(write) = publication {
                let result = match handoff {
                    Err(reason) => Err(reason),
                    Ok(()) => {
                        native::send_paste(
                            target,
                            hwnd,
                            write,
                            &cancelled,
                            cx.background_executor(),
                        )
                        .await
                    }
                };
                if let Err(reason) = result
                    && epoch == guard.get()
                    && !cancelled.load(Ordering::Acquire)
                    && reason != native::PasteFailure::Cancelled
                {
                    let _ = events.try_send(Event::PasteFailed(reason));
                }
            }
        })
        .detach();
        cx.notify();
    }
}
