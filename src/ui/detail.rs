use super::*;
use crate::clipboard::pretty_source;

impl Panel {
    pub(super) fn detail_page(&self, p: Palette, cx: &Context<Self>) -> Div {
        let Some(row) = self.current() else {
            return center().size_full();
        };
        let id = row.id;

        let time = chrono::DateTime::from_timestamp_millis(row.copied)
            .map(|d| {
                d.with_timezone(&chrono::Local)
                    .format(tr::date_pattern())
                    .to_string()
            })
            .unwrap_or_default();
        let mut page = vstack()
            .size_full()
            .px(px(20.))
            .py(px(12.))
            .gap(px(9.))
            .child(
                hstack()
                    .flex_shrink_0()
                    .gap(px(10.))
                    .h(px(44.))
                    .child(
                        center()
                            .size(px(28.))
                            .child(glyph(kind_glyph(row.kind), 19., p.sub)),
                    )
                    .child(
                        vstack()
                            .flex_1()
                            .min_w_0()
                            .child(
                                label(
                                    format!(
                                        "{}   ·   {}",
                                        pretty_source(&row.source),
                                        row.kind.label()
                                    ),
                                    13.5,
                                    p.text,
                                )
                                .truncate(),
                            )
                            .child(label(
                                format!("{time}    ·    {}", tr::copies(row.copies)),
                                11.5,
                                p.muted,
                            )),
                    )
                    .when(row.editable(), |el| {
                        el.child(self.icon_button(
                            "detail-edit",
                            "edit",
                            tr::edit_hint(),
                            Action::Edit(id),
                            p,
                            cx,
                        ))
                    })
                    .when(row.openable(), |el| {
                        el.child(self.icon_button(
                            "detail-open",
                            "external",
                            tr::open_hint(),
                            Action::Open(id, OpenMode::Default, None),
                            p,
                            cx,
                        ))
                    })
                    .child(self.icon_button(
                        "detail-star",
                        if row.starred { "starred" } else { "star" },
                        if row.starred {
                            tr::unfavorite()
                        } else {
                            tr::favorite_hint()
                        },
                        Action::Star(id),
                        p,
                        cx,
                    ))
                    .child(self.icon_button(
                        "detail-more",
                        "more",
                        tr::more(),
                        Action::More(id),
                        p,
                        cx,
                    )),
            );
        let mut content = vstack()
            .id("preview-scroll")
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    this.act(Action::More(id), window, cx);
                }),
            )
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.content_scroll)
            .pt(px(10.))
            .border_t_1()
            .border_color(rgb(p.line))
            .gap(px(9.));
        if let Some(info) = &self.preview {
            if let Some(image) = &info.image {
                let s = image.size(0);
                let height = ((s.height.0 as f32 / (s.width.0 as f32).max(1.)) * 440.).clamp(
                    100.,
                    if row.files == 0 {
                        248.
                    } else if row.kind == Kind::Video {
                        161.
                    } else {
                        182.
                    },
                );
                content = content.child(
                    center().h(px(height)).w_full().flex_shrink_0().child(
                        img(image.clone())
                            .object_fit(ObjectFit::Contain)
                            .size_full()
                            .rounded(px(5.)),
                    ),
                );
            }
            if row.kind == Kind::Video && self.film.duration > 0. {
                content = content.child(self.timeline(id, p, cx));
            }
            if !info.rich.body.is_empty() {
                let styled = StyledText::new(info.rich.body.clone()).with_highlights(
                    info.rich.spans.iter().map(|(range, face)| {
                        (
                            range.clone(),
                            HighlightStyle {
                                font_weight: face.strong.then_some(FontWeight::BOLD),
                                font_style: face.italic.then_some(FontStyle::Italic),
                                color: face.link.then(|| rgb(p.accent).into()),
                                underline: (face.link || face.underline).then_some(
                                    UnderlineStyle {
                                        thickness: px(1.),
                                        ..Default::default()
                                    },
                                ),
                                ..Default::default()
                            },
                        )
                    }),
                );
                content = content.child(
                    div()
                        .w_full()
                        .flex_shrink_0()
                        .text_size(px(15.))
                        .line_height(px(25.))
                        .child(styled),
                );
            }
            if info.truncated {
                content = content.child(label(tr::truncated(), 12., p.muted));
            }
            if row.files > 0 {
                let archived = if row.archived == row.files {
                    tr::archived().to_owned()
                } else if row.archived == 0 {
                    tr::paths_only().into()
                } else if tr::english() {
                    format!("{} of {} files archived", row.archived, row.files)
                } else {
                    format!("已保存 {} / {} 份文件副本", row.archived, row.files)
                };
                content = content.child(
                    label(
                        archived,
                        12.,
                        if row.archived == row.files {
                            p.accent
                        } else {
                            p.muted
                        },
                    )
                    .flex_shrink_0(),
                );
                for path in &info.paths {
                    content = content.child(
                        label(path.clone(), 13., p.sub)
                            .w_full()
                            .line_height(px(21.))
                            .flex_shrink_0(),
                    );
                }
            }
            page = page.child(content).child(
                hstack()
                    .gap(px(7.))
                    .flex_shrink_0()
                    .child(label(info.formats.join("  ·  "), 11.5, p.muted).truncate())
                    .child(space())
                    .child(label(format_size(row.bytes), 11.5, p.muted)),
            );
        } else {
            page = page.child(content.child(label(tr::loading(), 13., p.muted)));
        }
        page.child(
            hstack()
                .h(px(38.))
                .flex_shrink_0()
                .gap(px(7.))
                .child(self.icon_button(
                    "detail-delete",
                    "trash",
                    tr::delete_hint(),
                    Action::Remove(id),
                    p,
                    cx,
                ))
                .child(space())
                .when(row.can_plain, |el| {
                    el.child(
                        self.button("detail-plain", Action::Apply(id, PasteMode::Plain), cx)
                            .rounded(px(5.))
                            .px(px(11.))
                            .h(px(34.))
                            .hover(|el| el.bg(rgb(p.hover)))
                            .child(label(
                                if row.files > 0 {
                                    tr::paste_path()
                                } else {
                                    tr::plain()
                                },
                                12.5,
                                p.sub,
                            )),
                    )
                })
                .child(
                    self.button("detail-copy", Action::Apply(id, PasteMode::Copy), cx)
                        .h(px(34.))
                        .px(px(13.))
                        .rounded(px(5.))
                        .bg(rgb(p.field))
                        .hover(|el| el.bg(rgb(p.hover)))
                        .gap(px(6.))
                        .child(glyph("copy", 14., p.text))
                        .child(label(tr::copy(), 13., p.text)),
                )
                .child(self.primary(
                    "detail-paste",
                    tr::paste(),
                    Action::Apply(id, PasteMode::Paste),
                    p,
                    false,
                    cx,
                )),
        )
    }
}
