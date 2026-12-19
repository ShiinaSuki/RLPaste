use super::*;
use crate::clipboard::pretty_source;

pub(super) fn category(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "history",
        Filter::Stars => "star",
        Filter::Text => "text",
        Filter::Links => "link",
        Filter::Images => "image",
        Filter::Videos => "film",
        Filter::Files => "folder",
    }
}

impl Panel {
    // Smooth discrete wheel notches. Touchpads already deliver precise deltas
    // with momentum, so they always use GPUI's native scroll path.
    pub(super) fn step_scroll(&mut self, window: &Window) {
        let Some(glide) = self.glide else {
            return;
        };
        let state = self.scroll.0.borrow();
        let limit = state.base_handle.max_offset().y;
        let y = px(glide.value()).clamp(-limit, px(0.));
        state.base_handle.set_offset(point(px(0.), y));
        if glide.running() {
            window.request_animation_frame();
            crate::native::request_paint(self.hwnd, 20);
        } else {
            self.glide = None;
        }
    }

    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if !self.motion || event.delta.precise() || self.modal.is_some() {
            self.glide = None;
            return;
        }
        let state = self.scroll.0.borrow();
        let handle = &state.base_handle;
        let delta = event
            .delta
            .pixel_delta_for_viewport(px(ROW / 3.), handle.bounds().size)
            .y;
        if delta == px(0.) || handle.max_offset().y == px(0.) {
            return;
        }
        let actual = f32::from(handle.offset().y);
        let motion = self.glide.get_or_insert_with(|| Tween::at(actual));
        let d = f32::from(delta);
        let base = if (motion.target() - actual) * d < 0. {
            actual
        } else {
            motion.target()
        };
        let target = (base + d).clamp(-f32::from(handle.max_offset().y), 0.);
        motion.set(target, 132);
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn list(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let body = vstack().size_full();
        let area = div()
            .relative()
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_hidden()
            .mb(px(6.));
        if self.page.rows.is_empty() {
            return body.child(area.child(self.empty(p, cx)));
        }
        let view = cx.entity();
        let list = uniform_list("history", self.page.rows.len(), move |range, _, cx| {
            view.update(cx, |this, cx| {
                range
                    .filter_map(|index| this.item(index, p, cx))
                    .collect::<Vec<_>>()
            })
        })
        .size_full()
        .track_scroll(&self.scroll);
        body.child(area.child(list))
    }

