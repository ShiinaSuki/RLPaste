use super::*;
use crate::clipboard::pretty_source;

struct MenuItem(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Action,
);

impl Panel {
    fn menu_items(row: &Row) -> Vec<MenuItem> {
        let id = row.id;
        let mut items = vec![MenuItem(
            "preview",
            "eye",
            tr::preview(),
            "Space",
            Action::Preview(id),
        )];
        if row.editable() {
            let name = if row.kind == Kind::Rich {
                tr::edit_plain()
            } else {
                tr::edit()
            };
            items.push(MenuItem("edit", "edit", name, "Ctrl+E", Action::Edit(id)));
        }
        if row.openable() {
            let name = match row.kind {
                Kind::Link => tr::open_link(),
                Kind::Text | Kind::Rich => tr::open_editor(),
                _ if row.files > 1 => tr::pick_to_open(),
                _ => tr::open_default(),
            };
            items.push(MenuItem(
                "open",
                "external",
                name,
                "Ctrl+O",
                Action::Open(id, OpenMode::Default, None),
            ));
            if row.kind != Kind::Link {
                items.push(MenuItem(
                    "open-with",
                    "apps",
                    tr::open_with(),
                    "",
                    Action::Open(id, OpenMode::Choose, None),
                ));
            }
        }
        if row.files > 0 {
            items.push(MenuItem(
                "reveal",
                "folder",
                tr::show_in_folder(),
                "",
                Action::Open(id, OpenMode::Reveal, None),
            ));
        }
        items.push(MenuItem(
            "copy",
            "copy",
            tr::copy_only(),
            "Ctrl+C",
            Action::Apply(id, PasteMode::Copy),
        ));
        if row.can_plain {
            let name = if row.files > 0 {
                tr::paste_path()
            } else {
                tr::paste_plain()
            };
            items.push(MenuItem(
                "plain",
                "text",
                name,
                "",
                Action::Apply(id, PasteMode::Plain),
            ));
        }
        items.push(MenuItem(
            "star",
            "star",
            if row.starred {
                tr::unfavorite()
            } else {
                tr::favorite()
            },
            "Ctrl+D",
            Action::Star(id),
        ));
        if row.source != "Windows" {
            items.push(MenuItem(
                "exclude",
                "skip",
                tr::ignore_app(),
                "",
                Action::Exclude(id),
            ));
        }
        items.push(MenuItem(
            "delete",
            "trash",
            tr::delete_clip(),
            "Del",
            Action::Remove(id),
        ));
        items
    }

    pub(super) fn menu_key(&mut self, modal: Modal, e: &KeyDownEvent) -> Option<Action> {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        let items = match modal {
            Modal::Actions(id) => Self::menu_items(self.row(id)?),
            Modal::PickFile(_, _) => vec![],
            _ => return None,
        };
        let count = if items.is_empty() {
            self.file_choices.len()
        } else {
            items.len()
        };
        if count == 0 || key == "escape" {
            return Some(Action::Dismiss);
        }
        if let Some(hint) = match (m.control, key) {
            (true, "e") | (false, "f2") => Some("Ctrl+E"),
            (true, "o") if !m.shift => Some("Ctrl+O"),
            (true, "c") => Some("Ctrl+C"),
            (true, "d") => Some("Ctrl+D"),
            (false, "delete") => Some("Del"),
            (false, "space") => Some("Space"),
            _ => None,
        } {
            return items
                .iter()
                .find(|item| item.3 == hint && !e.is_held)
                .map(|item| item.4);
        }
        let next = match key {
            "down" => self.menu_index.map_or(0, |i| (i + 1) % count),
            "up" => self
                .menu_index
                .map_or(count - 1, |i| (i + count - 1) % count),
            "home" => 0,
            "end" => count - 1,
            "enter" if !e.is_held => {
                let index = self.menu_index?;
                return match modal {
                    Modal::PickFile(id, mode) => Some(Action::Open(id, mode, Some(index))),
                    _ => items.get(index).map(|item| item.4),
                };
            }
            "o" if m.control && m.shift && !e.is_held => {
                return items
                    .iter()
                    .find(|item| item.0 == "open-with")
                    .map(|item| item.4);
            }
            _ => return None,
        };
        self.menu_index = Some(next);
        if matches!(modal, Modal::PickFile(_, _)) {
            self.file_scroll.scroll_to_item(next);
        }
        None
    }

    pub(super) fn menu_height(row: &Row) -> f32 {
        Self::menu_items(row).len() as f32 * 33. + 25.
    }

