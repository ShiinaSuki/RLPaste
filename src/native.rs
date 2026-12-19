//! Native presentation and focus transfer, kept separate from GPUI rendering.
mod paste;
use crate::clipboard::wide;
use crate::i18n as tr;
use anyhow::{Context, Result, ensure};
#[cfg(test)]
pub(crate) use paste::send_with_foreground;
pub use paste::{PasteFailure, hide, send_paste};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::Cell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::*,
        UI::{
            Controls::Dialogs::*,
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, ShellExecuteW},
            WindowsAndMessaging::*,
        },
    },
    w,
};

pub const WIDTH: f32 = 486.;
pub const HEIGHT: f32 = 476.;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn error_dialog(message: &str) {
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(message).as_ptr(),
            w!("RLPaste"),
            MB_ICONERROR | MB_OK,
        );
    }
}

pub fn current_startup() -> bool {
    windows_registry::CURRENT_USER
        .open(RUN_KEY)
        .and_then(|key| key.get_string("RLPaste"))
        .is_ok()
}

pub fn set_startup(enabled: bool, root: &Path) -> Result<()> {
    let key = windows_registry::CURRENT_USER.create(RUN_KEY)?;
    if enabled {
        let cmd = format!(
            "\"{}\" --hidden --data-dir \"{}\"",
            std::env::current_exe()?.display(),
            root.display()
        );
        key.set_string("RLPaste", cmd)?;
    } else if current_startup() {
        key.remove_value("RLPaste")?;
    }
    Ok(())
}

pub fn animations_allowed() -> bool {
    let mut enabled: i32 = 1;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            ptr::addr_of_mut!(enabled).cast(),
            0,
        );
    }
    enabled != 0
}

pub fn window_id(window: &gpui::Window) -> isize {
    match HasWindowHandle::window_handle(window)
        .expect("Win32 handle")
        .as_raw()
    {
        RawWindowHandle::Win32(h) => h.hwnd.get(),
        _ => unreachable!("Windows only"),
    }
}

/// Use D3D11's opaque HWND swap chain. GPUI reads the setting once in its
/// platform constructor. Do not leak it to apps opened from a history entry.
pub fn opaque_application() -> gpui::Application {
    const KEY: &str = "GPUI_DISABLE_DIRECT_COMPOSITION";
    let previous = std::env::var_os(KEY);
    // SAFETY: This application only targets Windows, where process environment
    // updates are synchronized. The setting is restored before launching the UI.
    unsafe { std::env::set_var(KEY, "1") };
    let app = gpui_platform::application();
    unsafe {
        if let Some(value) = previous {
            std::env::set_var(KEY, value);
        } else {
            std::env::remove_var(KEY);
        }
    }
    app
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

fn pid(hwnd: HWND) -> u32 {
    let mut process = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut process);
    }
    process
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Target {
    pub handle: isize,
    pub process: u32,
    thread: u32,
    focus: isize,
}

impl Target {
    pub fn active() -> Self {
        let hwnd = foreground() as HWND;
        let process = pid(hwnd);
        if hwnd.is_null() || process == 0 || process == std::process::id() {
            return Self::default();
        }
        Self::capture(hwnd, process)
    }

    /// Fill a temporarily missing focus only while the same foreground
    /// window is still here. Never substitute a new foreground application.
    pub fn before_open(mut self) -> Self {
        if self.handle != 0 && self.focus == 0 && self.handle == foreground() && self.valid() {
            self.focus = gui_focus(self.thread).unwrap_or_default();
        }
        self
    }

    #[cfg(test)]
    pub(crate) fn test_receiver(hwnd: HWND) -> Self {
        assert_eq!(pid(hwnd), std::process::id());
        Self::capture(hwnd, std::process::id())
    }

