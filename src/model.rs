use crate::i18n as tr;
use serde::{Deserialize, Serialize};
use std::path::Path;
use url::Url;

pub const MIB: usize = 1024 * 1024;
pub const MAX_FORMAT_BYTES: usize = 96 * MIB;
pub const MAX_TEXT_BYTES: usize = 8 * MIB;
pub const MAX_FILES: usize = 512;
/// Inline editing uses the full body. Larger clips stay available to external editors.
pub const MAX_EDIT_BYTES: usize = 128 * 1024;
pub const MAX_PREVIEW_CHARS: usize = 24_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum Kind {
    Text = 0,
    Rich,
    Link,
    Image,
    Video,
    File,
}

impl Kind {
    pub fn from_code(value: i64) -> Option<Self> {
        Some(match value {
            0 => Self::Text,
            1 => Self::Rich,
            2 => Self::Link,
            3 => Self::Image,
            4 => Self::Video,
            5 => Self::File,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        tr::pick(
            self.index_label(),
            match self {
                Self::Text => "Text",
                Self::Rich => "Rich text",
                Self::Link => "Link",
                Self::Image => "Image",
                Self::Video => "Video",
                Self::File => "File",
            },
        )
    }

    // Database v1 indexes kind names in Chinese regardless of the UI language.
    pub fn index_label(self) -> &'static str {
        match self {
            Self::Text => "文本",
            Self::Rich => "富文本",
            Self::Link => "链接",
            Self::Image => "图片",
            Self::Video => "视频",
            Self::File => "文件",
        }
    }

    pub fn for_paths(paths: &[String]) -> Self {
        if paths.is_empty() {
            return Self::File;
        }
        let all_match = |extensions: &[&str]| {
            paths.iter().all(|path| {
                Path::new(path)
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| extensions.contains(&s.to_ascii_lowercase().as_str()))
            })
        };
        if all_match(&[
            "mp4", "m4v", "mov", "webm", "mkv", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "m2ts",
            "3gp", "ogv",
        ]) {
            Self::Video
        } else if all_match(&[
            "jpg", "jpeg", "png", "webp", "gif", "tif", "tiff", "bmp", "ico", "heic", "heif",
            "avif", "jxl",
        ]) {
            Self::Image
        } else {
            Self::File
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Stars,
    Text,
    Links,
    Images,
    Videos,
    Files,
}

impl Filter {
    pub const TABS: [Self; 7] = [
        Self::All,
        Self::Stars,
        Self::Text,
        Self::Links,
        Self::Images,
        Self::Videos,
        Self::Files,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => tr::all(),
            Self::Stars => tr::favorites(),
            Self::Text => tr::texts(),
            Self::Links => tr::links(),
            Self::Images => tr::images(),
            Self::Videos => tr::videos(),
            Self::Files => tr::files(),
        }
    }
    pub fn cycle(self, step: i32) -> Self {
        let index = Self::TABS
            .iter()
            .position(|&item| item == self)
            .unwrap_or(0);
        Self::TABS[(index as i32 + step).rem_euclid(Self::TABS.len() as i32) as usize]
    }
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ClickAction {
    #[default]
    Paste,
    Copy,
    Preview,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub language: crate::i18n::Language,
    pub theme: Theme,
    pub paused: bool,
    pub take_win_v: bool,
    pub motion: bool,
    pub follow_cursor: bool,
    pub history_limit: usize,
    pub file_limit_mb: usize,
    pub paste_plain: bool,
    pub click_action: ClickAction,
    pub close_after_paste: bool,
    pub exclude_apps: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: crate::i18n::Language::System,
            theme: Theme::Dark,
            paused: false,
            take_win_v: true,
            motion: true,
            follow_cursor: true,
            history_limit: 1000,
            file_limit_mb: 128,
            paste_plain: false,
            click_action: ClickAction::Paste,
            close_after_paste: true,
            exclude_apps: vec![
                "1password".into(),
                "bitwarden".into(),
                "keepass".into(),
                "keepassxc".into(),
            ],
        }
    }
}

