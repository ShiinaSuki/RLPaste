//! Inert previews. The original RTF and CF_HTML buffers are always used for paste.
//! No browser, external images, links, scripts, OLE objects or embedded fonts run here.
use crate::model::{MAX_PREVIEW_CHARS, short};
use html5ever::tokenizer::{
    BufferQueue, CharacterTokens, EndTag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
};
use std::ops::Range;

const MAX_INPUT: usize = 512 * 1024;
const MAX_SPANS: usize = 2048;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Face {
    pub strong: bool,
    pub italic: bool,
    pub underline: bool,
    pub link: bool,
}

#[derive(Default, Debug)]
pub struct Rich {
    pub body: String,
    pub spans: Vec<(Range<usize>, Face)>,
}

impl Rich {
    fn push(&mut self, s: &str, face: Face) {
        if s.is_empty() || self.body.len() > MAX_PREVIEW_CHARS * 4 {
            return;
        }
        let start = self.body.len();
        self.body.push_str(s);
        if face == Face::default() || self.spans.len() >= MAX_SPANS {
            return;
        }
        if let Some((last, last_face)) = self.spans.last_mut()
            && *last_face == face
            && last.end == start
        {
            last.end = self.body.len();
        } else {
            self.spans.push((start..self.body.len(), face));
        }
    }

    fn newline(&mut self) {
        if !self.body.is_empty() && !self.body.ends_with('\n') {
            self.push("\n", Face::default());
        }
    }

    fn finish(mut self) -> Self {
        self.body = short(self.body.trim_end(), MAX_PREVIEW_CHARS);
        let len = self.body.len();
        self.spans.retain_mut(|(range, _)| {
            range.end = range.end.min(len);
            range.start < range.end
                && self.body.is_char_boundary(range.start)
                && self.body.is_char_boundary(range.end)
        });
        self
    }
}

#[derive(Default)]
struct Html {
    out: Rich,
    stack: Vec<(String, Face)>,
    skip: Option<String>,
    face: Face,
    pending_space: bool,
    pre: bool,
}

