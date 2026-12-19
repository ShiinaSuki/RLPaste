//! Read and write the Windows clipboard as one multi-format transaction.
//! The hook thread never opens the clipboard or waits for delayed rendering.
use crate::i18n as tr;
use crate::model::*;
use anyhow::{Context, Result, bail, ensure};
use std::{path::Path, ptr, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GlobalFree, HGLOBAL, HWND},
    System::{
        DataExchange::*,
        Memory::*,
        Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT},
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    },
    UI::{
        Shell::DragQueryFileW,
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn register(s: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(wide(s).as_ptr()) }
}

pub fn sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Proof of a specific RLPaste publication. Windows and format consumers
/// may synthesize additional formats without replacing the original owner.
#[derive(Clone, Copy, Debug, Default)]
pub struct Publication {
    sequence: u32,
    owner: isize,
    format: u32,
    serial: u64,
    pub text: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicationState {
    Current,
    Busy,
    Replaced,
}

impl Publication {
    pub fn state(self) -> PublicationState {
        use PublicationState::*;
        if self.owner == 0 || unsafe { GetClipboardOwner() } as isize != self.owner {
            return Replaced;
        }
        // OpenClipboard(NULL) can also lock the clipboard without reporting
        // an open window. Check it non-blockingly, then release before delivery.
        if !unsafe { GetOpenClipboardWindow() }.is_null()
            || unsafe { OpenClipboard(self.owner as HWND) } == 0
        {
            return Busy;
        }
        let _guard = Open;
        if unsafe { GetClipboardOwner() } as isize != self.owner {
            return Replaced;
        }
        if sequence_number() == self.sequence {
            return Current;
        }
        // Accept format synthesis only when the original per-write marker and
        // owner are both still intact.
        if read_bytes(self.format, 64)
            .is_ok_and(|bytes| bytes.get(..8) == Some(&self.serial.to_le_bytes()))
        {
            Current
        } else {
            Replaced
        }
    }
}

pub struct Formats {
    html: u32,
    rtf: u32,
    png: u32,
    png_mime: u32,
    url: u32,
    effect: u32,
    own: u32,
    excluded: u32,
    history: u32,
    cloud: u32,
    private: u32,
}

impl Formats {
    pub fn new() -> Result<Self> {
        let formats = Self {
            html: register("HTML Format"),
            rtf: register("Rich Text Format"),
            png: register("PNG"),
            png_mime: register("image/png"),
            url: register("UniformResourceLocatorW"),
            effect: register("Preferred DropEffect"),
            own: register("RLPaste.Ignore.v1"),
            excluded: register("ExcludeClipboardContentFromMonitorProcessing"),
            history: register("CanIncludeInClipboardHistory"),
            private: register("Clipboard Viewer Ignore"),
            cloud: register("CanUploadToCloudClipboard"),
        };
        ensure!(
            [
                formats.html,
                formats.rtf,
                formats.png,
                formats.png_mime,
                formats.url,
                formats.effect,
                formats.own,
                formats.excluded,
                formats.history,
                formats.private,
                formats.cloud
            ]
            .iter()
            .all(|id| *id != 0),
            tr::register_formats()
        );
        Ok(formats)
    }

    fn ignore(&self) -> bool {
        if has(self.own) || has(self.excluded) || has(self.private) {
            return true;
        }
        if has(self.history) {
            let Ok(flag) = read_bytes(self.history, 256) else {
                return true;
            };
            return flag.get(..4) != Some(&1u32.to_le_bytes());
        }
        false
    }

    pub fn capture(
        &self,
        settings: &Settings,
        sequence: u32,
    ) -> Result<Option<(RawClip, String, u32)>> {
        if settings.paused {
            return Ok(None);
        }
        let _guard = Open::try_open(ptr::null_mut())?;
        let current = unsafe { GetClipboardSequenceNumber() };
        if current == sequence || self.ignore() {
            return Ok(None);
        }
        let owner = unsafe { GetClipboardOwner() };
        let source = app_name(if owner.is_null() {
            unsafe { GetForegroundWindow() }
        } else {
            owner
        });
        if settings.excluded(&source) {
            return Ok(None);
        }
        let raw = self.read_open()?;
        let current = unsafe { GetClipboardSequenceNumber() };
        Ok((!raw.is_empty()).then_some((raw, source, current)))
    }

