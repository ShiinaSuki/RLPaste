//! Render the real GPUI element tree into a D3D11 texture. There is no
//! platform window, keyboard hook, tray icon or access to the system clipboard.
use super::*;
use crate::store::Store;
use anyhow::{Result, ensure};
use core::prelude::v1::test;
use std::path::PathBuf;

/// Give each native D3D11 fixture its own process. When exporting a long
/// movie, creating a fresh headless device later in the same process can
/// otherwise crash the Windows graphics stack between test cases.
fn run_separately(case: &str) -> Result<bool> {
    use std::{os::windows::process::CommandExt, process::Command};
    let id = format!("ui::render_tests::{case}");
    if std::env::var("RLPASTE_RENDER_CASE").as_deref() == Ok(&id) {
        return Ok(false);
    }
    let output = Command::new(std::env::current_exe()?)
        .args(["--exact", &id, "--nocapture"])
        .env("RLPASTE_RENDER_CASE", &id)
        .creation_flags(0x08000000)
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success() && stdout.contains("1 passed"),
        "{id} exited with {}\n{stdout}\n{stderr}",
        output.status
    );
    if !stderr.is_empty() {
        eprint!("{stderr}");
    }
    Ok(true)
}

struct Fixture {
    cx: HeadlessAppContext,
    handle: WindowHandle<Panel>,
    folder: PathBuf,
}

impl Fixture {
    fn new() -> Result<Self> {
        Self::localized(tr::Language::Chinese)
    }

