use super::*;
use crate::{media::LocalFile, rich};
use rusqlite::blob::ZeroBlob;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read},
};

pub(super) fn digest(raw: &RawClip, files: &[Option<LocalFile>]) -> [u8; 32] {
    let mut h = Sha256::new();
    let mut add = |data: &[u8]| {
        h.update((data.len() as u64).to_le_bytes());
        h.update(data);
    };
    add(raw.text.as_bytes());
    add(&raw.html);
    add(&raw.rtf);
    add(&raw.png);
    add(&raw.dib);
    add(&[raw.dib_v5 as u8]);
    for (path, file) in raw.paths.iter().zip(files) {
        add(path.as_bytes());
        if let Some(info) = file {
            add(&info.size.to_le_bytes());
            add(&info.modified.to_le_bytes());
        }
    }
    h.finalize().into()
}

// Keep the storage format stable across locales and older RLPaste versions.
// Row::display_title and display_detail translate these generated fields.
pub(super) fn describe(
    raw: &RawClip,
    kind: Kind,
    files: &[Option<LocalFile>],
) -> (String, String, Vec<u8>) {
    let mut thumb = Vec::new();
    let mut detail = String::new();
    let local = files
        .first()
        .and_then(Option::as_ref)
        .is_some_and(|f| f.regular);
    if matches!(kind, Kind::Image | Kind::Video) {
        let max = if kind == Kind::Video { 768 } else { 240 };
        let decoded = if local {
            media::file_preview(&raw.paths[0], kind, max)
        } else {
            media::decode_clip(raw)
        };
        if let Ok(image) = decoded {
            if kind == Kind::Image {
                detail = format!("{} × {}", image.width(), image.height());
            }
            thumb = media::encode_png(&media::limit_image(&image, max)).unwrap_or_default();
        }
        if kind == Kind::Video && local {
            detail = media::describe_video(&raw.paths[0]).unwrap_or_default();
        }
    }
    let title = if let Some(first) = raw.paths.first() {
        let file = name(first);
        if raw.paths.len() > 1 {
            format!("{} 等 {} 项", short(file, 120), raw.paths.len())
        } else {
            short(file, 160)
        }
    } else if kind == Kind::Image {
        if detail.is_empty() {
            "剪贴板图片".into()
        } else {
            format!("图片   {detail}")
        }
    } else {
        let line = clean_line(&raw.text);
        if line.is_empty() {
            if kind == Kind::Rich {
                "富文本片段".into()
            } else {
                "空白文本".into()
            }
        } else {
            line
        }
    };
    if !raw.paths.is_empty() {
        let bytes: u64 = files
            .iter()
            .flatten()
            .filter(|f| f.regular)
            .map(|f| f.size)
            .fold(0, u64::saturating_add);
        if bytes > 0 {
            if !detail.is_empty() {
                detail.push_str(" · ");
            }
            detail.push_str(&format_size(bytes as usize));
        }
    } else {
        detail = match kind {
            Kind::Link => url::Url::parse(raw.text.trim())
                .ok()
                .and_then(|u| {
                    u.host_str()
                        .map(|s| s.trim_start_matches("www.").to_owned())
                })
                .unwrap_or_else(|| "链接".into()),
            Kind::Rich => format!("富文本 · {} 字", raw.text.chars().count()),
            Kind::Text => format!("{} 字", raw.text.chars().count()),
            _ => format_size(raw.bytes()),
        };
    }
    (title, detail, thumb)
}

pub(super) fn search_text(raw: &RawClip, kind: Kind, title: &str, detail: &str) -> String {
    format!(
        "{title}\n{detail}\n{}\n{}\n{}",
        kind.index_label(),
        raw.text,
        raw.paths.join("\n")
    )
    .to_lowercase()
}

fn save_file(tx: &Connection, id: i64, path: &str, info: &LocalFile) -> Result<()> {
    let mut input = File::open(path)?;
    tx.execute(
        "UPDATE attachments SET contents=?1 WHERE id=?2",
        params![ZeroBlob(info.size as i32), id],
    )?;
    if info.size > 0 {
        let mut blob = tx.blob_open("main", "attachments", "contents", id, false)?;
        ensure!(
            io::copy(&mut (&mut input).take(info.size), &mut blob)? == info.size,
            tr::short_read()
        );
        blob.close()?;
    }
    ensure!(
        media::local_file(path).as_ref() == Some(info),
        tr::file_changed()
    );
    Ok(())
}

