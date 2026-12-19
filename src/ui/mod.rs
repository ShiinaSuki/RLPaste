mod actions;
mod detail;
mod draft;
mod editing;
mod events;
mod input;
mod keyboard;
mod list;
mod modal;
mod pages;
mod presentation;
#[cfg(all(test, feature = "render-tests"))]
mod render_tests;
mod style;
mod video;
#[cfg(all(test, private_window_test))]
mod windows_tests;
use crate::i18n as tr;
use crate::native::{HEIGHT, WIDTH};

use crate::{
    model::*,
    native::{self, Target},
    service::{Command, Event, Service},
    shell::Status,
    store::Preview,
};
use gpui::{prelude::*, *};
use input::Editor;
use std::{
    cell::Cell,
    collections::{HashSet, VecDeque},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use style::*;

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Screen {
    List,
    Detail,
    Edit,
    Settings,
    Storage,
    Shortcuts,
    Exclusions,
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Modal {
    Filters,
    Actions(i64),
    PickFile(i64, OpenMode),
    Discard,
    Clear,
    Exclude(i64),
    Import,
    Export,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Filters,
    ClickMode(ClickAction),
    CloseOnPaste,
    Close,
    Back,
    Pin,
    Settings,
    Storage,
    Help,
    Quit,
    Pause,
    ClearSearch,
    Search,
    Tab(Filter),
    Select(i64),
    More(i64),
    Edit(i64),
    Save { as_copy: bool, paste: bool },
    Open(i64, OpenMode, Option<usize>),
    History(bool),
    Preview(i64),
    Star(i64),
    Remove(i64),
    Undo,
    Apply(i64, PasteMode),
    Previous,
    Next,
    ToggleWin,
    ToggleStartup,
    ToggleMotion,
    ToggleFollow,
    PlainDefault,
    Theme(Theme),
    Language(crate::i18n::Language),
    FileLimit(usize),
    HistoryLimit(usize),
    Folder,
    Clear,
    Merge,
    Export,
    Confirm,
    Dismiss,
    Exclude(i64),
    Exclusions,
    Allow(usize),
}

struct Toast {
    text: String,
    undo: Option<(i64, usize)>,
    started: Instant,
    ttl: Duration,
}

pub struct Panel {
    service: Service,
    status: Status,
    hwnd: isize,
    focus: FocusHandle,
    shown: bool,
    pinned: bool,
    retaining: bool,
    startup: bool,
    transferring: bool,
    target: Target,
    screen: Screen,
    previous: Screen,
    modal: Option<Modal>,
    menu_anchor: Point<Pixels>,
    menu_index: Option<usize>,
    file_scroll: ScrollHandle,
    switches: [Tween; 7],
    language_fade: Tween,
    input: Editor,
    draft: Option<draft::Draft>,
    file_choices: Vec<String>,
    saved_selection: Option<i64>,
    blink: bool,
    page: Page,
    filter: Filter,
    index: usize,
    hover: Option<i64>,
    scroll: UniformListScrollHandle,
    glide: Option<Tween>,
    content_scroll: ScrollHandle,
    preview: Option<Preview>,
    preview_id: Option<i64>,
    film: video::Transport,
    thumbs: VecDeque<(i64, Option<Arc<RenderImage>>)>,
    loading: HashSet<i64>,
    busy: bool,
    ticket: u64,
    pending_paste: Option<Arc<std::sync::atomic::AtomicBool>>,
    toast: Option<Toast>,
    banner: Option<String>,
    motion: bool,
    reveal: Tween,
    height: Tween,
    resize_id: Rc<Cell<u64>>,
    slide: Tween,
    selection: Tween,
    over: Tween,
    modal_fade: Tween,
    last_toggle: Option<Instant>,
    generation: Rc<Cell<u64>>,
}

pub fn run(service: Service, rx: async_channel::Receiver<Event>, hidden: bool) {
    let startup_target = Target::active();
    let app = native::opaque_application()
        .with_assets(Icons)
        .with_quit_mode(QuitMode::Explicit);
    app.run(move |cx| {
        load_fonts(cx);
        let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            kind: WindowKind::PopUp,
            titlebar: None,
            focus: false,
            show: false,
            is_movable: true,
            is_resizable: false,
            is_minimizable: false,
            inactive_frame_interval: None,
            window_background: WindowBackgroundAppearance::Opaque,
            ..Default::default()
        };
        let task = cx.open_window(options, move |window, cx| {
            window.set_window_title(if service.demo {
                tr::demo_title()
            } else {
                "RLPaste"
            });
            let hwnd = native::window_id(window);
            cx.new(|cx| Panel::new(service, rx, hwnd, window, cx))
        });
        cx.spawn(async move |cx| match task.await {
            Ok(handle) => {
                let _ = handle.update(cx, |panel, window, cx| {
                    let hwnd = panel.hwnd;
                    let demo = panel.service.demo;
                    cx.foreground_executor()
                        .spawn(async move {
                            native::configure_popup(hwnd, demo);
                        })
                        .detach();
                    if !hidden {
                        panel.open(startup_target, false, false, window, cx);
                    }
                });
                #[cfg(all(test, private_window_test))]
                windows_tests::probe(handle, cx).await;
            }
            Err(e) => {
                #[cfg(not(test))]
                native::error_dialog(&format!("{}\n{e:#}", tr::window_error()));
                #[cfg(test)]
                eprintln!("{} {e:#}", tr::window_error());
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}

impl Panel {
    fn new(
        mut service: Service,
        rx: async_channel::Receiver<Event>,
        hwnd: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let page = std::mem::take(&mut service.initial);
        let startup = !service.demo && native::current_startup();
        let motion = service.settings.motion && native::animations_allowed();
        let mut panel = Self {
            hwnd,
            service,
            status: Status::default(),
            focus,
            shown: false,
            pinned: false,
            retaining: false,
            startup,
            transferring: false,
            target: Target::default(),
            screen: Screen::List,
            previous: Screen::List,
            modal: None,
            menu_anchor: Point::default(),
            menu_index: None,
            file_scroll: ScrollHandle::new(),
            switches: [Tween::at(0.); 7],
            language_fade: Tween::at(1.),
            input: Editor::default(),
            draft: None,
            file_choices: Vec::new(),
            saved_selection: None,
            blink: true,
            page,
            filter: Filter::All,
            index: 0,
            hover: None,
            scroll: UniformListScrollHandle::default(),
            glide: None,
            content_scroll: ScrollHandle::new(),
            preview: None,
            preview_id: None,
            film: video::Transport::default(),
            thumbs: VecDeque::new(),
            loading: HashSet::new(),
            busy: false,
            ticket: 0,
            pending_paste: None,
            toast: None,
            banner: None,
            motion,
            reveal: Tween::at(0.),
            height: Tween::at(HEIGHT),
            resize_id: Rc::new(Cell::new(0)),
            slide: Tween::at(1.),
            selection: Tween::at(0.),
            over: Tween::at(0.),
            modal_fade: Tween::at(1.),
            last_toggle: None,
            generation: Rc::new(Cell::new(0)),
        };
        if hwnd != 0 {
            // A dirty view needs one paint even on machines that lose a vsync
            // wakeup when a window is restored from the tray.
            cx.observe(&cx.entity(), |this, _, _| {
                if this.shown {
                    native::request_paint(this.hwnd, 24);
                }
            })
            .detach();
        }
        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = view.update(cx, |this, cx| this.close(false, None, window, cx));
            false
        });
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                if this.retaining {
                    this.cancel_pending_paste();
                }
                this.retaining = false;
                if let Some(target) = native::take_previous_target() {
                    this.target = target;
                }
            } else if this.shown
                && !this.pinned
                && !this.retaining
                && !this.transferring
                && !this.service.demo
            {
                this.close(false, None, window, cx);
            }
            cx.notify();
        })
        .detach();
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(event) = rx.recv().await {
                if view
                    .update_in(cx, |this, window, cx| this.on_event(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        panel.animate_switches(false);
        panel.warm_thumbnails();
        panel
    }

    fn query(&self) -> Query {
        Query {
            filter: self.filter,
            text: self.input.text.trim().to_string(),
        }
    }
    fn ready(&self) -> bool {
        self.page.query == self.query()
    }
    fn current(&self) -> Option<&Row> {
        self.page.rows.get(self.index)
    }
    fn row(&self, id: i64) -> Option<&Row> {
        self.page.rows.iter().find(|row| row.id == id)
    }
    fn refresh(&mut self, reset: bool) {
        if reset {
            self.index = 0;
            self.glide = None;
            self.hover = None;
            self.selection = Tween::at(0.);
            self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        }
        self.service.search(self.query());
    }
    fn warm_thumbnails(&mut self) {
        for row in self.page.rows.iter().take(8).filter(|row| row.has_thumb) {
            if !self.thumbs.iter().any(|t| t.0 == row.id)
                && !self.loading.contains(&row.id)
                && self.service.thumbnail(row.id)
            {
                self.loading.insert(row.id);
            }
        }
    }

    fn clear_preview(&mut self, window: &mut Window) {
        if self.preview_id.is_some() {
            self.service.release_movie();
        }
        self.film = video::Transport::default();
        if let Some(image) = self.preview.take().and_then(|data| data.image) {
            let _ = window.drop_image(image);
        }
        self.preview_id = None;
    }
}

impl Panel {
    fn button(
        &self,
        id: impl Into<ElementId>,
        action: Action,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        hstack()
            .id(id)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.act(action, window, cx);
            }))
    }

    fn icon_button(
        &self,
        id: impl Into<ElementId>,
        name: &'static str,
        tip: &'static str,
        action: Action,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let active = matches!(action, Action::Pin) && self.pinned
            || matches!(action, Action::Filters) && self.filter != Filter::All
            || matches!(name, "play" | "starred");
        self.button(id, action, cx)
            .size(px(30.))
            .justify_center()
            .rounded(px(5.))
            .role(Role::Button)
            .aria_label(tip)
            .text_color(rgb(if active { p.accent } else { p.muted }))
            .hover(|el| el.text_color(rgb(p.accent)).bg(rgb(p.hover)))
            .active(|el| el.opacity(0.55))
            .group("toolbar-button")
            .child(
                glyph(name, 17.5, if active { p.accent } else { p.muted })
                    .group_hover("toolbar-button", |el| el.text_color(rgb(p.accent))),
            )
            .tooltip(move |_, cx| cx.new(|_| Tip(tip.into(), p)).into())
            .tooltip_show_delay(Duration::from_millis(380))
    }

    /// Publish the real bounds of the empty caption area after layout. Menus
    /// can cover the header, so they temporarily own ALL client clicks.
    fn drag_area(&self, area: Div) -> Div {
        let hwnd = self.hwnd;
        let enabled = self.modal.is_none() && self.shown;
        area.relative().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    native::drag_band(hwnd, enabled.then_some(bounds), window.scale_factor());
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }

    fn header(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        if self.screen == Screen::List {
            return self.search_bar(p, cx);
        }
        let title = match self.screen {
            Screen::Detail => tr::preview_title(),
            Screen::Edit => tr::edit(),
            Screen::Settings => tr::settings(),
            Screen::Storage => tr::storage(),
            Screen::Shortcuts => tr::shortcuts(),
            Screen::Exclusions => tr::ignored_apps(),
            Screen::List => unreachable!(),
        };
        hstack()
            .w_full()
            .h(px(54.))
            .flex_shrink_0()
            .px(px(12.))
            .gap(px(4.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(self.icon_button("back", "back", tr::back_hint(), Action::Back, p, cx))
            .child(
                self.drag_area(
                    hstack()
                        .flex_1()
                        .h_full()
                        .pl(px(4.))
                        .child(label(title, 15., p.text).font_weight(FontWeight::SEMIBOLD)),
                ),
            )
            .when(self.screen == Screen::Detail, |el| {
                el.child(
                    self.icon_button("prev", "left", tr::prev_hint(), Action::Previous, p, cx)
                        .when(self.index == 0, |e| e.opacity(0.35)),
                )
                .child(
                    self.icon_button("next", "right", tr::next_hint(), Action::Next, p, cx)
                        .when(self.index + 1 >= self.page.rows.len(), |e| e.opacity(0.35)),
                )
            })
            .when(self.screen == Screen::Edit, |el| {
                el.child(
                    self.icon_button(
                        "edit-undo",
                        "undo",
                        tr::undo_hint(),
                        Action::History(false),
                        p,
                        cx,
                    )
                    .when(
                        !self.draft.as_ref().is_some_and(|d| d.can_move(false)),
                        |s| s.opacity(0.32),
                    ),
                )
                .child(
                    self.icon_button(
                        "edit-redo",
                        "redo",
                        tr::redo_hint(),
                        Action::History(true),
                        p,
                        cx,
                    )
                    .when(
                        !self.draft.as_ref().is_some_and(|d| d.can_move(true)),
                        |s| s.opacity(0.32),
                    ),
                )
            })
            .when(self.screen == Screen::Settings, |el| {
                el.child(self.icon_button("help", "keyboard", tr::help_hint(), Action::Help, p, cx))
            })
            .child(self.icon_button("close", "x", tr::close_hint(), Action::Close, p, cx))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        native::paint_started(self.hwnd);
        self.step_scroll(window);
        let p = Palette::new(self.service.settings.theme, window);
        let progress = self.reveal.value();
        #[cfg(all(test, private_window_test))]
        if self.hwnd != 0 {
            windows_tests::record_frame(progress, self.screen);
        }
        let enter = self.slide.value();
        if let Some(draft) = &self.draft {
            draft.measure(window, p.text);
        }
        self.fit_content(window, cx);
        if [
            self.reveal,
            self.height,
            self.slide,
            self.over,
            self.selection,
            self.modal_fade,
            self.language_fade,
        ]
        .iter()
        .any(Tween::running)
            || self.switches.iter().any(Tween::running)
        {
            window.request_animation_frame();
            native::request_paint(self.hwnd, 20);
        }
        let displacement = (1. - progress) * 4.;
        let group = vstack()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .top(px(displacement))
            .opacity((0.75 + enter * 0.25) * (0.84 + progress * 0.16))
            .left(px((1. - enter)
                * if self.screen == Screen::List {
                    -9.
                } else {
                    12.
                }));
        let group = match self.screen {
            Screen::List => group.child(self.list(p, cx)),
            Screen::Settings => group.child(self.settings_page(p, cx)),
            Screen::Storage => group.child(self.storage_page(p, cx)),
            Screen::Detail => group.child(self.detail_page(p, cx)),
            Screen::Edit => group.child(self.edit_page(p, cx)),
            Screen::Shortcuts => group.child(self.shortcuts(p)),
            Screen::Exclusions => group.child(self.exclusions(p, cx)),
        };
        let mut surface = vstack()
            .relative()
            .size_full()
            .rounded(px(RADIUS))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(p.outline))
            .bg(rgb(p.base))
            .child(self.header(p, cx))
            .child(group);
        if let Some(modal) = self.modal {
            surface = surface.child(self.modal_layer(modal, p, window, cx));
        }
        if let Some(toast) = &self.toast
            && self.modal.is_none()
        {
            let dt = toast.started.elapsed();
            let fade = if !self.motion {
                1.
            } else {
                (dt.as_secs_f32() / 0.09)
                    .min(toast.ttl.saturating_sub(dt).as_secs_f32() / 0.15)
                    .clamp(0., 1.)
            };
            if self.motion && fade < 1. && dt < toast.ttl {
                window.request_animation_frame();
                native::request_paint(self.hwnd, 20);
            }
            surface = surface.child(
                center()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(if self.screen == Screen::Edit {
                        68.
                    } else {
                        15.
                    } - 5. * (1. - fade)))
                    .opacity(fade)
                    .child(
                        hstack()
                            .max_w(px(425.))
                            .gap(px(14.))
                            .bg(rgb(p.raised))
                            .border_1()
                            .border_color(rgb(p.outline))
                            .rounded(px(6.))
                            .px(px(14.))
                            .py(px(8.))
                            .occlude()
                            .child(label(toast.text.clone(), 13., p.text).line_clamp(2))
                            .when(toast.undo.is_some(), |el| {
                                el.child(
                                    self.button("undo", Action::Undo, cx)
                                        .gap(px(4.))
                                        .child(glyph("undo", 14., p.accent))
                                        .child(label(tr::undo(), 12., p.accent)),
                                )
                            }),
                    ),
            );
        }
        div()
            .id("root")
            .relative()
            .size_full()
            .bg(rgb(p.base))
            .text_color(rgb(p.text))
            .font(ui_font())
            .text_size(px(14.))
            .line_height(px(21.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::keyboard))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if this.input.active {
                        this.input.active = false;
                        cx.notify();
                    }
                    window.focus(&this.focus, cx);
                }),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(self.height.value()))
                    .max_h_full()
                    .child(surface),
            )
    }
}