    fn localized(language: tr::Language) -> Result<Self> {
        let folder = std::env::var_os("RLPASTE_RENDER_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("target/ui-check"));
        std::fs::create_dir_all(&folder)?;
        let mut cx = HeadlessAppContext::with_platform(
            gpui_platform::current_text_system(),
            Arc::new(Icons),
            gpui_platform::current_headless_renderer,
        );
        cx.update(|app| load_fonts(app));
        let dir = tempfile::tempdir()?;
        let root = dir.path().to_owned();
        Store::open(&root)?.save_settings(&Settings {
            language,
            ..Default::default()
        })?;
        let (service, rx) = Service::start(&root, Some(dir), true)?;
        let reader = Store::reader(&root)?;
        let handle = cx.open_window(size(px(WIDTH), px(HEIGHT)), move |window, cx| {
            cx.new(|cx| {
                let mut panel = Panel::new(service, rx, 0, window, cx);
                panel.reveal = Tween::at(1.);
                panel.shown = true;
                panel.motion = false;
                panel.blink = false;
                for row in &panel.page.rows {
                    if row.has_thumb {
                        panel
                            .thumbs
                            .push_back((row.id, reader.thumbnail(row.id).ok()));
                    }
                }
                panel
            })
        })?;
        Ok(Self { cx, handle, folder })
    }
    fn change(
        &mut self,
        f: impl FnOnce(&mut Panel, &mut Window, &mut Context<Panel>),
    ) -> Result<()> {
        self.handle.update(&mut self.cx, |panel, w, cx| {
            f(panel, w, cx);
            cx.notify();
        })?;
        self.cx.run_until_parked();
        Ok(())
    }
    fn act(&mut self, action: Action) -> Result<()> {
        self.change(|panel, w, cx| panel.act(action, w, cx))
    }
    fn settle(&mut self, cond: impl Fn(&Panel) -> bool) -> Result<()> {
        for _ in 0..1500 {
            self.cx.run_until_parked();
            if self.handle.read_with(&self.cx, |p, _| cond(p))? {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        anyhow::bail!("timed out waiting for view state")
    }
    fn draw(&mut self) -> Result<()> {
        self.cx.update_window(self.handle.into(), |_, w, cx| {
            w.simulate_next_frame(cx);
            w.refresh();
            w.draw(cx).clear(cx);
        })?;
        self.cx.run_until_parked();
        Ok(())
    }
    fn save(&mut self, name: &str) -> Result<()> {
        self.draw()?;
        self.draw()?;
        let frame = self.cx.capture_screenshot(self.handle.into())?;
        ensure!(frame.width() >= WIDTH as u32 && frame.height() >= 110);
        let reference = frame.get_pixel(frame.width() / 2, frame.height() / 2);
        ensure!(
            frame
                .pixels()
                .filter(|pixel| pixel != &reference)
                .take(4001)
                .count()
                > 4000,
            "frame has no content"
        );
        frame.save(self.folder.join(format!("{name}.png")))?;
        Ok(())
    }
    fn press(&mut self, key: &'static str) -> Result<()> {
        self.cx.update_window(self.handle.into(), |_, window, cx| {
            window.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: Keystroke::parse(key).expect("test key"),
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
        })?;
        self.cx.run_until_parked();
        self.draw()?;
        Ok(())
    }

    fn click(&mut self, x: f32, y: f32) -> Result<()> {
        self.mouse_button(x, y, MouseButton::Left)
    }
    fn mouse_button(&mut self, x: f32, y: f32, button: MouseButton) -> Result<()> {
        // Inject into GPUI's in-memory TestWindow, never into the OS.
        self.draw()?;
        let position = point(px(x), px(y));
        self.cx.update_window(self.handle.into(), |_, window, cx| {
            window.simulate_mouse_move(position, cx);
            window.draw(cx).clear(cx);
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    button,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    fn scroll(&mut self, delta: ScrollDelta) -> Result<()> {
        self.cx.update_window(self.handle.into(), |_, window, cx| {
            let position = point(px(100.), px(140.));
            window.simulate_mouse_move(position, cx);
            window.draw(cx).clear(cx);
            window.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    delta,
                    position,
                    touch_phase: TouchPhase::Moved,
                    ..Default::default()
                }),
                cx,
            );
        })?;
        self.cx.run_until_parked();
        Ok(())
    }
}

#[test]
fn smooth_notches_do_not_double_scroll() -> Result<()> {
    if run_separately("smooth_notches_do_not_double_scroll")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.change(|p, _, _| p.motion = true)?;
    f.draw()?;
    f.scroll(ScrollDelta::Lines(point(0., -3.)))?;
    let target = f
        .handle
        .read_with(&f.cx, |p, _| p.glide.map(|g| g.target()))?;
    assert_eq!(target, Some(-ROW));
    f.change(|p, _, _| p.glide = Some(Tween::at(-ROW)))?;
    f.draw()?;
    assert_eq!(
        f.handle
            .read_with(&f.cx, |p, _| p.scroll.0.borrow().base_handle.offset().y)?,
        px(-ROW)
    );
    f.scroll(ScrollDelta::Pixels(point(px(0.), px(20.))))?;
    f.draw()?;
    assert_eq!(
        f.handle
            .read_with(&f.cx, |p, _| p.scroll.0.borrow().base_handle.offset().y)?,
        px(20. - ROW)
    );
    Ok(())
}

#[test]
fn search_results_start_immediately_below_the_header() -> Result<()> {
    if run_separately("search_results_start_immediately_below_the_header")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    for scale in [1., 1.25, 1.5, 2.] {
        f.cx.simulate_window_scale_factor_change(f.handle.into(), scale);
        f.draw()?;
        f.scroll(ScrollDelta::Pixels(point(px(0.), px(-2. * ROW))))?;
        f.draw()?;
        assert!(f.handle.read_with(&f.cx, |p, _| {
            p.scroll.0.borrow().base_handle.offset().y < px(0.)
        })?);
        f.change(|p, w, cx| p.replace_text_in_range(None, "rust", w, cx))?;
        for rows in [1, 8] {
            if rows == 8 {
                f.act(Action::ClearSearch)?;
            }
            f.settle(|p| p.ready() && p.page.rows.len().min(8) == rows)?;
            f.draw()?;
            f.draw()?;
            let (bounds, offset, height) = f.handle.read_with(&f.cx, |p, _| {
                let scroll = p.scroll.0.borrow();
                let list = &scroll.base_handle;
                (list.bounds(), list.offset().y, p.height.value())
            })?;
            // One pixel of window border, then the 52 px search bar. No spacer.
            assert!(
                (f32::from(bounds.top()) - 53.).abs() < 1.,
                "{scale}: {bounds:?}"
            );
            assert!(
                (f32::from(bounds.size.height) - ROW * rows as f32).abs() < 1.,
                "{scale}: {bounds:?}"
            );
            assert_eq!(offset, px(0.), "{scale}");
            assert_eq!(height, 60. + rows as f32 * ROW);
        }
    }
    Ok(())
}

#[test]
fn click_preferences_are_independent_and_persist_after_exit() -> Result<()> {
    if run_separately("click_preferences_are_independent_and_persist_after_exit")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.click(425., 26.)?;
    f.settle(|p| p.screen == Screen::Settings)?;
    let preferences = |f: &Fixture| {
        f.handle.read_with(&f.cx, |p, _| {
            let s = &p.service.settings;
            (s.click_action, s.close_after_paste)
        })
    };
    assert_eq!(preferences(&f)?, (ClickAction::Paste, true));
    f.click(450., 176.)?;
    assert_eq!(preferences(&f)?, (ClickAction::Paste, false));
    f.click(404., 142.)?;
    assert_eq!(preferences(&f)?, (ClickAction::Copy, false));
    f.click(453., 142.)?;
    assert_eq!(preferences(&f)?, (ClickAction::Preview, false));
    f.click(27., 27.)?;
    f.settle(|p| p.screen == Screen::List)?;
    f.click(125., 55.)?;
    f.settle(|p| p.screen == Screen::Detail && p.preview.is_some())?;
    f.change(|p, _, _| p.service.shutdown())?;
    let root = f.handle.read_with(&f.cx, |p, _| p.service.root.clone())?;
    let saved = Store::reader(&root)?.settings()?;
    assert_eq!(saved.click_action, ClickAction::Preview);
    assert!(!saved.close_after_paste);
    Ok(())
}

#[test]
fn single_click_and_scoped_controls() -> Result<()> {
    if run_separately("single_click_and_scoped_controls")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.click(125., 80.)?;
    f.settle(|p| !p.shown)?;
    assert!(
        f.handle
            .read_with(&f.cx, |p, _| p.ticket == 2 && !p.busy && !p.retaining)?
    );
    f.change(|p, _, _| {
        p.shown = true;
        p.reveal = Tween::at(1.);
    })?;
    f.act(Action::CloseOnPaste)?;
    f.click(140., 131.)?;
    f.settle(|p| p.shown && p.retaining && !p.busy)?;
    f.act(Action::ClickMode(ClickAction::Preview))?;
    f.click(110., 80.)?;
    f.settle(|p| p.screen == Screen::Detail && p.preview.is_some())?;
    f.act(Action::Back)?;
    f.act(Action::ClickMode(ClickAction::Copy))?;
    f.click(115., 80.)?;
    f.settle(|p| p.shown && !p.busy && p.toast.is_some())?;
    f.act(Action::ClickMode(ClickAction::Paste))?;
    f.act(Action::CloseOnPaste)?;
    f.act(Action::Pin)?;
    f.click(110., 80.)?;
    f.settle(|p| p.shown && p.retaining && !p.busy)?;
    let before = f.handle.read_with(&f.cx, |p, _| p.ticket)?;
    f.click(376., 80.)?;
    f.settle(|p| p.page.rows.first().is_some_and(|r| r.starred))?;
    assert_eq!(
        before,
        f.handle.read_with(&f.cx, |p, _| p.ticket)?,
        "star click must not bubble into paste"
    );
    f.click(360., 26.)?;
    assert_eq!(
        Some(Modal::Filters),
        f.handle.read_with(&f.cx, |p, _| p.modal)?
    );
    f.click(312., 99.)?;
    f.settle(|p| p.filter == Filter::Stars && p.ready())?;
    f.click(425., 26.)?;
    f.settle(|p| p.screen == Screen::Settings)?;
    Ok(())
}

#[test]
fn language_switch_is_live_and_persistent() -> Result<()> {
    if run_separately("language_switch_is_live_and_persistent")? {
        return Ok(());
    }
    use tr::Language;
    let mut f = Fixture::new()?;
    let (root, clips) = f
        .handle
        .read_with(&f.cx, |p, _| (p.service.root.clone(), p.page.rows.clone()))?;
    let settings = |f: &Fixture| f.handle.read_with(&f.cx, |p, _| p.service.settings.clone());
    let first = clips[0].id;
    let expected = Store::reader(&root)?.recall(first, false)?.text;
    assert_eq!(tr::settings(), "设置");
    f.change(|p, w, cx| p.replace_text_in_range(None, "rust", w, cx))?;
    f.settle(|p| p.ready() && p.page.rows.len() == 1)?;
    f.press("ctrl-,")?;
    f.settle(|p| p.screen == Screen::Settings)?;
    for scale in [1., 1.25, 1.5, 2.] {
        f.cx.simulate_window_scale_factor_change(f.handle.into(), scale);
        f.draw()?;
        assert_eq!(settings(&f)?.language, Language::Chinese);
        f.click(364., 76.)?;
        assert_eq!(settings(&f)?.language, Language::English);
        assert_eq!(tr::settings(), "Settings");
        assert!(
            f.handle
                .read_with(&f.cx, |p, _| p.shown && p.screen == Screen::Settings)?
        );
        assert_eq!(tr::copies(1), "Copied once");
        assert_eq!(tr::copies(2), "Copied 2 times");
        assert_eq!(tr::deleted(1), "Deleted 1 clip");
        assert_eq!(tr::characters(1), "1 character");
        assert_eq!(age(0, 180_000), "3m ago");
        assert_eq!(crate::clipboard::pretty_source("explorer"), "File Explorer");
        assert_eq!(clips[0].display_title(), expected);
        assert!(clips[2].display_title().starts_with("Image"));
        assert!(clips[3].display_detail().starts_with("Rich text"));
        assert!(
            native::PasteFailure::Focus
                .message()
                .contains("Click the field")
        );
        f.click(285., 76.)?;
        assert_eq!(settings(&f)?.language, Language::System);
        f.click(443., 76.)?;
        assert_eq!(settings(&f)?.language, Language::Chinese);
        assert_eq!(tr::settings(), "设置");
        assert_eq!(clips[2].display_title(), clips[2].title);
        assert_eq!(clips[3].display_detail(), clips[3].detail);
    }
    f.click(364., 76.)?;
    f.press("escape")?;
    f.settle(|p| p.screen == Screen::List && p.input.text == "rust" && p.page.rows.len() == 1)?;
    f.change(|p, _, _| p.service.shutdown())?;
    let saved = Store::reader(&root)?.settings()?;
    assert_eq!(
        saved,
        Settings {
            language: Language::English,
            ..Default::default()
        }
    );
    Language::Chinese.activate();
    // Reopen the same database with the clipboard listener disabled.
    let (mut reopened, _) = Service::start(&root, Some(tempfile::tempdir()?), false)?;
    assert_eq!(tr::settings(), "Settings");
    assert_eq!(reopened.settings, saved);
    assert_eq!(reopened.initial.rows.len(), clips.len());
    assert_eq!(Store::reader(&root)?.recall(first, false)?.text, expected);
    reopened.shutdown();
    Ok(())
}

#[test]
fn english_panels() -> Result<()> {
    if run_separately("english_panels")? {
        return Ok(());
    }
    let mut f = Fixture::localized(tr::Language::English)?;
    f.folder.push("en");
    std::fs::create_dir_all(&f.folder)?;
    f.save("history")?;
    f.act(Action::Theme(Theme::Light))?;
    f.save("light")?;
    f.act(Action::Theme(Theme::Dark))?;
    f.act(Action::Filters)?;
    f.save("filters")?;
    f.act(Action::Dismiss)?;
    f.press("ctrl-,")?;
    f.save("settings")?;
    f.act(Action::Storage)?;
    f.save("storage")?;
    for (action, name) in [
        (Action::Export, "export"),
        (Action::Merge, "merge"),
        (Action::Clear, "clear"),
    ] {
        f.act(action)?;
        f.save(name)?;
        f.press("escape")?;
    }
    f.act(Action::Back)?;
    f.act(Action::Exclusions)?;
    f.save("ignored")?;
    f.act(Action::Back)?;
    f.press("f1")?;
    f.save("shortcuts")?;
    f.press("escape")?;
    f.press("escape")?;
    let (root, items) = f
        .handle
        .read_with(&f.cx, |p, _| (p.service.root.clone(), p.page.rows.clone()))?;
    assert_eq!(items[0].title, "Meet at the café on Friday at 3 PM.");
    for (i, name) in [(0, "text"), (1, "link"), (3, "rich"), (4, "video")] {
        f.act(Action::Preview(items[i].id))?;
        f.settle(|p| p.preview.is_some())?;
        if i == 4 {
            f.settle(|p| p.film.duration > 0.)?;
        }
        f.save(name)?;
        f.act(Action::Back)?;
    }
    f.act(Action::Edit(items[3].id))?;
    f.settle(|p| p.draft.is_some())?;
    f.save("editor-rich")?;
    f.press("escape")?;
    f.settle(|p| p.screen == Screen::List)?;
    f.mouse_button(185., 80., MouseButton::Right)?;
    f.save("context-text")?;
    f.click(230., 134.)?;
    f.settle(|p| p.screen == Screen::Edit)?;
    f.press("ctrl-a")?;
    f.change(|p, w, cx| {
        p.replace_text_in_range(
            None,
            "Meet at the café on Friday at 4:30 PM.\nBring the camera and batteries.",
            w,
            cx,
        )
    })?;
    f.save("editor")?;
    f.press("escape")?;
    f.save("discard")?;
    f.act(Action::Confirm)?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "rust", w, cx))?;
    f.settle(|p| p.ready() && p.page.rows.len() == 1)?;
    f.save("search")?;
    f.act(Action::ClearSearch)?;
    f.settle(|p| p.ready() && p.page.rows.len() == items.len())?;
    let paths = ["Spring photo trip.md", "Sunset on the coast.mp4"]
        .map(|n| root.join(n).to_string_lossy().into_owned());
    f.change(|p, _, _| {
        p.service.send(Command::Capture(
            Box::new(RawClip {
                paths: paths.to_vec(),
                ..Default::default()
            }),
            "Explorer".into(),
            now() + 100,
        ))
    })?;
    f.settle(|p| p.page.rows.first().is_some_and(|r| r.files == 2))?;
    assert_eq!(
        f.handle
            .read_with(&f.cx, |p, _| p.page.rows[0].display_title().into_owned())?,
        "Spring photo trip.md + 1 more"
    );
    f.mouse_button(199., 80., MouseButton::Right)?;
    f.save("context-file")?;
    f.click(248., 136.)?;
    f.settle(|p| matches!(p.modal, Some(Modal::PickFile(_, OpenMode::Default))))?;
    assert_eq!(
        f.handle.read_with(&f.cx, |p, _| p.file_choices.clone())?,
        paths.to_vec()
    );
    Ok(())
}

#[test]
fn offscreen_panels() -> Result<()> {
    if run_separately("offscreen_panels")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.save("history")?;
    f.act(Action::Filters)?;
    f.save("filters")?;
    f.act(Action::Dismiss)?;
    f.cx.simulate_window_scale_factor_change(f.handle.into(), 1.);
    f.save("history-1x")?;
    f.cx.simulate_window_scale_factor_change(f.handle.into(), 1.5);
    f.act(Action::Theme(Theme::Light))?;
    f.save("light")?;
    f.act(Action::Theme(Theme::Dark))?;
    f.press("down")?;
    assert_eq!(f.handle.read_with(&f.cx, |p, _| p.index)?, 1);
    f.press("space")?;
    f.settle(|p| p.preview.is_some())?;
    f.save("link")?;
    f.press("escape")?;
    assert_eq!(f.handle.read_with(&f.cx, |p, _| p.screen)?, Screen::List);
    let items = f.handle.read_with(&f.cx, |p, _| p.page.rows.clone())?;
    for row in items
        .iter()
        .filter(|r| matches!(r.kind, Kind::Image | Kind::Video | Kind::Rich | Kind::File))
    {
        f.act(Action::Preview(row.id))?;
        f.settle(|p| p.preview.is_some())?;
        if row.kind == Kind::Video {
            f.settle(|p| p.film.duration > 0.)?;
            f.draw()?;
            let (bounds, old) = f.handle.read_with(&f.cx, |p, _| {
                (
                    p.film.bounds.get(),
                    p.preview.as_ref().unwrap().image.clone().unwrap(),
                )
            })?;
            f.click(
                f32::from(bounds.left() + bounds.size.width * 0.72),
                f32::from(bounds.center().y),
            )?;
            f.settle(|p| {
                p.film.progress > 0.70
                    && p.preview.as_ref().unwrap().image.as_ref().unwrap().id != old.id
            })?;
            assert_ne!(
                old.as_bytes(0),
                f.handle
                    .read_with(&f.cx, |p, _| p
                        .preview
                        .as_ref()
                        .unwrap()
                        .image
                        .clone()
                        .unwrap())?
                    .as_bytes(0)
            );
        }
        f.save(kind_glyph(row.kind))?;
        f.act(Action::Back)?;
    }
    f.change(|p, _, _| {
        p.hover = Some(items[3].id);
        p.over = Tween::at(1.);
    })?;
    f.save("actions")?;
    f.act(Action::More(items[3].id))?;
    f.change(|p, _, _| p.menu_anchor = point(px(412.), px(270.)))?;
    f.save("menu")?;
    f.act(Action::Dismiss)?;
    f.act(Action::Settings)?;
    f.save("settings")?;
    f.act(Action::Storage)?;
    f.save("storage")?;
    f.act(Action::Export)?;
    f.save("confirm")?;
    f.act(Action::Dismiss)?;
    f.act(Action::Back)?;
    f.act(Action::Help)?;
    f.save("shortcuts")?;
    f.act(Action::Back)?;
    f.act(Action::Back)?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "rust", w, cx))?;
    f.settle(|p| p.ready() && !p.page.rows.is_empty())?;
    f.save("search")?;
    f.act(Action::ClearSearch)?;
    f.act(Action::Tab(Filter::Stars))?;
    f.settle(|p| p.ready() && p.page.rows.iter().all(|r| r.starred))?;
    f.save("stars")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "无法找到", w, cx))?;
    f.settle(|p| p.ready() && p.page.rows.is_empty())?;
    f.save("no-results")?;
    f.change(|p, _, _| {
        p.page = Page::default();
        p.filter = Filter::All;
        p.input.clear();
        p.input.active = false;
    })?;
    f.save("empty")?;
    Ok(())
}

