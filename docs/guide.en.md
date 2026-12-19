# RLPaste 0.1.4

A local clipboard manager for Windows 10 and 11 x64. Extract the entire ZIP into a writable folder and run `RLPaste.exe`. The app starts recording new copies. Your existing Windows clipboard history stays separate.

**Choose your language** with **Ctrl + ,**. In the first row of Settings (设置), choose **System**, **English** or **简体中文**. The panel, menus, tray and app notifications switch immediately. System uses Simplified Chinese for a Chinese Windows display language and English otherwise. Your choice stays with this data folder. Changing languages leaves your clips, file names and search terms intact.

**Upgrading from 0.1.3?** Right-click the RLPaste tray icon and choose **Quit RLPaste** (退出 RLPaste). Closing just the panel keeps the process running. Start the new version using the same data folder. If a prompt is already open, quit the old version and click Retry. Keep the `Data` folder and `portable.flag` when upgrading the portable edition.

## Find and paste a clip

1. Copy something from an app. Click where you want to paste, press **Win + V** and release both keys.
2. Type to filter the list by content, source process, file name or path. Separate terms with spaces. The filter icon narrows the results by type. Hover over a clip to see its actions.
3. Click a clip or use the arrow keys and press **Enter**. By default, the panel closes and RLPaste pastes the original formats back into the input field. The clip stays on the Windows clipboard.

The sliders icon opens Settings. **Single click** can paste, copy only or preview. **Close after pasting** works independently. Pin the panel to keep it open for several pastes. You can drag the space between the search field and the toolbar, or drag the title of a subpage.

RLPaste handles **Win + V** while it runs. You can disable **Open with Win + V** and use **Ctrl + Alt + V**, the tray icon or the executable. Launch at sign-in is off by default. Enable **Start with Windows** for your current Windows account to start the app in the tray.

### If the clip was copied but did not paste

Read the message on the panel or in the tray notification. RLPaste waits for the shortcut keys to be released and the original input field to regain focus. It uses a paste message for standard Windows text controls and Ctrl + V for other apps.

- If the focus moved or you held the shortcut, click the intended field and press Ctrl + V.
- If the clipboard changed, select the clip again. If the field timed out, check whether the paste arrived before trying again.
- Read-only fields, elevated windows and apps with custom paste shortcuts may reject a paste. RLPaste does not elevate itself or retry a paste that may already have arrived.

## Edit and open

Right-click a clip, click the three dots or press **Shift + F10**. The menu adapts to the content.

- **Edit** a text clip or link with F2. Saving updates the search index and link detection while keeping favorites, source, copy time and count. Save as new to keep both versions. If the edited clip duplicates an existing one, the draft stays open.
- **Edit as plain text** creates a separate clip for formatted or mixed content. The original HTML and RTF remain available. The built-in editor accepts up to 128 KiB of UTF-8 text. Open longer clips in an external editor.
- **Save and paste** follows the pin and auto-close settings. Save alone leaves the Windows clipboard unchanged. Esc or Back lets you discard edits. Hiding the panel keeps the draft in memory until the app exits.
- **Open** sends a URL to its default handler. RLPaste writes text and full-resolution PNG copies to `Opened` for external apps. Changes to those copies stay separate from history. Open with lets you choose an app.
- Files and videos open from their original location when unchanged. If the source changed or disappeared and a copy was archived, RLPaste uses `Restored`. Saving changes to an original file affects that file. For groups, choose a file before opening it or showing it in File Explorer.
- Common local documents, images, audio, video and archives can open directly. For executables, shortcuts, scripts and unrecognized files, use Show in folder. Use Paste path for network locations, reparse points or cloud placeholders. Open only files and links you trust.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| Win + V or Ctrl + Alt + V | Toggle the panel |
| Start typing or Ctrl + F | Search or select the current query |
| ↑ / ↓ or Page Up / Page Down | Select a clip or move through results |
| Tab / Shift + Tab | Next or previous filter |
| ← / → | Change filter outside the search field or move the caret while typing |
| Enter | Paste the selected clip |
| Shift + Enter | Paste plain text or file paths |
| Alt + 1 through 9 | Paste by position in the current results |
| Space | Toggle preview when the search field is empty |
| Right-click or Shift + F10 | Open the context menu, then use ↑ / ↓ and Enter |
| Ctrl + E or F2 | Edit text or a link |
| Ctrl + O / Ctrl + Shift + O | Open in the default app or choose an app |
| Ctrl + S / Ctrl + Shift + S | Save edits or save a new clip |
| Ctrl + Enter | Save and paste |
| Ctrl + Z / Ctrl + Y | Undo or redo in the editor |
| Ctrl + C / Ctrl + D | Copy only or toggle favorite |
| Delete / Ctrl + Z | Delete with an empty query or undo while the notification is visible |
| Ctrl + P | Pin or unpin the panel |
| Ctrl + , / F1 | Settings or keyboard shortcuts |
| Esc | Dismiss a menu, leave preview, clear search or close the panel |

