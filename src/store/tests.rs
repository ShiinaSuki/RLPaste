use super::*;
use image::GenericImageView;
use tempfile::tempdir;

fn text(s: &str) -> RawClip {
    RawClip {
        text: s.into(),
        ..Default::default()
    }
}
fn put(db: &mut Store, s: &str, at: i64) -> i64 {
    db.capture(text(s), "Editor", at, &Settings::default())
        .unwrap()
        .unwrap()
}

#[test]
fn language_upgrades_and_backup_merge_preserve_preferences_and_content() -> Result<()> {
    use crate::i18n::Language;
    let old_dir = tempdir()?;
    let mut old = Store::open(old_dir.path())?;
    old.db.execute("INSERT INTO preferences VALUES('settings', ?1)",
        [r#"{"theme":"Light","take_win_v":false,"click_action":"Copy","close_after_paste":false,"history_limit":5000}"#])?;
    let mut settings = old.settings()?;
    assert_eq!(settings.language, Language::System);
    assert_eq!(settings.theme, Theme::Light);
    assert_eq!(settings.click_action, ClickAction::Copy);
    assert!(!settings.take_win_v && !settings.close_after_paste);
    assert_eq!(settings.history_limit, 5000);
    let literal = "空白文本";
    let id = put(&mut old, literal, 1);
    old.star(id)?;
    let blank_id = put(&mut old, "    ", 2);
    let rich_id = old
        .capture(
            RawClip {
                html: b"<b>ok</b>".to_vec(),
                ..text("富文本片段")
            },
            "Word",
            3,
            &settings,
        )?
        .unwrap();
    let file = old_dir.path().join("图片   holiday.png");
    std::fs::write(
        &file,
        include_bytes!(concat!(env!("OUT_DIR"), "/coast.png")),
    )?;
    let file_id = old
        .capture(
            RawClip {
                paths: vec![file.to_string_lossy().into_owned()],
                ..Default::default()
            },
            "explorer",
            4,
            &settings,
        )?
        .unwrap();
    let before = old.page(Query::default())?;
    let row = |id| before.rows.iter().find(|r| r.id == id).unwrap();
    assert_eq!(row(id).display_title(), literal);
    assert_eq!(row(rich_id).display_title(), "富文本片段");
    assert_eq!(row(file_id).display_title(), "图片   holiday.png");
    assert!(row(blank_id).title.is_empty());
    for query in ["images", "图片", "EXPLORER image"] {
        let matches = old.page(Query {
            text: query.to_owned(),
            ..Default::default()
        })?;
        assert_eq!(matches.rows.len(), 1);
        assert_eq!(matches.rows[0].id, file_id);
    }
    settings.language = Language::English;
    old.save_settings(&settings)?;
    assert_eq!(Store::reader(old_dir.path())?.settings()?, settings);
    assert_eq!(old.recall(id, false)?.text, literal);
    assert_eq!(old.recall(blank_id, false)?.text, "    ");
    let backup = old_dir.path().join("history.rlpaste");
    old.export(&backup)?;
    let new_dir = tempdir()?;
    let mut new = Store::open(new_dir.path())?;
    let local = Settings {
        language: Language::Chinese,
        ..Default::default()
    };
    new.save_settings(&local)?;
    assert_eq!(new.import(&backup)?, 4);
    assert_eq!(new.settings()?, local);
    let imported = new.page(Query::default())?;
    assert_eq!(imported.stats.stars, 1);
    assert_eq!(imported.stats.total, 4);
    assert_eq!(
        new.recall(imported.rows.iter().find(|r| r.starred).unwrap().id, false)?
            .text,
        literal
    );
    Ok(())
}

#[test]
fn dedup_without_losing_formats_search_and_favorites() -> Result<()> {
    let dir = tempdir()?;
    let mut db = Store::open(dir.path())?;
    let a = put(&mut db, "Beijing\n今天晴", 1);
    db.star(a)?;
    put(&mut db, "other", 2);
    assert_eq!(a, put(&mut db, "Beijing\n今天晴", 3));
    let mut raw = text("Beijing\n今天晴");
    raw.html = b"<b>Beijing</b>".to_vec();
    raw.rtf = br"{\rtf1 Beijing}".to_vec();
    let rich = db
        .capture(raw.clone(), "Word", 4, &Settings::default())?
        .unwrap();
    let page = db.page(Query {
        filter: Filter::Text,
        text: "北".into(),
    })?;
    assert_eq!(page.stats.total, 3);
    assert_eq!(page.stats.stars, 1);
    assert!(page.rows.is_empty());
    let page = db.page(Query {
        filter: Filter::Text,
        text: "beiJING 晴".into(),
    })?;
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page.rows[0].id, rich);
    assert_eq!(page.rows[1].copies, 2);
    assert!(page.rows[1].starred);
    assert_eq!(db.recall(rich, false)?.html, raw.html);
    assert_eq!(db.recall(rich, false)?.rtf, raw.rtf);
    assert!(db.recall(rich, true)?.html.is_empty());
    assert_eq!(
        db.page(Query {
            filter: Filter::Stars,
            text: "EDITOR".into()
        })?
        .rows
        .len(),
        1
    );
    assert!(
        db.page(Query {
            filter: Filter::All,
            text: "%".into()
        })?
        .rows
        .is_empty()
    );
    Ok(())
}

#[test]
fn policy_limits_undo_and_reopen() -> Result<()> {
    let dir = tempdir()?;
    let mut db = Store::open(dir.path())?;
    let mut settings = Settings {
        history_limit: 2,
        ..Default::default()
    };
    let id = put(&mut db, "starred", 1);
    db.star(id)?;
    for i in 2..7 {
        db.capture(text(&format!("item{i}")), "Test", i, &settings)?;
    }
    assert_eq!(db.page(Query::default())?.stats.total, 3);
    assert!(
        db.capture(text("skip"), "KeePassXC", 10, &settings)?
            .is_none()
    );
    settings.paused = true;
    settings.close_after_paste = false;
    settings.click_action = ClickAction::Preview;
    assert!(db.capture(text("skip"), "Test", 11, &settings)?.is_none());
    db.save_settings(&settings)?;
    assert_eq!(db.remove(None, 20)?, 2);
    assert_eq!(db.page(Query::default())?.stats.total, 1);
    db.undo(20)?;
    assert_eq!(db.page(Query::default())?.stats.total, 3);
    db.remove(Some(id), 21)?;
    drop(db);
    let db = Store::open(dir.path())?;
    assert_eq!(db.settings()?, settings);
    assert_eq!(db.page(Query::default())?.stats.total, 2);
    Ok(())
}

#[test]
fn path_only_upgrades_on_recopy_or_merge_without_duplicate_entries() -> Result<()> {
    let temp = tempdir()?;
    let file = temp.path().join("行程.txt");
    fs::write(&file, "2026")?;
    let raw = RawClip {
        paths: vec![file.to_string_lossy().into_owned()],
        ..Default::default()
    };
    let mut db = Store::open(&temp.path().join("a"))?;
    let mut other = Store::open(&temp.path().join("b"))?;
    let mut prefs = Settings {
        file_limit_mb: 0,
        ..Default::default()
    };
    let id = db.capture(raw.clone(), "explorer", 1, &prefs)?.unwrap();
    other.capture(raw.clone(), "explorer", 1, &prefs)?;
    assert_eq!(db.page(Query::default())?.stats.references, 1);
    prefs.file_limit_mb = 32;
    assert_eq!(db.capture(raw.clone(), "explorer", 2, &prefs)?, Some(id));
    assert_eq!(db.capture(raw, "explorer", 3, &prefs)?, Some(id));
    let row = &db.page(Query::default())?.rows[0];
    assert_eq!(row.archived, 1);
    assert_eq!(row.copies, 3);
    let backup = temp.path().join("merge.rlpaste");
    db.export(&backup)?;
    fs::remove_file(file)?;
    assert_eq!(other.import(&backup)?, 0);
    assert_eq!(other.import(&backup)?, 0);
    let page = other.page(Query::default())?;
    assert_eq!(page.stats.references, 0);
    assert_eq!(page.rows[0].bytes, row.bytes);
    let restored = other.recall(page.rows[0].id, false)?;
    assert_eq!(fs::read_to_string(&restored.paths[0])?, "2026");
    Ok(())
}

#[test]
fn single_file_backup_merges_and_restores_missing_movie() -> Result<()> {
    let dir = tempdir()?;
    let mut db = Store::open(&dir.path().join("a"))?;
    let file = dir.path().join("夜景.mp4");
    let bytes = vec![42; 100_000];
    fs::write(&file, &bytes)?;
    let clip = RawClip {
        paths: vec![file.to_string_lossy().into_owned()],
        ..Default::default()
    };
    let id = db
        .capture(clip, "Explorer", 1, &Settings::default())?
        .unwrap();
    db.star(id)?;
    let trash = put(&mut db, "secret-deleted", 2);
    db.remove(Some(trash), 3)?;
    let backup = dir.path().join("迁移 测试 #1.rlpaste");
    db.export(&backup)?;
    assert!(
        !fs::read(&backup)?
            .windows(14)
            .any(|w| w == b"secret-deleted")
    );
    fs::remove_file(file)?;
    let mut dest = Store::open(&dir.path().join("b"))?;
    put(&mut dest, "keep", 4);
    assert_eq!(dest.import(&backup)?, 1);
    assert_eq!(dest.import(&backup)?, 0);
    let page = dest.page(Query {
        filter: Filter::Videos,
        ..Default::default()
    })?;
    assert_eq!(page.stats.total, 2);
    let row = &page.rows[0];
    assert!(row.starred);
    assert_eq!(row.archived, 1);
    let recalled = dest.recall(row.id, false)?;
    assert_eq!(fs::read(&recalled.paths[0])?, bytes);
    assert!(recalled.paths[0].ends_with("夜景.mp4"));
    assert_eq!(dest.recall(row.id, false)?.paths, recalled.paths);
    fs::write(&recalled.paths[0], vec![17; bytes.len()])?;
    let another = dest.recall(row.id, false)?;
    assert_ne!(another.paths, recalled.paths);
    assert_eq!(fs::read(&another.paths[0])?, bytes);
    assert_eq!(fs::read(&recalled.paths[0])?, vec![17; bytes.len()]);
    Ok(())
}

#[test]
fn migrated_movie_can_seek_without_source_and_temp_file_is_released() -> Result<()> {
    let _winrt = crate::service::Apartment::new();
    let dir = tempdir()?;
    let mut db = Store::open(&dir.path().join("first"))?;
    let path = dir.path().join("海滨.MP4");
    let bytes = include_bytes!("../../assets/coast.mp4");
    fs::write(&path, bytes)?;
    let raw = RawClip {
        paths: vec![path.to_string_lossy().into_owned()],
        ..Default::default()
    };
    db.capture(raw, "explorer", now(), &Settings::default())?;
    let archive = dir.path().join("test.rlpaste");
    db.export(&archive)?;
    fs::remove_file(path)?;
    let destination = dir.path().join("second");
    let mut copy = Store::open(&destination)?;
    assert_eq!(copy.import(&archive)?, 1);
    let row = copy.page(Query::default())?.rows.remove(0);
    assert!(row.has_thumb && row.archived == 1);
    let session = copy.open_movie(row.id)?;
    let start = session.movie.at(0.1, 320)?;
    let end = session.movie.at(0.85, 320)?;
    assert!(session.movie.duration() > 4.);
    assert!(start.width() == 320 && start.height() == 200);
    assert_ne!(start.get_pixel(20, 20), end.get_pixel(20, 20));
    drop(session);
    assert!(
        fs::read_dir(&destination)?
            .flatten()
            .all(|f| !f.file_name().to_string_lossy().starts_with("preview-"))
    );
    let recalled = copy.recall(row.id, false)?;
    assert_eq!(fs::read(&recalled.paths[0])?.as_slice(), bytes.as_slice());
    Ok(())
}

#[test]
fn refuse_wrong_backup_without_changing_live_history() -> Result<()> {
    let dir = tempdir()?;
    let mut db = Store::open(dir.path())?;
    put(&mut db, "keep", 1);
    let invalid = dir.path().join("other.sqlite3");
    Connection::open(&invalid)?.execute_batch("CREATE TABLE notes (id INTEGER)")?;
    assert!(db.import(&invalid).is_err());
    assert!(db.export(&dir.path().join("history.sqlite3")).is_err());
    assert_eq!(db.page(Query::default())?.stats.total, 1);
    Ok(())
}

#[test]
fn png_survives_reload_and_creates_windows_bitmap() -> Result<()> {
    let dir = tempdir()?;
    let mut db = Store::open(dir.path())?;
    let png = media::encode_png(&image::DynamicImage::new_rgba8(32, 20))?;
    let id = db
        .capture(
            RawClip {
                png: png.clone(),
                ..Default::default()
            },
            "Test",
            0,
            &Settings::default(),
        )?
        .unwrap();
    let reader = Store::reader(dir.path())?;
    assert!(reader.preview(id, Kind::Image)?.image.is_some());
    let raw = reader.recall(id, false)?;
    assert_eq!(raw.png, png);
    assert_eq!(media::decode_dib(&raw.dib)?.width(), 32);
    Ok(())
}

mod stress {
    use super::*;
    use std::time::Instant;

    #[test]
    #[ignore = "run with cargo test --release -- --ignored --nocapture"]
    fn five_thousand_records() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Store::open(dir.path())?;
        let prefs = Settings {
            history_limit: 5000,
            ..Default::default()
        };
        let start = Instant::now();
        for i in 0..5000 {
            let text = format!(
                "第 {i} 条。{}\n{}\n#case{i:04}",
                "中文测试行".repeat(8),
                "A second line containing mixed input. ".repeat(4)
            );
            db.capture(
                RawClip {
                    text,
                    ..Default::default()
                },
                if i % 2 == 0 { "Word" } else { "Editor" },
                i,
                &prefs,
            )?;
        }
        let written = start.elapsed();
        let reader = Store::reader(dir.path())?;
        let empty = reader.page(Query::default())?;
        assert_eq!(empty.rows.len(), 5000);
        for (q, expected) in [
            ("", 5000usize),
            ("测试 #case2189", 1),
            ("Word second", 2500),
            ("找不到这个词", 0),
        ] {
            let mut micros = vec![];
            for _ in 0..32 {
                let start = Instant::now();
                let result = reader.page(Query {
                    text: q.to_owned(),
                    ..Default::default()
                })?;
                micros.push(start.elapsed().as_micros());
                assert_eq!(result.rows.len(), expected);
            }
            micros.sort();
            eprintln!(
                "Query {q:?} matches {expected} / 5000: p50 {} µs, p95 {} µs",
                micros[15], micros[30]
            );
        }
        let mut times = vec![];
        for row in empty.rows.iter().step_by(17) {
            let start = Instant::now();
            let clip = reader.recall(row.id, false)?;
            times.push(start.elapsed().as_micros());
            assert!(clip.text.contains("#case"));
        }
        times.sort_unstable();
        eprintln!(
            "Inserted 5,000 clips in {written:?}. Recall p50 {} µs, p95 {} µs",
            times[times.len() / 2],
            times[times.len() * 95 / 100]
        );
        Ok(())
    }
}