/// Replay GPUI input against a deterministic tween clock. Without the optional
/// encoder this checks transitions in a few dozen frames, without writing a movie.
#[test]
fn motion_replay() -> Result<()> {
    if run_separately("motion_replay")? {
        return Ok(());
    }
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let file = std::env::var_os("RLPASTE_MOTION_FILE");
    let english = std::env::var("RLPASTE_MOTION_LANGUAGE").as_deref() == Ok("en");
    let mut f = Fixture::localized(if english {
        tr::Language::English
    } else {
        tr::Language::Chinese
    })?;
    let time_range = if english { 30..31 } else { 4..6 };
    let new_time = tr::pick("四点半", "4:30");
    let reminder = tr::pick("请带上相机和电池。", "Bring the camera and batteries.");
    let mut ffmpeg = if let Some(file) = file {
        Some(
            Command::new("ffmpeg")
                .creation_flags(0x08000000)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-y",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgba",
                    "-s",
                    "972x952",
                    "-r",
                    "60",
                    "-i",
                    "pipe:0",
                    "-an",
                    "-c:v",
                    "libx264",
                    "-crf",
                    "15",
                    "-threads",
                    "4",
                    "-preset",
                    "fast",
                    "-pix_fmt",
                    "yuv420p",
                    "-vf",
                    "pad=1080:1060:54:54:black",
                    "-movflags",
                    "+faststart",
                ])
                .arg(file)
                .stdin(Stdio::piped())
                .spawn()?,
        )
    } else {
        None
    };
    let start = Instant::now();
    sample_time(Some(start));
    f.change(|p, _, _| {
        p.motion = true;
        p.reveal.from(0., 1., 145);
    })?;
    let mut previous = 0.;
    let mut levels = Vec::new();
    let mut render_us = vec![];
    for i in 0..684 {
        sample_time(Some(start + Duration::from_secs_f64(i as f64 / 60.)));
        match i {
            43 | 60 => f.press("down")?,
            92 => {
                f.press("space")?;
                f.settle(|p| p.preview.is_some())?;
            }
            154 => f.press("space")?,
            185 => f.act(Action::Filters)?,
            234 => f.act(Action::Dismiss)?,
            255 => f.act(Action::Settings)?,
            285 | 322 => f.act(Action::CloseOnPaste)?,
            353 => f.act(Action::Back)?,
            376 => f.mouse_button(185., 80., MouseButton::Right)?,
            428 => {
                f.click(229., 134.)?;
                f.settle(|p| p.screen == Screen::Edit)?;
            }
            467 => f.change(|p, w, cx| p.set_selected_text_range(time_range.clone(), w, cx))?,
            493 => f.change(|p, w, cx| p.replace_text_in_range(None, new_time, w, cx))?,
            515 => f.press("ctrl-end")?,
            516 => f.press("enter")?,
            523..=558 => {
                let ch = reminder.chars().nth(i - 523);
                if let Some(ch) = ch {
                    f.change(|p, w, cx| p.replace_text_in_range(None, &ch.to_string(), w, cx))?;
                }
            }
            582 => {
                f.press("ctrl-s")?;
                f.settle(|p| {
                    p.draft.is_none()
                        && p.current().is_some_and(|r| {
                            r.title.contains(reminder) && r.title.contains(new_time)
                        })
                })?;
            }
            664 => f.act(Action::Close)?,
            _ => {}
        }
        let progress = f.handle.read_with(&f.cx, |p, _| p.reveal.value())?;
        if i < 10 {
            assert!(progress >= previous);
            levels.push(progress);
        }
        if i >= 664 {
            assert!(progress <= previous);
        }
        previous = progress;
        if ffmpeg.is_some() || !(10..664).contains(&i) || (425..445).contains(&i) || i % 20 == 0 {
            let before = Instant::now();
            f.draw()?;
            render_us.push(before.elapsed().as_micros());
        }
        if i == 500 {
            assert_eq!(f.handle.read_with(&f.cx, |p, _| p.height.value())?, 237.);
        }
        if let Some(encoder) = &mut ffmpeg {
            let mut pixels = f.cx.capture_screenshot(f.handle.into())?;
            assert_eq!(pixels.dimensions(), (972, 952));
            // The headless texture is a fixed rectangle. Emulate the opaque
            // native region and SW_HIDE outside its client pixels.
            let height = f
                .handle
                .read_with(&f.cx, |p, _| (p.height.value() * 2.).round() as u32)?;
            let shown = i < 664 || progress > 0.;
            let width = pixels.width();
            let radius = (RADIUS * 2.).round() as u32;
            for y in 0..pixels.height() {
                if y >= height || !shown {
                    let offset = (y * width * 4) as usize;
                    pixels.as_mut()[offset..offset + width as usize * 4].fill(0);
                    continue;
                }
                let dy = radius.saturating_sub(y.min(height - 1 - y));
                if dy == 0 {
                    continue;
                }
                for x in 0..radius {
                    if (radius - x).pow(2) + dy.pow(2) > radius.pow(2) {
                        pixels.get_pixel_mut(x, y).0 = [0, 0, 0, 255];
                        pixels.get_pixel_mut(width - 1 - x, y).0 = [0, 0, 0, 255];
                    }
                }
            }
            encoder.stdin.as_mut().unwrap().write_all(pixels.as_raw())?;
        }
    }
    sample_time(None);
    if let Some(mut encoder) = ffmpeg {
        drop(encoder.stdin.take());
        ensure!(encoder.wait()?.success(), "encoding failed");
    }
    assert_eq!(levels.first(), Some(&0.));
    assert_eq!(levels.last(), Some(&1.));
    assert_eq!(previous, 0.);
    assert!(levels[3] > 0. && levels[3] < 1.);
    render_us.sort_unstable();
    eprintln!(
        "GPUI offscreen CPU frame preparation, {} samples: p50 {} µs, p95 {} µs",
        render_us.len(),
        render_us[render_us.len() / 2],
        render_us[render_us.len() * 95 / 100]
    );
    Ok(())
}

