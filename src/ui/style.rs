use crate::model::{Kind, Theme};
use gpui::{prelude::*, *};
use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

pub const FONT: &str = "Outfit";
pub const ROW: f32 = 52.;
pub const RADIUS: f32 = 13.;

pub fn load_fonts(cx: &App) {
    let fonts: [&'static [u8]; 3] = [
        include_bytes!("../../assets/fonts/outfit-400.ttf"),
        include_bytes!("../../assets/fonts/outfit-500.ttf"),
        include_bytes!("../../assets/fonts/outfit-600.ttf"),
    ];
    let _ = cx
        .text_system()
        .add_fonts(fonts.into_iter().map(Cow::Borrowed).collect());
}

pub fn ui_font() -> Font {
    let mut face = font(FONT);
    face.fallbacks = Some(FontFallbacks::from_fonts(vec![
        "Microsoft YaHei".into(),
        "Microsoft YaHei UI".into(),
        "Segoe UI Emoji".into(),
    ]));
    face
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub base: u32,
    pub outline: u32,
    pub line: u32,
    pub field: u32,
    pub raised: u32,
    pub hover: u32,
    pub selected: u32,
    pub text: u32,
    pub sub: u32,
    pub muted: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub danger: u32,
}

impl Palette {
    pub fn new(theme: Theme, window: &Window) -> Self {
        let dark = match theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        // ECHO Classic neutral surfaces, with one level of elevation.
        if dark {
            Self {
                base: 0x151517,
                outline: 0x303033,
                line: 0x28282c,
                field: 0x18181b,
                raised: 0x1e1e21,
                hover: 0x202024,
                selected: 0x26262a,
                text: 0xe4e4e7,
                sub: 0xb7b7c0,
                muted: 0x9797a1,
                accent: 0xf4f4f5,
                on_accent: 0x09090b,
                danger: 0xff9ca9,
            }
        } else {
            Self {
                base: 0xffffff,
                outline: 0xe0e1e9,
                line: 0xececf1,
                field: 0xfafafd,
                raised: 0xffffff,
                hover: 0xf5f5f8,
                selected: 0xeeeef3,
                text: 0x30323c,
                sub: 0x525663,
                muted: 0x6c707e,
                accent: 0x222530,
                on_accent: 0xffffff,
                danger: 0xa12c3c,
            }
        }
    }
}

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0., 1.);
    let channel = |n: u32| {
        let av = ((a >> n) & 255) as f32;
        let bv = ((b >> n) & 255) as f32;
        ((av + (bv - av) * t).round() as u32) << n
    };
    channel(16) | channel(8) | channel(0)
}

#[derive(Clone, Copy, Debug)]
pub struct Tween {
    start: f32,
    end: f32,
    since: Instant,
    duration: Duration,
}

#[cfg(all(test, feature = "render-tests"))]
thread_local! { static SAMPLE_TIME: std::cell::Cell<Option<Instant>> = const {std::cell::Cell::new(None)}; }

#[cfg(all(test, feature = "render-tests"))]
pub(super) fn sample_time(time: Option<Instant>) {
    SAMPLE_TIME.with(|slot| slot.set(time));
}

fn clock() -> Instant {
    #[cfg(all(test, feature = "render-tests"))]
    if let Some(time) = SAMPLE_TIME.with(std::cell::Cell::get) {
        return time;
    }
    Instant::now()
}

impl Tween {
    pub fn at(v: f32) -> Self {
        Self {
            start: v,
            end: v,
            since: clock(),
            duration: Duration::ZERO,
        }
    }
    pub fn target(&self) -> f32 {
        self.end
    }
    pub fn running(&self) -> bool {
        self.start != self.end && clock().saturating_duration_since(self.since) < self.duration
    }
    pub fn set(&mut self, value: f32, ms: u64) {
        if self.end == value {
            return;
        }
        *self = Self {
            start: self.value(),
            end: value,
            since: clock(),
            duration: Duration::from_millis(ms),
        };
    }
    pub fn from(&mut self, start: f32, end: f32, ms: u64) {
        *self = Self {
            start,
            end,
            since: clock(),
            duration: Duration::from_millis(ms),
        };
    }
    pub fn value(&self) -> f32 {
        if !self.running() {
            return self.end;
        }
        let t = (clock().saturating_duration_since(self.since).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0., 1.);
        let eased = 1. - (1. - t).powi(3);
        self.start + (self.end - self.start) * eased
    }
}