impl Settings {
    pub fn dismiss_on_paste(&self, pinned: bool) -> bool {
        self.close_after_paste && !pinned
    }

    pub fn excluded(&self, source: &str) -> bool {
        self.paused
            || self
                .exclude_apps
                .iter()
                .any(|app| app.eq_ignore_ascii_case(source))
    }
}

/// One clipboard transaction. Image and rich formats can coexist with plain text.
#[derive(Debug, Default, Clone)]
pub struct RawClip {
    pub text: String,
    pub html: Vec<u8>,
    pub rtf: Vec<u8>,
    pub png: Vec<u8>,
    pub dib: Vec<u8>,
    pub dib_v5: bool,
    pub paths: Vec<String>,
}

impl RawClip {
    pub fn kind(&self) -> Kind {
        if !self.paths.is_empty() {
            return Kind::for_paths(&self.paths);
        }
        if !self.text.trim().is_empty() && is_link(&self.text) {
            return Kind::Link;
        }
        if (!self.html.is_empty() || !self.rtf.is_empty())
            && (!self.text.trim().is_empty() || (self.png.is_empty() && self.dib.is_empty()))
        {
            return Kind::Rich;
        }
        if !self.png.is_empty() || !self.dib.is_empty() {
            return Kind::Image;
        }
        Kind::Text
    }

    pub fn bytes(&self) -> usize {
        self.text.len()
            + self.png.len()
            + self.dib.len()
            + self.html.len()
            + self.rtf.len()
            + self.paths.iter().map(|s| s.len()).sum::<usize>()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes() == 0
    }
}

pub fn is_link(s: &str) -> bool {
    let s = s.trim();
    if s.len() > 16_384 || s.chars().any(char::is_whitespace) {
        return false;
    }
    Url::parse(s).is_ok_and(|u| match u.scheme() {
        "http" | "https" | "ftp" => u.has_host(),
        "mailto" => u.path().contains('@'),
        _ => false,
    })
}

#[derive(Clone, Debug)]
pub struct Row {
    pub id: i64,
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    pub source: String,
    pub copied: i64,
    pub starred: bool,
    pub has_thumb: bool,
    pub can_plain: bool,
    pub files: usize,
    pub archived: usize,
    pub bytes: usize,
    pub copies: usize,
}

impl Row {
    // Localize only fields generated by the v1 store. Never run clipboard
    // text, a single file name or a URL through a translation dictionary.
    pub fn display_title(&self) -> std::borrow::Cow<'_, str> {
        use std::borrow::Cow;
        if self.title.is_empty() {
            return Cow::Borrowed(if self.kind == Kind::Rich {
                tr::pick("富文本片段", "Rich text clip")
            } else {
                tr::pick("空白文本", "Blank text")
            });
        }
        if tr::english() {
            if self.files == 0 && self.kind == Kind::Image {
                if let Some(size) = self.title.strip_prefix("图片   ") {
                    return Cow::Owned(format!("Image   {size}"));
                }
                return Cow::Borrowed("Clipboard image");
            }
            if self.files > 1
                && let Some((first, _)) = self.title.rsplit_once(" 等 ")
            {
                return Cow::Owned(format!("{first} + {} more", self.files - 1));
            }
        }
        Cow::Borrowed(&self.title)
    }

    pub fn display_detail(&self) -> std::borrow::Cow<'_, str> {
        use std::borrow::Cow;
        if tr::english() {
            if matches!(self.kind, Kind::Text | Kind::Rich)
                && let Some(n) = self
                    .detail
                    .trim_start_matches("富文本 · ")
                    .strip_suffix(" 字")
                && let Ok(n) = n.parse::<usize>()
            {
                let chars = tr::characters(n);
                return Cow::Owned(if self.kind == Kind::Rich {
                    format!("Rich text · {chars}")
                } else {
                    chars
                });
            }
            if self.kind == Kind::Link && self.detail == "链接" {
                return Cow::Borrowed("Link");
            }
        }
        Cow::Borrowed(&self.detail)
    }

    pub fn editable(&self) -> bool {
        self.can_plain
            && self.files == 0
            && matches!(self.kind, Kind::Text | Kind::Link | Kind::Rich)
    }
    pub fn openable(&self) -> bool {
        self.files > 0 || self.editable() || self.kind == Kind::Image
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    Default,
    Choose,
    Reveal,
}