#[test]
fn context_edit_multiline_ime_save_and_paste() -> Result<()> {
    if run_separately("context_edit_multiline_ime_save_and_paste")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.cx.simulate_window_scale_factor_change(f.handle.into(), 1.5);
    let id = f.handle.read_with(&f.cx, |p, _| p.current().unwrap().id)?;
    f.mouse_button(185., 80., MouseButton::Right)?;
    assert_eq!(
        f.handle.read_with(&f.cx, |p, _| p.modal)?,
        Some(Modal::Actions(id))
    );
    f.save("context-text")?;
    f.click(230., 134.)?;
    f.settle(|p| p.screen == Screen::Edit)?;
    f.press("ctrl-a")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "周五下午四点，在一楼咖啡厅碰面。", w, cx))?;
    f.press("enter")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "请带上相机和", w, cx))?;
    f.change(|p, w, cx| p.replace_and_mark_text_in_range(None, "dian", Some(4..4), w, cx))?;
    f.draw()?;
    f.change(|p, w, cx| p.replace_and_mark_text_in_range(None, "dian chi", Some(8..8), w, cx))?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "电池。", w, cx))?;
    f.press("ctrl-z")?;
    assert_eq!(
        f.handle
            .read_with(&f.cx, |p, _| p.draft.as_ref().unwrap().input.text.clone())?,
        "周五下午四点，在一楼咖啡厅碰面。\n请带上相机和"
    );
    f.press("ctrl-y")?;
    f.save("editor")?;
    f.press("escape")?;
    assert_eq!(
        f.handle.read_with(&f.cx, |p, _| p.modal)?,
        Some(Modal::Discard)
    );
    f.press("escape")?;
    f.press("ctrl-s")?;
    f.settle(|p| {
        p.screen == Screen::List && p.current().is_some_and(|r| r.title.contains("相机和电池"))
    })?;
    let root = f.handle.read_with(&f.cx, |p, _| p.service.root.clone())?;
    let store = Store::reader(&root)?;
    assert_eq!(
        store.recall(id, false)?.text,
        "周五下午四点，在一楼咖啡厅碰面。\r\n请带上相机和电池。"
    );
    f.press("f2")?;
    f.settle(|p| p.draft.is_some())?;
    f.press("ctrl-end")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "🍐", w, cx))?;
    f.press("ctrl-enter")?;
    f.settle(|p| !p.shown && !p.busy && p.draft.is_none())?;
    assert!(store.recall(id, false)?.text.ends_with("🍐"));
    Ok(())
}