    fn capture(hwnd: HWND, process: u32) -> Self {
        let thread = unsafe { GetWindowThreadProcessId(hwnd, ptr::null_mut()) };
        Self {
            handle: hwnd as isize,
            process,
            thread,
            focus: gui_focus(thread).unwrap_or_default(),
        }
    }
    pub fn valid(self) -> bool {
        self.handle != 0
            && self.thread != 0
            && self.process != 0
            && is_shown(self.handle)
            && pid(self.handle as HWND) == self.process
            && unsafe {
                GetWindowThreadProcessId(self.handle as HWND, ptr::null_mut()) == self.thread
            }
    }
}

fn gui_focus(thread: u32) -> Option<isize> {
    let mut gui = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    (thread != 0 && unsafe { GetGUIThreadInfo(thread, &mut gui) } != 0)
        .then_some(gui.hwndFocus as isize)
}

pub const INPUT_TAG: usize = 0x524c_5041;

pub fn key_down(code: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(code)) < 0 }
}

fn send_keys(keys: &[(u16, bool)]) -> bool {
    let mut inputs = [INPUT::default(); 4];
    for (input, &(key, up)) in inputs.iter_mut().zip(keys) {
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki = KEYBDINPUT {
            wVk: key,
            dwExtraInfo: INPUT_TAG,
            dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
            ..Default::default()
        };
    }
    unsafe {
        SendInput(
            keys.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        ) == keys.len() as u32
    }
}

/// Mark the held Windows key as used, otherwise Windows also opens Start on release.
/// 0xE8 is an unassigned, non-printing virtual key.
pub fn mask_windows_menu() {
    let _ = send_keys(&[(0xe8, false), (0xe8, true)]);
}

const PAINT_RETRY: usize = 0x524c50;

thread_local! {
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    static DRAG_BAND: Cell<Option<(isize, RECT)>> = const { Cell::new(None) };
    static PENDING_PAINT: Cell<isize> = const { Cell::new(0) };
    static BEFORE_ACTIVATION:Cell<Option<Target>>=const {Cell::new(None)};
}

#[derive(Clone, Copy)]
struct Drag {
    hwnd: isize,
    grab: POINT,
    dpi: u32,
}

fn unpack_point(l: isize) -> POINT {
    POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    }
}

fn begin_drag(hwnd: HWND, screen: POINT) {
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return;
        }
        let grab = POINT {
            x: screen.x - rect.left,
            y: screen.y - rect.top,
        };
        if !in_drag_band(hwnd as isize, grab.x, grab.y) {
            return;
        }
        SetCapture(hwnd);
        if GetCapture() == hwnd {
            DRAG.with(|drag| {
                drag.set(Some(Drag {
                    hwnd: hwnd as isize,
                    grab,
                    dpi: GetDpiForWindow(hwnd).max(96),
                }))
            });
        }
    }
}

fn end_drag(hwnd: HWND) {
    DRAG.with(|drag| {
        if drag.get().is_some_and(|state| state.hwnd == hwnd as isize) {
            drag.set(None);
            unsafe {
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
            }
        }
    });
}

fn drag_to(hwnd: HWND, mut pt: POINT, client: bool) {
    let Some(drag) = DRAG.with(Cell::get).filter(|d| d.hwnd == hwnd as isize) else {
        return;
    };
    unsafe {
        if GetCapture() != hwnd {
            end_drag(hwnd);
            return;
        }
        if client && ClientToScreen(hwnd, &mut pt) == 0 {
            return;
        }
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / drag.dpi as f32;
        let x = pt.x - (drag.grab.x as f32 * scale).round() as i32;
        let y = pt.y - (drag.grab.y as f32 * scale).round() as i32;
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        );
    }
}

/// The window procedure and GPUI layout run on the same thread. Keep only
/// measured, noninteractive header space, in device pixels, for hit testing.
pub fn drag_band(hwnd: isize, rect: Option<gpui::Bounds<gpui::Pixels>>, scale: f32) {
    if hwnd == 0 {
        return;
    }
    let pixel = |v: gpui::Pixels| (f32::from(v) * scale).round() as i32;
    let band = rect.map(|b| {
        (
            hwnd,
            RECT {
                left: pixel(b.left()),
                top: pixel(b.top()),
                right: pixel(b.right()),
                bottom: pixel(b.bottom()),
            },
        )
    });
    DRAG_BAND.with(|slot| slot.set(band));
}