pub fn hstack() -> Div {
    div().flex().flex_row().items_center()
}
pub fn vstack() -> Div {
    div().flex().flex_col()
}
pub fn center() -> Div {
    hstack().justify_center()
}
pub fn space() -> Div {
    div().flex_1().min_w_0()
}
pub fn label(value: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size + 7.))
        .text_color(rgb(color))
        .child(value.into())
}
pub fn glyph(name: &'static str, size: f32, color: u32) -> Svg {
    svg()
        .path(name)
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}
pub struct Icons;
impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        // A consistent 24-unit stroke grid, rasterized and cached at the monitor's scale.
        let d = match path {
            "filter" => "M3 5h18l-7 8v5l-4 2v-7z",
            "search" => "M17 17l5 5M19 10.5a8.5 8.5 0 1 1-17 0 8.5 8.5 0 0 1 17 0",
            "x" => "M5.7 5.7l12.6 12.6M18.3 5.7L5.7 18.3",
            "pin" => "M8 3h8a1 1 0 1 1 0 2h-1v6l3.5 3v2h-13v-2L9 11V5H8a1 1 0 1 1 0-2M12 16v6",
            "sliders" => {
                "M3.5 7h9M18.5 7H21M3.5 17H6M12 17H21M18.5 7a3 3 0 1 1-6 0 3 3 0 1 1 6 0M12 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
            }
            "history" => "M3 4v5h5M3 9a9.2 9.2 0 1 1 .8 8M12 7v5l3.5 2",
            "lines" => "M3 5h18M3 10h12M3 15h18M3 20h9",
            "film" => {
                "M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2zM7 3v18M17 3v18M3 12h18M3 7.5h4m10 0h4M3 16.5h4m10 0h4"
            }
            "gear" => {
                "M9 4l.9-2h4.2l.9 2 2 .9 2.1-.6 2.1 3.6-1.5 1.8v4.5l1.5 1.8-2.1 3.6-2.1-.6-2 .9-.9 2H9.9l-.9-2-2-.9-2.1.6L2.8 16l1.5-1.8V9.7L2.8 7.9l2.1-3.6 2.1.6L9 4zM15.4 12a3.4 3.4 0 1 1-6.8 0 3.4 3.4 0 0 1 6.8 0"
            }
            "pause" => "M8 5v14m8-14v14",
            "play" => "M7 4l13 8-13 8z",
            "star" | "starred" => {
                "M12 2.5l3 6.1 6.7 1-4.9 4.8 1.2 6.7-6-3.2-6 3.2 1.2-6.7-4.9-4.8 6.7-1z"
            }
            "copy" => {
                "M9 8h10a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2zM16 5V4a1.5 1.5 0 0 0-1.5-1.5H5A2 2 0 0 0 3 4.5v10A1.5 1.5 0 0 0 4.5 16"
            }
            "check" => "M4 12l5 5L20 6",
            "more" => {
                "M4.5 12a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M11.2 12a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M17.9 12a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0"
            }
            "text" => "M4 8V5h16v3M12 5v14m-4 0h8",
            "rich" => {
                "M5 3h10l4.5 4.5V20a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM14 3v5h5M8 8h2m-2 4h8m-8 4h5"
            }
            "link" => {
                "M9.8 6.5l2.4-2.4a5.4 5.4 0 0 1 7.7 7.7l-3.1 3.1a5.4 5.4 0 0 1-7.5.1M14.2 17.5l-2.4 2.4a5.4 5.4 0 0 1-7.7-7.7l3.1-3.1a5.4 5.4 0 0 1 7.5-.1"
            }
            "file" => {
                "M5.5 2.5h8L20 9v10a2 2 0 0 1-2 2H5.5a2 2 0 0 1-2-2V4.5a2 2 0 0 1 2-2zM13 3v6h6"
            }
            "video" => {
                "M5 5.5h10a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2zM17 10l5-3v10l-5-3"
            }
            "image" => {
                "M5 3.5h14a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2zM3 17l5-5 5.5 5.5M12 16l4-4 5 5M16 8a1.2 1.2 0 1 1-2.4 0A1.2 1.2 0 0 1 16 8"
            }
            "back" => "M11 5l-7 7 7 7M4 12h16",
            "right" => "M9 5l7 7-7 7",
            "left" => "M15 5l-7 7 7 7",
            "trash" => {
                "M3 6h18M9 6V3h6v3M5 6l1.3 14a1 1 0 0 0 1 1h9.4a1 1 0 0 0 1-1L19 6M10 10v7m4-7v7"
            }
            "paste" => {
                "M8 5H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-2M9 3h6a1 1 0 0 1 1 1v3H8V4a1 1 0 0 1 1-1zM8 12h8m-8 4h5"
            }
            "folder" => {
                "M2 6a2 2 0 0 1 2-2h5l3 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2zM2 10h20"
            }
            "export" => "M12 16V3m-5 5l5-5 5 5M4 14v5a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-5",
            "import" => "M12 3v12m-5-5l5 5 5-5M4 14v5a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-5",
            "power" => "M12 2v10M6.4 5.2a9 9 0 1 0 11.2 0",
            "clock" => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 6.5V12l3.5 2",
            "lock" => {
                "M6 10h12a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2zM7 10V7a5 5 0 1 1 10 0v3m-5 4v3"
            }
            "eye" => {
                "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12zM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
            }
            "skip" => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M5.7 5.7l12.6 12.6",
            "keyboard" => {
                "M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2zM6 9h.1M10 9h.1M14 9h.1M18 9h.1M6 12h.1M10 12h.1M14 12h.1M18 12h.1M8 15h8"
            }
            "windows" => "M3 4l8-1v8H3zm10-1l8-1v9h-8zM3 13h8v8l-8-1zm10 0h8v9l-8-1z",
            "edit" => "M14 5l5 5M4 15L16 3a2 2 0 0 1 3 0l2 2a2 2 0 0 1 0 3L9 20l-6 1z",
            "apps" => "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
            "redo" => "M16 4l5 5-5 5M21 9H11a6 6 0 1 0 0 12h4",
            "undo" => "M8 4L3 9l5 5M4 9h10a6 6 0 1 1 0 12H9",
            "enter" => "M20 5v8H5m5-5l-5 5 5 5",
            "database" => "M3 6v12c0 5 18 5 18 0V6M3 6c0-5 18-5 18 0S3 11 3 6M3 12c0 5 18 5 18 0",
            "external" => {
                "M14 4h6v6m0-6L10 14M10 5H5a1 1 0 0 0-1 1v13a1 1 0 0 0 1 1h13a1 1 0 0 0 1-1v-5"
            }
            _ => return Ok(None),
        };
        let fill = if matches!(path, "starred" | "play" | "more" | "windows") {
            "black"
        } else {
            "none"
        };
        let width = if path == "windows" {
            0.
        } else if path == "pause" {
            2.3
        } else {
            1.7
        };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{d}" stroke="black" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round" fill="{fill}"/></svg>"#
        );
        Ok(Some(Cow::Owned(svg.into_bytes())))
    }
    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

pub fn kind_glyph(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "lines",
        Kind::Rich => "rich",
        Kind::Link => "link",
        Kind::File => "file",
        Kind::Image => "image",
        Kind::Video => "film",
    }
}

pub struct Tip(pub String, pub Palette);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.1;
        label(self.0.clone(), 12., p.text)
            .font(ui_font())
            .px(px(8.))
            .py(px(4.))
            .bg(rgb(p.raised))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(p.outline))
    }
}