    pub(super) fn search_bar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let active = self.input.active || !self.input.text.is_empty();
        let paused = self.service.settings.paused;
        let filter = self.filter;
        let filtering = filter != Filter::All;
        hstack()
            .h(px(52.))
            .flex_shrink_0()
            .pl(px(16.))
            .pr(px(10.))
            .gap(px(3.))
            .child(
                self.button("search", Action::Search, cx)
                    .when(active, |el| el.flex_1())
                    .when(!active, |el| {
                        el.w(px(if tr::english() { 172. } else { 134. }))
                    })
                    .min_w_0()
                    .h_full()
                    .cursor_text()
                    .gap(px(12.))
                    .role(Role::SearchInput)
                    .aria_label(tr::search_clipboard())
                    .child(glyph("search", 19., if active { p.text } else { p.muted }))
                    .child(self.search_input(p, cx)),
            )
            .when(!self.input.text.is_empty(), |el| {
                el.child(self.icon_button(
                    "clear-query",
                    "x",
                    tr::clear_search(),
                    Action::ClearSearch,
                    p,
                    cx,
                ))
            })
            .when(paused, |el| {
                el.child(self.icon_button(
                    "resume",
                    "play",
                    tr::resume_hint(),
                    Action::Pause,
                    p,
                    cx,
                ))
            })
            .child(
                self.drag_area(
                    div()
                        .h_full()
                        .when(active, |el| el.w(px(64.)).flex_shrink_0())
                        .when(!active, |el| el.flex_1()),
                ),
            )
            .child(self.icon_button(
                "filters",
                if filtering {
                    category(filter)
                } else {
                    "filter"
                },
                tr::filter_hint(),
                Action::Filters,
                p,
                cx,
            ))
            .child(self.icon_button(
                "pin",
                "pin",
                if self.pinned {
                    tr::unpin_hint()
                } else {
                    tr::pin_hint()
                },
                Action::Pin,
                p,
                cx,
            ))
            .child(self.icon_button(
                "settings",
                "sliders",
                tr::settings_hint(),
                Action::Settings,
                p,
                cx,
            ))
            .child(self.icon_button("close", "x", tr::close_hint(), Action::Close, p, cx))
    }

    fn item(&mut self, index: usize, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let row = self.page.rows.get(index)?;
        let id = row.id;
        let selected = self.index == index;
        let highlight = (1. - (index as f32 - self.selection.value()).abs()).clamp(0., 1.);
        let hovered = self.hover == Some(id);
        let hover = if hovered { self.over.value() } else { 0. };
        let bg = mix(mix(p.base, p.hover, hover), p.selected, highlight);
        let media = self.thumbs.iter().find(|(item, _)| *item == id);
        if row.has_thumb
            && media.is_none()
            && !self.loading.contains(&id)
            && self.service.thumbnail(id)
        {
            self.loading.insert(id);
        }
        let thumb = media.and_then(|(_, t)| t.clone());
        let mut icon = center().relative().size(px(34.)).flex_shrink_0();
        if let Some(image) = thumb {
            icon = icon.child(
                img(image)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(px(4.)),
            );
            if row.kind == Kind::Video {
                icon = icon.child(
                    center()
                        .absolute()
                        .inset_0()
                        .rounded(px(4.))
                        .bg(rgba(0x09090b38))
                        .child(glyph("play", 15., 0xffffff)),
                );
            }
        } else {
            icon = icon.child(glyph(
                kind_glyph(row.kind),
                18.5,
                mix(p.muted, p.text, highlight),
            ));
        }
        let source = pretty_source(&row.source);
        let title = row.display_title();
        let mut meta = source.clone();
        if !row.detail.is_empty() {
            meta.push_str("  ·  ");
            meta.push_str(&row.display_detail());
        }
        if row.files > row.archived {
            meta.push_str("  ·  ");
            meta.push_str(tr::path_only());
        }
        let text = vstack()
            .flex_1()
            .min_w_0()
            .justify_center()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(14.))
                    .line_height(px(21.))
                    .text_color(rgb(p.text))
                    .child(highlight_query(&title, &self.page.query.text, p)),
            )
            .child(label(meta, 12., p.muted).truncate().line_height(px(17.)));
        let mut line = self
            .button(("row", id as u64), self.click_action(id), cx)
            .role(Role::ListBoxOption)
            .aria_label(format!("{}, {}, {}", row.kind.label(), title, source))
            .aria_selected(selected)
            .pl(px(7.))
            .pr(px(10.))
            .gap(px(10.))
            .w_full()
            .h(px(ROW))
            .rounded(px(6.))
            .when(highlight > 0. || hovered, |el| el.bg(rgb(bg)))
            .active(|el| el.bg(rgb(mix(bg, p.accent, 0.07))))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.hover = Some(id);
                    this.over.from(0.1, 1., this.duration(135));
                } else if this.hover == Some(id) {
                    this.hover = None;
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| this.act(Action::More(id), window, cx)),
            )
            .on_scroll(cx.listener(|this, event, _, cx| this.wheel(event, cx)))
            .child(icon)
            .child(text);
        if hovered {
            let star = if row.starred { "starred" } else { "star" };
            let action_button = |name: &'static str, tip: &'static str, action: Action| {
                self.button((name, id as u64), action, cx)
                    .role(Role::Button)
                    .aria_label(tip)
                    .size(px(26.))
                    .justify_center()
                    .rounded(px(4.))
                    .text_color(rgb(p.sub))
                    .hover(|el| {
                        el.text_color(rgb(p.accent))
                            .bg(rgb(mix(bg, p.accent, 0.075)))
                    })
                    .active(|el| el.opacity(0.55))
                    .group("row-action")
                    .child(
                        glyph(name, 15.5, p.sub)
                            .group_hover("row-action", |el| el.text_color(rgb(p.accent))),
                    )
                    .tooltip(move |_, cx| cx.new(|_| Tip(tip.into(), p)).into())
            };
            let tools = hstack()
                .flex_shrink_0()
                .gap(px(2.))
                .relative()
                .left(px(2. * (1. - hover)))
                .opacity(0.3 + 0.7 * hover)
                .child(action_button(
                    star,
                    if row.starred {
                        tr::unfavorite()
                    } else {
                        tr::favorite_hint()
                    },
                    Action::Star(id),
                ))
                .child(action_button(
                    "eye",
                    tr::preview_hint(),
                    Action::Preview(id),
                ))
                .child(action_button(
                    "copy",
                    tr::copy_hint(),
                    Action::Apply(id, PasteMode::Copy),
                ))
                .child(action_button("more", tr::more(), Action::More(id)));
            line = line.child(tools);
        } else {
            line = line.child(
                hstack()
                    .gap(px(11.))
                    .flex_shrink_0()
                    .when(row.starred, |el| el.child(glyph("starred", 12., p.sub)))
                    .child(label(age(row.copied, now()), 12., p.muted))
                    .child(
                        center()
                            .w(px(15.))
                            .when(selected, |el| el.child(glyph("enter", 15., p.sub))),
                    ),
            );
        }
        Some(hstack().h(px(ROW)).w_full().px(px(7.)).child(line))
    }

    fn empty(&self, p: Palette, cx: &Context<Self>) -> Div {
        let search = !self.page.query.text.is_empty();
        let fresh = self.page.stats.total == 0;
        let paused = self.service.settings.paused;
        let (title, icon) = if search {
            (tr::no_results(), "search")
        } else if paused && fresh {
            (tr::paused(), "pause")
        } else if fresh {
            (tr::empty_history(), "paste")
        } else if self.filter == Filter::Stars {
            (tr::no_stars(), "star")
        } else {
            (tr::no_clips(), category(self.filter))
        };
        let mut empty = vstack()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .child(glyph(icon, 22., p.muted))
            .child(label(title, 13., p.muted));
        if search || (paused && fresh) {
            empty = empty.child(
                self.button(
                    "restore",
                    if search {
                        Action::ClearSearch
                    } else {
                        Action::Pause
                    },
                    cx,
                )
                .hover(|el| el.opacity(0.7))
                .child(label(
                    if search {
                        tr::clear_search()
                    } else {
                        tr::resume()
                    },
                    13.,
                    p.text,
                )),
            );
        }
        empty
    }
}

fn highlight_query(title: &str, query: &str, p: Palette) -> StyledText {
    let mut highlights = Vec::new();
    for term in query.split_whitespace().take(8) {
        let mut title_ascii = title.to_owned();
        title_ascii.make_ascii_lowercase();
        for (i, part) in title_ascii.match_indices(&term.to_ascii_lowercase()) {
            highlights.push((
                i..i + part.len(),
                HighlightStyle {
                    color: Some(rgb(p.accent).into()),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                },
            ));
        }
    }
    highlights.sort_by_key(|(r, _)| r.start);
    let mut last = 0;
    highlights.retain(|(r, _)| {
        if r.start >= last {
            last = r.end;
            true
        } else {
            false
        }
    });
    StyledText::new(title.to_owned()).with_highlights(highlights)
}
