<div align="center">
  <p><strong>English</strong> &nbsp; · &nbsp; <a href="README.zh-CN.md">简体中文</a></p>
  <img src="assets/mark.svg" width="64" height="64" alt="">
  <h1>RLPaste</h1>
  <p><strong>Copy as you go. Paste in any order.</strong></p>
  <p>Press <kbd>Win</kbd> + <kbd>V</kbd> to search your local clipboard history and paste right where you were typing.</p>
  <p><sub>Windows 10 / 11 x64 &nbsp; · &nbsp; Simplified Chinese UI &nbsp; · &nbsp; Rust &nbsp; · &nbsp; GPUI &nbsp; · &nbsp; SQLite</sub></p>
  <p>
    <a href="https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.3/RLPaste-0.1.3-Windows-x64.zip"><strong>Download standard ZIP</strong></a>
    &nbsp; · &nbsp;
    <a href="https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.3/RLPaste-0.1.3-Portable-x64.zip"><strong>Download portable ZIP</strong></a>
    &nbsp; · &nbsp;
    <a href="https://github.com/ChunchunOwO/RLPaste/releases/tag/v0.1.3">v0.1.3 release notes</a>
  </p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/preview/history.png">
    <img src="docs/preview/light.png" width="466" alt="RLPaste clipboard history with a message, a link, a screenshot, formatted text, a video and a file">
  </picture>
  <p>
    <a href="docs/preview/RLPaste.mp4">Watch the 11-second demo</a>
    &nbsp; · &nbsp;
    <a href="docs/guide.md">User guide (中文)</a>
    &nbsp; · &nbsp;
    <a href="docs/verification.md">Test results (中文)</a>
  </p>
</div>

## Get started

Extract the ZIP and run `RLPaste.exe`. Neither edition requires an installer, Rust or a separate copy of SQLite.

| Edition | Where your history lives | Best for |
| --- | --- | --- |
| [Standard][standard] | `%LOCALAPPDATA%\RLPaste` | Everyday use. You can move the app without moving your history. |
| [Portable][portable] | The `Data` folder beside `RLPaste.exe` | Taking your history with you. Keep `portable.flag` and move the whole folder together. |

RLPaste starts with the next item you copy. Your existing Windows clipboard history stays separate. Before upgrading or switching editions, right-click the tray icon and choose **Quit RLPaste** (`退出 RLPaste`).

- **Try it with sample data.** Run `.\RLPaste.exe --demo` from the extracted folder. Demo mode uses a temporary database and leaves your clipboard and global shortcuts alone.
- **Keep Win + V for Windows.** Press <kbd>Ctrl</kbd> + <kbd>,</kbd> to open settings and turn off `用 Win + V 打开`. Use <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>V</kbd> for RLPaste. Quitting the app also releases Win + V. Launch at sign-in is off by default.
- **Verify a download.** The builds are unsigned. Use `Get-FileHash` in PowerShell to compare your ZIP or EXE with the [SHA-256 checksums][checksums].

## Copy three things and paste the first

Copy a sentence, copy a link, then take a screenshot. To paste the sentence into a chat, click the message box, press <kbd>Win</kbd> + <kbd>V</kbd>, release both keys, then press <kbd>Alt</kbd> + <kbd>3</kbd>. The numbers 1–9 follow the order of the current results.

Looking for something you copied last week?

1. Open the panel and start typing. Search across text, source apps, file names and paths. For example, `chrome rust` finds Rust links you copied from Chrome.
2. **Click a result** or select it with the arrow keys and press <kbd>Enter</kbd>. By default, the panel closes and RLPaste pastes into the original input field.
3. To paste several items in a row, click the pin in the upper right. Settings let you choose whether a click pastes, copies or previews a clip. A separate switch controls whether the panel closes after pasting.

<p align="center">
  <img src="docs/preview/search.png" width="466" alt="The panel shrinks to a single row when only one link matches the search for rust">
</p>

## Edit before you paste

Suppose your meeting moves from 3 PM to 4:30 PM. Right-click the message and choose **Edit** (`编辑内容`), or press <kbd>F2</kbd>. Change the time, add a reminder to bring a camera and batteries, then press <kbd>Ctrl</kbd> + <kbd>Enter</kbd> to save and paste.

