//! A separate multiline buffer keeps edits and the history search independent.
use super::*;
use std::{cell::RefCell, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

const LINE: Pixels = px(24.);

struct Snapshot {
    text: String,
    anchor: usize,
    caret: usize,
}

pub(super) struct Draft {
    pub source: EditSource,
    pub input: Editor,
    pub saving: bool,
    pub paste: Option<(u64, u32)>,
    original: String,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    view: Rc<RefCell<Layout>>,
    dragging: bool,
    goal_x: Option<Pixels>,
}

fn normalize(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

impl Draft {
    pub fn new(source: EditSource) -> Self {
        let original = normalize(&source.text);
        let mut input = Editor::default();
        input.text.clone_from(&original);
        input.active = true;
        Self {
            source,
            input,
            original,
            undo: VecDeque::new(),
            redo: Vec::new(),
            saving: false,
            paste: None,
            view: Rc::default(),
            dragging: false,
            goal_x: None,
        }
    }

    pub fn measure(&self, window: &Window, color: u32) {
        // Outer border, text insets and room for the scroll indicator.
        let width = (window.viewport_size().width - px(42.)).max(px(10.));
        self.view
            .borrow_mut()
            .reflow(&self.input.text, width, color, window);
    }
    pub fn panel_height(&self) -> f32 {
        let content = f32::from(self.view.borrow().height);
        (141. + content.max(4. * f32::from(LINE))).min(HEIGHT)
    }

    pub fn dirty(&self) -> bool {
        self.input.text != self.original
    }
    pub fn change(&self, as_copy: bool) -> EditChange {
        let text = if !self.dirty() {
            self.source.text.clone()
        } else if self.source.text.contains("\r\n") || !self.source.text.contains('\n') {
            self.input.text.replace('\n', "\r\n")
        } else {
            self.input.text.clone()
        };
        EditChange {
            id: self.source.id,
            fingerprint: self.source.fingerprint,
            text,
            as_copy: as_copy || self.source.copy_only,
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.input.text.clone(),
            anchor: self.input.anchor,
            caret: self.input.caret,
        }
    }
    pub fn can_move(&self, redo: bool) -> bool {
        if redo {
            !self.redo.is_empty()
        } else {
            !self.undo.is_empty()
        }
    }
    pub fn history(&mut self, redo: bool) {
        if self.saving || self.input.marked.is_some() {
            return;
        }
        let state = if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        };
        if let Some(state) = state {
            let before = self.snapshot();
            if redo {
                self.undo.push_back(before);
            } else {
                self.redo.push(before);
            }
            self.input.text = state.text;
            self.input.anchor = state.anchor;
            self.input.caret = state.caret;
            self.reveal();
        }
    }
    pub fn reveal(&mut self) {
        self.view.borrow_mut().follow = true;
        self.goal_x = None;
    }
    pub fn replace(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        mark: bool,
        selected: Option<Range<usize>>,
    ) -> bool {
        if self.saving {
            return false;
        }
        let r = range
            .map(|r| self.input.bytes(r))
            .or_else(|| self.input.marked.clone())
            .unwrap_or_else(|| self.input.selection());
        let value = normalize(value);
        if self.input.text.len() - r.len() + value.len() > MAX_EDIT_BYTES || value.contains('\0') {
            return false;
        }
        // All IME composition updates and the final commit form one undo step.
        if self.input.marked.is_none() && (mark || self.input.text[r.clone()] != value) {
            self.undo.push_back(self.snapshot());
            if self.undo.len() > 64 {
                self.undo.pop_front();
            }
            self.redo.clear();
        }
        self.input.text.replace_range(r.clone(), &value);
        let end = r.start + value.len();
        self.input.marked = (mark && !value.is_empty()).then_some(r.start..end);
        if let Some(sel) = selected {
            self.input.anchor = r.start + input::byte(&value, sel.start);
            self.input.caret = r.start + input::byte(&value, sel.end);
        } else {
            self.input.anchor = end;
            self.input.caret = end;
        }
        self.reveal();
        true
    }
    pub fn erase(&mut self, forward: bool, word: bool) {
        if self.saving {
            return;
        }
        if self.input.selection().is_empty() {
            // Snapshot the caret before extending the deletion range.
            let before = (self.input.anchor, self.input.caret);
            self.input
                .navigate(if forward { "right" } else { "left" }, true, word);
            if self.input.selection().is_empty() {
                return;
            }
            self.replace(None, "", false, None);
            if let Some(state) = self.undo.back_mut() {
                (state.anchor, state.caret) = before;
            }
        } else {
            self.replace(None, "", false, None);
        }
    }
    pub fn navigate(&mut self, key: &str, shift: bool, ctrl: bool) {
        if matches!(key, "up" | "down" | "pageup" | "pagedown") {
            let view = self.view.borrow();
            let pos = view.point_at(self.input.caret);
            let x = *self.goal_x.get_or_insert(pos.x);
            let step = match key {
                "up" => -LINE,
                "down" => LINE,
                "pageup" => -(view.bounds.size.height - LINE).max(LINE),
                _ => (view.bounds.size.height - LINE).max(LINE),
            };
            let index = view.at(point(x, pos.y + step + LINE * 0.5));
            self.input.caret = self.safe_index(index);
        } else if !ctrl && (key == "home" || key == "end") {
            let view = self.view.borrow();
            let p = view.point_at(self.input.caret);
            let x = if key == "home" {
                px(-1.)
            } else {
                view.bounds.size.width + px(8.)
            };
            self.input.caret = self.safe_index(view.at(point(x, p.y + LINE * 0.5)));
            self.goal_x = None;
        } else {
            self.input.navigate(key, shift, ctrl);
            self.goal_x = None;
        }
        if !shift {
            self.input.anchor = self.input.caret;
        }
        self.view.borrow_mut().follow = true;
    }
    fn safe_index(&self, idx: usize) -> usize {
        self.input
            .text
            .floor_char_boundary(idx.min(self.input.text.len()))
    }
    pub fn hit(&self, position: Point<Pixels>) -> usize {
        let view = self.view.borrow();
        self.safe_index(view.at(position - view.origin()))
    }
    fn mouse(&mut self, event: &MouseDownEvent) {
        let index = self.hit(event.position);
        self.dragging = true;
        let text = &self.input.text;
        let (a, b) = match event.click_count {
            0 | 1 => (
                if event.modifiers.shift {
                    self.input.anchor
                } else {
                    index
                },
                index,
            ),
            2 => text
                .split_word_bound_indices()
                .find(|(start, s)| index < *start + s.len())
                .map(|(start, s)| (start, start + s.len()))
                .unwrap_or((index, index)),
            _ => (
                text[..index].rfind('\n').map_or(0, |i| i + 1),
                text[index..].find('\n').map_or(text.len(), |i| index + i),
            ),
        };
        self.input.anchor = a;
        self.input.caret = b;
        self.reveal();
    }
    pub fn range_bounds(&self, r: Range<usize>, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        let view = self.view.borrow();
        let r = self.input.bytes(r);
        let start = view.origin() + view.point_at(r.start);
        let end = view.origin() + view.point_at(r.end);
        Bounds::new(
            point(
                start.x.clamp(bounds.left(), bounds.right()),
                start
                    .y
                    .clamp(bounds.top(), (bounds.bottom() - LINE).max(bounds.top())),
            ),
            size((end.x - start.x).max(px(1.)), LINE),
        )
    }
}

struct Paragraph {
    start: usize,
    top: Pixels,
    line: WrappedLine,
}

#[derive(Default)]
struct Layout {
    rows: Vec<Paragraph>,
    wrap_width: Pixels,
    text: String,
    color: u32,
    bounds: Bounds<Pixels>,
    height: Pixels,
    scroll: Pixels,
    follow: bool,
}

impl Layout {
    fn origin(&self) -> Point<Pixels> {
        self.bounds.origin - point(px(0.), self.scroll)
    }
    fn point_at(&self, index: usize) -> Point<Pixels> {
        let n = self
            .rows
            .partition_point(|r| r.start <= index)
            .saturating_sub(1);
        let Some(row) = self.rows.get(n) else {
            return Point::default();
        };
        let local = index.saturating_sub(row.start).min(row.line.len());
        let mut p = row.line.position_for_index(local, LINE).unwrap_or_default();
        // A soft wrap shares a byte index between the end of one visual row
        // and the beginning of the next. Prefer the leading edge for navigation.
        if local < row.line.len()
            && p.x > px(0.)
            && let Some(boundary) = row.line.wrap_boundaries().get((p.y / LINE) as usize)
        {
            let glyph = &row.line.runs()[boundary.run_ix].glyphs[boundary.glyph_ix];
            if glyph.index == local {
                p.x = px(0.);
                p.y += LINE;
            }
        }
        p.y += row.top;
        p
    }
    fn at(&self, p: Point<Pixels>) -> usize {
        if p.y < px(0.) {
            return 0;
        }
        if p.y >= self.height {
            return self.text.len();
        }
        let n = self
            .rows
            .partition_point(|row| row.top <= p.y)
            .saturating_sub(1);
        let Some(row) = self.rows.get(n) else {
            return 0;
        };
        let pos = point(p.x, p.y - row.top);
        let index = row
            .line
            .closest_index_for_position(pos, LINE)
            .unwrap_or_else(|v| v);
        row.start + index
    }
    fn reflow(&mut self, text: &str, width: Pixels, color: u32, window: &Window) {
        if self.text != text
            || self.wrap_width != width
            || self.color != color
            || self.rows.is_empty()
        {
            self.rows.clear();
            self.height = px(0.);
            let run = TextRun {
                len: text.len(),
                font: ui_font(),
                color: rgb(color).into(),
                ..Default::default()
            };
            let lines = window
                .text_system()
                .shape_text(text.to_owned().into(), px(15.), &[run], Some(width), None)
                .unwrap_or_default();
            let mut start = 0;
            for line in lines {
                let top = self.height;
                self.height += line.size(LINE).height;
                let end = start + line.len();
                self.rows.push(Paragraph { start, top, line });
                start = end + 1;
            }
            self.color = color;
            self.wrap_width = width;
            text.clone_into(&mut self.text);
            self.follow = true;
        }
    }
    fn prepare(&mut self, bounds: Bounds<Pixels>, caret: usize) {
        if self.bounds.size.height != bounds.size.height {
            self.follow = true;
        }
        self.bounds = bounds;
        if self.follow {
            let y = self.point_at(caret).y;
            self.scroll = self.scroll.min(y).max(y + LINE - bounds.size.height);
            self.follow = false;
        }
        self.scroll = self
            .scroll
            .clamp(px(0.), (self.height - bounds.size.height).max(px(0.)));
    }
}

impl Layout {
    fn highlight(&self, range: Range<usize>, underline: bool, color: u32, window: &mut Window) {
        if range.is_empty() {
            return;
        }
        let from = self.point_at(range.start);
        let to = self.point_at(range.end);
        let mut y = from.y.max(LINE * (self.scroll / LINE).floor());
        let bottom = to.y.min(self.scroll + self.bounds.size.height);
        while y <= bottom {
            let x = if y == from.y { from.x } else { px(0.) };
            let end = if y == to.y {
                to.x
            } else {
                let end_ix = self.at(point(self.bounds.size.width, y + px(1.)));
                let point = self.point_at(end_ix);
                if point.y == y {
                    point.x + px(5.)
                } else {
                    self.bounds.size.width - px(3.)
                }
            };
            if end > x {
                let thickness = if underline { px(1.) } else { LINE - px(1.) };
                let origin = self.origin() + point(x, y + LINE - thickness);
                window.paint_quad(fill(
                    Bounds::new(origin, size(end - x, thickness)),
                    rgb(color),
                ));
            }
            y += LINE;
        }
    }
    fn paint(
        &self,
        p: Palette,
        selection: Range<usize>,
        mark: Option<Range<usize>>,
        caret: Option<usize>,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(
            Some(ContentMask {
                bounds: self.bounds,
            }),
            |window| {
                self.highlight(selection, false, mix(p.base, p.accent, 0.24), window);
                let origin = self.origin();
                let first = self
                    .rows
                    .partition_point(|r| r.top + r.line.size(LINE).height < self.scroll);
                for paragraph in &self.rows[first..] {
                    let pos = origin + point(px(0.), paragraph.top);
                    if pos.y > self.bounds.bottom() {
                        break;
                    }
                    let _ = paragraph
                        .line
                        .paint(pos, LINE, TextAlign::Left, None, window, cx);
                }
                if let Some(mark) = mark {
                    self.highlight(mark, true, p.accent, window);
                }
                if let Some(index) = caret {
                    let dot = origin + self.point_at(index) + point(px(0.), px(3.));
                    window.paint_quad(fill(
                        Bounds::new(dot, size(px(1.35), LINE - px(5.))),
                        rgb(p.accent),
                    ));
                }
                if self.height > self.bounds.size.height {
                    let h = self.bounds.size.height;
                    let thumb = (h * (h / self.height)).max(px(16.)).min(h);
                    let y = (h - thumb) * (self.scroll / (self.height - h));
                    let pos = point(self.bounds.right() - px(3.), self.bounds.top() + y);
                    window.paint_quad(
                        fill(
                            Bounds::new(pos, size(px(2.5), thumb)),
                            rgb(mix(p.base, p.muted, 0.5)),
                        )
                        .corner_radii(px(1.5)),
                    );
                }
            },
        );
    }
}

impl Panel {
    pub(super) fn edit_field(
        &self,
        draft: &Draft,
        p: Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let selection = draft.input.selection();
        let caret = draft.input.caret;
        let show = self.blink
            && self.shown
            && selection.is_empty()
            && !draft.saving
            && self.modal.is_none();
        let mark = draft.input.marked.clone();
        let view = draft.view.clone();
        let entity = cx.entity();
        let focus = self.focus.clone();
        let enabled = self.modal.is_none() && !draft.saving;
        let field = canvas(
            move |bounds, _, _| {
                view.borrow_mut().prepare(bounds, caret);
                view
            },
            move |bounds, view, window, cx| {
                if enabled {
                    window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                }
                let cursor = (show && window.is_window_active()).then_some(caret);
                view.borrow().paint(p, selection, mark, cursor, window, cx);
            },
        )
        .size_full();
        div()
            .id("edit-field")
            .size_full()
            .cursor_text()
            .role(Role::MultilineTextInput)
            .aria_label(tr::edit())
            .child(field)
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                if let Some(draft) = this.draft.as_ref() {
                    let mut view = draft.view.borrow_mut();
                    let delta = event.delta.pixel_delta_for_viewport(LINE, view.bounds.size);
                    let limit = (view.height - view.bounds.size.height).max(px(0.));
                    view.scroll = (view.scroll - delta.y).clamp(px(0.), limit);
                    view.follow = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    if let Some(draft) = this.draft.as_mut() {
                        window.focus(&this.focus, cx);
                        draft.mouse(e);
                        this.blink = true;
                        window.notify_text_selection_changed(&this.focus);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
                if e.dragging()
                    && let Some(draft) = this.draft.as_mut()
                    && draft.dragging
                {
                    draft.input.caret = draft.hit(e.position);
                    draft.reveal();
                    this.blink = true;
                    window.notify_text_selection_changed(&this.focus);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    if let Some(draft) = this.draft.as_mut() {
                        draft.dragging = false;
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    if let Some(draft) = this.draft.as_mut() {
                        draft.dragging = false;
                    }
                }),
            )
    }
}
