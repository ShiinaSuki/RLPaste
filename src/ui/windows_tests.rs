//! Exercise this process's own GPUI window on a private, non-interactive
//! station. No system input injection, desktop capture, tray or keyboard hooks.
use super::*;
use anyhow::{Result, ensure};
use core::prelude::v1::test;
use std::{
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    w,
};

static FRAMES: AtomicU32 = AtomicU32::new(0);
static LAST: AtomicU32 = AtomicU32::new(0);

thread_local! { static LAST_SCREEN: Cell<Screen> = const { Cell::new(Screen::List) }; }
pub(super) fn record_frame(progress: f32, screen: Screen) {
    LAST_SCREEN.with(|slot| slot.set(screen));
    FRAMES.fetch_add(1, Ordering::Relaxed);
    LAST.store(progress.to_bits(), Ordering::Relaxed);
}

fn private_station() -> bool {
    unsafe {
        let mut flags = USEROBJECTFLAGS::default();
        let mut bytes = 0;
        GetUserObjectInformationW(
            GetProcessWindowStation(),
            UOI_FLAGS,
            ptr::addr_of_mut!(flags).cast(),
            size_of::<USEROBJECTFLAGS>() as u32,
            &mut bytes,
        ) != 0
            && flags.dwFlags & WSF_VISIBLE as u32 == 0
    }
}

fn isolate() -> Result<()> {
    unsafe {
        let old = GetProcessWindowStation();
        let station = CreateWindowStationW(ptr::null(), 0, 0x037f, ptr::null());
        ensure!(!station.is_null() && station != old);
        ensure!(SetProcessWindowStation(station) != 0 && private_station());
        let desktop = CreateDesktopW(
            w!("RLPasteWindowTest"),
            ptr::null(),
            ptr::null(),
            0,
            0x01ff,
            ptr::null(),
        );
        ensure!(!desktop.is_null() && SetThreadDesktop(desktop) != 0);
        ensure!(
            GetProcessWindowStation() == station
                && GetThreadDesktop(GetCurrentThreadId()) == desktop
        );
    }
    Ok(())
}

#[test]
fn isolated_window_lifecycle() -> Result<()> {
    if std::env::var_os("RLPASTE_PRIVATE_WINDOW").is_none() {
        for mode in ["startup", "tray-empty", "paste"] {
            let result = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "ui::windows_tests::isolated_window_lifecycle",
                    "--nocapture",
                ])
                .env("RLPASTE_PRIVATE_WINDOW", "1")
                .env("RLPASTE_PROBE_MODE", mode)
                .output()?;
            let logs = String::from_utf8_lossy(&result.stderr);
            eprintln!("{logs}");
            ensure!(
                result.status.success() && logs.contains("private window passed"),
                "process status {}",
                result.status
            );
        }
        return Ok(());
    }
    isolate()?;
    ensure!(private_station());
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(14));
        eprintln!(
            "private test timeout, frames {}",
            FRAMES.load(Ordering::Relaxed)
        );
        std::process::exit(17)
    });
    let dir = tempfile::tempdir()?;
    let root = dir.path().to_owned();
    let mode = std::env::var("RLPASTE_PROBE_MODE")?;
    // The private paste fixture checks an exact, known Chinese sentence.
    crate::store::Store::open(&root)?.save_settings(&Settings {
        language: if mode == "paste" {
            tr::Language::Chinese
        } else {
            tr::Language::English
        },
        ..Default::default()
    })?;
    let owner = if mode == "paste" {
        use windows_sys::Win32::System::DataExchange::CountClipboardFormats;
        ensure!(private_station());
        crate::clipboard::prepare_private_fixture()?;
        ensure!(unsafe { CountClipboardFormats() } == 0);
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Private Writer"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        ensure!(!hwnd.is_null());
        hwnd as isize
    } else {
        0
    };
    let (mut service, rx) =
        Service::start_with_owner(&root, Some(dir), mode != "tray-empty", owner)?;
    let hidden = mode != "startup";
    // All modes use a temporary store with no listener or system input.
    // The paste mode writes only to this noninteractive station's clipboard.
    assert!(service.listener.is_none());
    service.demo = false;
    eprintln!("station isolated, starting GPUI");
    run(service, rx, hidden);
    if owner != 0 {
        unsafe {
            use windows_sys::Win32::System::DataExchange::*;
            if GetClipboardOwner() == owner as HWND && OpenClipboard(owner as HWND) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
            DestroyWindow(owner as HWND);
        }
    }
    Ok(())
}