    pub(super) fn modal_layer(
        &self,
        modal: Modal,
        p: Palette,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let alpha = self.modal_fade.value();
        let layer = center()
            .absolute()
            .inset_0()
            .rounded(px(RADIUS))
            .when(!matches!(modal, Modal::Actions(_) | Modal::Filters), |el| {
                el.bg(rgba(0x080a1052))
            })
            .occlude()
            .opacity(alpha)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.act(Action::Dismiss, window, cx)),
            );
        let card = vstack()
            .relative()
            .top(px((1. - alpha) * 8.))
            .w(px(340.))
            .max_w(relative(0.92))
            .px(px(19.))
            .py(px(17.))
            .bg(rgb(p.raised))
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(p.outline))
            .shadow_md()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if modal == Modal::Filters {
            let mut menu = card
                .absolute()
                .w(px(160.))
                .px(px(12.))
                .py(px(5.))
                .right(px(82.))
                .top(px(44. + (1. - alpha) * 4.));
            for (index, filter) in Filter::TABS.into_iter().enumerate() {
                let selected = filter == self.filter;
                menu = menu.child(
                    self.button(("filter", index), Action::Tab(filter), cx)
                        .h(px(32.))
                        .mx(px(-6.))
                        .px(px(7.))
                        .gap(px(11.))
                        .rounded(px(4.))
                        .role(Role::MenuItem)
                        .aria_label(filter.name())
                        .hover(|el| el.bg(rgb(mix(p.raised, p.accent, 0.07))))
                        .child(glyph(super::list::category(filter), 16., p.sub))
                        .child(label(filter.name(), 13., p.text))
                        .child(space())
                        .when(selected, |el| el.child(glyph("check", 15., p.text))),
                );
            }
            return layer.child(menu);
        }
        if let Modal::Actions(id) = modal {
            let Some(row) = self.row(id) else {
                return layer.child(card);
            };
            let available = window.viewport_size() - size(px(2.), px(2.));
            let items = Self::menu_items(row);
            let width = if tr::english() { 242. } else { 215. };
            let height = Self::menu_height(row);
            let x = self
                .menu_anchor
                .x
                .min(available.width - px(width + 7.))
                .max(px(6.));
            let y = self
                .menu_anchor
                .y
                .min(px(self.height.target() - height - 9.))
                .max(px(6.));
            let mut menu = card
                .absolute()
                .w(px(width))
                .px(px(12.))
                .py(px(5.))
                .left(x)
                .top(y + px((1. - alpha) * 4.));
            let mut separated = false;
            for (index, MenuItem(key, icon, title, hint, action)) in items.into_iter().enumerate() {
                if !separated && matches!(action, Action::Exclude(_) | Action::Remove(_)) {
                    menu = menu.child(
                        div()
                            .w_full()
                            .h(px(1.))
                            .flex_shrink_0()
                            .bg(rgb(p.outline))
                            .my(px(6.)),
                    );
                    separated = true;
                }
                menu = menu.child(
                    self.line_button(key, icon, title, action, p, cx)
                        .role(Role::MenuItem)
                        .when(self.menu_index == Some(index), |el| {
                            el.bg(rgb(mix(p.raised, p.accent, 0.09)))
                        })
                        .when(!hint.is_empty(), |el| {
                            el.child(space()).child(label(hint, 11.5, p.muted))
                        }),
                );
            }
            return layer.child(menu);
        }
        if let Modal::PickFile(id, mode) = modal {
            let mut files = vstack()
                .id(("pick-file", id as u64))
                .max_h(px(46. * 6.))
                .track_scroll(&self.file_scroll)
                .overflow_y_scroll();
            for (index, path) in self.file_choices.iter().enumerate() {
                let file = std::path::Path::new(path);
                let leaf = file.file_name().and_then(|n| n.to_str()).unwrap_or(path);
                let owner = file.parent().and_then(|n| n.to_str()).unwrap_or_default();
                files = files.child(
                    self.button(("pick", index), Action::Open(id, mode, Some(index)), cx)
                        .h(px(46.))
                        .flex_shrink_0()
                        .gap(px(11.))
                        .px(px(8.))
                        .rounded(px(5.))
                        .aria_label(path.clone())
                        .when(self.menu_index == Some(index), |el| {
                            el.bg(rgb(mix(p.raised, p.accent, 0.09)))
                        })
                        .hover(|el| el.bg(rgb(p.hover)))
                        .child(glyph(
                            kind_glyph(Kind::for_paths(std::slice::from_ref(path))),
                            17.,
                            p.sub,
                        ))
                        .child(
                            vstack()
                                .min_w_0()
                                .flex_1()
                                .child(label(leaf.to_owned(), 13.5, p.text).truncate())
                                .child(label(owner.to_owned(), 11.5, p.muted).truncate()),
                        ),
                );
            }
            return layer.child(
                card.w(px(400.))
                    .px(px(11.))
                    .py(px(9.))
                    .child(
                        hstack()
                            .pl(px(8.))
                            .mb(px(6.))
                            .child(
                                label(tr::choose_file(), 14., p.text)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(space())
                            .child(self.icon_button(
                                "cancel-pick",
                                "x",
                                tr::cancel(),
                                Action::Dismiss,
                                p,
                                cx,
                            )),
                    )
                    .child(files),
            );
        }
        let stats = &self.page.stats;
        let (title, detail, button, danger) = match modal {
            Modal::Discard => (
                tr::discard_question(),
                tr::discard_explanation().into(),
                tr::discard(),
                true,
            ),
            Modal::Clear => (
                tr::clear_question(),
                tr::clear_summary(stats.total - stats.stars, stats.stars),
                tr::clear(),
                true,
            ),
            Modal::Exclude(id) => (
                tr::ignore_question(),
                tr::ignore_summary(
                    self.row(id)
                        .map(|r| pretty_source(&r.source))
                        .unwrap_or_default(),
                ),
                tr::ignore(),
                false,
            ),
            Modal::Export => (
                tr::export_title(),
                tr::export_summary(stats.total, stats.references),
                tr::choose_location(),
                false,
            ),
            Modal::Import => (
                tr::merge_title(),
                tr::merge_explanation().into(),
                tr::choose_backup(),
                false,
            ),
            _ => unreachable!(),
        };
        layer.child(
            card.child(label(title, 16., p.text).font_weight(FontWeight::SEMIBOLD))
                .child(label(detail, 13., p.sub).line_height(px(22.)).mt(px(10.)))
                .child(
                    hstack()
                        .mt(px(20.))
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            self.button("cancel", Action::Dismiss, cx)
                                .h(px(34.))
                                .px(px(14.))
                                .rounded(px(5.))
                                .hover(|el| el.bg(rgb(p.hover)))
                                .child(label(tr::cancel(), 13., p.sub)),
                        )
                        .child(self.primary("confirm", button, Action::Confirm, p, danger, cx)),
                ),
        )
    }
}