    fn read_open(&self) -> Result<RawClip> {
        let mut raw = RawClip::default();
        if has(CF_HDROP as u32) {
            raw.paths = read_paths()?;
            // A shell preview bitmap is not the material the user copied.
            if !raw.paths.is_empty() {
                return Ok(raw);
            }
        }
        let mut remaining = MAX_FORMAT_BYTES;
        let mut take = |format, limit: usize| -> Result<Vec<u8>> {
            let data = read_bytes(format, remaining.min(limit))?;
            remaining -= data.len();
            Ok(data)
        };
        if has(CF_UNICODETEXT as u32) {
            raw.text = from_wide(&take(CF_UNICODETEXT as u32, MAX_TEXT_BYTES * 2)?);
        }
        if raw.text.is_empty() && has(self.url) {
            raw.text = from_wide(&take(self.url, MAX_TEXT_BYTES * 2)?);
        }
        ensure!(raw.text.len() <= MAX_TEXT_BYTES, tr::large_text());
        raw.html = take(self.html, 32 * MIB)?;
        raw.rtf = take(self.rtf, 32 * MIB)?;
        // GlobalAlloc may pad the tail. Preserve interior NULs and binary RTF.
        trim_nuls(&mut raw.html);
        trim_nuls(&mut raw.rtf);
        raw.png = take(
            if has(self.png) {
                self.png
            } else {
                self.png_mime
            },
            MAX_FORMAT_BYTES,
        )?;
        let format = if has(CF_DIBV5 as u32) {
            CF_DIBV5
        } else {
            CF_DIB
        };
        let dib = take(format as u32, MAX_FORMAT_BYTES);
        if raw.png.is_empty() {
            raw.dib = dib?;
        } else {
            raw.dib = dib.unwrap_or_default();
        }
        raw.dib_v5 = !raw.dib.is_empty() && format == CF_DIBV5;
        Ok(raw)
    }

