//! Persistent history. All connections are confined to their owner threads.
mod capture;
mod edit;
mod external;
pub use external::OpenPlan;
mod recall;
#[cfg(test)]
mod tests;
mod transfer;

use crate::i18n as tr;
use crate::{media, model::*, rich::Rich};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const APP_ID: i64 = 0x524C5054;
const SCHEMA: i64 = 1;
const STORAGE_LIMIT: i64 = 2 * 1024 * MIB as i64;
const SCHEMA_SQL: &str = include_str!("schema.sql");

pub struct Store {
    db: Connection,
    root: PathBuf,
}

#[derive(Default, Debug)]
pub struct Preview {
    pub rich: Rich,
    pub image: Option<Arc<gpui::RenderImage>>,
    pub paths: Vec<String>,
    pub formats: Vec<&'static str>,
    pub truncated: bool,
}

/// The decoder releases the file before an optional private extraction is
/// dropped. Scrubbing an archived video never creates a permanent copy.
pub struct MovieSession {
    pub movie: media::Movie,
    _extraction: Option<tempfile::TempDir>,
}

struct Part {
    rowid: i64,
    path: String,
    size: u64,
    modified: u64,
    archived: bool,
}

pub fn display_image(image: image::DynamicImage) -> Arc<gpui::RenderImage> {
    let mut rgba = image.into_rgba8();
    // RenderImage expects BGRA. The D3D texture is uploaded without conversion.
    for px in rgba.pixels_mut() {
        px.0.swap(0, 2);
    }
    Arc::new(gpui::RenderImage::new([image::Frame::new(rgba)]))
}

fn configure(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::from_secs(4))?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-8192;")?;
    db.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    Ok(())
}

fn validate(db: &Connection, prefix: &str) -> Result<()> {
    let id: i64 = db.query_row(&format!("PRAGMA {prefix}.application_id"), [], |r| r.get(0))?;
    let version: i64 = db.query_row(&format!("PRAGMA {prefix}.user_version"), [], |r| r.get(0))?;
    ensure!(id == APP_ID, tr::not_backup());
    ensure!(
        version == SCHEMA,
        "{} ({version})",
        tr::pick("不支持这个数据库版本", "Unsupported database version")
    );
    Ok(())
}

fn name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or(path)
}

impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let db = Connection::open(root.join("history.sqlite3"))?;
        configure(&db)?;
        let id: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        if id == 0 {
            let n: i64 = db.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE type='table'",
                [],
                |r| r.get(0),
            )?;
            ensure!(n == 0, tr::foreign_db());
            db.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; BEGIN IMMEDIATE;")?;
            db.pragma_update(None, "application_id", APP_ID)?;
            db.pragma_update(None, "user_version", SCHEMA)?;
            db.execute_batch(SCHEMA_SQL)?;
            db.execute_batch("COMMIT")?;
        }
        validate(&db, "main")?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA secure_delete=FAST;
            PRAGMA journal_size_limit=16777216; DELETE FROM entries WHERE removed IS NOT NULL;",
        )?;
        Ok(Self {
            db,
            root: root.to_owned(),
        })
    }

    pub fn reader(root: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(
            root.join("history.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        configure(&db)?;
        validate(&db, "main")?;
        Ok(Self {
            db,
            root: root.to_owned(),
        })
    }

    pub fn settings(&self) -> Result<Settings> {
        let v: Option<String> = self
            .db
            .query_row(
                "SELECT value FROM preferences WHERE name='settings'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let mut settings = match v {
            Some(s) => serde_json::from_str(&s)?,
            None => Settings::default(),
        };
        settings.history_limit = settings.history_limit.clamp(1, 10_000);
        settings.file_limit_mb = settings.file_limit_mb.min(512);
        Ok(settings)
    }

    pub fn save_settings(&self, value: &Settings) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO preferences VALUES ('settings',?1)",
            [serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn page(&self, query: Query) -> Result<Page> {
        // Use one read snapshot for the list and footer even during a capture.
        let tx = self.db.unchecked_transaction()?;
        let page = self.page_in_snapshot(query)?;
        tx.commit()?;
        Ok(page)
    }

    pub fn interrupt_search(&self) -> rusqlite::InterruptHandle {
        self.db.get_interrupt_handle()
    }

    fn page_in_snapshot(&self, query: Query) -> Result<Page> {
        let predicate = match query.filter {
            Filter::All => "1",
            Filter::Stars => "starred=1",
            Filter::Text => "kind IN (0,1)",
            Filter::Links => "kind=2",
            Filter::Images => "kind=3",
            Filter::Videos => "kind=4",
            Filter::Files => "kind=5",
        };
        // v1 uses two literal placeholders for whitespace-only text. Only look
        // up the body for those ambiguous titles so a user who copied the
        // exact same words still sees their own text in every language.
        let mut sql = format!("SELECT id,kind,
            CASE WHEN kind IN (0,1) AND title IN ('空白文本','富文本片段')
                 AND EXISTS(SELECT 1 FROM bodies WHERE entry=entries.id AND instr(text,entries.title)=0)
                 THEN '' ELSE title END,
            detail,source,copied,starred,has_thumb,can_plain,nfiles,archived,bytes,copies
            FROM entries WHERE removed IS NULL AND {predicate}");
        let terms = query
            .text
            .split_whitespace()
            .take(8)
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        for (index, term) in terms.iter().enumerate() {
            let i = index + 1;
            // English type names also find pre-0.1.4 clips without rebuilding
            // existing databases or changing what a search means on switch.
            let kind = match term.as_str() {
                "text" => "kind IN (0,1) OR ",
                "rich" => "kind=1 OR ",
                "link" | "links" => "kind=2 OR ",
                "image" | "images" => "kind=3 OR ",
                "video" | "videos" => "kind=4 OR ",
                "file" | "files" => "kind=5 OR ",
                _ => "",
            };
            sql.push_str(&format!(" AND ({kind}instr(lower(source),?{i}) OR EXISTS(SELECT 1 FROM searchable WHERE entry=entries.id AND instr(content,?{i})))"));
        }
        sql.push_str(" ORDER BY copied DESC,id DESC");
        let mut stmt = self.db.prepare_cached(&sql)?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(terms), |r| {
                Ok(Row {
                    id: r.get(0)?,
                    kind: Kind::from_code(r.get(1)?).unwrap_or(Kind::Text),
                    title: r.get(2)?,
                    detail: r.get(3)?,
                    source: r.get(4)?,
                    copied: r.get(5)?,
                    starred: r.get(6)?,
                    has_thumb: r.get(7)?,
                    can_plain: r.get(8)?,
                    files: r.get(9)?,
                    archived: r.get(10)?,
                    bytes: r.get(11)?,
                    copies: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let stats = self.db.query_row("SELECT count(*),coalesce(sum(starred),0),coalesce(sum(nfiles-archived),0),coalesce(sum(bytes),0) FROM entries WHERE removed IS NULL", [], |r|
            Ok(Stats {total:r.get(0)?,stars:r.get(1)?,references:r.get(2)?,bytes:r.get(3)?}))?;
        Ok(Page { query, rows, stats })
    }

    pub fn star(&self, id: i64) -> Result<()> {
        self.db.execute(
            "UPDATE entries SET starred=1-starred WHERE id=?1 AND removed IS NULL",
            [id],
        )?;
        Ok(())
    }

    pub fn remove(&self, id: Option<i64>, token: i64) -> Result<usize> {
        // None is the confirmed "clear unstarred" command.
        Ok(self.db.execute(
            "UPDATE entries SET removed=?1 WHERE removed IS NULL AND
            ((?2 IS NULL AND starred=0) OR id=?2)",
            params![token, id],
        )?)
    }

    pub fn undo(&self, token: i64) -> Result<()> {
        self.db
            .execute("UPDATE entries SET removed=NULL WHERE removed=?1", [token])?;
        Ok(())
    }

    pub fn purge(&self, before: i64) -> Result<()> {
        if self
            .db
            .execute("DELETE FROM entries WHERE removed<=?1", [before])?
            > 0
        {
            self.db
                .execute_batch("PRAGMA incremental_vacuum(512); PRAGMA wal_checkpoint(PASSIVE);")?;
        }
        Ok(())
    }
}
