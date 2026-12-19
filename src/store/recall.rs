use super::*;
use crate::rich;
use anyhow::{Context, bail};
use std::{
    fs::File,
    io::{self, Read, Write},
};
use tempfile::Builder;

impl Store {
    pub fn thumbnail(&self, id: i64) -> Result<Arc<gpui::RenderImage>> {
        let data: Vec<u8> =
            self.db
                .query_row("SELECT thumb FROM bodies WHERE entry=?1", [id], |r| {
                    r.get(0)
                })?;
        let img = media::decode(&data)?;
        Ok(display_image(media::limit_image(&img, 128)))
    }

    pub(super) fn parts(&self, id: i64) -> Result<Vec<Part>> {
        let mut stmt = self.db.prepare_cached("SELECT id,path,size,modified,contents IS NOT NULL FROM attachments WHERE entry=?1 ORDER BY position")?;
        Ok(stmt
            .query_map([id], |r| {
                Ok(Part {
                    rowid: r.get(0)?,
                    path: r.get(1)?,
                    size: r.get(2)?,
                    modified: r.get(3)?,
                    archived: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn body(&self, id: i64) -> Result<RawClip> {
        Ok(self.db.query_row("SELECT text,html,rtf,png,dib,dib_v5 FROM bodies JOIN entries ON entries.id=entry WHERE entry=?1 AND removed IS NULL", [id], |r| Ok(RawClip {
            text:r.get(0)?,html:r.get(1)?,rtf:r.get(2)?,png:r.get(3)?,dib:r.get(4)?,dib_v5:r.get(5)?,paths:vec![],
        }))?)
    }

    pub fn preview(&self, id: i64, kind: Kind) -> Result<Preview> {
        let body = self.body(id)?;
        let parts = self.parts(id)?;
        let mut formats = vec![];
        if !body.text.is_empty() {
            formats.push(tr::texts());
        }
        if !body.html.is_empty() {
            formats.push("HTML");
        }
        if !body.rtf.is_empty() {
            formats.push("RTF");
        }
        if !body.png.is_empty() {
            formats.push("PNG");
        }
        if !body.dib.is_empty() {
            formats.push(if body.dib_v5 { "DIB V5" } else { "DIB" });
        }
        if !parts.is_empty() {
            formats.push(tr::files());
        }
        let mut rich = Rich::default();
        if kind == Kind::Rich {
            if !body.html.is_empty() {
                rich = rich::html_preview(&body.html);
            }
            if rich.body.is_empty() && !body.rtf.is_empty() {
                rich = rich::rtf_preview(&body.rtf);
            }
        }
        let truncated = body.text.chars().nth(MAX_PREVIEW_CHARS).is_some();
        if rich.body.is_empty() {
            rich.body = short(&body.text, MAX_PREVIEW_CHARS);
        }
        let mut image = None;
        if matches!(kind, Kind::Image | Kind::Video) {
            let mut decoded = media::decode_clip(&body).ok();
            if decoded.is_none()
                && kind == Kind::Image
                && let Some(part) = parts.first()
            {
                if part.archived && part.size <= MAX_FORMAT_BYTES as u64 {
                    let mut bytes = vec![];
                    self.db
                        .blob_open("main", "attachments", "contents", part.rowid, true)?
                        .read_to_end(&mut bytes)?;
                    decoded = media::decode(&bytes).ok();
                } else if !part.archived {
                    decoded = media::file_preview(&part.path, kind, 1024).ok();
                }
            }
            if decoded.is_none() {
                let thumb: Vec<u8> =
                    self.db
                        .query_row("SELECT thumb FROM bodies WHERE entry=?1", [id], |r| {
                            r.get(0)
                        })?;
                decoded = media::decode(&thumb).ok();
            }
            image = decoded.map(|img| display_image(media::limit_image(&img, 1400)));
        }
        Ok(Preview {
            rich,
            image,
            paths: parts.into_iter().map(|p| p.path).collect(),
            formats,
            truncated,
        })
    }

    fn extract_into(&self, part: &Part, path: &Path) -> Result<()> {
        let mut f = File::create_new(path)?;
        let mut reader = self
            .db
            .blob_open("main", "attachments", "contents", part.rowid, true)?;
        ensure!(
            io::copy(&mut reader, &mut f)? == part.size,
            tr::incomplete_file()
        );
        f.flush()?;
        Ok(())
    }

    pub fn open_movie(&self, id: i64) -> Result<MovieSession> {
        let part = self.parts(id)?.into_iter().next().context(tr::no_video())?;
        ensure!(
            Kind::for_paths(std::slice::from_ref(&part.path)) == Kind::Video,
            tr::not_video()
        );
        let local = media::local_file(&part.path);
        if local.is_some_and(|v| {
            v.regular && (!part.archived || (v.modified == part.modified && v.size == part.size))
        }) {
            return Ok(MovieSession {
                movie: media::Movie::open(&part.path)?,
                _extraction: None,
            });
        }
        ensure!(part.archived, tr::path_saved());
        let temp = Builder::new().prefix("preview-").tempdir_in(&self.root)?;
        let ext = Path::new(&part.path)
            .extension()
            .and_then(|ext| ext.to_str())
            .context(tr::bad_video())?;
        let target = temp.path().join(format!("video.{ext}"));
        self.extract_into(&part, &target)?;
        let movie = media::Movie::open(target.to_str().context(tr::bad_path())?)?;
        Ok(MovieSession {
            movie,
            _extraction: Some(temp),
        })
    }

    /// Reuse only byte-identical extractions. The receiver (or the user) may
    /// have edited a previous export. Do not overwrite or delete those edits.
    pub(super) fn materialize(&self, entry: i64, part: &Part) -> Result<PathBuf> {
        let leaf = name(&part.path);
        ensure!(media::safe_leaf(leaf), tr::bad_name());
        let base = self.root.join("Restored");
        fs::create_dir_all(&base)?;
        ensure!(
            media::file_for_open(&base.to_string_lossy()).is_some_and(|f| !f.regular),
            tr::bad_restore()
        );
        for suffix in 0..1000 {
            let dir = base.join(format!("{entry}-{}-{suffix}", part.rowid));
            let target = dir.join(leaf);
            match fs::create_dir(&dir) {
                Ok(()) => {
                    let mut staging = Builder::new().prefix(".restore-").tempfile_in(&dir)?;
                    let mut reader =
                        self.db
                            .blob_open("main", "attachments", "contents", part.rowid, true)?;
                    ensure!(
                        io::copy(&mut reader, &mut staging)? == part.size,
                        tr::incomplete_file()
                    );
                    staging.flush()?;
                    staging.persist_noclobber(&target)?;
                    return Ok(target);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    if !media::file_for_open(&dir.to_string_lossy()).is_some_and(|f| !f.regular) {
                        continue;
                    }
                    if !target.exists() {
                        // A receiver may have moved the file out of this folder.
                        match self.extract_into(part, &target) {
                            Ok(()) => return Ok(target),
                            Err(_) => continue,
                        }
                    }
                    if self.matches_file(part, &target).unwrap_or(false) {
                        return Ok(target);
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        bail!(tr::no_restore_path())
    }

    fn matches_file(&self, part: &Part, target: &Path) -> Result<bool> {
        if !media::file_for_open(&target.to_string_lossy())
            .is_some_and(|f| f.regular && f.size == part.size)
        {
            return Ok(false);
        }
        let mut disk = File::open(target)?;
        let mut blob = self
            .db
            .blob_open("main", "attachments", "contents", part.rowid, true)?;
        let mut a = vec![0; 64 * 1024];
        let mut b = vec![0; 64 * 1024];
        loop {
            let n = blob.read(&mut a)?;
            if n == 0 {
                return Ok(disk.read(&mut b)? == 0);
            }
            disk.read_exact(&mut b[..n])?;
            if a[..n] != b[..n] {
                return Ok(false);
            }
        }
    }

    pub fn recall(&self, id: i64, plain: bool) -> Result<RawClip> {
        let parts = self.parts(id)?;
        if plain {
            let mut text: String = self.db.query_row("SELECT text FROM bodies JOIN entries ON entries.id=entry WHERE entry=?1 AND removed IS NULL", [id], |r| r.get(0))?;
            if text.is_empty() {
                text = parts
                    .iter()
                    .map(|p| p.path.as_str())
                    .collect::<Vec<_>>()
                    .join("\r\n");
            }
            ensure!(!text.is_empty(), tr::plain_missing());
            return Ok(RawClip {
                text,
                ..Default::default()
            });
        }
        let mut raw = self.body(id)?;
        for part in parts {
            let unchanged = media::local_file(&part.path)
                .is_some_and(|f| f.size == part.size && f.modified == part.modified);
            if unchanged || !part.archived {
                if !part.archived && !Path::new(&part.path).try_exists().unwrap_or(false) {
                    bail!(tr::file_path_only());
                }
                raw.paths.push(part.path);
                continue;
            }
            let target = self.materialize(id, &part)?;
            raw.paths.push(target.to_string_lossy().into_owned());
        }
        // A CF_HDROP receiver may open paths long after CloseClipboard or after
        // the app exits. Keep restored originals in an explicit, visible folder.
        if raw.dib.is_empty()
            && !raw.png.is_empty()
            && let Ok(image) = media::decode(&raw.png)
            && u64::from(image.width()) * u64::from(image.height()) <= 24_000_000
        {
            raw.dib = media::encode_dib(&image).unwrap_or_default();
        }
        Ok(raw)
    }
}
