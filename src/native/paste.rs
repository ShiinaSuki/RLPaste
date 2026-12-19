//! Bounded handoff to the exact window and focused control that opened us.
use super::*;
use crate::clipboard::{Publication, PublicationState};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum PasteFailure {
    NoTarget,
    Closed,
    Switched,
    Foreground,
    Focus,
    Keys,
    Replaced,
    ClipboardBusy,
    Rejected,
    ReadOnly,
    UnknownDelivery,
    Cancelled,
}

impl PasteFailure {
    pub fn from_code(code: usize) -> Option<Self> {
        use PasteFailure::*;
        [
            NoTarget,
            Closed,
            Switched,
            Foreground,
            Focus,
            Keys,
            Replaced,
            ClipboardBusy,
            Rejected,
            ReadOnly,
            UnknownDelivery,
            Cancelled,
        ]
        .into_iter()
        .find(|v| *v as usize == code)
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::NoTarget => "未识别到输入窗口。内容已复制，请在输入框按 Ctrl + V。",
            Self::Closed => "原窗口已关闭或最小化。内容已复制。",
            Self::Switched => "当前窗口已切换。为避免粘贴到其他应用，已仅复制。",
            Self::Foreground => "未能切回原窗口。请在原输入框按 Ctrl + V。",
            Self::Focus => "原输入框未恢复焦点。内容已复制，请点击输入框后按 Ctrl + V。",
            Self::Keys => "快捷键仍被按住。请松开按键后按 Ctrl + V。",
            Self::Replaced => "剪贴板已被其他内容替换，已取消粘贴。请重新选择记录。",
            Self::ClipboardBusy => "其他应用正在使用剪贴板，请稍后重试。",
            Self::Rejected => "Windows 未接受粘贴请求。请在目标窗口按 Ctrl + V。",
            Self::ReadOnly => "输入框只读或已禁用。内容已复制。",
            Self::UnknownDelivery => "输入框没有及时响应，请先检查内容是否已粘贴。",
            Self::Cancelled => "已取消粘贴",
        }
    }
}

type Outcome = std::result::Result<(), PasteFailure>;