    /// All allocations are prepared before EmptyClipboard. Ownership transfers
    /// only for successfully published handles. Unpublished handles are freed.
    pub fn write_if_current(
        &self,
        owner: isize,
        raw: &RawClip,
        plain: bool,
        expected: u32,
        valid: impl FnOnce() -> bool,
    ) -> Result<Publication> {
        let mut blocks = Vec::new();
        let mut add = |format: u32, bytes: &[u8], terminated: bool| -> Result<()> {
            if !bytes.is_empty() {
                blocks.push((format, Block::new(bytes, terminated)?));
            }
            Ok(())
        };
        if !raw.paths.is_empty() {
            add(CF_HDROP as u32, &encode_paths(&raw.paths)?, false)?;
            // History must never repeat a cut operation.
            add(self.effect, &1u32.to_le_bytes(), false)?;
        }
        add(self.html, &raw.html, true)?;
        add(self.rtf, &raw.rtf, true)?;
        add(self.png, &raw.png, false)?;
        add(
            if raw.dib_v5 { CF_DIBV5 } else { CF_DIB } as u32,
            &raw.dib,
            false,
        )?;
        if !raw.text.is_empty() {
            let bytes = to_wide(&raw.text);
            add(CF_UNICODETEXT as u32, &bytes, false)?;
            if !plain && is_link(&raw.text) {
                add(self.url, &bytes, false)?;
            }
        }
        ensure!(!blocks.is_empty() && owner != 0, tr::nothing_to_copy());
        use std::sync::atomic::{AtomicU64, Ordering};
        static SERIAL: AtomicU64 = AtomicU64::new(1);
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let marker = Block::new(&serial.to_le_bytes(), false)?;
        let local_only = Block::new(&0u32.to_le_bytes(), false)?;
        let guard = Open::try_open(owner as HWND)?;
        // No other process can write between this check and EmptyClipboard.
        // Decoding, allocation and waiting for a clipboard lock may all take time.
        ensure!(valid(), tr::cancelled());
        ensure!(sequence_number() == expected, tr::new_copy());
        ensure!(unsafe { EmptyClipboard() } != 0, tr::busy());
        marker.publish(self.own)?;
        local_only.publish(self.cloud)?;
        for (format, block) in blocks {
            block.publish(format)?;
        }
        drop(guard);
        // Windows can synthesize companion formats during CloseClipboard and
        // increment the sequence again. Read it afterwards, then confirm the
        // clipboard still belongs to this writer before queuing Ctrl+V.
        let sequence = sequence_number();
        ensure!(
            unsafe { GetClipboardOwner() } == owner as HWND && has(self.own),
            tr::changed()
        );
        Ok(Publication {
            sequence,
            owner,
            format: self.own,
            serial,
            text: !raw.text.is_empty(),
        })
    }
}

#[cfg(all(test, private_window_test))]
pub(crate) fn prepare_private_fixture() -> Result<()> {
    use windows_sys::Win32::{
        System::StationsAndDesktops::*, UI::WindowsAndMessaging::WSF_VISIBLE,
    };
    unsafe {
        let mut flags = USEROBJECTFLAGS::default();
        let mut len = 0;
        ensure!(
            GetUserObjectInformationW(
                GetProcessWindowStation(),
                UOI_FLAGS,
                ptr::addr_of_mut!(flags).cast(),
                size_of::<USEROBJECTFLAGS>() as u32,
                &mut len
            ) != 0
                && flags.dwFlags & WSF_VISIBLE as u32 == 0
        );
        if CountClipboardFormats() == 0 {
            return Ok(());
        }
        // A crashed integration test can leave our own fixture on the
        // noninteractive logon station. Never remove any other contents.
        let fmt = Formats::new()?;
        let _open = Open::try_open(ptr::null_mut())?;
        ensure!(
            GetClipboardOwner().is_null() && has(fmt.own),
            "独立窗口站中已有其他剪贴板内容，测试已停止"
        );
        let text = read_bytes(CF_UNICODETEXT as u32, 512)?;
        ensure!(
            from_wide(&text) == "周五下午三点，在一楼咖啡厅碰面。",
            "独立剪贴板包含非测试内容"
        );
        ensure!(EmptyClipboard() != 0);
    }
    Ok(())
}

pub fn app_name(hwnd: HWND) -> String {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return "Windows".into();
        }
        let mut buffer = vec![0u16; 32768];
        let mut n = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut n);
        CloseHandle(process);
        if ok == 0 {
            return "Windows".into();
        }
        let path = String::from_utf16_lossy(&buffer[..n as usize]);
        Path::new(&path)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

pub fn pretty_source(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "chrome" => "Chrome",
        "msedge" => "Edge",
        "explorer" => tr::explorer(),
        "winword" => "Word",
        "excel" => "Excel",
        "powerpnt" => "PowerPoint",
        "notepad" => tr::notepad(),
        "code" => "VS Code",
        "firefox" => "Firefox",
        "snippingtool" | "screenclippinghost" => tr::snipping(),
        "wechat" | "weixin" => tr::wechat(),
        "windowsterminal" => tr::terminal(),
        "mspaint" => tr::paint(),
        "wps" => "WPS",
        _ => name,
    }
    .to_owned()
}

struct Open;
impl Open {
    fn try_open(hwnd: HWND) -> Result<Self> {
        for delay in [0, 2, 4, 8, 12, 20, 36, 60, 90] {
            if delay != 0 {
                thread::sleep(Duration::from_millis(delay));
            }
            if unsafe { OpenClipboard(hwnd) } != 0 {
                return Ok(Self);
            }
        }
        bail!(tr::open_clipboard());
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

fn has(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) != 0 }
}