fn edited(source: &EditSource, text: &str, as_copy: bool) -> EditChange {
    EditChange {
        id: source.id,
        fingerprint: source.fingerprint,
        text: text.to_owned(),
        as_copy,
    }
}

#[test]
fn edited_text_keeps_identity_updates_full_search_and_migrates() -> Result<()> {
    let dir = tempdir()?;
    let mut db = Store::open(dir.path())?;
    let original = format!("{}\r\n结尾标签", "a".repeat(MAX_PREVIEW_CHARS + 1));
    let id = put(&mut db, &original, 10);
    db.star(id)?;
    put(&mut db, &original, 20);
    let source = db.edit_source(id)?;
    assert_eq!(source.text, original);
    assert!(!source.copy_only);
    let other = put(&mut db, "其他", 30);
    assert!(db.save_edit(edited(&source, "其他", false)).is_err());
    assert!(db.save_edit(edited(&source, "", false)).is_err());
    assert_eq!(db.recall(id, false)?.text, original);
    let url = "https://example.org/新链接?x=15";
    assert_eq!(db.save_edit(edited(&source, url, false))?, id);
    assert!(db.save_edit(edited(&source, "旧编辑器", false)).is_err());
    let rows = db
        .page(Query {
            filter: Filter::Links,
            text: "example 新链接".into(),
        })?
        .rows;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(
        (row.id, row.copied, row.copies, row.bytes),
        (id, 20, 2, url.len())
    );
    assert!(row.starred);
    assert_eq!(row.source, "Editor");
    assert_eq!(row.detail, "example.org");
    assert!(
        db.page(Query {
            filter: Filter::All,
            text: "结尾标签".into()
        })?
        .rows
        .is_empty()
    );
    assert_eq!(put(&mut db, url, 40), id);
    assert_eq!(db.recall(other, false)?.text, "其他");
    let copy = db.save_edit(edited(&db.edit_source(id)?, "备忘录\n第二行", true))?;
    assert_ne!(id, copy);
    assert_eq!(db.recall(id, false)?.text, url);
    let backup = dir.path().join("edited.rlpaste");
    db.export(&backup)?;
    let mut target = Store::open(&dir.path().join("other"))?;
    assert_eq!(target.import(&backup)?, 3);
    assert_eq!(
        target
            .page(Query {
                filter: Filter::Stars,
                text: String::new()
            })?
            .rows[0]
            .title,
        url
    );
    assert_eq!(
        target
            .page(Query {
                filter: Filter::Text,
                text: "第二行".into()
            })?
            .rows
            .len(),
        1
    );
    db.remove(Some(id), 120)?;
    assert!(db.edit_source(id).is_err());
    assert!(db.prepare_open(id, OpenMode::Default, None).is_err());
    Ok(())
}