fn packed(x: i32, y: i32) -> isize {
    ((x as u16 as u32) | ((y as u16 as u32) << 16)) as isize
}

fn message(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    assert!(private_station());
    let mut pid = 0;
    unsafe {
        assert_eq!(
            GetWindowThreadProcessId(hwnd, &mut pid),
            GetCurrentThreadId()
        );
        assert_eq!(pid, std::process::id());
        SendMessageW(hwnd, msg, w, l)
    }
}

fn coords(hwnd: HWND, x: f32, y: f32, screen: bool) -> isize {
    unsafe {
        let mut rect = RECT::default();
        assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
        let scale = GetDpiForWindow(hwnd) as f32 / 96.;
        packed(
            (x * scale).round() as i32 + if screen { rect.left } else { 0 },
            (y * scale).round() as i32 + if screen { rect.top } else { 0 },
        )
    }
}

fn hit(hwnd: HWND, x: f32, y: f32) -> u32 {
    message(hwnd, WM_NCHITTEST, 0, coords(hwnd, x, y, true)) as u32
}

async fn click(hwnd: HWND, x: f32, y: f32, right: bool, timer: &BackgroundExecutor) {
    assert_eq!(hit(hwnd, x, y), HTCLIENT, "button at ({x},{y})");
    let point = coords(hwnd, x, y, false);
    message(hwnd, WM_MOUSEMOVE, 0, point);
    timer.timer(Duration::from_millis(45)).await;
    let (down, up, state) = if right {
        (WM_RBUTTONDOWN, WM_RBUTTONUP, 2)
    } else {
        (WM_LBUTTONDOWN, WM_LBUTTONUP, 1)
    };
    message(hwnd, down, state, point);
    message(hwnd, up, 0, point);
    timer.timer(Duration::from_millis(240)).await;
}

fn move_window(hwnd: HWND) {
    assert!(private_station());
    let point = coords(hwnd, 220., 27., true);
    assert_eq!(hit(hwnd, 220., 27.), HTCAPTION);
    let mut area = RECT::default();
    unsafe {
        assert_ne!(GetWindowRect(hwnd, &mut area), 0);
    }
    message(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, point);
    let capture = || unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() };
    assert_eq!(capture(), hwnd);
    let offset = |x: i32, y: i32| {
        packed(
            point as i16 as i32 - area.left + x,
            (point >> 16) as i16 as i32 - area.top + y,
        )
    };
    message(hwnd, WM_MOUSEMOVE, 1, offset(37, 24));
    let mut after = RECT::default();
    unsafe {
        assert_ne!(GetWindowRect(hwnd, &mut after), 0);
    }
    assert_eq!((after.left, after.top), (area.left + 37, area.top + 24));
    message(hwnd, WM_MOUSEMOVE, 1, offset(-7, -12));
    message(hwnd, WM_LBUTTONUP, 0, offset(0, 0));
    assert_ne!(capture(), hwnd);
    unsafe {
        assert_ne!(GetWindowRect(hwnd, &mut after), 0);
    }
    assert_eq!((after.left, after.top), (area.left + 30, area.top + 12));
    assert_eq!(
        (after.right - after.left, after.bottom - after.top),
        (area.right - area.left, area.bottom - area.top)
    );
    message(
        hwnd,
        WM_NCLBUTTONDOWN,
        HTCAPTION as usize,
        coords(hwnd, 220., 27., true),
    );
    message(hwnd, WM_CANCELMODE, 0, 0);
    assert_ne!(capture(), hwnd);
}