#[test]
fn context_single_result_link_open_and_draft_survive_hide() -> Result<()> {
    if run_separately("context_single_result_link_open_and_draft_survive_hide")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "rust", w, cx))?;
    f.settle(|p| p.ready() && p.page.rows.len() == 1)?;
    f.draw()?;
    f.draw()?;
    f.mouse_button(410., 80., MouseButton::Right)?;
    f.save("context-link")?;
    assert!(f.handle.read_with(&f.cx, |p, _| p.height.target() > 270.)?);
    f.click(344., 97.)?;
    f.settle(|p| {
        !p.busy
            && p.modal.is_none()
            && p.toast
                .as_ref()
                .is_some_and(|t| t.text.contains("演示模式"))
    })?;
    assert!(
        f.handle
            .read_with(&f.cx, |p, _| p.shown && p.input.text == "rust")?
    );
    f.press("ctrl-e")?;
    f.settle(|p| p.screen == Screen::Edit)?;
    f.press("ctrl-a")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "https://example.org/一二三", w, cx))?;
    f.change(|p, w, cx| p.close(false, None, w, cx))?;
    f.change(|p, w, cx| p.open(Target::default(), false, false, w, cx))?;
    f.draw()?;
    assert!(f.handle.read_with(&f.cx, |p, _| p.screen == Screen::Edit
        && p.draft.as_ref().unwrap().input.text.ends_with("一二三"))?);
    f.press("escape")?;
    f.act(Action::Confirm)?;
    f.settle(|p| p.screen == Screen::List && p.draft.is_none() && p.ready())?;
    assert!(f.handle.read_with(&f.cx, |p, _| {
        p.page
            .rows
            .iter()
            .any(|r| r.title.contains("www.rust-lang.org"))
    })?);
    Ok(())
}

