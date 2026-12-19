//! A small Win32 message loop for the tray, keyboard shortcut and clipboard
//! notifications. The low level hook only looks at V and modifier state.
use crate::i18n as tr;
use crate::{
    clipboard::wide,
    native::{self, Target},
    service::Event,
};
use anyhow::{Context, Result, ensure};
use async_channel::Sender;
use crossbeam_channel::Sender as SyncSender;
use std::{
    cell::{Cell, OnceCell},
    ptr, thread,
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT,
            WPARAM,
        },
        System::{
            DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
            LibraryLoader::GetModuleHandleW,
            Threading::CreateMutexW,
        },
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    w,
};

const CLASS: *const u16 = w!("RLPaste.Listener.1");
const TRAY: u32 = WM_APP + 1;
const OPEN: u32 = WM_APP + 2;
const CHANGE: u32 = WM_APP + 3;
const SHORTCUT: u32 = WM_APP + 4;
const NOTIFY: u32 = WM_APP + 5;
const QUERY_PANEL: u32 = WM_APP + 6;
const PANEL_PROTOCOL: isize = 0x524c04;
const HOTKEY_ID: i32 = 41;

pub struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub fn single_instance(hidden: bool) -> Result<Option<Instance>> {
    loop {
        let guard = unsafe {
            let mutex = CreateMutexW(ptr::null(), 0, w!("Local\\RLPaste.Desktop.1"));
            ensure!(!mutex.is_null(), tr::instance_lock());
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let guard = Instance(mutex);
            if !exists {
                return Ok(Some(guard));
            }
            guard
        };
        if hidden {
            return Ok(None);
        }
        // Don't keep the other process's mutex alive while it is exiting.
        drop(guard);
        for _ in 0..50 {
            let hwnd = unsafe { FindWindowW(CLASS, ptr::null()) };
            if hwnd.is_null() {
                thread::sleep(Duration::from_millis(30));
                continue;
            }
            let mut response = 0;
            let compatible = unsafe {
                SendMessageTimeoutW(
                    hwnd,
                    QUERY_PANEL,
                    0,
                    0,
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    400,
                    &mut response,
                ) != 0
                    && response == PANEL_PROTOCOL as usize
            };
            if compatible {
                unsafe {
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    AllowSetForegroundWindow(pid);
                    PostMessageW(hwnd, OPEN, 0, 0);
                }
                return Ok(None);
            }
            break;
        }
        // Never silently forward a launch of the fix to a frozen older version.
        // Keep that process and any unsaved draft intact until the user exits it.
        let message = wide(tr::older_instance());
        if unsafe {
            MessageBoxW(
                ptr::null_mut(),
                message.as_ptr(),
                wide(tr::upgrade()).as_ptr(),
                MB_RETRYCANCEL | MB_ICONINFORMATION | MB_SETFOREGROUND,
            )
        } != IDRETRY
        {
            return Ok(None);
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Status {
    pub win_v: bool,
    pub fallback: bool,
    pub tray: bool,
    pub listening: bool,
}

struct State {
    events: Sender<Event>,
    captures: SyncSender<()>,
    hwnd: HWND,
    taskbar: u32,
    icon: HICON,
    paused: Cell<bool>,
    hook: Cell<HHOOK>,
    held: Cell<bool>,
    shortcut_target: Cell<Option<Target>>,
    status: Cell<Status>,
}

thread_local! { static STATE: OnceCell<State> = const { OnceCell::new() }; }

impl State {
    fn emit(&self, event: Event) {
        let _ = self.events.try_send(event);
    }
    fn open(&self, toggle: bool, settings: bool) {
        self.emit(Event::Open {
            target: Target::active(),
            toggle,
            settings,
        });
    }

    fn update_hook(&self, enabled: bool) {
        unsafe {
            if enabled && self.hook.get().is_null() {
                self.hook.set(SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(keyboard_proc),
                    GetModuleHandleW(ptr::null()),
                    0,
                ));
            } else if !enabled && !self.hook.get().is_null() {
                UnhookWindowsHookEx(self.hook.replace(ptr::null_mut()));
                self.held.set(false);
            }
        }
        let mut status = self.status.get();
        status.win_v = !self.hook.get().is_null();
        self.status.set(status);
    }

    fn tray(&self, message: NOTIFY_ICON_MESSAGE) {
        let mut status = self.status.get();
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        let status_text = if self.paused.get() {
            tr::paused()
        } else if status.listening {
            tr::recording()
        } else {
            tr::listener_down()
        };
        let shortcut = if status.win_v {
            "Win + V"
        } else if status.fallback {
            "Ctrl + Alt + V"
        } else {
            tr::click_open()
        };
        let tip = wide(&format!("RLPaste · {status_text} · {shortcut}"));
        data.szTip[..tip.len()].copy_from_slice(&tip);
        let ok = unsafe { Shell_NotifyIconW(message, &data) != 0 };
        if message == NIM_ADD {
            status.tray = ok;
            self.status.set(status);
        }
        if message == NIM_MODIFY && !ok {
            self.tray(NIM_ADD);
        }
    }

    fn notify_copy(&self, reason: native::PasteFailure) {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO | NIIF_NOSOUND,
            ..Default::default()
        };
        let title = wide("RLPaste");
        let info = wide(reason.message());
        data.szInfoTitle[..title.len()].copy_from_slice(&title);
        data.szInfo[..info.len()].copy_from_slice(&info);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    fn menu(&self) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let hotkey = if self.status.get().win_v {
                "Win+V"
            } else if self.status.get().fallback {
                "Ctrl+Alt+V"
            } else {
                ""
            };
            AppendMenuW(
                menu,
                MF_STRING,
                1,
                wide(&format!("{}\t{hotkey}", tr::open_history())).as_ptr(),
            );
            AppendMenuW(
                menu,
                MF_STRING,
                2,
                wide(if self.paused.get() {
                    tr::resume()
                } else {
                    tr::pause()
                })
                .as_ptr(),
            );
            AppendMenuW(menu, MF_STRING, 3, wide(tr::settings()).as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            AppendMenuW(menu, MF_STRING, 4, wide(tr::quit_tray()).as_ptr());
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            SetForegroundWindow(self.hwnd);
            let action = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
                p.x,
                p.y,
                0,
                self.hwnd,
                ptr::null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            match action {
                1 => self.open(false, false),
                2 => self.emit(Event::TogglePause),
                3 => self.open(false, true),
                4 => self.emit(Event::Quit),
                _ => {}
            }
        }
    }
}

pub struct Listener {
    pub hwnd: isize,
    thread: Option<thread::JoinHandle<()>>,
}
impl Listener {
    pub fn start(
        events: Sender<Event>,
        captures: SyncSender<()>,
        enabled: bool,
        paused: bool,
    ) -> Result<Self> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let handle = thread::Builder::new()
            .name("RLPaste shell".into())
            .spawn(move || {
                if let Err(error) = message_loop(events, captures, enabled, paused, &tx) {
                    let _ = tx.try_send(Err(error));
                }
            })?;
        let hwnd = rx.recv().context(tr::shortcut_service())??;
        Ok(Self {
            hwnd,
            thread: Some(handle),
        })
    }

    pub fn configure(&self, win_v: bool, paused: bool) {
        unsafe {
            PostMessageW(self.hwnd as HWND, CHANGE, win_v as usize, paused as isize);
        }
    }
    pub fn copy_notification(&self, reason: native::PasteFailure) {
        unsafe {
            PostMessageW(self.hwnd as HWND, NOTIFY, reason as usize, 0);
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn message_loop(
    events: Sender<Event>,
    captures: SyncSender<()>,
    enabled: bool,
    paused: bool,
    ready: &std::sync::mpsc::SyncSender<Result<isize>>,
) -> Result<()> {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        ensure!(RegisterClassW(&class) != 0, tr::register_window());
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            wide(tr::service_window()).as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        ensure!(!hwnd.is_null(), tr::message_window());
        let status = Status {
            fallback: RegisterHotKey(
                hwnd,
                HOTKEY_ID,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                u32::from(VK_V),
            ) != 0,
            listening: AddClipboardFormatListener(hwnd) != 0,
            ..Default::default()
        };
        let mut icon = LoadIconW(instance, 101usize as *const u16);
        if icon.is_null() {
            icon = LoadIconW(ptr::null_mut(), IDI_APPLICATION);
        }
        STATE.with(|cell| {
            let state = cell.get_or_init(|| State {
                events,
                captures,
                hwnd,
                taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
                icon,
                paused: Cell::new(paused),
                hook: Cell::new(ptr::null_mut()),
                held: Cell::new(false),
                shortcut_target: Cell::new(None),
                status: Cell::new(status),
            });
            state.update_hook(enabled);
            state.tray(NIM_ADD);
            state.emit(Event::Shell(state.status.get()));
        });
        ready.send(Ok(hwnd as isize))?;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnregisterClassW(CLASS, instance);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VKey {
    Forward,
    Suppress,
    Toggle,
}

fn shortcut_candidate(key: &KBDLLHOOKSTRUCT) -> bool {
    key.vkCode == u32::from(VK_V) && key.dwExtraInfo != native::INPUT_TAG
}

fn handle_v(held: &Cell<bool>, release: bool, down: impl Fn(u16) -> bool) -> VKey {
    if release {
        return if held.replace(false) {
            VKey::Suppress
        } else {
            VKey::Forward
        };
    }
    if held.get() {
        return VKey::Suppress;
    }
    if (down(VK_LWIN) || down(VK_RWIN)) && ![VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().any(down) {
        held.set(true);
        VKey::Toggle
    } else {
        VKey::Forward
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && l != 0 && unsafe { shortcut_candidate(&*(l as *const KBDLLHOOKSTRUCT)) } {
        let consumed = STATE.with(|slot| {
            let Some(s) = slot.get() else {
                return false;
            };
            match handle_v(
                &s.held,
                matches!(w as u32, WM_KEYUP | WM_SYSKEYUP),
                native::key_down,
            ) {
                VKey::Forward => false,
                VKey::Suppress => true,
                VKey::Toggle => {
                    // Snapshot the foreground and child control before a posted
                    // message or the Windows-key menu can change either of them.
                    s.shortcut_target.set(Some(Target::active()));
                    native::mask_windows_menu();
                    unsafe {
                        PostMessageW(s.hwnd, SHORTCUT, 0, 0);
                    }
                    true
                }
            }
        });
        if consumed {
            return 1;
        }
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, w, l) }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == QUERY_PANEL {
        return PANEL_PROTOCOL;
    }
    let handled = STATE.with(|cell| {
        let Some(s) = cell.get() else {
            return false;
        };
        match msg {
            WM_CLIPBOARDUPDATE => {
                if !s.paused.get() {
                    let _ = s.captures.try_send(());
                }
            }
            WM_HOTKEY if w == HOTKEY_ID as usize => s.open(true, false),
            OPEN => s.open(false, false),
            SHORTCUT => {
                if let Some(target) = s.shortcut_target.take() {
                    s.emit(Event::Open {
                        target: target.before_open(),
                        toggle: true,
                        settings: false,
                    });
                }
            }
            TRAY => match l as u32 {
                WM_LBUTTONUP => s.open(false, false),
                WM_RBUTTONUP => s.menu(),
                _ => {}
            },
            CHANGE => {
                s.paused.set(l != 0);
                s.update_hook(w != 0);
                s.tray(NIM_MODIFY);
                s.emit(Event::Shell(s.status.get()));
            }
            NOTIFY => {
                if let Some(reason) = native::PasteFailure::from_code(w) {
                    s.notify_copy(reason);
                }
            }
            WM_CLOSE => unsafe {
                DestroyWindow(hwnd);
            },
            WM_DESTROY => unsafe {
                s.update_hook(false);
                s.tray(NIM_DELETE);
                RemoveClipboardFormatListener(hwnd);
                UnregisterHotKey(hwnd, HOTKEY_ID);
                PostQuitMessage(0);
            },
            m if m != 0 && m == s.taskbar => {
                s.tray(NIM_ADD);
                s.emit(Event::Shell(s.status.get()));
            }
            _ => return false,
        }
        true
    });
    if handled {
        0
    } else {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paste_chord_does_not_reenter_win_v_hook() {
        let mut key = KBDLLHOOKSTRUCT {
            vkCode: u32::from(VK_V),
            ..Default::default()
        };
        assert!(shortcut_candidate(&key));
        key.dwExtraInfo = native::INPUT_TAG;
        assert!(!shortcut_candidate(&key));
        key.dwExtraInfo = 0;
        key.vkCode = u32::from(VK_CONTROL);
        assert!(!shortcut_candidate(&key));
    }

    #[test]
    fn only_lone_win_v_is_consumed_and_repeat_is_suppressed() {
        let held = Cell::new(false);
        for win in [VK_LWIN, VK_RWIN] {
            assert_eq!(handle_v(&held, false, |key| key == win), VKey::Toggle);
            assert_eq!(handle_v(&held, false, |key| key == win), VKey::Suppress);
            assert_eq!(handle_v(&held, true, |_| false), VKey::Suppress);
            assert_eq!(handle_v(&held, true, |_| false), VKey::Forward);
            for other in [VK_CONTROL, VK_MENU, VK_SHIFT] {
                assert_eq!(
                    handle_v(&held, false, |key| key == win || key == other),
                    VKey::Forward
                );
            }
        }
        assert_eq!(
            handle_v(&held, false, |key| key == VK_CONTROL),
            VKey::Forward
        );
        assert_eq!(handle_v(&held, false, |_| false), VKey::Forward);
    }
}
