//! Single-line UTF-8 search editor. GPUI / Windows IME ranges are UTF-16,
//! glyph layout uses byte indices, and keyboard movement uses grapheme clusters.
use super::{Panel, Screen, style::*};
use crate::i18n as tr;
use gpui::{prelude::*, *};
use std::{cell::RefCell, ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
struct Metrics {
    line: ShapedLine,
    origin: Point<Pixels>,
    offset: Pixels,
}

#[derive(Default)]
pub(super) struct Editor {
    pub text: String,
    pub marked: Option<Range<usize>>,
    pub active: bool,
    pub(super) anchor: usize,
    pub(super) caret: usize,
    metrics: Rc<RefCell<Metrics>>,
    dragging: bool,
}

pub(super) fn byte(s: &str, utf16: usize) -> usize {
    let mut n = 0;
    for (offset, ch) in s.char_indices() {
        n += ch.len_utf16();
        if n > utf16 {
            return offset;
        }
    }
    s.len()
}
fn utf16(s: &str, offset: usize) -> usize {
    s[..offset].encode_utf16().count()
}

impl Editor {
    pub fn clear(&mut self) {
        self.text.clear();
        self.anchor = 0;
        self.caret = 0;
        self.marked = None;
        self.metrics.borrow_mut().offset = px(0.);
    }
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.caret.max(self.anchor)
    }
    pub(super) fn bytes(&self, r: Range<usize>) -> Range<usize> {
        let a = byte(&self.text, r.start);
        a..byte(&self.text, r.end).max(a)
    }
    fn utf16(&self, r: Range<usize>) -> Range<usize> {
        utf16(&self.text, r.start)..utf16(&self.text, r.end)
    }
    pub fn replace(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        mark: bool,
        selected: Option<Range<usize>>,
    ) {
        let r = range
            .map(|r| self.bytes(r))
            .or_else(|| self.marked.take())
            .unwrap_or_else(|| self.selection());
        let remaining = 256usize.saturating_sub(
            self.text[..r.start].chars().count() + self.text[r.end..].chars().count(),
        );
        let value = value
            .chars()
            .take(remaining)
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect::<String>();
        self.text.replace_range(r.clone(), &value);
        let end = r.start + value.len();
        self.marked = (mark && !value.is_empty()).then_some(r.start..end);
        self.active = true;
        if let Some(selection) = selected {
            self.anchor = r.start + byte(&value, selection.start);
            self.caret = r.start + byte(&value, selection.end);
        } else {
            self.anchor = end;
            self.caret = end;
        }
    }
    pub fn all(&mut self) {
        self.active = true;
        self.anchor = 0;
        self.caret = self.text.len();
    }
    pub fn navigate(&mut self, key: &str, shift: bool, control: bool) {
        self.active = true;
        let sel = self.selection();
        let next = match key {
            "home" => 0,
            "end" => self.text.len(),
            "left" if !sel.is_empty() && !shift => sel.start,
            "right" if !sel.is_empty() && !shift => sel.end,
            "left" if control => self.text[..self.caret]
                .unicode_word_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0),
            "right" if control => self.text[self.caret..]
                .unicode_word_indices()
                .next()
                .map(|(i, s)| self.caret + i + s.len())
                .unwrap_or(self.text.len()),
            "left" => self.text[..self.caret]
                .grapheme_indices(true)
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0),
            "right" => self.text[self.caret..]
                .graphemes(true)
                .next()
                .map(|s| self.caret + s.len())
                .unwrap_or(self.text.len()),
            _ => self.caret,
        };
        self.caret = next;
        if !shift {
            self.anchor = next;
        }
    }
    pub fn erase(&mut self, forward: bool, word: bool) {
        if self.selection().is_empty() {
            self.navigate(if forward { "right" } else { "left" }, true, word);
        }
        self.replace(None, "", false, None);
    }
    fn index(&self, x: Pixels) -> usize {
        let metrics = self.metrics.borrow();
        let b = metrics
            .line
            .closest_index_for_x(x - metrics.origin.x)
            .min(self.text.len());
        self.text.floor_char_boundary(b)
    }
}