fn archive_files(
    tx: &Connection,
    root: &Path,
    id: i64,
    paths: &[String],
    files: &[Option<LocalFile>],
    limit_mb: usize,
) -> Result<()> {
    let cap = limit_mb.min(512) * MIB;
    let total = files
        .iter()
        .flatten()
        .filter(|f| f.regular)
        .fold(0u64, |sum, f| sum.saturating_add(f.size));
    if cap == 0 || total > cap as u64 || paths.is_empty() {
        return Ok(());
    }
    let mut count = 0;
    let mut bytes = 0;
    let mut missing = tx.prepare_cached(
        "SELECT id FROM attachments WHERE entry=?1 AND position=?2 AND contents IS NULL",
    )?;
    for (pos, (path, info)) in paths.iter().zip(files).enumerate() {
        let Some(f) = info.as_ref().filter(|f| f.regular) else {
            continue;
        };
        let internal = Path::new(path)
            .parent()
            .is_some_and(|dir| dir.as_os_str().eq_ignore_ascii_case(root.as_os_str()))
            && name(path)
                .to_ascii_lowercase()
                .starts_with("history.sqlite3");
        if internal || path.to_ascii_lowercase().ends_with(".rlpaste") {
            continue;
        }
        let Some(rowid) = missing
            .query_row(params![id, pos], |r| r.get(0))
            .optional()?
        else {
            continue;
        };
        if save_file(tx, rowid, path, f).is_ok() {
            count += 1;
            bytes += f.size;
        } else {
            tx.execute("UPDATE attachments SET contents=NULL WHERE id=?1", [rowid])?;
        }
    }
    if count > 0 {
        tx.execute(
            "UPDATE entries SET archived=archived+?1,bytes=bytes+?2 WHERE id=?3",
            params![count, bytes, id],
        )?;
    }
    Ok(())
}

impl Store {
    pub fn capture(
        &mut self,
        mut raw: RawClip,
        source: &str,
        at: i64,
        settings: &Settings,
    ) -> Result<Option<i64>> {
        if settings.excluded(source) || raw.is_empty() {
            return Ok(None);
        }
        ensure!(
            raw.bytes() <= MAX_FORMAT_BYTES
                && raw.text.len() <= MAX_TEXT_BYTES
                && raw.paths.len() <= MAX_FILES,
            tr::clip_limit_error()
        );
        if raw.text.is_empty() && (!raw.html.is_empty() || !raw.rtf.is_empty()) {
            if !raw.html.is_empty() {
                raw.text = rich::html_preview(&raw.html).body;
            }
            if raw.text.is_empty() && !raw.rtf.is_empty() {
                raw.text = rich::rtf_preview(&raw.rtf).body;
            }
        }
        let files: Vec<_> = raw.paths.iter().map(|p| media::local_file(p)).collect();
        let fingerprint = digest(&raw, &files);
        let existing: Option<i64> = self
            .db
            .query_row(
                "SELECT id FROM entries WHERE fingerprint=?1",
                [fingerprint.as_slice()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            let tx = self.db.transaction()?;
            tx.execute(
                "UPDATE entries SET copied=?1,source=?2,copies=copies+1,removed=NULL WHERE id=?3",
                params![at, source, id],
            )?;
            if !files.is_empty() {
                archive_files(
                    &tx,
                    &self.root,
                    id,
                    &raw.paths,
                    &files,
                    settings.file_limit_mb,
                )?;
            }
            Self::prune(&tx, settings.history_limit, STORAGE_LIMIT)?;
            tx.commit()?;
            return Ok(Some(id));
        }

        let kind = raw.kind();
        let (title, detail, thumb) = describe(&raw, kind, &files);
        let search = search_text(&raw, kind, &title, &detail);
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO entries (fingerprint,kind,title,detail,source,copied,bytes,has_thumb,can_plain,nfiles)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)", params![fingerprint.as_slice(), kind as i64, title, detail, source, at,
            raw.bytes() + thumb.len(), !thumb.is_empty(), !raw.text.is_empty() || !raw.paths.is_empty(), raw.paths.len()])?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO bodies VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                id, thumb, raw.text, raw.html, raw.rtf, raw.png, raw.dib, raw.dib_v5
            ],
        )?;
        tx.execute("INSERT INTO searchable VALUES(?1,?2)", params![id, search])?;

        for (pos, (path, info)) in raw.paths.iter().zip(&files).enumerate() {
            let f = info.as_ref().cloned().unwrap_or_default();
            tx.execute("INSERT INTO attachments (entry,position,path,size,modified) VALUES (?1,?2,?3,?4,?5)", params![id, pos, path, f.size, f.modified])?;
        }
        archive_files(
            &tx,
            &self.root,
            id,
            &raw.paths,
            &files,
            settings.file_limit_mb,
        )?;
        Self::prune(&tx, settings.history_limit, STORAGE_LIMIT)?;
        tx.commit()?;
        Ok(Some(id))
    }

    fn prune(db: &Connection, limit: usize, max_bytes: i64) -> Result<()> {
        // Most writes don't evict anything. Avoid constructing a window over
        // the entire history unless the aggregate actually crosses a limit.
        let (count,bytes):(usize,i64) = db.query_row(
            "SELECT count(*),coalesce(sum(bytes),0) FROM entries WHERE starred=0 AND removed IS NULL",
            [], |r|Ok((r.get(0)?,r.get(1)?)))?;
        if bytes <= max_bytes {
            if count > limit.max(1) {
                db.execute(
                    "DELETE FROM entries WHERE id IN (SELECT id FROM entries
                    WHERE removed IS NULL AND starred=0 ORDER BY copied ASC,id ASC LIMIT ?1)",
                    [count - limit.max(1)],
                )?;
            }
            return Ok(());
        }
        db.execute("DELETE FROM entries WHERE id IN (
            SELECT id FROM (SELECT id, row_number() OVER w AS n, sum(bytes) OVER w AS used
                FROM entries WHERE starred=0 AND removed IS NULL WINDOW w AS (ORDER BY copied DESC,id DESC))
            WHERE n > ?1 OR (used > ?2 AND n > 1))", params![limit.max(1), max_bytes])?;
        Ok(())
    }
}
