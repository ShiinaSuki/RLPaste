use super::*;
use tr::Language;

const SETTING_HEIGHT: f32 = 33.;

impl Panel {
    fn section(title: &str, p: Palette) -> Div {
        label(title.to_owned(), 12., p.muted)
            .border_t_1()
            .border_color(rgb(p.line))
            .pt(px(11.))
            .mt(px(8.))
            .mb(px(5.))
            .flex_shrink_0()
    }

    fn setting(name: &str, p: Palette) -> Div {
        hstack()
            .h(px(SETTING_HEIGHT))
            .flex_shrink_0()
            .gap(px(8.))
            .child(label(name.to_owned(), 13., p.text))
            .child(space())
    }

    fn switch(
        &self,
        slot: usize,
        name: &'static str,
        action: Action,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tween = &self.switches[slot];
        let progress = tween.value();
        let off = mix(p.base, p.muted, 0.36);
        self.button(("switch", slot), action, cx)
            .role(Role::Switch)
            .aria_label(name)
            .aria_toggled(if tween.target() > 0.5 {
                Toggled::True
            } else {
                Toggled::False
            })
            .h(px(SETTING_HEIGHT))
            .flex_shrink_0()
            .px(px(6.))
            .mx(px(-6.))
            .rounded(px(5.))
            .hover(|el| el.bg(rgb(p.hover)))
            .child(label(name, 13.5, p.text))
            .child(space())
            .child(
                hstack()
                    .w(px(31.))
                    .h(px(17.))
                    .rounded_full()
                    .bg(rgb(mix(off, p.accent, progress)))
                    .child(
                        div()
                            .relative()
                            .left(px(2. + 14. * progress))
                            .size(px(13.))
                            .rounded_full()
                            .bg(rgb(mix(0xffffff, p.on_accent, progress))),
                    ),
            )
    }

