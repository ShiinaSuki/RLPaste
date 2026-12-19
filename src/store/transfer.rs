use super::*;
use anyhow::Context;
use std::fs::File;
use tempfile::Builder;

impl Store {
    /// Write to a new, same-directory staging file, validate it, then replace
    /// the requested destination. Never export uncommitted WAL sidecars or trash.
    pub fn export(&self, path: &Path) -> Result<()> {
        let parent = path.parent().context(tr::backup_path())?;
        let live = self.root.join("history.sqlite3");
        if path.exists() {
            ensure!(
                fs::canonicalize(path)? != fs::canonicalize(&live)?,
                tr::choose_other()
            );
        }
        if fs::canonicalize(parent)? == fs::canonicalize(&self.root)? {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            ensure!(!name.starts_with("history.sqlite3"), tr::overwrite_db());
        }
        let stage = Builder::new()
            .prefix(".rlpaste-")
            .suffix(".tmp")
            .tempfile_in(parent)?
            .into_temp_path();
        self.db.backup("main", &stage, None)?;
        {
            let copy = Connection::open(&stage)?;
            configure(&copy)?;
            copy.execute_batch(
                "PRAGMA journal_mode=DELETE; PRAGMA secure_delete=ON;
                DELETE FROM entries WHERE removed IS NOT NULL; VACUUM;",
            )?;
            validate(&copy, "main")?;
            let ok: String = copy.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
            ensure!(ok == "ok", tr::verify_error());
        }
        File::options().write(true).open(&stage)?.sync_all()?;
        stage.persist(path)?;
        Ok(())
    }

    pub fn import(&mut self, path: &Path) -> Result<usize> {
        ensure!(path.is_file(), tr::missing_backup());
        ensure!(
            fs::canonicalize(path)? != fs::canonicalize(self.root.join("history.sqlite3"))?,
            tr::merge_self()
        );
        let mut uri = url::Url::from_file_path(fs::canonicalize(path)?)
            .map_err(|_| anyhow::anyhow!(tr::bad_path()))?;
        uri.set_query(Some("mode=ro"));
        self.db
            .execute("ATTACH DATABASE ?1 AS incoming", [uri.as_str()])?;
        let result = self.merge_attached();
        let detach = self.db.execute_batch("DETACH DATABASE incoming");
        let count = result?;
        detach?;
        Ok(count)
    }