## Supported content

- Text and links retain Unicode and line breaks. Copying identical content in the same formats updates the count and order while keeping the favorite.
- Rich text keeps HTML, RTF and available plain text. Preview supports common styling and skips scripts and remote images. The receiving app decides which format to use. Enable **Paste as plain text by default** for text clips.
- PNG, DIB and DIB V5 images paste as images. Pictures copied as files from File Explorer paste as files.
- File groups use Windows CF_HDROP and paste as copies. Video files support thumbnails, duration and silent seeking when the Windows codecs are available. Copying a web video URL stores the link only.
- Limits per copy are 8 MiB of text, 32 MiB each for HTML and RTF, 96 MiB of clipboard memory and 512 files. File archives have their own limit. Very large clips, app-specific formats or copies replaced too quickly may be skipped.

## Storage, privacy and migration

**History, backups and extracted files are unencrypted.** The standard edition uses `%LOCALAPPDATA%\RLPaste\history.sqlite3`. The portable edition looks for `portable.flag` beside the executable and uses `Data\history.sqlite3` there. Both editions share a single-instance lock.

- Open **Settings → Data and migration → Export backup** to create a `.rlpaste` snapshot with clips, favorites, thumbnails and archived files. You can do this while the app is running.
- Choose **Merge backup** on another PC. Only use trusted backups. Matching clips merge favorites and missing file copies. Language and other settings on the destination stay in place. A backup also contains a copy of the original preferences.
- To transfer all preferences, quit both apps and copy the entire data folder to an empty destination. Recent writes can still be in the SQLite WAL while the app is running. If the executable moves, toggle Start with Windows again to register its new location.
- Keep 200, 1,000 (default) or 5,000 clips outside favorites, with an approximate 2 GiB budget. New writes remove the oldest non-favorites as needed. Indexes, thumbnails and logs affect actual disk usage.
- Each clip can archive up to 128 MiB of local files by default. Other choices are Path only, 32 MB and 512 MB. Folders, network files, cloud placeholders, reparse points, failed archives and over-limit groups need the originals. For path-only clips, take the original files with you when moving PCs. The app skips archiving its own database and `.rlpaste` backups.
- Files in `Opened` and `Restored` remain after the panel closes so other apps can finish reading them. Edited copies are preserved. These folders are outside the history limit and backup. Clean them up when no longer needed.
- RLPaste respects Windows clipboard exclusion markers and ignores common 1Password, Bitwarden, KeePass and KeePassXC process names by default. Use **Ignore this app** on a clip or **Pause recording** from the tray before copying secrets. Exclusions cannot catch every sensitive item. Deleting clips leaves the current clipboard, Windows history, older backups and extracted files untouched. Windows cloud sync settings are unchanged.

## Command line

| Option | Effect |
| --- | --- |
| `--hidden` | Start in the tray |
| `--portable` | Use the adjacent Data folder for this launch |
| `--data-dir "D:\Data\RLPaste"` | Use a specific data folder, overriding portable mode |
| `--demo` or `--demo-empty` | Use temporary sample or empty data without clipboard monitoring, global shortcuts, clipboard writes or external clip launches |
| `--version` | Print the version and exit |

The release bundles the Rust application and SQLite. The Windows interface uses GPUI, D3D11 and the Outfit font with system fallbacks. Third-party notices are in `THIRD-PARTY-NOTICES.txt`. Source, build instructions and test notes are available in the [RLPaste repository](https://github.com/ChunchunOwO/RLPaste).
