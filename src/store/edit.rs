use super::capture::{describe, digest, search_text};
use super::*;
use anyhow::Context;

impl Store {
    /// Read the original text rather than the truncated preview or list title.
    pub fn edit_source(&self, id: i64) -> Result<EditSource> {
        let source = self.db.query_row(
            "SELECT fingerprint, text, (kind=1 OR length(html)+length(rtf)+length(png)+length(dib)>0)
             FROM entries JOIN bodies ON entry=id
             WHERE id=?1 AND removed IS NULL AND nfiles=0 AND kind IN (0,1,2)",
            [id],
            |r| Ok(EditSource {
                id, fingerprint: r.get(0)?, text: r.get(1)?, copy_only: r.get(2)?,
            }),
        ).optional()?.context("记录已不存在或不支持编辑")?;
        ensure!(
            !source.text.is_empty() && !source.text.contains('\0'),
            "没有可编辑的文本"
        );
        ensure!(
            source.text.len() <= MAX_EDIT_BYTES,
            "超过 128 KB，请用系统应用打开完整文本"
        );
        Ok(source)
    }

    /// Commit metadata, content and search terms as one change. A stale editor
    /// must not overwrite another edit, a deletion, or a rich clipboard body.
    pub fn save_edit(&self, change: EditChange) -> Result<i64> {
        ensure!(!change.text.is_empty(), "请输入内容");
        ensure!(
            change.text.len() <= MAX_TEXT_BYTES && !change.text.contains('\0'),
            "文本过大或含空字符"
        );
        let tx = self.db.unchecked_transaction()?;
        let original = self.edit_source(change.id)?;
        ensure!(
            original.fingerprint == change.fingerprint,
            "原记录已更改，请重新打开"
        );
        ensure!(
            !original.copy_only || change.as_copy,
            "此记录含有其他格式，请另存为文本"
        );
        if !change.as_copy && change.text == original.text {
            return Ok(change.id);
        }
        let raw = RawClip {
            text: change.text,
            ..Default::default()
        };
        let hash = digest(&raw, &[]);
        let kind = raw.kind();
        let (title, detail, _) = describe(&raw, kind, &[]);
        let search = search_text(&raw, kind, &title, &detail);
        let duplicate: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE fingerprint=?1)",
            [hash.as_slice()],
            |row| row.get(0),
        )?;
        ensure!(!duplicate, "已有相同记录，请修改内容后再保存");
        let id = if change.as_copy {
            tx.execute(
                "INSERT INTO entries(fingerprint,kind,title,detail,source,copied,bytes,has_thumb,can_plain,nfiles)
                 VALUES(?1,?2,?3,?4,'RLPaste',?5,?6,0,1,0)",
                params![hash.as_slice(), kind as i64, title, detail, now(), raw.bytes()])?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO bodies VALUES(?1,x'',?2,x'',x'',x'',x'',0)",
                params![id, raw.text],
            )?;
            tx.execute("INSERT INTO searchable VALUES(?1,?2)", params![id, search])?;
            id
        } else {
            tx.execute(
                "UPDATE entries SET fingerprint=?1,kind=?2,title=?3,detail=?4,bytes=?5,has_thumb=0,can_plain=1
                 WHERE id=?6",
                params![hash.as_slice(), kind as i64, title, detail, raw.bytes(), change.id])?;
            tx.execute(
                "UPDATE bodies SET text=?1,thumb=x'',dib_v5=0 WHERE entry=?2",
                params![raw.text, change.id],
            )?;
            tx.execute(
                "UPDATE searchable SET content=?1 WHERE entry=?2",
                params![search, change.id],
            )?;
            change.id
        };
        tx.commit()?;
        Ok(id)
    }
}