    fn merge_attached(&mut self) -> Result<usize> {
        let tx = self.db.transaction()?;
        validate(&tx, "incoming")?;
        let ok: String = tx.query_row("PRAGMA incoming.quick_check(1)", [], |r| r.get(0))?;
        ensure!(ok == "ok", tr::corrupt_backup());
        let tables:i64 = tx.query_row("SELECT count(*) FROM incoming.sqlite_schema WHERE type='table'
            AND name IN ('entries','bodies','attachments','searchable','preferences') AND sql NOT LIKE 'CREATE VIRTUAL%'", [], |r| r.get(0))?;
        ensure!(tables == 5, tr::bad_schema());
        let bad:bool = tx.query_row("SELECT EXISTS(
            SELECT 1 FROM incoming.entries e
            LEFT JOIN incoming.bodies b ON b.entry=e.id
            LEFT JOIN incoming.searchable s ON s.entry=e.id
            WHERE e.removed IS NULL AND (b.entry IS NULL OR s.entry IS NULL OR length(e.fingerprint)!=32
            OR length(e.title)>4096 OR length(e.source)>1024 OR length(e.detail)>4096 OR length(b.thumb)>8388608
            OR length(CAST(b.text AS BLOB))>8388608 OR length(b.png)+length(b.dib)+length(b.html)+length(b.rtf)>100663296
            OR e.nfiles!=(SELECT count(*) FROM incoming.attachments a WHERE a.entry=e.id)
            OR e.archived!=(SELECT count(*) FROM incoming.attachments a WHERE a.entry=e.id AND a.contents IS NOT NULL)))", [], |r|r.get(0))?;
        ensure!(!bad, tr::incomplete_backup());
        let bad_path:bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM incoming.attachments WHERE
            length(path) NOT BETWEEN 1 AND 32767 OR instr(path,char(0))>0 OR size<0 OR (contents IS NOT NULL AND length(contents)!=size))", [], |r|r.get(0))?;
        ensure!(!bad_path, tr::bad_file_info());
        // A matching path-only entry can be upgraded without replacing any
        // existing local bytes. Count only newly inserted entries as imports.
        tx.execute_batch("CREATE TEMP TABLE upgrades AS
            SELECT a.id AS local_id, a.entry AS local_entry, b.id AS other_id, a.size AS bytes
            FROM incoming.entries src JOIN main.entries dst ON dst.fingerprint=src.fingerprint
            JOIN main.attachments a ON a.entry=dst.id
            JOIN incoming.attachments b ON b.entry=src.id AND b.position=a.position
            WHERE src.removed IS NULL AND dst.removed IS NULL AND a.contents IS NULL AND b.contents IS NOT NULL
              AND a.path=b.path AND a.size=b.size AND a.modified=b.modified;
            UPDATE main.attachments SET contents=(SELECT b.contents FROM incoming.attachments b
                JOIN upgrades u ON u.other_id=b.id WHERE u.local_id=main.attachments.id)
                WHERE id IN (SELECT local_id FROM upgrades);
            UPDATE main.entries SET archived=archived+(SELECT count(*) FROM upgrades WHERE local_entry=main.entries.id),
                bytes=bytes+(SELECT sum(bytes) FROM upgrades WHERE local_entry=main.entries.id)
                WHERE id IN (SELECT local_entry FROM upgrades);
            DROP TABLE upgrades;")?;
        // Keep all local data and preferences. Only new fingerprints are copied.
        // Map by fingerprint, never by foreign row IDs or user-controlled SQL.
        tx.execute_batch("CREATE TEMP TABLE to_add (old_id INTEGER PRIMARY KEY, fingerprint BLOB UNIQUE NOT NULL);
            INSERT INTO to_add SELECT e.id,e.fingerprint FROM incoming.entries e WHERE removed IS NULL
            AND NOT EXISTS(SELECT 1 FROM main.entries m WHERE m.fingerprint=e.fingerprint);
            UPDATE main.entries SET starred=1 WHERE fingerprint IN (SELECT fingerprint FROM incoming.entries WHERE starred=1 AND removed IS NULL);")?;
        let count = tx.execute("INSERT INTO main.entries (fingerprint,kind,title,detail,source,copied,starred,copies,bytes,has_thumb,can_plain,nfiles,archived)
            SELECT e.fingerprint,kind,title,detail,source,copied,starred,copies,bytes,has_thumb,can_plain,nfiles,archived FROM incoming.entries e
            JOIN to_add t ON t.old_id=e.id ORDER BY e.id", [])?;
        tx.execute_batch("INSERT INTO main.bodies
                SELECT e.id,b.thumb,b.text,b.html,b.rtf,b.png,b.dib,b.dib_v5 FROM incoming.bodies b
                JOIN to_add t ON t.old_id=b.entry JOIN main.entries e ON e.fingerprint=t.fingerprint;
            INSERT INTO main.searchable
                SELECT e.id,s.content FROM incoming.searchable s JOIN to_add t ON t.old_id=s.entry
                JOIN main.entries e ON e.fingerprint=t.fingerprint;
            INSERT INTO main.attachments (entry,position,path,size,modified,contents)
                SELECT e.id,a.position,a.path,a.size,a.modified,a.contents FROM incoming.attachments a
                JOIN to_add t ON t.old_id=a.entry JOIN main.entries e ON e.fingerprint=t.fingerprint;
            DROP TABLE to_add;")?;
        tx.commit()?;
        Ok(count)
    }
}
