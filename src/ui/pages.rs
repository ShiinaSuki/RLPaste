use super::*;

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
            .h(px(36.))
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
            .h(px(36.))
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
        let mut row = hstack().h(px(29.)).gap(px(10.)).mr(px(-3.));
        for (i, (text, active, action)) in items.iter().enumerate() {
            row = row.child(
                self.button((id, i), *action, cx)
                    .role(Role::RadioButton)
                    .aria_label(text.to_string())
                    .justify_center()
                    .px(px(3.))
                    .h_full()
                    .gap(px(4.))
                    .when(*active, |el| el.child(glyph("check", 13., p.accent)))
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
            .h(px(if self.modal.is_some() { 33. } else { 36. }))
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
            .py(px(9.));
        if !self.service.demo
            && (!self.status.listening
                || !self.status.tray
                || !self.status.fallback
                || (prefs.take_win_v && !self.status.win_v))
        {
            let message = if !self.status.listening {
                "剪贴板监听不可用，请重启应用"
            } else if prefs.take_win_v && !self.status.win_v {
                "Win + V 未能接管，可从托盘打开"
            } else if !self.status.fallback {
                "Ctrl + Alt + V 已被其他应用占用"
            } else {
                "托盘图标不可用，可重新运行程序打开"
            };
            content = content.child(label(message, 12., p.danger).mb(px(6.)));
        }
        content
            .child(Self::setting("外观", p).child(self.choices(
                "theme",
                &[
                    (
                        "深色",
                        prefs.theme == Theme::Dark,
                        Action::Theme(Theme::Dark),
                    ),
                    (
                        "浅色",
                        prefs.theme == Theme::Light,
                        Action::Theme(Theme::Light),
                    ),
                    (
                        "跟随系统",
                        prefs.theme == Theme::System,
                        Action::Theme(Theme::System),
                    ),
                ],
                p,
                cx,
            )))
            .child(Self::setting("单击记录", p).child(self.choices(
                "click-mode",
                &[
                    (
                        "粘贴",
                        prefs.click_action == ClickAction::Paste,
                        Action::ClickMode(ClickAction::Paste),
                    ),
                    (
                        "仅复制",
                        prefs.click_action == ClickAction::Copy,
                        Action::ClickMode(ClickAction::Copy),
                    ),
                    (
                        "预览",
                        prefs.click_action == ClickAction::Preview,
                        Action::ClickMode(ClickAction::Preview),
                    ),
                ],
                p,
                cx,
            )))
            .child(self.switch(6, "粘贴后自动关闭", Action::CloseOnPaste, p, cx))
            .child(self.switch(0, "用 Win + V 打开", Action::ToggleWin, p, cx))
            .child(self.switch(1, "登录 Windows 时启动", Action::ToggleStartup, p, cx))
            .child(self.switch(2, "在鼠标附近打开", Action::ToggleFollow, p, cx))
            .child(self.switch(3, "默认以纯文本粘贴", Action::PlainDefault, p, cx))
            .child(self.switch(4, "过渡动画", Action::ToggleMotion, p, cx))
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
                "忽略的应用",
                Action::Exclusions,
                p,
                cx,
            ))
            .child(self.line_button("data", "database", "数据与迁移", Action::Storage, p, cx))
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
                            .child(label("退出程序", 12., p.sub)),
                    ),
            )
    }

    pub(super) fn storage_page(&self, p: Palette, cx: &Context<Self>) -> impl IntoElement {
        let prefs = &self.service.settings;
        let stats = &self.page.stats;
        vstack().id("storage-scroll").size_full().overflow_y_scroll().track_scroll(&self.content_scroll)
            .px(px(21.)).py(px(8.))
            .child(self.switch(5,"记录剪贴板",Action::Pause,p,cx))
            .child(Self::setting("未收藏上限",p).child(self.choices("count",&[
                ("200",prefs.history_limit==200,Action::HistoryLimit(200)),
                ("1,000",prefs.history_limit==1000,Action::HistoryLimit(1000)),
                ("5,000",prefs.history_limit==5000,Action::HistoryLimit(5000)),
            ],p,cx)))
            .child(Self::setting("单条文件副本",p).child(self.choices("limit",&[
                ("仅路径",prefs.file_limit_mb==0,Action::FileLimit(0)),
                ("32 MB",prefs.file_limit_mb==32,Action::FileLimit(32)),
                ("128 MB",prefs.file_limit_mb==128,Action::FileLimit(128)),
                ("512 MB",prefs.file_limit_mb==512,Action::FileLimit(512)),
            ],p,cx)))
            .child(label("目录、云端占位文件和超限文件仅保存路径。写入时会清理超出条数或 2 GB 的最早未收藏记录。",12.,p.muted)
                .line_height(px(19.)).mt(px(2.)).mb(px(4.)).flex_shrink_0())
            .child(Self::section(&format!("本地数据   ·   {} 条   ·   {}",stats.total,format_size(stats.bytes)),p))
            .child(self.line_button("export","export","导出备份",Action::Export,p,cx))
            .child(self.line_button("merge","import","合并备份",Action::Merge,p,cx))
            .child(self.line_button("directory","folder","打开数据目录",Action::Folder,p,cx))
            .child(self.line_button("clear","trash","清空未收藏记录",Action::Clear,p,cx))
            .child(label("数据库和备份为本地明文，请妥善保管。",11.5,p.muted).mt(px(5.)).flex_shrink_0())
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
                "唤起与查找",
                vec![
                    ("显示或隐藏", "Win + V"),
                    ("备用快捷键", "Ctrl + Alt + V"),
                    ("搜索", "直接输入 / Ctrl + F"),
                    ("切换分类", "Tab / Shift + Tab"),
                    ("选择记录", "↑ / ↓"),
                    ("预览或返回", "Space"),
                    ("清除搜索或返回", "Esc"),
                ],
            ),
            (
                "处理内容",
                vec![
                    ("粘贴所选记录", "Enter"),
                    ("纯文本或文件路径", "Shift + Enter"),
                    ("仅复制", "Ctrl + C"),
                    ("编辑文本或链接", "Ctrl + E / F2"),
                    ("用系统应用打开", "Ctrl + O"),
                    ("选择打开方式", "Ctrl + Shift + O"),
                    ("保存编辑或保存并粘贴", "Ctrl + S / Ctrl + Enter"),
                    ("快速粘贴第 1 至 9 条", "Alt + 1 … 9"),
                    ("收藏或取消收藏", "Ctrl + D"),
                    ("删除记录", "Delete"),
                    ("撤销删除", "Ctrl + Z"),
                    ("更多操作", "右键 / Shift + F10"),
                ],
            ),
            (
                "窗口",
                vec![
                    ("固定窗口", "Ctrl + P"),
                    ("设置", "Ctrl + ,"),
                    ("快捷键", "F1"),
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
                label(
                    "右键任意记录，选择“忽略此应用”即可添加来源。移除后只会记录新复制的内容。",
                    13.,
                    p.sub,
                )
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
                        "移除",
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