#[test]
fn context_rich_copy_multi_file_picker_and_preview_actions() -> Result<()> {
    if run_separately("context_rich_copy_multi_file_picker_and_preview_actions")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.cx.simulate_window_scale_factor_change(f.handle.into(), 1.5);
    let (root, rich, count) = f.handle.read_with(&f.cx, |p, _| {
        (p.service.root.clone(), p.page.rows[3].id, p.page.rows.len())
    })?;
    f.act(Action::Preview(rich))?;
    f.settle(|p| p.preview.is_some())?;
    f.mouse_button(160., 170., MouseButton::Right)?;
    f.save("context-rich")?;
    f.press("escape")?;
    f.press("ctrl-e")?;
    f.settle(|p| p.draft.is_some())?;
    f.save("editor-rich")?;
    f.press("ctrl-end")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "\n傍晚集合。", w, cx))?;
    f.press("ctrl-s")?;
    f.settle(|p| p.page.rows.len() == count + 1 && p.screen == Screen::List)?;
    assert!(!Store::reader(&root)?.recall(rich, false)?.html.is_empty());
    let paths =
        ["春季摄影计划.md", "海岸 · 日落.mp4"].map(|n| root.join(n).to_string_lossy().into_owned());
    f.change(|p, _, _| {
        p.service.send(Command::Capture(
            Box::new(RawClip {
                paths: paths.to_vec(),
                ..Default::default()
            }),
            "Explorer".into(),
            now() + 100,
        ))
    })?;
    f.settle(|p| p.page.rows.first().is_some_and(|r| r.files == 2))?;
    f.mouse_button(199., 80., MouseButton::Right)?;
    f.save("context-file")?;
    f.click(248., 136.)?;
    f.settle(|p| matches!(p.modal, Some(Modal::PickFile(_, OpenMode::Default))))?;
    f.save("choose-file")?;
    assert_eq!(
        f.handle.read_with(&f.cx, |p, _| p.file_choices.clone())?,
        paths.to_vec()
    );
    f.click(126., 273.)?;
    f.settle(|p| {
        !p.busy
            && p.modal.is_none()
            && p.toast
                .as_ref()
                .is_some_and(|t| t.text.contains("演示模式"))
    })?;
    Ok(())
}