#[test]
fn editing_rich_and_mixed_links_keeps_every_original_format() -> Result<()> {
    let temp = tempdir()?;
    let mut db = Store::open(temp.path())?;
    for (i, value) in ["原文", "https://example.org"].into_iter().enumerate() {
        let raw = RawClip {
            html: "<b>原文</b>".as_bytes().into(),
            rtf: br"{\rtf1 \b test}".to_vec(),
            ..text(value)
        };
        let id = db
            .capture(raw.clone(), "Writer", 1, &Settings::default())?
            .unwrap();
        let edit = db.edit_source(id)?;
        assert!(edit.copy_only);
        assert!(db.save_edit(edited(&edit, "覆盖", false)).is_err());
        let change = format!("修改后 {i} 🍐");
        let copy = db.save_edit(edited(&edit, &change, true))?;
        let result = db.recall(copy, false)?;
        assert_eq!(result.text, change);
        assert!(result.html.is_empty() && result.rtf.is_empty());
        let original = db.recall(id, false)?;
        assert_eq!(original.text, value);
        assert_eq!(original.html, raw.html);
        assert_eq!(original.rtf, raw.rtf);
    }
    Ok(())
}

fn file_plan(plan: OpenPlan, expected: OpenMode) -> PathBuf {
    let OpenPlan::File(file, mode) = plan else {
        panic!("expected a file plan")
    };
    assert_eq!(mode, expected);
    file
}

