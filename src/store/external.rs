//! Resolve clipboard history to an explicit, typed shell action. Never treat
//! arbitrary clipboard text as a path, command line or shell protocol.
use super::*;
use anyhow::Context;
use std::io::{self, Write};

#[derive(Debug, PartialEq, Eq)]
pub enum OpenPlan {
    Pick(Vec<String>),
    Link(String),
    File(PathBuf, OpenMode),
}

fn document(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "markdown"
            | "log"
            | "json"
            | "yaml"
            | "yml"
            | "xml"
            | "toml"
            | "pdf"
            | "rtf"
            | "doc"
            | "docx"
            | "odt"
            | "xls"
            | "xlsx"
            | "ods"
            | "csv"
            | "ppt"
            | "pptx"
            | "odp"
            | "epub"
            | "zip"
            | "7z"
            | "rar"
            | "gz"
            | "tar"
            | "png"
            | "jpg"
            | "jpeg"
            | "bmp"
            | "gif"
            | "tiff"
            | "tif"
            | "ico"
            | "webp"
            | "heic"
            | "heif"
            | "avif"
            | "jxl"
            | "svg"
            | "psd"
            | "raw"
            | "dng"
            | "mp3"
            | "wav"
            | "m4a"
            | "ogg"
            | "aac"
            | "wma"
            | "flac"
            | "opus"
            | "mp4"
            | "m4v"
            | "mov"
            | "webm"
            | "mkv"
            | "avi"
            | "wmv"
            | "flv"
            | "mpg"
            | "mpeg"
            | "ts"
            | "m2ts"
            | "3gp"
            | "ogv"
            | "srt"
            | "vtt"
            | "ass"
            | "rs"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "cs"
            | "go"
            | "java"
            | "css"
            | "sql"
    )
}

fn checked_link(text: &str) -> Result<OpenPlan> {
    let text = text.trim();
    ensure!(
        is_link(text) && !text.contains(['"', '\\']) && !text.chars().any(char::is_control),
        tr::error_link()
    );
    let url = url::Url::parse(text)?;
    ensure!(url.as_str().encode_utf16().count() < 32767, tr::long_link());
    Ok(OpenPlan::Link(url.into()))
}

impl Store {
    pub fn prepare_open(&self, id: i64, mode: OpenMode, index: Option<usize>) -> Result<OpenPlan> {
        let tx = self.db.unchecked_transaction()?;
        let (kind, count): (i64, usize) = tx
            .query_row(
                "SELECT kind,nfiles FROM entries WHERE id=?1 AND removed IS NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .context(tr::missing_clip())?;
        let kind = Kind::from_code(kind).context(tr::unknown_kind())?;
        let result = if count > 0 {
            let files = self.parts(id)?;
            ensure!(
                files.len() == count && count <= MAX_FILES,
                tr::incomplete_list()
            );
            if count > 1 && index.is_none() {
                OpenPlan::Pick(files.into_iter().map(|part| part.path).collect())
            } else {
                let part = files
                    .get(index.unwrap_or_default())
                    .context(tr::missing_file())?;
                let original = Path::new(&part.path);
                let meta = media::file_for_open(&part.path);
                let unchanged = meta.as_ref().is_some_and(|f| {
                    f.regular && f.size == part.size && f.modified == part.modified
                });
                let restore =
                    part.archived && !unchanged && !(mode == OpenMode::Reveal && meta.is_some());
                if !restore {
                    ensure!(meta.is_some(), tr::original_missing());
                }
                let folder = !restore && meta.is_some_and(|f| !f.regular);
                ensure!(!folder || mode != OpenMode::Choose, tr::folder_direct());
                if !folder && mode != OpenMode::Reveal {
                    ensure!(document(original), tr::unsupported_file());
                }
                let path = if restore {
                    self.materialize(id, part)?
                } else {
                    original.to_owned()
                };
                OpenPlan::File(path, mode)
            }
        } else {
            ensure!(mode != OpenMode::Reveal && index.is_none(), tr::no_files());
            match kind {
                Kind::Link | Kind::Text | Kind::Rich => {
                    let text: String =
                        tx.query_row("SELECT text FROM bodies WHERE entry=?1", [id], |r| r.get(0))?;
                    if kind == Kind::Link && mode == OpenMode::Default {
                        checked_link(&text)?
                    } else {
                        ensure!(
                            !text.is_empty() && text.len() <= MAX_TEXT_BYTES,
                            tr::no_open_text()
                        );
                        OpenPlan::File(self.open_copy(id, "txt", text.as_bytes())?, mode)
                    }
                }
                Kind::Image => {
                    let raw = self.body(id)?;
                    let image = media::decode_clip(&raw).context(tr::source_image())?;
                    let png = media::encode_png(&image)?;
                    OpenPlan::File(self.open_copy(id, "png", &png)?, mode)
                }
                _ => anyhow::bail!(tr::nothing_to_open()),
            }
        };
        tx.commit()?;
        Ok(result)
    }

    // A Windows application may keep a path long after the popup closes.
    // Reuse an identical copy and never overwrite a user's externally saved edits.
    fn open_copy(&self, id: i64, extension: &str, bytes: &[u8]) -> Result<PathBuf> {
        let base = self.root.join("Opened");
        fs::create_dir_all(&base)?;
        ensure!(
            media::file_for_open(&base.to_string_lossy()).is_some_and(|f| !f.regular),
            tr::open_dir()
        );
        let mut stage = None;
        for suffix in 0..1000 {
            let filename = if suffix == 0 {
                format!("RLPaste-{id}.{extension}")
            } else {
                format!("RLPaste-{id}-{suffix}.{extension}")
            };
            let path = base.join(filename);
            if let Some(meta) = media::file_for_open(&path.to_string_lossy()) {
                if meta.regular
                    && meta.size == bytes.len() as u64
                    && fs::read(&path).is_ok_and(|v| v == bytes)
                {
                    return Ok(path);
                }
                continue;
            }
            let file = match stage.take() {
                Some(f) => f,
                None => {
                    let mut f = tempfile::Builder::new()
                        .prefix(".open-")
                        .tempfile_in(&base)?;
                    f.write_all(bytes)?;
                    f.flush()?;
                    f
                }
            };
            match file.persist_noclobber(&path) {
                Ok(_) => return Ok(path),
                Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => stage = Some(e.file),
                Err(e) => return Err(e.into()),
            }
        }
        anyhow::bail!(tr::copy_error())
    }
}