pub(super) async fn probe(handle: WindowHandle<Panel>, cx: &mut AsyncApp) {
    assert!(private_station());
    let timer = cx.background_executor().clone();
    let pause = |ms| timer.timer(Duration::from_millis(ms));
    if std::env::var("RLPASTE_PROBE_MODE").as_deref() == Ok("paste") {
        paste_roundtrip(handle, cx).await;
        eprintln!("private window passed");
        cx.update(|cx| cx.quit());
        return;
    }
    let hidden = std::env::var("RLPASTE_PROBE_MODE").as_deref() == Ok("tray-empty");
    if hidden {
        pause(130).await;
        handle
            .update(cx, |p, _, _| {
                assert!(!p.shown && !native::is_shown(p.hwnd));
                assert!(p.page.rows.is_empty());
                p.service
                    .events
                    .try_send(Event::Open {
                        target: Target::default(),
                        toggle: true,
                        settings: false,
                    })
                    .ok()
                    .unwrap();
            })
            .unwrap();
    }
    pause(420).await;
    let (id, events) = handle
        .update(cx, |p, w, _| {
            eprintln!(
                "size {:?}, active {}, GPUI visible {}, shown {}, painted progress {}, {} frames",
                w.viewport_size(),
                w.is_window_active(),
                w.is_visible(),
                p.shown,
                f32::from_bits(LAST.load(Ordering::Relaxed)),
                FRAMES.load(Ordering::Relaxed)
            );
            assert!(p.shown && native::is_shown(p.hwnd));
            assert!((f32::from(w.viewport_size().width) - WIDTH).abs() < 1.);
            (p.hwnd, p.service.events.clone())
        })
        .unwrap();
    let hwnd = id as HWND;
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
    let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    assert_eq!(style & WS_DISABLED, 0);
    assert_eq!(
        ex & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP),
        0
    );
    assert_eq!(f32::from_bits(LAST.load(Ordering::Relaxed)), 1.);
    for x in [195., 220., 317.] {
        assert_eq!(hit(hwnd, x, 27.), HTCAPTION);
    }
    for x in [36., 85., 357., 391., 425., 456.] {
        assert_eq!(hit(hwnd, x, 27.), HTCLIENT);
    }
    assert_eq!(hit(hwnd, 80., 83.), HTCLIENT);
    eprintln!("Opaque HWND, search, buttons and list hit tests passed");
    move_window(hwnd);
    eprintln!("Caption mouse capture, two moves, release and cancellation passed");
    if hidden {
        let initial = handle
            .update(cx, |_, w, _| f32::from(w.viewport_size().height))
            .unwrap();
        assert!((initial - 172.).abs() < 1.);
        click(hwnd, 425., 26., false, &timer).await;
        assert_eq!(LAST_SCREEN.with(Cell::get), Screen::Settings);
        click(hwnd, 26., 26., false, &timer).await;
        assert_eq!(LAST_SCREEN.with(Cell::get), Screen::List);
        click(hwnd, 392., 26., false, &timer).await;
        assert!(handle.update(cx, |p, _, _| p.pinned).unwrap());
        click(hwnd, 392., 26., false, &timer).await;
        assert!(!handle.update(cx, |p, _, _| p.pinned).unwrap());
        click(hwnd, 358., 26., false, &timer).await;
        assert!(
            handle
                .update(cx, |p, _, _| p.modal == Some(Modal::Filters))
                .unwrap()
        );
        click(hwnd, 90., 90., false, &timer).await;
        assert!(handle.update(cx, |p, _, _| p.modal.is_none()).unwrap());
        eprintln!("Hidden startup, empty panel, resize, pin and filters passed");
    } else {
        click(hwnd, 62., 26., false, &timer).await;
        assert!(handle.update(cx, |p, _, _| p.input.active).unwrap());
        assert_eq!(hit(hwnd, 220., 27.), HTCLIENT);
        for ch in "rust".encode_utf16() {
            message(hwnd, WM_CHAR, ch as usize, 1);
        }
        pause(340).await;
        let (query, count, height) = handle
            .update(cx, |p, w, _| {
                (
                    p.input.text.clone(),
                    p.page.rows.len(),
                    f32::from(w.viewport_size().height),
                )
            })
            .unwrap();
        eprintln!("Search: {query} rows: {count}, height: {height}");
        assert_eq!(query, "rust");
        assert_eq!(count, 1);
        assert!((height - 112.).abs() < 1.);
        click(hwnd, 263., 26., false, &timer).await;
        assert!(
            handle
                .update(cx, |p, _, _| p.input.text.is_empty())
                .unwrap()
        );
        click(hwnd, 425., 26., false, &timer).await;
        assert_eq!(LAST_SCREEN.with(Cell::get), Screen::Settings);
        assert_eq!(hit(hwnd, 126., 26.), HTCAPTION);
        // Without a shell listener the settings page includes a warning line.
        let language_y = 76. + 25.;
        click(hwnd, 443., language_y, false, &timer).await;
        assert_eq!(
            handle
                .update(cx, |p, _, _| p.service.settings.language)
                .unwrap(),
            tr::Language::Chinese
        );
        assert_eq!(tr::settings(), "设置");
        click(hwnd, 364., language_y, false, &timer).await;
        assert_eq!(
            handle
                .update(cx, |p, _, _| p.service.settings.language)
                .unwrap(),
            tr::Language::English
        );
        assert_eq!(tr::settings(), "Settings");
        eprintln!("Native language switches passed");
        click(hwnd, 26., 26., false, &timer).await;
        assert_eq!(LAST_SCREEN.with(Cell::get), Screen::List);
        click(hwnd, 155., 79., true, &timer).await;
        assert!(
            handle
                .update(cx, |p, _, _| matches!(p.modal, Some(Modal::Actions(_))))
                .unwrap()
        );
        assert_eq!(hit(hwnd, 220., 26.), HTCLIENT);
        click(hwnd, 200., 135., false, &timer).await;
        assert_eq!(LAST_SCREEN.with(Cell::get), Screen::Edit);
        click(hwnd, 26., 26., false, &timer).await;
        assert_eq!(LAST_SCREEN.with(Cell::get), Screen::List);
        eprintln!("Settings, back, right click, editing and repaint passed");
    }
    for i in 0..3 {
        click(hwnd, 458., 26., false, &timer).await;
        assert!(!native::is_shown(id), "close {i}");
        events
            .try_send(Event::Open {
                target: Target::default(),
                toggle: false,
                settings: false,
            })
            .ok()
            .unwrap();
        pause(320).await;
        assert!(native::is_shown(id), "reopen {i}");
        assert_eq!(f32::from_bits(LAST.load(Ordering::Relaxed)), 1.);
        assert_eq!(hit(hwnd, 225., 27.), HTCAPTION);
    }
    let idle = FRAMES.load(Ordering::Relaxed);
    pause(260).await;
    assert!(FRAMES.load(Ordering::Relaxed) <= idle + 1);
    eprintln!("Repeated hide and reopen, idle rendering passed");
    eprintln!("private window passed");
    cx.update(|cx| cx.quit());
}