fn read_bytes(format: u32, limit: usize) -> Result<Vec<u8>> {
    if !has(format) {
        return Ok(vec![]);
    }
    unsafe {
        let h = GetClipboardData(format);
        if h.is_null() {
            return Ok(vec![]);
        }
        let size = GlobalSize(h);
        ensure!(size <= limit, tr::too_large());
        if size == 0 {
            return Ok(vec![]);
        }
        let p = GlobalLock(h);
        ensure!(!p.is_null(), tr::read_clipboard());
        // The handle stays open and locked throughout the copy. Never retain
        // a pointer after GlobalUnlock, even for delayed-rendered formats.
        let result = std::slice::from_raw_parts(p.cast::<u8>(), size).to_vec();
        GlobalUnlock(h);
        Ok(result)
    }
}

fn read_paths() -> Result<Vec<String>> {
    unsafe {
        let h = GetClipboardData(CF_HDROP as u32);
        ensure!(!h.is_null(), tr::read_list());
        let count = DragQueryFileW(h, u32::MAX, ptr::null_mut(), 0);
        ensure!(
            count as usize <= MAX_FILES,
            if tr::english() {
                format!("A clip can contain up to {MAX_FILES} files.")
            } else {
                format!("单次最多记录 {MAX_FILES} 个文件")
            }
        );
        let mut paths = Vec::with_capacity(count as usize);
        for i in 0..count {
            let n = DragQueryFileW(h, i, ptr::null_mut(), 0);
            ensure!((1..=32767).contains(&n), tr::invalid_path());
            let mut path = vec![0; n as usize + 1];
            ensure!(
                DragQueryFileW(h, i, path.as_mut_ptr(), n + 1) == n,
                tr::incomplete_list()
            );
            paths.push(String::from_utf16(&path[..n as usize]).context(tr::invalid_encoding())?);
        }
        Ok(paths)
    }
}