#[derive(Clone, Debug)]
pub struct EditSource {
    pub id: i64,
    pub fingerprint: [u8; 32],
    pub text: String,
    pub copy_only: bool,
}

#[derive(Debug, Clone)]
pub struct EditChange {
    pub id: i64,
    pub fingerprint: [u8; 32],
    pub text: String,
    pub as_copy: bool,
}

#[derive(Default, Clone, Debug)]
pub struct Stats {
    pub total: usize,
    pub stars: usize,
    pub references: usize,
    pub bytes: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub filter: Filter,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Page {
    pub query: Query,
    pub rows: Vec<Row>,
    pub stats: Stats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteMode {
    Paste,
    Plain,
    Copy,
}

pub fn short(s: &str, limit: usize) -> String {
    match s.char_indices().nth(limit) {
        None => s.to_owned(),
        Some((n, _)) => format!("{}…", &s[..n]),
    }
}

pub fn clean_line(s: &str) -> String {
    short(
        &s.split_whitespace()
            .take(120)
            .map(|v| short(v, 180))
            .collect::<Vec<_>>()
            .join(" "),
        180,
    )
}

pub fn format_size(bytes: usize) -> String {
    if bytes >= MIB * 1024 {
        format!("{:.1} GB", bytes as f64 / (MIB * 1024) as f64)
    } else if bytes >= MIB {
        format!("{:.1} MB", bytes as f64 / MIB as f64)
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn age(timestamp: i64, current: i64) -> String {
    let seconds = current.saturating_sub(timestamp).max(0) / 1000;
    match seconds {
        0..=59 => tr::just_now().into(),
        60..=3599 if tr::english() => format!("{}m ago", seconds / 60),
        3600..=86_399 if tr::english() => format!("{}h ago", seconds / 3600),
        86_400..=604_799 if tr::english() => format!("{}d ago", seconds / 86400),
        60..=3599 => format!("{} 分钟前", seconds / 60),
        3600..=86_399 => format!("{} 小时前", seconds / 3600),
        86_400..=604_799 => format!("{} 天前", seconds / 86400),
        _ => chrono::DateTime::from_timestamp_millis(timestamp)
            .map(|v| v.with_timezone(&chrono::Local).format("%m-%d").to_string())
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rich_links_are_links_but_keep_html() {
        let clip = RawClip {
            text: " https://example.org/路径 ".into(),
            html: b"<a/>".to_vec(),
            ..Default::default()
        };
        assert_eq!(clip.kind(), Kind::Link);
        assert!(!is_link("https://example.org here"));
        assert!(!is_link("javascript:alert(1)"));
        assert_eq!(Kind::for_paths(&["D:/电影.MKV".to_string()]), Kind::Video);
        assert_eq!(
            Kind::for_paths(&["1.jpg".into(), "2.png".into()]),
            Kind::Image
        );
        assert_eq!(
            Kind::for_paths(&["1.jpg".into(), "2.doc".into()]),
            Kind::File
        );
    }
    #[test]
    fn time_and_truncation() {
        assert_eq!(age(500, 100), tr::just_now());
        assert_eq!(short("你好🦀Rust", 3), "你好🦀…");
        assert_eq!(Filter::All.cycle(-1), Filter::Files);
    }
    #[test]
    fn old_prefs_also_paste_and_auto_dismiss_by_default() {
        let mut p: Settings = serde_json::from_str(r#"{"motion":false}"#).unwrap();
        assert_eq!(p.click_action, ClickAction::Paste);
        assert!(p.dismiss_on_paste(false));
        assert!(!p.dismiss_on_paste(true));
        p.close_after_paste = false;
        assert!(!p.dismiss_on_paste(false));
    }
}