async fn paste_roundtrip(handle: WindowHandle<Panel>, cx: &mut AsyncApp) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
    assert!(private_station());
    let timer = cx.background_executor().clone();
    let wait = |ms| timer.timer(Duration::from_millis(ms));
    let parent = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Private editor"),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            400,
            160,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    assert!(!parent.is_null());
    let edit = unsafe {
        CreateWindowExW(
            0,
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | ES_MULTILINE as u32,
            0,
            0,
            320,
            80,
            parent,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    assert!(!edit.is_null());
    let (id, events) = handle
        .update(cx, |p, _, _| (p.hwnd, p.service.events.clone()))
        .unwrap();
    let hwnd = id as HWND;
    wait(120).await;
    for stay in [false, true] {
        unsafe {
            SetActiveWindow(parent);
            SetFocus(edit);
            SetWindowTextW(edit, w!(""));
        }
        let target = Target::test_receiver(parent);
        assert!(target.valid());
        handle
            .update(cx, |p, _, _| p.service.settings.close_after_paste = !stay)
            .unwrap();
        // Same Target snapshot and event as the Win+V listener. No global input.
        events
            .try_send(Event::Open {
                target,
                toggle: true,
                settings: false,
            })
            .ok()
            .unwrap();
        wait(280).await;
        assert!(native::is_shown(id));
        let original = handle
            .update(cx, |p, _, _| p.current().unwrap().title.clone())
            .unwrap();
        assert!(!original.is_empty());
        click(hwnd, 110., 80., false, &timer).await;
        assert_eq!(native::is_shown(id), stay);
        // Restore our own control late to exercise asynchronous activation.
        unsafe {
            SetActiveWindow(parent);
            SetFocus(edit);
        }
        let mut value = [0u16; 256];
        for _ in 0..110 {
            wait(12).await;
            if unsafe { GetWindowTextLengthW(edit) } != 0 {
                break;
            }
        }
        wait(80).await;
        let n = unsafe { GetWindowTextW(edit, value.as_mut_ptr(), value.len() as i32) };
        let actual = String::from_utf16_lossy(&value[..n as usize]);
        assert_eq!(actual, original, "selected text must arrive exactly once");
        eprintln!("Private clipboard: list click -> SQLite -> Win32 EDIT OK, stay open={stay}");
    }
    unsafe {
        DestroyWindow(parent);
    }
}
