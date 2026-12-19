use super::*;
use std::ops::Range;

impl Panel {
    pub(super) fn begin_edit(&mut self, id: i64, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ready() || self.busy || self.draft.is_some() {
            return;
        }
        self.modal = None;
        let Some(row) = self.row(id) else { return };
        if !row.editable() {
            self.toast("此记录可用系统应用打开", None, w, cx);
            return;
        }
        self.ticket = self.ticket.wrapping_add(1);
        self.busy = true;
        self.service.edit(id, self.ticket);
    }

    pub(super) fn open_entry(
        &mut self,
        id: i64,
        mode: OpenMode,
        index: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ready() || self.busy || self.draft.is_some() {
            return;
        }
        self.modal = None;
        self.file_choices.clear();
        let Some(row) = self.row(id) else { return };
        if !row.openable() {
            self.toast("没有可打开的内容", None, w, cx);
            return;
        }
        self.ticket = self.ticket.wrapping_add(1);
        self.busy = true;
        self.service.prepare_open(id, mode, index, self.ticket);
    }

    pub(super) fn leave_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.draft.as_ref().is_some_and(|d| d.saving) {
            return;
        }
        if self.draft.as_ref().is_some_and(|d| d.dirty()) {
            self.prompt(Modal::Discard);
        } else {
            self.finish_edit(w, cx);
        }
    }

    pub(super) fn finish_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let id = self.draft.take().map(|d| d.source.id);
        w.notify_text_input_changed(&self.focus);
        if self.previous == Screen::Detail
            && let Some(id) = id
            && self.row(id).is_some()
        {
            self.detail(id, w, cx);
        } else {
            self.route(Screen::List, w, cx);
        }
    }

    pub(super) fn save_draft(
        &mut self,
        as_copy: bool,
        paste: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        if draft.saving || draft.input.marked.is_some() || self.modal.is_some() {
            return;
        }
        if draft.input.text.is_empty() {
            self.toast("请输入内容", None, w, cx);
            return;
        }
        draft.saving = true;
        draft.paste = paste.then(|| {
            (
                self.generation.get(),
                if self.service.demo {
                    0
                } else {
                    crate::clipboard::sequence_number()
                },
            )
        });
        self.service.send(Command::Save(draft.change(as_copy)));
    }

    pub(super) fn saved(
        &mut self,
        id: i64,
        result: anyhow::Result<i64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self
            .draft
            .as_mut()
            .filter(|d| d.source.id == id && d.saving)
        else {
            return;
        };
        draft.saving = false;
        let paste = draft.paste.take();
        let saved = match result {
            Ok(saved) => saved,
            Err(e) => {
                self.toast(e.to_string(), None, w, cx);
                return;
            }
        };
        self.draft = None;
        self.saved_selection = Some(saved);
        if self.shown {
            self.route(Screen::List, w, cx);
            w.notify_text_input_changed(&self.focus);
        } else {
            self.screen = Screen::List;
        }
        if let Some((generation, sequence)) = paste
            && self.shown
            && self.generation.get() == generation
            && (self.hwnd == 0 || w.is_window_active())
        {
            self.cancel_pending_paste();
            self.busy = true;
            self.ticket = self.ticket.wrapping_add(1);
            self.service
                .recall_at(saved, PasteMode::Paste, self.ticket, sequence);
        } else {
            self.toast(
                if saved == id {
                    "已保存修改"
                } else {
                    "已另存为新记录"
                },
                None,
                w,
                cx,
            );
        }
    }

    pub(super) fn insert_edit(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        mark: bool,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        if draft.saving {
            return;
        }
        if !draft.replace(range, text, mark, selection) {
            self.toast(
                "无法插入 · 文本上限为 128 KB，不能含空字符",
                None,
                window,
                cx,
            );
        } else {
            self.blink = true;
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }

    pub(super) fn edit_history(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(draft) = self.draft.as_mut() {
            draft.history(redo);
            self.blink = true;
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }

    pub(super) fn edit_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        if draft.input.marked.is_some() {
            return;
        }
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        let mut changed = false;
        if !draft.saving {
            match key {
                "escape" => self.leave_editor(w, cx),
                "s" | "enter" if m.control && !e.is_held && !e.prefer_character_input => {
                    self.save_draft(m.shift && key == "s", key == "enter", w, cx)
                }
                "z" | "y" if m.control && !e.prefer_character_input => {
                    self.edit_history(key == "y" || m.shift, w, cx)
                }
                "a" if m.control && !e.prefer_character_input => {
                    draft.input.all();
                    draft.reveal();
                }
                "c" | "x" if m.control && !e.prefer_character_input => {
                    let selection = draft.input.selection();
                    if !selection.is_empty() && !self.service.demo {
                        let text = draft.input.text[selection].replace('\n', "\r\n");
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        if key == "x" {
                            draft.replace(None, "", false, None);
                            changed = true;
                        }
                    }
                }
                "v" if m.control && !e.prefer_character_input => {
                    if !self.service.demo
                        && let Some(text) = cx.read_from_clipboard().and_then(|v| v.text())
                    {
                        self.insert_edit(None, &text, false, None, w, cx);
                    }
                }
                "backspace" | "delete" => {
                    draft.erase(key == "delete", m.control);
                    changed = true;
                }
                "left" | "right" | "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                    draft.navigate(key, m.shift, m.control)
                }
                "enter" if !m.control => self.insert_edit(None, "\n", false, None, w, cx),
                "tab" if !m.control => self.insert_edit(None, "\t", false, None, w, cx),
                _ => return,
            }
        }
        self.blink = true;
        if changed {
            w.notify_text_input_changed(&self.focus);
        } else {
            w.notify_text_selection_changed(&self.focus);
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }

    pub(super) fn edit_page(&self, p: Palette, cx: &Context<Self>) -> Div {
        let Some(draft) = self.draft.as_ref() else {
            return vstack();
        };
        let summary = if draft.source.copy_only {
            "另存纯文本，保留原记录".to_owned()
        } else {
            format!("{} 字", draft.input.text.chars().count())
        };
        let secondary = |id, name: &'static str, as_copy, paste| {
            self.button(id, Action::Save { as_copy, paste }, cx)
                .h(px(34.))
                .px(px(9.))
                .rounded(px(5.))
                .hover(|el| el.bg(rgb(p.hover)))
                .child(label(name, 13., p.sub))
        };
        vstack()
            .size_full()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pl(px(20.))
                    .pr(px(14.))
                    .py(px(14.))
                    .child(self.edit_field(draft, p, cx)),
            )
            .child(
                hstack()
                    .h(px(57.))
                    .flex_shrink_0()
                    .px(px(16.))
                    .gap(px(5.))
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(label(summary, 12., p.muted).truncate())
                    .child(space())
                    .when(!draft.source.copy_only, |el| {
                        el.child(secondary("save-copy", "另存为新记录", true, false))
                    })
                    .child(secondary("save-paste", "保存并粘贴", false, true))
                    .child(self.primary(
                        "save",
                        if draft.saving {
                            "保存中…"
                        } else if draft.source.copy_only {
                            "另存为文本"
                        } else {
                            "保存"
                        },
                        Action::Save {
                            as_copy: false,
                            paste: false,
                        },
                        p,
                        false,
                        cx,
                    )),
            )
    }
}