#[test]
fn external_open_resolves_urls_text_and_full_size_png_without_launching() -> Result<()> {
    let temp = tempdir()?;
    let mut db = Store::open(temp.path())?;
    let id = put(&mut db, "  https://example.org/中文  ", 2);
    assert_eq!(
        db.prepare_open(id, OpenMode::Default, None)?,
        OpenPlan::Link("https://example.org/%E4%B8%AD%E6%96%87".into())
    );
    let content = "中文\r\n😀 <script> 以及 C:\\hello.exe";
    let text_id = put(&mut db, content, 3);
    let path = file_plan(
        db.prepare_open(text_id, OpenMode::Default, None)?,
        OpenMode::Default,
    );
    assert_eq!(path.extension().unwrap(), "txt");
    assert_eq!(fs::read_to_string(&path)?, content);
    assert_eq!(
        path,
        file_plan(
            db.prepare_open(text_id, OpenMode::Choose, None)?,
            OpenMode::Choose
        )
    );
    fs::write(&path, "用户在外部的修改")?;
    let path2 = file_plan(
        db.prepare_open(text_id, OpenMode::Default, None)?,
        OpenMode::Default,
    );
    assert_ne!(path, path2);
    assert_eq!(fs::read_to_string(&path)?, "用户在外部的修改");
    assert_eq!(fs::read_to_string(&path2)?, content);
    assert!(db.prepare_open(text_id, OpenMode::Reveal, None).is_err());
    // Even a backup with a forged link classification must never run a shell protocol.
    db.db
        .execute("UPDATE entries SET kind=2 WHERE id=?1", [text_id])?;
    assert!(db.prepare_open(text_id, OpenMode::Default, None).is_err());
    let img = image::DynamicImage::new_rgba8(960, 600);
    let shot = RawClip {
        dib: media::encode_dib(&img)?,
        ..Default::default()
    };
    let id = db
        .capture(shot, "SnippingTool", 4, &Settings::default())?
        .unwrap();
    assert!(db.edit_source(id).is_err());
    let file = file_plan(
        db.prepare_open(id, OpenMode::Choose, None)?,
        OpenMode::Choose,
    );
    assert_eq!(file.extension().unwrap(), "png");
    assert_eq!(image::open(&file)?.dimensions(), (960, 600));
    Ok(())
}