fn to_wide(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(Some(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn from_wide(bytes: &[u8]) -> String {
    let data = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&x| u16::from_le_bytes(x))
        .take_while(|&x| x != 0);
    char::decode_utf16(data)
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn trim_nuls(bytes: &mut Vec<u8>) {
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
}

fn encode_paths(paths: &[String]) -> Result<Vec<u8>> {
    // DROPFILES: DWORD pFiles, POINT pt, BOOL fNC, BOOL fWide.
    let mut result = vec![0; 20];
    result[0] = 20;
    result[16] = 1;
    for path in paths {
        ensure!(!path.is_empty() && !path.contains('\0'), tr::bad_path());
        result.extend(to_wide(path));
    }
    result.extend([0, 0]);
    Ok(result)
}

struct Block(HGLOBAL);
impl Block {
    fn new(bytes: &[u8], terminated: bool) -> Result<Self> {
        unsafe {
            let block = Self(GlobalAlloc(
                GMEM_MOVEABLE | GMEM_ZEROINIT,
                bytes.len() + terminated as usize,
            ));
            ensure!(!block.0.is_null(), tr::out_of_memory());
            let p = GlobalLock(block.0);
            ensure!(!p.is_null(), tr::allocate());
            ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
            GlobalUnlock(block.0);
            Ok(block)
        }
    }
    fn publish(mut self, format: u32) -> Result<()> {
        ensure!(
            !unsafe { SetClipboardData(format, self.0) }.is_null(),
            tr::write_format()
        );
        self.0 = ptr::null_mut();
        Ok(())
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_and_dropfiles() {
        let s = "π：中文 🏔️\r\n下一行";
        let mut buf = to_wide(s);
        buf.extend([9, 0, 4]);
        assert_eq!(from_wide(&buf), s);
        let paths = vec![r"C:\资料\a.mov".to_owned(), r"D:\b.png".to_owned()];
        let buf = encode_paths(&paths).unwrap();
        assert_eq!(&buf[..4], &20u32.to_le_bytes());
        assert_eq!(from_wide(&buf[20..]), paths[0]);
        assert!(buf.ends_with(&[0, 0, 0, 0]));
    }

    /// A private, noninteractive window station gives this subprocess its own
    /// real Win32 clipboard. No read, write or restore of the user's clipboard.
    #[test]
    fn windows_clipboard_roundtrip() -> Result<()> {
        use windows_sys::Win32::{System::StationsAndDesktops::*, UI::WindowsAndMessaging::*};
        use windows_sys::w;
        if std::env::var_os("RLPASTE_TEST_STATION").is_none() {
            let ok = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "clipboard::tests::windows_clipboard_roundtrip",
                    "--nocapture",
                ])
                .env("RLPASTE_TEST_STATION", "1")
                .status()?;
            ensure!(ok.success(), "独立剪贴板测试失败");
            return Ok(());
        }
        unsafe {
            let previous = GetProcessWindowStation();
            // Use the noninteractive logon station. Only administrators may
            // choose its name. Verify its identity before any clipboard calls.
            let station = CreateWindowStationW(ptr::null(), 0, 0x0000_037f, ptr::null());
            ensure!(
                !station.is_null() && station != previous,
                "创建测试窗口站失败 {:?}",
                std::io::Error::last_os_error()
            );
            let station_name = |station| -> Result<String> {
                let mut name = [0u16; 256];
                let mut len = 0;
                ensure!(
                    GetUserObjectInformationW(
                        station,
                        UOI_NAME,
                        name.as_mut_ptr().cast(),
                        512,
                        &mut len
                    ) != 0
                );
                Ok(String::from_utf16_lossy(
                    &name[..name.iter().position(|&u| u == 0).unwrap_or(256)],
                ))
            };
            ensure!(
                station_name(station)?.starts_with("Service-")
                    && station_name(station)? != station_name(previous)?
            );
            ensure!(SetProcessWindowStation(station) != 0);
            let desktop = CreateDesktopW(
                w!("PrivateClipboard"),
                ptr::null(),
                ptr::null(),
                0,
                0x0000_00c3,
                ptr::null(),
            );
            ensure!(!desktop.is_null() && SetThreadDesktop(desktop) != 0);
            ensure!(GetProcessWindowStation() == station);
            let mut flags = USEROBJECTFLAGS::default();
            let mut length = 0;
            ensure!(
                GetUserObjectInformationW(
                    station,
                    UOI_FLAGS,
                    ptr::addr_of_mut!(flags).cast(),
                    size_of::<USEROBJECTFLAGS>() as u32,
                    &mut length
                ) != 0
                    && flags.dwFlags & WSF_VISIBLE as u32 == 0
            );
            ensure!(
                CountClipboardFormats() == 0,
                "非交互剪贴板正在使用，已中止测试"
            );
            let hwnd = CreateWindowExW(
                0,
                w!("STATIC"),
                w!("RLPaste test"),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            ensure!(!hwnd.is_null());
            let fmt = Formats::new()?;
            struct EmptyOnExit(HWND);
            impl Drop for EmptyOnExit {
                fn drop(&mut self) {
                    if let Ok(_open) = Open::try_open(self.0)
                        && unsafe { GetClipboardOwner() } == self.0
                    {
                        unsafe {
                            EmptyClipboard();
                        }
                    }
                }
            }
            let cleanup = EmptyOnExit(hwnd);
            ensure!(AddClipboardFormatListener(hwnd) != 0);
            {
                let _open = Open::try_open(hwnd)?;
                ensure!(EmptyClipboard() != 0);
                Block::new(&to_wide("通知测试"), false)?.publish(CF_UNICODETEXT as u32)?;
            }
            let mut message = MSG::default();
            let mut delivered = false;
            for _ in 0..50 {
                if PeekMessageW(
                    &mut message,
                    hwnd,
                    WM_CLIPBOARDUPDATE,
                    WM_CLIPBOARDUPDATE,
                    PM_REMOVE,
                ) != 0
                {
                    delivered = true;
                    break;
                }
                thread::sleep(Duration::from_millis(2));
            }
            ensure!(delivered, "未投递 WM_CLIPBOARDUPDATE");
            let (received, _, seq) = fmt.capture(&Settings::default(), 0)?.context("缺少内容")?;
            assert_eq!(received.text, "通知测试");
            assert!(fmt.capture(&Settings::default(), seq)?.is_none());
            assert!(
                fmt.capture(
                    &Settings {
                        paused: true,
                        ..Default::default()
                    },
                    0
                )?
                .is_none()
            );
            RemoveClipboardFormatListener(hwnd);
            let url = RawClip {
                text: "https://example.org".to_string(),
                ..Default::default()
            };
            assert!(
                fmt.write_if_current(hwnd as isize, &url, true, seq.wrapping_add(1), || true)
                    .is_err()
            );
            assert!(
                fmt.write_if_current(hwnd as isize, &url, true, seq, || false)
                    .is_err()
            );
            assert_eq!(
                fmt.capture(&Settings::default(), 0)?.unwrap().0.text,
                "通知测试"
            );
            let write = |raw: &RawClip, plain| {
                fmt.write_if_current(hwnd as isize, raw, plain, sequence_number(), || true)
            };
            let written = write(&url, true)?;
            assert_eq!(written.sequence, sequence_number());
            assert_eq!(written.state(), PublicationState::Current);
            // Same publication, even if Windows incremented the sequence.
            assert_eq!(
                Publication {
                    sequence: written.sequence.wrapping_add(1),
                    ..written
                }
                .state(),
                PublicationState::Current
            );
            {
                let _open = Open::try_open(hwnd)?;
                assert!(!has(fmt.url));
                assert_eq!(&read_bytes(fmt.cloud, 64)?[..4], &[0; 4]);
            }
            let second = write(&url, false)?;
            assert_eq!(written.state(), PublicationState::Replaced);
            assert_eq!(second.state(), PublicationState::Current);
            assert!(has(fmt.url));
            assert!(fmt.capture(&Settings::default(), 0)?.is_none());
            let sample = RawClip {
                text: "粘贴🙂\r\nline".into(),
                html: b"<b>rich</b>".to_vec(),
                rtf: br"{\rtf1 hello}".to_vec(),
                ..Default::default()
            };
            write(&sample, false)?;
            {
                let _open = Open::try_open(hwnd)?;
                assert!(fmt.ignore());
                let copy = fmt.read_open()?;
                assert_eq!(sample.text, copy.text);
                assert_eq!(sample.html, copy.html);
                assert_eq!(sample.rtf, copy.rtf);
            }
            test_paste_into_edit(&fmt, hwnd)?;
            let files = RawClip {
                paths: vec!["C:\\示例.mp4".into(), "D:\\file.txt".into()],
                ..Default::default()
            };
            write(&files, false)?;
            {
                let _open = Open::try_open(hwnd)?;
                assert_eq!(fmt.read_open()?.paths, files.paths);
                assert_eq!(&read_bytes(fmt.effect, 64)?[..4], &1u32.to_le_bytes());
            }
            let image = image::DynamicImage::new_rgba8(13, 7);
            let bitmap = RawClip {
                png: crate::media::encode_png(&image)?,
                dib: crate::media::encode_dib(&image)?,
                ..Default::default()
            };
            write(&bitmap, false)?;
            {
                let _open = Open::try_open(hwnd)?;
                let raw = fmt.read_open()?;
                assert_eq!(crate::media::decode_clip(&raw)?.width(), 13);
                assert!(!raw.dib.is_empty());
                for (format, val, skip) in [
                    (fmt.history, 0u32, true),
                    (fmt.history, 1, false),
                    (fmt.excluded, 1, true),
                ] {
                    assert_ne!(EmptyClipboard(), 0);
                    Block::new(&val.to_le_bytes(), false)?.publish(format)?;
                    assert_eq!(fmt.ignore(), skip);
                }
            }
            {
                let _guard = Open::try_open(hwnd)?;
                EmptyClipboard();
            }
            drop(cleanup);
            DestroyWindow(hwnd);
        }
        Ok(())
    }
    // Called only inside the private station above. This uses a real Win32
    // control and verifies the final string, without emitting global keys.
    fn test_paste_into_edit(fmt: &Formats, owner: HWND) -> Result<()> {
        use crate::native::{self, PasteFailure, Target};
        use std::sync::atomic::AtomicBool;
        use windows_sys::{
            Win32::UI::{
                Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow, SetFocus},
                WindowsAndMessaging::*,
            },
            w,
        };
        unsafe {
            let parent = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("RLPaste test receiver"),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                400,
                160,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            ensure!(!parent.is_null());
            let edit = CreateWindowExW(
                0,
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_VISIBLE | ES_MULTILINE as u32,
                0,
                0,
                350,
                80,
                parent,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            ensure!(!edit.is_null());
            SetActiveWindow(parent);
            SetFocus(edit);
            let target = Target::test_receiver(parent);
            assert_eq!(GetActiveWindow(), parent);
            let active = || GetActiveWindow() as isize;
            let raw = RawClip {
                text: "自动粘贴📋\r\n第二行".into(),
                ..Default::default()
            };
            let publication =
                fmt.write_if_current(owner as isize, &raw, true, sequence_number(), || true)?;
            ensure!(publication.state() == PublicationState::Current);
            assert_eq!(
                native::send_with_foreground(
                    target,
                    0,
                    publication,
                    &AtomicBool::new(true),
                    active
                ),
                Err(PasteFailure::Cancelled)
            );
            // A noninteractive window station has no global foreground. Use
            // the real per-thread active HWND and restore its focus late.
            SetFocus(parent);
            let mut tries = 0;
            let result = native::send_with_foreground(
                target,
                0,
                publication,
                &AtomicBool::new(false),
                || {
                    tries += 1;
                    if tries == 5 {
                        SetFocus(edit);
                    }
                    active()
                },
            );
            ensure!(tries >= 7, "did not wait for stable input focus");
            ensure!(result.is_ok(), "原生编辑框粘贴失败 {result:?}");
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), raw.text);
            let keep = AtomicBool::new(false);
            assert_eq!(
                native::send_with_foreground(target, 0, publication, &keep, || owner as isize),
                Err(PasteFailure::Switched)
            );
            {
                let _open = Open::try_open(ptr::null_mut())?;
                assert_eq!(publication.state(), PublicationState::Busy);
            }
            let old_style = GetWindowLongW(edit, GWL_STYLE);
            SetWindowLongW(edit, GWL_STYLE, old_style | ES_READONLY);
            let status = native::send_with_foreground(target, 0, publication, &keep, active);
            assert_eq!(status, Err(PasteFailure::ReadOnly));
            SetWindowLongW(edit, GWL_STYLE, old_style);
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(edit, 0);
            SetFocus(edit);
            let mut attempts = 0;
            let cancel_during = AtomicBool::new(false);
            let status =
                native::send_with_foreground(target, 0, publication, &cancel_during, || {
                    attempts += 1;
                    if attempts == 2 {
                        cancel_during.store(true, std::sync::atomic::Ordering::Release);
                    }
                    active()
                });
            assert_eq!(status, Err(PasteFailure::Cancelled));
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(edit, 1);
            SetFocus(edit);
            let _ = fmt.write_if_current(owner as isize, &raw, true, sequence_number(), || true)?;
            assert_eq!(
                native::send_with_foreground(
                    target,
                    0,
                    publication,
                    &AtomicBool::new(false),
                    active
                ),
                Err(PasteFailure::Replaced)
            );
            let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), raw.text);
            eprintln!("Private EDIT received the original multiline text once after delayed focus");
            DestroyWindow(parent);
        }
        Ok(())
    }
}