/// Only the foreground panel can hand off focus. Hiding it can itself cause
/// Windows to restore the preceding top-level window, so check again afterwards.
pub fn hide(hwnd: isize, target: Target, leave_open: bool) -> Outcome {
    let current = foreground();
    let status = if target.handle == 0 {
        Err(PasteFailure::NoTarget)
    } else if !target.valid() {
        Err(PasteFailure::Closed)
    } else if current != hwnd && current != target.handle && current != 0 {
        Err(PasteFailure::Switched)
    } else {
        if current != target.handle {
            unsafe {
                SetForegroundWindow(target.handle as HWND);
            }
        }
        Ok(())
    };
    if !leave_open {
        unsafe {
            ShowWindow(hwnd as HWND, SW_HIDE);
        }
        if status.is_ok() && target.valid() {
            let after = foreground();
            if after == 0 || after == hwnd {
                unsafe {
                    SetForegroundWindow(target.handle as HWND);
                }
            }
        }
    }
    status
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Poll {
    Wait(PasteFailure),
    Ready(isize),
    Stop(PasteFailure),
}

fn evaluate(
    target: Target,
    panel: isize,
    current: isize,
    focus: Option<isize>,
    held: bool,
    clipboard: PublicationState,
) -> Poll {
    use PasteFailure::*;
    if clipboard == PublicationState::Replaced {
        return Poll::Stop(Replaced);
    }
    if current != target.handle {
        if current == panel || current == 0 {
            return Poll::Wait(Foreground);
        }
        return Poll::Stop(Switched);
    }
    if held {
        return Poll::Wait(Keys);
    }
    if clipboard == PublicationState::Busy {
        return Poll::Wait(ClipboardBusy);
    }
    // The foreground HWND often changes before the app restores the child
    // with the caret. An empty or temporarily different child is not ready.
    match focus {
        Some(f) if f != 0 && (target.focus == 0 || target.focus == f) => Poll::Ready(f),
        _ => Poll::Wait(Focus),
    }
}

fn poll(target: Target, panel: isize, publication: Publication, current: isize) -> Poll {
    if !target.valid() {
        return Poll::Stop(PasteFailure::Closed);
    }
    let focus = gui_focus(target.thread).filter(|&child| {
        child == target.handle
            || (child != 0 && unsafe { IsChild(target.handle as HWND, child as HWND) != 0 })
    });
    let held = [
        VK_LWIN, VK_RWIN, VK_MENU, VK_CONTROL, VK_SHIFT, VK_RETURN, VK_V,
    ]
    .into_iter()
    .any(key_down);
    evaluate(target, panel, current, focus, held, publication.state())
}

fn native_edit(focus: HWND) -> bool {
    let mut class = [0u16; 96];
    let len = unsafe { GetClassNameW(focus, class.as_mut_ptr(), class.len() as i32) };
    let name = String::from_utf16_lossy(&class[..len.max(0) as usize]);
    matches!(
        name.to_ascii_lowercase().as_str(),
        "edit"
            | "richedit"
            | "richedit20a"
            | "richedit20w"
            | "richedit50w"
            | "richeditd2d"
            | "richeditd2dpt"
    )
}

/// Do not send Ctrl+V as well if a control was slow to process WM_PASTE.
fn paste_edit(focus: HWND) -> Outcome {
    unsafe {
        if IsWindowEnabled(focus) == 0
            || GetWindowLongW(focus, GWL_STYLE) as u32 & ES_READONLY as u32 != 0
        {
            return Err(PasteFailure::ReadOnly);
        }
        let mut result = 0;
        windows_sys::Win32::Foundation::SetLastError(0);
        if SendMessageTimeoutW(
            focus,
            WM_PASTE,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            180,
            &mut result,
        ) != 0
        {
            Ok(())
        } else if windows_sys::Win32::Foundation::GetLastError()
            == windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED
        {
            Err(PasteFailure::Rejected)
        } else {
            Err(PasteFailure::UnknownDelivery)
        }
    }
}

const PASTE_KEYS: [(u16, bool); 4] = [
    (VK_CONTROL, false),
    (VK_V, false),
    (VK_V, true),
    (VK_CONTROL, true),
];

/// Run on the GPUI window thread. A thread pool worker may have no
/// connection to this window's input queue or even the same desktop.
pub async fn send_paste(
    target: Target,
    panel: isize,
    publication: Publication,
    cancelled: &AtomicBool,
    timer: &gpui::BackgroundExecutor,
) -> Outcome {
    let current = || {
        #[cfg(all(test, private_window_test))]
        if target.process == std::process::id() {
            // The private test station has a thread-local active window only.
            let mut gui = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            unsafe {
                GetGUIThreadInfo(target.thread, &mut gui);
            }
            return gui.hwndActive as isize;
        }
        foreground()
    };
    send_when_ready(target, panel, publication, cancelled, current, || {
        timer.timer(Duration::from_millis(8))
    })
    .await
}

async fn send_when_ready<F: Future<Output = ()>>(
    target: Target,
    panel: isize,
    publication: Publication,
    cancelled: &AtomicBool,
    mut current: impl FnMut() -> isize,
    wait: impl FnMut() -> F,
) -> Outcome {
    wait_for_handoff(
        cancelled,
        || poll(target, panel, publication, current()),
        |focus| publication.text && native_edit(focus as HWND),
        |focus, edit| {
            if edit {
                return paste_edit(focus as HWND);
            }
            // Test builds do not inject any system-wide keyboard events.
            if !cfg!(test) && send_keys(&PASTE_KEYS) {
                Ok(())
            } else {
                Err(PasteFailure::Rejected)
            }
        },
        wait,
    )
    .await
}

#[cfg(test)]
fn immediately(f: impl Future<Output = Outcome>) -> Outcome {
    let mut task = std::pin::pin!(f);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match task.as_mut().poll(&mut context) {
        std::task::Poll::Ready(result) => result,
        std::task::Poll::Pending => panic!("fixture timer must be immediate"),
    }
}

#[cfg(test)]
pub(crate) fn send_with_foreground(
    target: Target,
    panel: isize,
    publication: Publication,
    cancelled: &AtomicBool,
    current: impl FnMut() -> isize,
) -> Outcome {
    immediately(send_when_ready(
        target,
        panel,
        publication,
        cancelled,
        current,
        || std::future::ready(()),
    ))
}

/// Require a stable control over two samples. Re-check the target after
/// classifying it and perform the chosen delivery operation at most once.
async fn wait_for_handoff<F: Future<Output = ()>>(
    cancelled: &AtomicBool,
    mut sample: impl FnMut() -> Poll,
    mut classify: impl FnMut(isize) -> bool,
    deliver: impl FnOnce(isize, bool) -> Outcome,
    mut wait: impl FnMut() -> F,
) -> Outcome {
    let started = Instant::now();
    let mut stable = None;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(PasteFailure::Cancelled);
        }
        let mut state = sample();
        if let Poll::Ready(focus) = state
            && stable == Some(focus)
        {
            let edit = classify(focus);
            state = sample();
            if cancelled.load(Ordering::Acquire) {
                return Err(PasteFailure::Cancelled);
            }
            if state == Poll::Ready(focus) {
                return deliver(focus, edit);
            }
        }
        match state {
            Poll::Stop(reason) => return Err(reason),
            Poll::Wait(reason) => {
                stable = None;
                let limit = if reason == PasteFailure::Keys {
                    1800
                } else {
                    950
                };
                if started.elapsed() >= Duration::from_millis(limit) {
                    return Err(reason);
                }
            }
            Poll::Ready(focus) => stable = Some(focus),
        }
        if started.elapsed() >= Duration::from_millis(1850) {
            return Err(PasteFailure::Focus);
        }
        wait().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PasteFailure::*;
    use PublicationState::{Busy, Current};
    fn handoff(
        cancelled: &AtomicBool,
        sample: impl FnMut() -> Poll,
        classify: impl FnMut(isize) -> bool,
        deliver: impl FnOnce(isize, bool) -> Outcome,
    ) -> Outcome {
        immediately(wait_for_handoff(
            cancelled,
            sample,
            classify,
            deliver,
            || std::future::ready(()),
        ))
    }
    fn target() -> Target {
        Target {
            handle: 90,
            focus: 91,
            thread: 11,
            process: 10,
        }
    }

    #[test]
    fn win_v_waits_for_modifiers_and_focus_then_sends_exactly_one_chord() {
        let t = target();
        let steps = [
            evaluate(t, 70, 70, None, true, Current),
            evaluate(t, 70, 0, None, true, Current),
            evaluate(t, 70, 90, Some(91), true, Current),
            evaluate(t, 70, 90, Some(90), false, Current),
            evaluate(t, 70, 90, None, false, Current),
            evaluate(t, 70, 90, Some(91), false, Busy),
            evaluate(t, 70, 90, Some(91), false, Current),
            evaluate(t, 70, 90, Some(91), false, Current),
            evaluate(t, 70, 90, Some(91), false, Current),
        ];
        assert_eq!(
            &steps[..6],
            &[
                Poll::Wait(Foreground),
                Poll::Wait(Foreground),
                Poll::Wait(Keys),
                Poll::Wait(Focus),
                Poll::Wait(Focus),
                Poll::Wait(ClipboardBusy)
            ]
        );
        let mut samples = steps.into_iter();
        let mut keys = vec![];
        let result = handoff(
            &AtomicBool::new(false),
            || samples.next().unwrap(),
            |_| false,
            |focus, edit| {
                assert_eq!(focus, t.focus);
                assert!(!edit);
                keys.extend(PASTE_KEYS);
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(samples.len(), 0);
        assert_eq!(
            keys,
            [
                (VK_CONTROL, false),
                (VK_V, false),
                (VK_V, true),
                (VK_CONTROL, true)
            ]
        );
    }

    #[test]
    fn late_switch_replacement_or_cancel_never_pastes() {
        for (last, reason) in [
            (
                evaluate(target(), 70, 86, Some(91), false, Current),
                Switched,
            ),
            (
                evaluate(
                    target(),
                    70,
                    90,
                    Some(91),
                    false,
                    PublicationState::Replaced,
                ),
                PasteFailure::Replaced,
            ),
            (Poll::Stop(Closed), Closed),
        ] {
            let mut seq = [Poll::Ready(91), Poll::Ready(91), last].into_iter();
            let result = handoff(
                &AtomicBool::new(false),
                || seq.next().unwrap(),
                |_| false,
                |_, _| panic!("wrong destination"),
            );
            assert_eq!(result, Err(reason));
        }
        let cancel = AtomicBool::new(false);
        let result = handoff(
            &cancel,
            || Poll::Ready(91),
            |_| {
                cancel.store(true, Ordering::Release);
                true
            },
            |_, _| panic!("cancelled"),
        );
        assert_eq!(result, Err(Cancelled));
    }

    #[test]
    fn focus_must_match_original_and_errors_are_distinct() {
        assert_eq!(
            evaluate(target(), 70, 90, Some(92), false, Current),
            Poll::Wait(Focus)
        );
        assert_eq!(
            evaluate(target(), 70, 90, Some(0), false, Current),
            Poll::Wait(Focus)
        );
        let mut labels = std::collections::HashSet::new();
        for i in 0..=Cancelled as usize {
            let reason = PasteFailure::from_code(i).unwrap();
            assert_eq!(reason as usize, i);
            assert!(labels.insert(reason.message()));
            assert!(reason.message().encode_utf16().count() < 256);
        }
        assert!(PasteFailure::from_code(usize::MAX).is_none());
    }
}