    fn choices(
        &self,
        id: &'static str,
        items: &[(&str, bool, Action)],
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let language = matches!(items.first(), Some((_, _, Action::Language(_))));
        let mut row = hstack()
            .h(px(29.))
            .gap(px(if language { 4. } else { 10. }))
            .mr(px(-3.));
        for (i, (text, active, action)) in items.iter().enumerate() {
            row = row.child(
                self.button((id, i), *action, cx)
                    .role(Role::RadioButton)
                    .aria_toggled(if *active {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .aria_label(text.to_string())
                    .justify_center()
                    .px(px(3.))
                    .h_full()
                    .gap(px(4.))
                    // Keep both language names stationary as the active check moves.
                    .when(language, |el| {
                        el.child(glyph("check", 13., p.accent).opacity(if *active {
                            self.language_fade.value()
                        } else {
                            0.
                        }))
                    })
                    .when(!language && *active, |el| {
                        el.child(glyph("check", 13., p.accent))
                    })
                    .text_color(rgb(if *active { p.accent } else { p.muted }))
                    .hover(|el| el.text_color(rgb(p.text)))
                    .child(div().text_size(px(12.5)).child(text.to_string())),
            );
        }
        row
    }

    pub(super) fn line_button(
        &self,
        id: &'static str,
        icon: &'static str,
        text: &str,
        action: Action,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let color = match action {
            Action::Clear | Action::Remove(_) => p.danger,
            Action::Exclude(_) => p.sub,
            _ => p.text,
        };
        let subpage = matches!(action, Action::Exclusions | Action::Storage);
        self.button(id, action, cx)
            .role(Role::Button)
            .aria_label(text.to_owned())
            .h(px(SETTING_HEIGHT))
            .flex_shrink_0()
            .rounded(px(5.))
            .gap(px(11.))
            .px(px(6.))
            .mx(px(-6.))
            .hover(|el| el.bg(rgb(mix(p.hover, p.sub, 0.055))))
            .child(glyph(icon, 16., color))
            .child(label(text.to_owned(), 13., color))
            .when(subpage, |el| {
                el.child(space()).child(glyph("right", 14., p.muted))
            })
    }

    pub(super) fn settings_page(&self, p: Palette, cx: &Context<Self>) -> impl IntoElement {
        let prefs = &self.service.settings;
        let mut content = vstack()
            .id("settings-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.content_scroll)
            .px(px(21.))
            .py(px(5.));
        if !self.service.demo
            && (!self.status.listening
                || !self.status.tray
                || !self.status.fallback
                || (prefs.take_win_v && !self.status.win_v))
        {
            let message = if !self.status.listening {
                tr::listener_warning()
            } else if prefs.take_win_v && !self.status.win_v {
                tr::hotkey_warning()
            } else if !self.status.fallback {
                tr::fallback_warning()
            } else {
                tr::tray_warning()
            };
            content = content.child(label(message, 12., p.danger).mb(px(6.)));
        }
        content
            .child(Self::setting(tr::language(), p).child(self.choices(
                "language",
                &[
                    (
                        tr::system(),
                        prefs.language == Language::System,
                        Action::Language(Language::System),
                    ),
                    (
                        "English",
                        prefs.language == Language::English,
                        Action::Language(Language::English),
                    ),
                    (
                        "简体中文",
                        prefs.language == Language::Chinese,
                        Action::Language(Language::Chinese),
                    ),
                ],
                p,
                cx,
            )))
            .child(Self::setting(tr::theme(), p).child(self.choices(
                "theme",
                &[
                    (
                        tr::dark(),
                        prefs.theme == Theme::Dark,
                        Action::Theme(Theme::Dark),
                    ),
                    (
                        tr::light(),
                        prefs.theme == Theme::Light,
                        Action::Theme(Theme::Light),
                    ),
                    (
                        tr::system(),
                        prefs.theme == Theme::System,
                        Action::Theme(Theme::System),
                    ),
                ],
                p,
                cx,
            )))
            .child(Self::setting(tr::single_click(), p).child(self.choices(
                "click-mode",
                &[
                    (
                        tr::paste(),
                        prefs.click_action == ClickAction::Paste,
                        Action::ClickMode(ClickAction::Paste),
                    ),
                    (
                        tr::copy_only(),
                        prefs.click_action == ClickAction::Copy,
                        Action::ClickMode(ClickAction::Copy),
                    ),
                    (
                        tr::preview(),
                        prefs.click_action == ClickAction::Preview,
                        Action::ClickMode(ClickAction::Preview),
                    ),
                ],
                p,
                cx,
            )))
            .child(self.switch(6, tr::close_on_paste(), Action::CloseOnPaste, p, cx))
            .child(self.switch(0, tr::win_v(), Action::ToggleWin, p, cx))
            .child(self.switch(1, tr::start_at_login(), Action::ToggleStartup, p, cx))
            .child(self.switch(2, tr::near_pointer(), Action::ToggleFollow, p, cx))
            .child(self.switch(3, tr::default_plain(), Action::PlainDefault, p, cx))
            .child(self.switch(4, tr::animations(), Action::ToggleMotion, p, cx))
            .child(
                div()
                    .w_full()
                    .h(px(1.))
                    .bg(rgb(p.line))
                    .my(px(7.))
                    .flex_shrink_0(),
            )
            .child(self.line_button(
                "exclusions",
                "skip",
                tr::ignored_apps(),
                Action::Exclusions,
                p,
                cx,
            ))
            .child(self.line_button("data", "database", tr::storage(), Action::Storage, p, cx))
            .child(space())
            .child(
                hstack()
                    .h(px(31.))
                    .flex_shrink_0()
                    .child(label(
                        format!("RLPaste   {}", env!("CARGO_PKG_VERSION")),
                        12.,
                        p.muted,
                    ))
                    .child(space())
                    .child(
                        self.button("quit", Action::Quit, cx)
                            .h(px(30.))
                            .hover(|el| el.opacity(0.7))
                            .gap(px(6.))
                            .child(glyph("power", 14., p.sub))
                            .child(label(tr::quit(), 12., p.sub)),
                    ),
            )
    }

    pub(super) fn storage_page(&self, p: Palette, cx: &Context<Self>) -> impl IntoElement {
        let prefs = &self.service.settings;
        let stats = &self.page.stats;
        vstack()
            .id("storage-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.content_scroll)
            .px(px(21.))
            .py(px(8.))
            .child(self.switch(5, tr::record(), Action::Pause, p, cx))
            .child(Self::setting(tr::clip_limit(), p).child(self.choices(
                "count",
                &[
                    ("200", prefs.history_limit == 200, Action::HistoryLimit(200)),
                    (
                        "1,000",
                        prefs.history_limit == 1000,
                        Action::HistoryLimit(1000),
                    ),
                    (
                        "5,000",
                        prefs.history_limit == 5000,
                        Action::HistoryLimit(5000),
                    ),
                ],
                p,
                cx,
            )))
            .child(Self::setting(tr::file_limit(), p).child(self.choices(
                "limit",
                &[
                    (
                        tr::path_only(),
                        prefs.file_limit_mb == 0,
                        Action::FileLimit(0),
                    ),
                    ("32 MB", prefs.file_limit_mb == 32, Action::FileLimit(32)),
                    ("128 MB", prefs.file_limit_mb == 128, Action::FileLimit(128)),
                    ("512 MB", prefs.file_limit_mb == 512, Action::FileLimit(512)),
                ],
                p,
                cx,
            )))
            .child(
                label(tr::limit_info(), 12., p.muted)
                    .line_height(px(19.))
                    .mt(px(2.))
                    .mb(px(4.))
                    .flex_shrink_0(),
            )
            .child(Self::section(
                &tr::local_data(stats.total, format_size(stats.bytes)),
                p,
            ))
            .child(self.line_button("export", "export", tr::export(), Action::Export, p, cx))
            .child(self.line_button("merge", "import", tr::merge(), Action::Merge, p, cx))
            .child(self.line_button(
                "directory",
                "folder",
                tr::data_folder(),
                Action::Folder,
                p,
                cx,
            ))
            .child(self.line_button("clear", "trash", tr::clear_others(), Action::Clear, p, cx))
            .child(
                label(tr::privacy(), 11.5, p.muted)
                    .mt(px(5.))
                    .flex_shrink_0(),
            )
    }

    pub(super) fn shortcuts(&self, p: Palette) -> impl IntoElement {
        let mut page = vstack()
            .id("help-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.content_scroll)
            .px(px(18.))
            .pb(px(14.));
        for (title, items) in [
            (
                tr::navigation(),
                vec![
                    (tr::toggle(), "Win + V"),
                    (tr::alternate(), "Ctrl + Alt + V"),
                    (tr::search(), tr::type_to_search()),
                    (tr::cycle(), "Tab / Shift + Tab"),
                    (tr::select_clip(), "↑ / ↓"),
                    (tr::preview_back(), "Space"),
                    (tr::clear_or_back(), "Esc"),
                ],
            ),
            (
                tr::clip_actions(),
                vec![
                    (tr::paste_selected(), "Enter"),
                    (tr::plain_or_paths(), "Shift + Enter"),
                    (tr::copy_only(), "Ctrl + C"),
                    (tr::edit_text(), "Ctrl + E / F2"),
                    (tr::open_app(), "Ctrl + O"),
                    (tr::choose_app(), "Ctrl + Shift + O"),
                    (tr::save_or_paste(), "Ctrl + S / Ctrl + Enter"),
                    (tr::quick_paste(), "Alt + 1 … 9"),
                    (tr::toggle_favorite(), "Ctrl + D"),
                    (tr::delete_clip(), "Delete"),
                    (tr::undo_delete(), "Ctrl + Z"),
                    (tr::more(), tr::right_click()),
                ],
            ),
            (
                tr::window(),
                vec![
                    (tr::pin(), "Ctrl + P"),
                    (tr::settings(), "Ctrl + ,"),
                    (tr::shortcuts(), "F1"),
                ],
            ),
        ] {
            let mut card = vstack().w_full().flex_shrink_0();
            for (name, binding) in items {
                card = card.child(Self::setting(name, p).child(label(binding, 12., p.sub)));
            }
            page = page.child(Self::section(title, p)).child(card);
        }
        page
    }

    pub(super) fn exclusions(&self, p: Palette, cx: &Context<Self>) -> impl IntoElement {
        let mut body = vstack()
            .id("exclude-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.content_scroll)
            .px(px(18.))
            .child(
                label(tr::ignore_tip(), 13., p.sub)
                    .line_height(px(21.))
                    .mb(px(16.))
                    .flex_shrink_0(),
            );
        for (index, app) in self.service.settings.exclude_apps.iter().enumerate() {
            body = body.child(
                Self::setting(&format!("{app}.exe"), p)
                    .h(px(44.))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(self.icon_button(
                        ("allow", index),
                        "x",
                        tr::remove(),
                        Action::Allow(index),
                        p,
                        cx,
                    )),
            );
        }
        body
    }

    pub(super) fn primary(
        &self,
        id: &'static str,
        text: &str,
        action: Action,
        p: Palette,
        danger: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let bg = if danger { p.danger } else { p.accent };
        self.button(id, action, cx)
            .h(px(34.))
            .px(px(19.))
            .justify_center()
            .rounded(px(5.))
            .bg(rgb(bg))
            .hover(|el| el.bg(rgb(mix(bg, p.base, 0.13))))
            .active(|el| el.opacity(0.7))
            .child(label(text.to_owned(), 13., p.on_accent).font_weight(FontWeight::SEMIBOLD))
    }
}