#[test]
fn external_open_picks_one_file_restores_missing_and_rejects_executables() -> Result<()> {
    let temp = tempdir()?;
    let mut db = Store::open(temp.path())?;
    let paths = [
        "会议 计划.txt",
        "海岸.mp4",
        "script.BAT",
        "link.lnk",
        "app.exe",
        "未知.bin",
    ];
    let files: Vec<String> = paths
        .iter()
        .map(|name| temp.path().join(name).to_string_lossy().into_owned())
        .collect();
    for file in &files {
        fs::write(file, b"fixture-only")?;
    }
    let id = db
        .capture(
            RawClip {
                paths: files.clone(),
                ..Default::default()
            },
            "Explorer",
            1,
            &Settings::default(),
        )?
        .unwrap();
    assert_eq!(
        db.prepare_open(id, OpenMode::Default, None)?,
        OpenPlan::Pick(files.clone())
    );
    assert!(db.prepare_open(id, OpenMode::Default, Some(6)).is_err());
    assert!(db.edit_source(id).is_err());
    let path = file_plan(
        db.prepare_open(id, OpenMode::Default, Some(0))?,
        OpenMode::Default,
    );
    assert_eq!(path, Path::new(&files[0]));
    fs::remove_file(&files[1])?;
    let restored = file_plan(
        db.prepare_open(id, OpenMode::Default, Some(1))?,
        OpenMode::Default,
    );
    assert!(restored.starts_with(temp.path().join("Restored")));
    assert_eq!(fs::read(&restored)?, b"fixture-only");
    for i in 2..files.len() {
        assert!(db.prepare_open(id, OpenMode::Default, Some(i)).is_err());
        assert!(db.prepare_open(id, OpenMode::Choose, Some(i)).is_err());
        assert!(db.prepare_open(id, OpenMode::Reveal, Some(i)).is_ok());
    }
    let id = db
        .capture(
            RawClip {
                paths: vec![files[0].clone()],
                ..Default::default()
            },
            "Explorer",
            3,
            &Settings {
                file_limit_mb: 0,
                ..Default::default()
            },
        )?
        .unwrap();
    fs::remove_file(&files[0])?;
    assert!(db.prepare_open(id, OpenMode::Default, None).is_err());
    Ok(())
}