impl TokenSink for Html {
    type Handle = ();
    fn process_token(&mut self, token: Token, _: u64) -> TokenSinkResult<()> {
        match token {
            TagToken(tag) => {
                let name = tag.name.as_ref();
                let end = tag.kind == EndTag;
                if let Some(skip) = self.skip.as_ref() {
                    if end && skip == name {
                        self.skip = None;
                    }
                    return TokenSinkResult::Continue;
                }
                if matches!(
                    name,
                    "style" | "script" | "head" | "noscript" | "object" | "svg" | "template"
                ) && !end
                    && !tag.self_closing
                {
                    self.skip = Some(name.to_owned());
                    return TokenSinkResult::Continue;
                }
                if matches!(
                    name,
                    "p" | "br"
                        | "div"
                        | "tr"
                        | "li"
                        | "section"
                        | "pre"
                        | "blockquote"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                ) {
                    self.out.newline();
                    self.pending_space = false;
                }
                if name == "li" && !end {
                    self.out.push("• ", self.face);
                }
                if name == "td" && end {
                    self.out.push("  ", self.face);
                }
                if name == "pre" {
                    self.pre = !end;
                }
                if end {
                    if let Some(i) = self.stack.iter().rposition(|(n, _)| n == name) {
                        self.face = self.stack[i].1;
                        self.stack.truncate(i);
                    }
                } else if !tag.self_closing
                    && self.stack.len() < 128
                    && !matches!(
                        name,
                        "img" | "br" | "input" | "wbr" | "hr" | "meta" | "link" | "source"
                    )
                {
                    self.stack.push((name.to_owned(), self.face));
                    match name {
                        "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th" => {
                            self.face.strong = true
                        }
                        "i" | "em" => self.face.italic = true,
                        "u" => self.face.underline = true,
                        "a" => self.face.link = true,
                        _ => {}
                    }
                    for attr in &tag.attrs {
                        if attr.name.local.as_ref() == "style" {
                            let css = attr.value.to_ascii_lowercase().replace(' ', "");
                            self.face.strong |=
                                css.contains("font-weight:bold") || css.contains("font-weight:700");
                            self.face.italic |= css.contains("font-style:italic");
                            self.face.underline |= css.contains("text-decoration:underline");
                        }
                    }
                }
            }
            CharacterTokens(s) if self.skip.is_none() => {
                if self.pre {
                    self.out.push(&s, self.face);
                } else {
                    for c in s.chars() {
                        if c.is_whitespace() {
                            self.pending_space = true;
                        } else {
                            if self.pending_space
                                && !self.out.body.is_empty()
                                && !self.out.body.ends_with(['\n', ' '])
                            {
                                self.out.push(" ", self.face);
                            }
                            self.pending_space = false;
                            self.out.push(c.encode_utf8(&mut [0; 4]), self.face);
                        }
                    }
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn html_fragment(data: &[u8]) -> &[u8] {
    // Offsets in CF_HTML are in bytes, including the header. A surprising number
    // of writers leave them at -1, so handle the fragment comments as well.
    let header = String::from_utf8_lossy(&data[..data.len().min(1024)]);
    let offset = |label: &str| {
        header
            .lines()
            .find_map(|line| line.strip_prefix(label)?.trim().parse::<usize>().ok())
    };
    if let (Some(a), Some(b)) = (offset("StartFragment:"), offset("EndFragment:"))
        && a < b
        && b <= data.len()
    {
        return &data[a..b];
    }
    let find = |needle: &[u8]| {
        data.windows(needle.len())
            .position(|w| w.eq_ignore_ascii_case(needle))
    };
    let start = find(b"<!--StartFragment-->")
        .map(|a| a + b"<!--StartFragment-->".len())
        .or_else(|| data.iter().position(|&b| b == b'<'))
        .unwrap_or(0);
    let end = find(b"<!--EndFragment-->").unwrap_or(data.len());
    data.get(start..end).unwrap_or_default()
}

pub fn html_preview(data: &[u8]) -> Rich {
    let data = html_fragment(&data[..data.len().min(MAX_INPUT)]);
    let text = String::from_utf8_lossy(data);
    let mut q = BufferQueue::default();
    q.push_back(text.trim_end_matches('\0').into());
    let mut parser = Tokenizer::new(Html::default(), Default::default());
    let _ = parser.feed(&mut q);
    parser.end();
    parser.sink.out.finish()
}

#[derive(Default, Clone, Copy)]
struct RtfState {
    face: Face,
    skip: bool,
    fallback: usize,
}

/// A deliberately small reader for display when there is no HTML alternative.
/// Groups bound style changes, destinations are skipped, and surrogate pairs
/// in signed RTF Unicode escapes are decoded together.
pub fn rtf_preview(bytes: &[u8]) -> Rich {
    let bytes = &bytes[..bytes.len().min(MAX_INPUT)];
    let mut out = Rich::default();
    let mut state = RtfState {
        fallback: 1,
        ..Default::default()
    };
    let mut stack = Vec::new();
    let mut encoding = encoding_rs::WINDOWS_1252;
    let mut pending = Vec::new();
    let mut unicode = Vec::new();
    let mut skip_chars = 0;
    let mut i = 0;
    while i < bytes.len() && out.body.len() < MAX_PREVIEW_CHARS * 4 {
        let b = bytes[i];
        let hex = b == b'\\' && bytes.get(i + 1) == Some(&b'\'');
        let uni = b == b'\\'
            && bytes.get(i + 1) == Some(&b'u')
            && bytes
                .get(i + 2)
                .is_some_and(|x| x.is_ascii_digit() || *x == b'-');
        if !unicode.is_empty() && !uni && skip_chars == 0 {
            out.push(&String::from_utf16_lossy(&unicode), state.face);
            unicode.clear();
        }
        if !pending.is_empty() && (matches!(b, b'{' | b'}') || (b == b'\\' && !hex)) {
            out.push(&encoding.decode(&pending).0, state.face);
            pending.clear();
        }
        i += 1;
        match b {
            b'{' => {
                if stack.len() >= 256 {
                    break;
                }
                stack.push(state);
            }
            b'}' => {
                state = stack.pop().unwrap_or_default();
                skip_chars = 0;
            }
            b'\r' | b'\n' | 0 => {}
            b'\\' if hex && i + 2 < bytes.len() => {
                if skip_chars > 0 {
                    skip_chars -= 1;
                } else if !state.skip
                    && let Ok(v) = std::str::from_utf8(&bytes[i + 1..i + 3])
                    && let Ok(v) = u8::from_str_radix(v, 16)
                {
                    pending.push(v);
                }
                i += 3;
            }
            b'\\' if i < bytes.len() => {
                if !bytes[i].is_ascii_alphabetic() {
                    if bytes[i] == b'*' {
                        state.skip = true;
                    } else if skip_chars > 0 {
                        skip_chars -= 1;
                    } else if !state.skip && matches!(bytes[i], b'\\' | b'{' | b'}' | b'~') {
                        pending.push(if bytes[i] == b'~' { b' ' } else { bytes[i] });
                    }
                    i += 1;
                    continue;
                }
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word = &bytes[start..i];
                let num = i;
                if bytes.get(i) == Some(&b'-') {
                    i += 1;
                }
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let n = std::str::from_utf8(&bytes[num..i])
                    .ok()
                    .and_then(|s| s.parse::<i32>().ok());
                if bytes.get(i) == Some(&b' ') {
                    i += 1;
                }
                match word {
                    b"fonttbl" | b"colortbl" | b"pict" | b"object" | b"objdata" | b"stylesheet"
                    | b"info" | b"filetbl" | b"fldinst" | b"datastore" | b"listtable"
                    | b"generator" => state.skip = true,
                    b"bin" => i = i.saturating_add(n.unwrap_or_default().max(0) as usize),
                    _ if state.skip => {}
                    b"ansicpg" => {
                        encoding = match n {
                            Some(936) => encoding_rs::GBK,
                            Some(950) => encoding_rs::BIG5,
                            Some(932) => encoding_rs::SHIFT_JIS,
                            Some(65001) => encoding_rs::UTF_8,
                            _ => encoding_rs::Encoding::for_label(
                                format!("windows-{}", n.unwrap_or(1252)).as_bytes(),
                            )
                            .unwrap_or(encoding_rs::WINDOWS_1252),
                        };
                    }
                    b"uc" => state.fallback = n.unwrap_or(1).clamp(0, 16) as usize,
                    b"u" => {
                        if let Some(v) = n {
                            unicode.push(v as u16);
                            skip_chars = state.fallback;
                        }
                    }
                    b"b" => state.face.strong = n != Some(0),
                    b"i" => state.face.italic = n != Some(0),
                    b"ul" => state.face.underline = n != Some(0),
                    b"ulnone" => state.face.underline = false,
                    b"plain" => state.face = Face::default(),
                    b"par" | b"line" => out.push("\n", state.face),
                    b"tab" => out.push("\t", state.face),
                    b"bullet" => out.push("• ", state.face),
                    _ => {}
                }
            }
            _ if skip_chars > 0 => skip_chars -= 1,
            _ if !state.skip => pending.push(b),
            _ => {}
        }
    }
    if !pending.is_empty() {
        out.push(&encoding.decode(&pending).0, state.face);
    }
    if !unicode.is_empty() {
        out.push(&String::from_utf16_lossy(&unicode), state.face);
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn html_is_inert_and_uses_fragment() {
        let preview = html_preview("Version:1.0\r\n<p>ignore</p><!--StartFragment--><b>你好</b> &amp; <i>世界</i><script>ignore</script><!--EndFragment-->".as_bytes());
        assert_eq!(preview.body, "你好 & 世界");
        assert!(preview.spans[0].1.strong);
        assert!(preview.spans[1].1.italic);
    }
    #[test]
    fn rtf_groups_unicode_and_binary() {
        let preview = rtf_preview(br"{\rtf1\ansi{\fonttbl{\f0 Arial;}}{\b Hi}\par \u20320?\u22909?{\pict\bin3 xyz} \u-10178?\u-8832?}");
        assert!(preview.body.starts_with("Hi\n你好 "));
        assert!(!preview.body.contains('�'));
        assert!(preview.spans[0].1.strong);
    }
    #[test]
    fn rtf_legacy_chinese_codepage() {
        assert_eq!(
            rtf_preview(br"{\rtf1\ansicpg936 \'c4\'e3\'ba\'c3}").body,
            "你好"
        );
    }
}