impl Panel {
    pub(super) fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.blink = true;
        self.refresh(true);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub(super) fn search_input(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = &self.input;
        let placeholder = editor.text.is_empty();
        let text = if placeholder {
            if self.filter == crate::model::Filter::All {
                tr::search_clipboard().to_owned()
            } else if tr::english() {
                format!("Search {}", self.filter.name().to_lowercase())
            } else {
                format!("搜索{}", self.filter.name())
            }
        } else {
            editor.text.clone()
        };
        let color = if placeholder { p.muted } else { p.text };
        let anchor = editor.anchor;
        let caret = editor.caret;
        let metrics = editor.metrics.clone();
        let show_caret = self.blink && editor.active && self.shown;
        let mark = editor.marked.clone();
        let focus = self.focus.clone();
        let view = cx.entity();
        let canvas = canvas(
            move |_bounds, window, _| {
                let run = TextRun {
                    len: text.len(),
                    font: ui_font(),
                    color: rgb(color).into(),
                    ..Default::default()
                };
                window
                    .text_system()
                    .shape_line(text.into(), px(16.), &[run], None)
            },
            move |bounds, line, window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
                let head = line.x_for_index(caret);
                let tail = line.x_for_index(anchor);
                let width = bounds.size.width - px(3.);
                let mut offset = metrics.borrow().offset;
                if placeholder {
                    offset = px(0.);
                } else {
                    if head < offset {
                        offset = head;
                    }
                    if head > offset + width {
                        offset = head - width;
                    }
                    offset = offset.min(line.width() - width).max(px(0.));
                }
                let origin = point(bounds.left() + px(1.) - offset, bounds.top());
                let height = bounds.size.height;
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    if head != tail {
                        let select = Bounds::new(
                            point(origin.x + head.min(tail), origin.y + px(2.)),
                            size((head - tail).abs(), height - px(4.)),
                        );
                        window.paint_quad(
                            fill(select, rgb(mix(p.field, p.accent, 0.3))).corner_radii(px(2.)),
                        );
                    }
                    let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
                    if let Some(mark) = mark {
                        let start = line.x_for_index(mark.start);
                        let end = line.x_for_index(mark.end);
                        window.paint_quad(fill(
                            Bounds::new(
                                point(origin.x + start, bounds.bottom() - px(2.)),
                                size(end - start, px(1.)),
                            ),
                            rgb(p.accent),
                        ));
                    }
                    if show_caret && head == tail && window.is_window_active() {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(origin.x + head, origin.y + px(4.)),
                                size(px(1.4), height - px(8.)),
                            ),
                            rgb(p.accent),
                        ));
                    }
                });
                *metrics.borrow_mut() = Metrics {
                    line,
                    origin,
                    offset,
                };
            },
        )
        .size_full();

        div()
            .id("editor")
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .cursor_text()
            .child(canvas)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    let index = this.input.index(event.position.x);
                    this.input.active = true;
                    this.input.dragging = true;
                    if event.click_count >= 2 {
                        this.input.all();
                    } else {
                        if !event.modifiers.shift {
                            this.input.anchor = index;
                        }
                        this.input.caret = index;
                    }
                    this.blink = true;
                    window.notify_text_selection_changed(&this.focus);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if event.dragging() && this.input.dragging {
                    this.input.caret = this.input.index(event.position.x);
                    window.notify_text_selection_changed(&this.focus);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.input.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.input.dragging = false),
            )
    }
}

impl Panel {
    fn active_field(&self) -> &Editor {
        self.draft
            .as_ref()
            .map_or(&self.input, |draft| &draft.input)
    }
}

impl EntityInputHandler for Panel {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let field = self.active_field();
        let r = field.bytes(r);
        *adjusted = Some(field.utf16(r.clone()));
        Some(field.text[r].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let field = self.active_field();
        Some(UTF16Selection {
            range: field.utf16(field.selection()),
            reversed: field.caret < field.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let field = self.active_field();
        field.marked.clone().map(|r| field.utf16(r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(draft) = self.draft.as_mut() {
            draft.input.marked = None;
        } else {
            self.input.marked = None;
        }
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == Screen::Edit && self.shown && self.modal.is_none() {
            if !text.chars().all(char::is_control) || text.is_empty() {
                self.insert_edit(range, text, false, None, window, cx);
            }
            return;
        }
        if self.screen != Screen::List || self.modal.is_some() || !self.shown {
            return;
        }
        if text.chars().all(char::is_control) && !text.is_empty() {
            return;
        }
        self.input.replace(range, text, false, None);
        self.edited(window, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == Screen::Edit && self.shown && self.modal.is_none() {
            self.insert_edit(range, text, true, selection, window, cx);
            return;
        }
        if self.screen != Screen::List || self.modal.is_some() || !self.shown {
            return;
        }
        self.input.replace(range, text, true, selection);
        self.edited(window, cx);
    }
    fn bounds_for_range(
        &mut self,
        utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if let Some(draft) = &self.draft {
            return Some(draft.range_bounds(utf16, bounds));
        }
        let m = self.input.metrics.borrow();
        let range = self.input.bytes(utf16);
        let x = m.origin.x + m.line.x_for_index(range.start);
        let right = m.origin.x + m.line.x_for_index(range.end);
        Some(Bounds::new(
            point(x.clamp(bounds.left(), bounds.right()), bounds.top()),
            size((right - x).max(px(1.)), bounds.size.height),
        ))
    }
    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        if let Some(draft) = &self.draft {
            return Some(utf16(&draft.input.text, draft.hit(position)));
        }
        Some(utf16(&self.input.text, self.input.index(position.x)))
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.active_field().text.encode_utf16().count())
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        let field = match self.draft.as_mut() {
            Some(draft) => {
                draft.reveal();
                &mut draft.input
            }
            None => &mut self.input,
        };
        let r = field.bytes(r);
        field.anchor = r.start;
        field.caret = r.end;
        cx.notify();
    }
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.shown
            && self.modal.is_none()
            && (self.screen == Screen::List || self.draft.as_ref().is_some_and(|d| !d.saving))
    }
}

#[cfg(test)]
mod tests {
    use super::Editor;
    #[test]
    fn composition_uses_utf16_and_grapheme_navigation() {
        let mut input = Editor::default();
        input.replace(None, "📍上海", false, None);
        input.replace(Some(2..4), "bei", true, Some(3..3));
        assert_eq!(input.text, "📍bei");
        input.replace(None, "北京", false, None);
        assert_eq!(input.text, "📍北京");
        input.replace(None, "👩‍🚀", false, None);
        input.erase(false, false);
        assert_eq!(input.text, "📍北京");
        input.navigate("home", false, false);
        input.erase(true, false);
        assert_eq!(input.text, "北京");
    }
    #[test]
    fn long_input_stays_bounded() {
        let mut input = Editor::default();
        input.replace(None, &"a\r\n".repeat(512), false, None);
        assert_eq!(input.text.len(), 256);
        assert!(!input.text.contains('\n'));
    }
}