fn in_drag_band(hwnd: isize, x: i32, y: i32) -> bool {
    DRAG_BAND.with(Cell::get).is_some_and(|(owner, r)| {
        owner == hwnd && (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
    })
}

// IsWindowVisible includes the visibility of the desktop. A newly shown
// window can already have WS_VISIBLE before Windows reports its first vsync.
pub fn is_shown(hwnd: isize) -> bool {
    hwnd != 0
        && unsafe {
            GetWindowLongW(hwnd as HWND, GWL_STYLE) as u32 & WS_VISIBLE != 0
                && IsIconic(hwnd as HWND) == 0
        }
}

/// One-shot insurance for changes requested while GPUI still considers the
/// HWND hidden. A normal compositor frame cancels it before it fires.
pub fn request_paint(hwnd: isize, delay: u32) {
    if hwnd == 0 {
        return;
    }
    PENDING_PAINT.with(|pending| {
        if pending.get() != hwnd && unsafe { SetTimer(hwnd as HWND, PAINT_RETRY, delay, None) } != 0
        {
            pending.set(hwnd);
        }
    });
}

pub fn paint_started(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    PENDING_PAINT.with(|pending| {
        if pending.get() == hwnd {
            pending.set(0);
            unsafe {
                KillTimer(hwnd as HWND, PAINT_RETRY);
            }
        }
    });
}

pub fn take_previous_target() -> Option<Target> {
    BEFORE_ACTIVATION.with(Cell::take)
}

// A retained panel can be clicked again after the user switched to another
// editor. Windows supplies WM_MOUSEACTIVATE before focus moves into our HWND.
unsafe extern "system" fn popup_event(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    _data: usize,
) -> isize {
    if DRAG
        .with(Cell::get)
        .is_some_and(|drag| drag.hwnd == hwnd as isize)
    {
        match msg {
            WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                if msg == WM_MOUSEMOVE && w & 1 == 0 {
                    end_drag(hwnd);
                } else {
                    drag_to(hwnd, unpack_point(l), msg == WM_MOUSEMOVE);
                }
                return 0;
            }
            WM_LBUTTONUP | WM_NCLBUTTONUP => {
                end_drag(hwnd);
                return 0;
            }
            WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS | WM_NCDESTROY => end_drag(hwnd),
            WM_SHOWWINDOW if w == 0 => end_drag(hwnd),
            _ => {}
        }
    }
    if msg == WM_NCHITTEST {
        let mut pt = unpack_point(l);
        if unsafe { ScreenToClient(hwnd, &mut pt) } != 0 && in_drag_band(hwnd as isize, pt.x, pt.y)
        {
            return HTCAPTION as isize;
        }
        return HTCLIENT as isize;
    } else if msg == WM_NCLBUTTONDOWN && w == HTCAPTION as usize {
        begin_drag(hwnd, unpack_point(l));
        return 0;
    } else if msg == WM_SETCURSOR && l as u16 == HTCAPTION as u16 {
        unsafe {
            SetCursor(LoadCursorW(ptr::null_mut(), IDC_SIZEALL));
        }
        return 1;
    } else if msg == WM_NCLBUTTONDBLCLK && w == HTCAPTION as usize {
        return 0;
    } else if msg == WM_TIMER && w == PAINT_RETRY {
        paint_started(hwnd as isize);
        unsafe {
            if is_shown(hwnd as isize) {
                // Queue a paint on this HWND's own message loop, outside any
                // view borrow. Invalidating alone depends on desktop exposure.
                PostMessageW(hwnd, WM_PAINT, 0, 0);
            }
        }
        return 0;
    } else if msg == WM_MOUSEACTIVATE {
        let target = Target::active();
        BEFORE_ACTIVATION.with(|slot| slot.set(target.valid().then_some(target)));
    } else if msg == WM_NCDESTROY {
        paint_started(hwnd as isize);
        drag_band(hwnd as isize, None, 1.);
        unsafe {
            RemoveWindowSubclass(hwnd, Some(popup_event), id);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

pub fn configure_popup(hwnd: isize, demo: bool) {
    unsafe {
        let hwnd = hwnd as HWND;
        SetWindowSubclass(hwnd, Some(popup_event), 1, 0);
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let extended = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            ((style & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_DISABLED)) | WS_POPUP)
                as isize,
        );
        let kind = if demo {
            WS_EX_APPWINDOW
        } else {
            WS_EX_TOOLWINDOW
        };
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            ((extended
                & !(WS_EX_WINDOWEDGE
                    | WS_EX_APPWINDOW
                    | WS_EX_TOOLWINDOW
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE))
                | kind
                | WS_EX_TOPMOST) as isize,
        );
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

fn placement(
    work: RECT,
    cursor: POINT,
    scale: f32,
    follow: bool,
    panel_height: f32,
) -> (i32, i32, i32, i32) {
    let width = work.right - work.left;
    let height = work.bottom - work.top;
    let w = ((WIDTH * scale).round() as i32).min(width);
    let h = ((panel_height * scale).round() as i32).min(height);
    let mut x = work.left + (width - w) / 2;
    let mut y = work.top + (height - h) / 2;
    if follow {
        x = cursor.x + (4. * scale) as i32;
        y = cursor.y + (4. * scale) as i32;
        if x + w > work.right {
            x = cursor.x - w - (4. * scale) as i32;
        }
        if y + h > work.bottom && cursor.y - h >= work.top {
            y = cursor.y - h - (4. * scale) as i32;
        }
    }
    (
        x.clamp(work.left, work.right - w),
        y.clamp(work.top, work.bottom - h),
        w,
        h,
    )
}

pub fn position_panel(hwnd: isize, follow: bool, panel_height: f32) {
    take_previous_target();
    unsafe {
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            let (mut dpi, mut other) = (96u32, 96u32);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut other);
            let scale = dpi.max(96) as f32 / 96.;
            let (x, y, w, h) = placement(info.rcWork, point, scale, follow, panel_height);
            SetWindowPos(hwnd as HWND, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
            clip_corners(hwnd, w, h, scale);
        }
    }
}

/// GPUI handles the initial presentation. Later activations also have to
/// undo SW_HIDE, since the platform only invokes its initial show once.
pub fn ensure_shown(hwnd: isize) {
    unsafe {
        if !is_shown(hwnd) {
            ShowWindow(hwnd as HWND, SW_SHOW);
        }
        if foreground() != hwnd {
            SetForegroundWindow(hwnd as HWND);
        }
        InvalidateRect(hwnd as HWND, ptr::null(), 0);
        request_paint(hwnd, 20);
    }
}

fn clip_corners(hwnd: isize, w: i32, h: i32, scale: f32) {
    let diameter = (26. * scale).round() as i32;
    unsafe {
        let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, diameter, diameter);
        if !region.is_null() && SetWindowRgn(hwnd as HWND, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}

/// Resize the native swap chain only once per transition. GPUI animates the
/// panel inside it. A short result list should not block clicks below it.
pub fn resize_panel(hwnd: isize, logical: f32) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd as HWND, &mut rect) == 0 || !is_shown(hwnd) {
            return;
        }
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(
            MonitorFromWindow(hwnd as HWND, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) == 0
        {
            return;
        }
        let work = monitor.rcWork;
        let scale = GetDpiForWindow(hwnd as HWND).max(96) as f32 / 96.;
        let h = ((logical * scale).round() as i32).min(work.bottom - work.top);
        let y = rect.top.clamp(work.top, work.bottom - h);
        let w = rect.right - rect.left;
        if h == rect.bottom - rect.top && y == rect.top {
            return;
        }
        SetWindowPos(
            hwnd as HWND,
            ptr::null_mut(),
            rect.left,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        clip_corners(hwnd, w, h, scale);
    }
}

pub fn choose_file(owner: isize, save: bool) -> Result<Option<PathBuf>> {
    let mut path = vec![0u16; 32768];
    let filter = if save {
        wide(tr::export_filter())
    } else {
        wide(tr::import_filter())
    };
    let title = wide(if save {
        tr::export_dialog()
    } else {
        tr::merge_dialog()
    });
    if save {
        let default = wide(&format!(
            "RLPaste-{}.rlpaste",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        ));
        path[..default.len()].copy_from_slice(&default);
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as HWND,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: w!("rlpaste"),
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if ok == 0 {
        ensure!(
            unsafe { CommDlgExtendedError() } == 0,
            tr::picker_unavailable()
        );
        return Ok(None);
    }
    let n = path
        .iter()
        .position(|&c| c == 0)
        .context(tr::path_too_long())?;
    Ok(Some(PathBuf::from(OsString::from_wide(&path[..n]))))
}

/// The caller resolves one explicit history entry before reaching the shell.
/// No command interpreter, shell arguments or raw clipboard strings are used.
pub fn open_external(plan: crate::store::OpenPlan) -> Result<bool> {
    use crate::{model::OpenMode, store::OpenPlan};
    use windows_sys::Win32::UI::Shell::*;
    let (name, mode) = match plan {
        OpenPlan::Pick(_) => anyhow::bail!(tr::choose_first()),
        OpenPlan::Link(url) => (wide(&url), OpenMode::Default),
        OpenPlan::File(path, mode) => {
            let path = path.to_str().context(tr::read_path())?;
            ensure!(
                crate::media::file_for_open(path).is_some(),
                tr::missing_local()
            );
            (wide(path), mode)
        }
    };
    let choose = || -> Result<bool> {
        let info = OPENASINFO {
            pcszFile: name.as_ptr(),
            pcszClass: ptr::null(),
            oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION,
        };
        let result = unsafe { SHOpenWithDialog(ptr::null_mut(), &info) };
        if matches!(result as u32, 0x800704c7 | 0x80004004) {
            return Ok(false);
        }
        ensure!(result >= 0, tr::open_with_failed());
        Ok(true)
    };
    match mode {
        OpenMode::Choose => choose(),
        OpenMode::Reveal => unsafe {
            let item = ILCreateFromPathW(name.as_ptr());
            ensure!(!item.is_null(), tr::locate_failed());
            // A single absolute PIDL and cidl=0 selects it in its parent folder.
            let status = SHOpenFolderAndSelectItems(item, 0, ptr::null(), 0);
            ILFree(item);
            ensure!(status >= 0, tr::reveal_failed());
            Ok(true)
        },
        OpenMode::Default => {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
                lpVerb: w!("open"),
                lpFile: name.as_ptr(),
                nShow: SW_SHOWNORMAL,
                ..Default::default()
            };
            if unsafe { ShellExecuteExW(&mut info) } != 0 {
                return Ok(true);
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(1223) {
                return Ok(false);
            }
            if err.raw_os_error() == Some(1155) && name.get(1) == Some(&(b':' as u16)) {
                return choose();
            }
            anyhow::bail!("{} · {err}", tr::open_failed())
        }
    }
}

pub fn reveal_folder(dir: &Path) -> Result<()> {
    ensure!(dir.is_dir(), tr::no_folder());
    let path = wide(&dir.to_string_lossy());
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            w!("open"),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(result as isize > 32, tr::folder_failed());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn popup_never_crosses_work_area() {
        let work = RECT {
            left: -1920,
            top: -300,
            right: 0,
            bottom: 740,
        };
        for scale in [1., 1.25, 1.5, 2., 2.5] {
            for (x, y) in [(-1, 730), (-1919, -295), (-920, 280)] {
                let (x, y, w, h) = placement(work, POINT { x, y }, scale, true, HEIGHT);
                assert!(
                    x >= work.left && y >= work.top && x + w <= work.right && y + h <= work.bottom
                );
            }
        }
    }
}