#[test]
fn context_keyboard_wrapping_scroll_and_failed_save() -> Result<()> {
    if run_separately("context_keyboard_wrapping_scroll_and_failed_save")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.press("shift-f10")?;
    assert!(
        f.handle
            .read_with(&f.cx, |p, _| matches!(p.modal, Some(Modal::Actions(_)))
                && p.menu_index == Some(0))?
    );
    f.press("down")?;
    f.press("enter")?;
    f.settle(|p| p.draft.is_some())?;
    f.draw()?;
    f.draw()?;
    assert_eq!(f.handle.read_with(&f.cx, |p, _| p.height.target())?, 237.);
    f.press("ctrl-a")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "#7CE2BD", w, cx))?;
    f.press("ctrl-s")?;
    f.settle(|p| {
        p.draft.as_ref().is_some_and(|d| !d.saving)
            && p.toast
                .as_ref()
                .is_some_and(|t| t.text.contains("相同记录"))
    })?;
    assert!(
        f.handle
            .read_with(&f.cx, |p, _| p.draft.as_ref().unwrap().input.text
                == "#7CE2BD")?
    );
    f.press("ctrl-a")?;
    let text = "春日沿海  🌊  车窗外的光线变得柔和，沿着海边的小路继续走。".repeat(39);
    f.change(|p, w, cx| p.replace_text_in_range(None, &text, w, cx))?;
    f.draw()?;
    f.draw()?;
    assert_eq!(f.handle.read_with(&f.cx, |p, _| p.height.target())?, HEIGHT);
    f.press("ctrl-home")?;
    f.press("down")?;
    let middle = f
        .handle
        .read_with(&f.cx, |p, _| p.draft.as_ref().unwrap().input.caret)?;
    assert!(middle > 0 && middle < text.len() && text.is_char_boundary(middle));
    f.press("up")?;
    assert_eq!(
        f.handle
            .read_with(&f.cx, |p, _| p.draft.as_ref().unwrap().input.caret)?,
        0
    );
    f.press("ctrl-end")?;
    f.press("shift-left")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "！", w, cx))?;
    f.draw()?;
    assert_eq!(f.handle.read_with(&f.cx, |p, _| p.height.target())?, HEIGHT);
    f.press("ctrl-a")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, &"x".repeat(MAX_EDIT_BYTES + 1), w, cx))?;
    assert!(f.handle.read_with(&f.cx, |p, _| {
        p.draft.as_ref().unwrap().input.text.ends_with("！")
    })?);
    f.change(|p, w, cx| p.replace_text_in_range(None, "第 1 行\n\n第 3 行\n📍上海", w, cx))?;
    f.draw()?;
    f.draw()?;
    assert_eq!(f.handle.read_with(&f.cx, |p, _| p.height.target())?, 237.);
    f.change(|p, w, cx| {
        let start = "第 1 行\n\n第 3 行\n".encode_utf16().count();
        let emoji = start..start + "📍".encode_utf16().count();
        let mut adjusted = None;
        assert_eq!(
            p.text_for_range(emoji.clone(), &mut adjusted, w, cx)
                .unwrap(),
            "📍"
        );
        assert_eq!(adjusted, Some(emoji.clone()));
        p.set_selected_text_range(emoji.clone(), w, cx);
        let bounds = p
            .bounds_for_range(
                emoji,
                Bounds::new(point(px(21.), px(69.)), size(px(450.), px(96.))),
                w,
                cx,
            )
            .unwrap();
        assert!(bounds.top() >= px(137.) && bounds.size.width > px(2.));
    })?;
    f.press("backspace")?;
    assert!(f.handle.read_with(&f.cx, |p, _| {
        p.draft.as_ref().unwrap().input.text.ends_with("\n上海")
    })?);
    f.press("ctrl-z")?;
    f.press("ctrl-shift-s")?;
    f.settle(|p| {
        p.draft.is_none()
            && p.page
                .rows
                .first()
                .is_some_and(|r| r.title.contains("📍上海"))
    })?;
    Ok(())
}