To keep both versions, press <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>S</kbd> to save a new clip. When you edit rich text, RLPaste automatically saves a plain-text copy and keeps the formatted original.

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/preview/editor.png">
    <img src="docs/preview/edit.webp" width="466" alt="Editing the meeting time and adding a second line in the built-in editor">
  </picture>
  <br>
  <sub><a href="docs/preview/context-text.png">Right-click menu</a> &nbsp; · &nbsp; <a href="docs/preview/editor.png">Still image</a></sub>
</p>

## What you can copy

| Content | What you can do |
| --- | --- |
| Text and links | Search, edit, mark a favorite or open a URL in your default browser. Copying the same content in the same formats updates its count. |
| Word and web selections | Keep HTML, RTF and plain text when available. Press <kbd>Shift</kbd> + <kbd>Enter</kbd> to paste without formatting. |
| Screenshots and image files | Press <kbd>Space</kbd> for a larger preview. Screenshots paste as images. Pictures copied from File Explorer paste as files. |
| Video files | See the thumbnail and duration, preview silently and drag the timeline to find a frame. Playback uses the codecs installed on your PC. |
| Groups of files | Paste the whole group or right-click to open one file or show it in File Explorer. Press <kbd>Shift</kbd> + <kbd>Enter</kbd> to paste file paths. |

<details>
<summary>More screenshots of rich text, file actions, settings and backups</summary>

<p align="center">
  <img src="docs/preview/rich.png" width="46%" alt="Rich text preview with a heading and a list">
  <img src="docs/preview/context-file.png" width="46%" alt="File actions for a clip containing multiple files">
  <br>
  <img src="docs/preview/settings.png" width="46%" alt="Settings for appearance, click behavior, automatic closing and shortcuts">
  <img src="docs/preview/storage.png" width="46%" alt="History limits, file archiving and backup controls">
</p>

</details>

## Local storage and backups

RLPaste stores your history, favorites and archived files in a local SQLite database named `history.sqlite3`. By default, it keeps the latest **1,000 non-favorite clips** within a budget of about **2 GiB**. Favorites are exempt from automatic cleanup.

**Moving to another PC?** Open settings with <kbd>Ctrl</kbd> + <kbd>,</kbd> and select **Data and migration** (`数据与迁移`). Choose **Export backup** (`导出备份`) and transfer the `.rlpaste` file. On the new PC, choose **Merge backup** (`合并备份`). RLPaste merges duplicates, brings over favorites and missing attachments, and keeps the new PC’s settings.

By default, RLPaste archives up to **128 MiB** of local files per clip. Bring the originals for any files marked **Path only** (`仅路径`). Copying a link to an online video saves the URL.

> [!IMPORTANT]
> Clipboard history and backups are **unencrypted**. Before copying passwords or keys, right-click the tray icon and choose **Pause recording** (`暂停记录`). To exclude an app, right-click one of its clips and choose `忽略此应用`. RLPaste leaves Windows clipboard history and cloud sync settings unchanged.

## Build from source

On Windows x64, install rustup, Visual Studio 2022 C++ Build Tools and the Windows SDK. The repository pins the Rust toolchain in `rust-toolchain.toml`.

```powershell
git clone https://github.com/ChunchunOwO/RLPaste.git
cd RLPaste
cargo build --locked --release
.\target\release\rlpaste.exe --demo
```

- The [virtualized list](src/ui/list.rs) renders visible rows with GPUI and D3D11 and stops redrawing when idle.
- The [paste handler](src/native/paste.rs) checks the original window, input focus and clipboard before pasting. Switching apps cancels the paste.
- The [storage layer](src/store/transfer.rs) uses SQLite in WAL mode, consistent snapshots and transactional merges. Large file transfers run in the background.

[Shortcuts and command-line options (中文)](docs/guide.md) · [Test coverage (中文)](docs/verification.md) · [Windows packaging script](scripts/package.ps1) · [Report an issue](https://github.com/ChunchunOwO/RLPaste/issues/new)

For paste issues, include the RLPaste version, target app, content type and exact error message. Reproduce the issue with sample text and keep your real clipboard history and database private.

[standard]: https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.3/RLPaste-0.1.3-Windows-x64.zip
[portable]: https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.3/RLPaste-0.1.3-Portable-x64.zip
[checksums]: https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.3/SHA256SUMS.txt