#[test]
fn context_long_text_selection_and_light_mode() -> Result<()> {
    if run_separately("context_long_text_selection_and_light_mode")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.act(Action::Theme(Theme::Light))?;
    f.cx.simulate_window_scale_factor_change(f.handle.into(), 1.25);
    f.press("ctrl-e")?;
    f.settle(|p| p.draft.is_some())?;
    f.press("ctrl-a")?;
    let text = (1..=38)
        .map(|i| format!("第 {i} 行　海岸线的尽头有一座白色灯塔。"))
        .collect::<Vec<_>>()
        .join("\r\n");
    f.change(|p, w, cx| p.replace_text_in_range(None, &text, w, cx))?;
    f.draw()?;
    f.draw()?;
    f.press("ctrl-home")?;
    f.press("shift-down")?;
    f.press("shift-down")?;
    f.save("editor-light")?;
    let before = f.handle.read_with(&f.cx, |p, _| {
        p.draft.as_ref().unwrap().hit(point(px(33.), px(75.)))
    })?;
    f.scroll(ScrollDelta::Pixels(point(px(0.), px(-120.))))?;
    f.draw()?;
    assert!(f.handle.read_with(
        &f.cx,
        |p, _| p.draft.as_ref().unwrap().hit(point(px(33.), px(75.))) > before
    )?);
    f.press("ctrl-end")?;
    f.press("enter")?;
    f.change(|p, w, cx| p.replace_text_in_range(None, "👩‍🚀", w, cx))?;
    f.press("backspace")?;
    assert!(f.handle.read_with(&f.cx, |p, _| {
        p.draft.as_ref().unwrap().input.text.ends_with("。\n")
    })?);
    f.press("ctrl-s")?;
    f.settle(|p| p.draft.is_none())?;
    let (root, id) = f.handle.read_with(&f.cx, |p, _| {
        (p.service.root.clone(), p.current().unwrap().id)
    })?;
    assert_eq!(Store::reader(&root)?.recall(id, false)?.text, text + "\r\n");
    Ok(())
}

#[test]
fn panel_background_stays_solid_during_transition() -> Result<()> {
    if run_separately("panel_background_stays_solid_during_transition")? {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.cx.simulate_window_scale_factor_change(f.handle.into(), 1.);
    for theme in [Theme::Dark, Theme::Light] {
        f.act(Action::Theme(theme))?;
        let mut reference = None;
        for t in [1., 0., 0.05, 0.3, 0.85, 1.] {
            f.change(|p, _, _| p.reveal = Tween::at(t))?;
            f.draw()?;
            f.draw()?;
            let frame = f.cx.capture_screenshot(f.handle.into())?;
            let background = frame.get_pixel(180, 20).0;
            assert_eq!(background[3], 255);
            assert_ne!(&background[..3], &[0u8; 3]);
            assert_eq!(*reference.get_or_insert(background), background);
            assert_eq!(frame.get_pixel(4, 160).0, background);
        }
    }
    Ok(())
}
