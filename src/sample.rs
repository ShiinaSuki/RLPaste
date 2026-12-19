//! Opt-in preview fixtures. These are never inserted into a user's database.
use crate::{model::*, store::Store};
use anyhow::Result;
use std::path::Path;

pub fn populate(db: &mut Store, root: &Path) -> Result<()> {
    let _com = crate::service::Apartment::new();
    let current = now();
    let prefs = Settings::default();
    let mut put = |raw: RawClip, app: &str, minutes: i64, star: bool| -> Result<()> {
        if let Some(id) = db.capture(raw, app, current - minutes * 60_000, &prefs)?
            && star
        {
            db.star(id)?;
        }
        Ok(())
    };
    let text = |s: &str| RawClip {
        text: s.to_owned(),
        ..Default::default()
    };
    put(text("周五下午三点，在一楼咖啡厅碰面。"), "Weixin", 0, false)?;
    put(
        text("https://www.rust-lang.org/zh-CN/learn"),
        "Chrome",
        3,
        true,
    )?;
    put(
        RawClip {
            png: include_bytes!(concat!(env!("OUT_DIR"), "/coast.png")).to_vec(),
            ..Default::default()
        },
        "SnippingTool",
        8,
        false,
    )?;
    put(RawClip {html:"<h2>山海之间 · 旅行手记</h2><p>从<em>灯塔</em>往西走，日落前可以到达海湾。</p><p><b>随身物品</b></p><ul><li>相机和备用电池</li><li>一件挡风外套</li></ul>".as_bytes().to_vec(),
        ..text("山海之间 · 旅行手记\n从灯塔往西走，日落前可以到达海湾。\n随身物品\n相机和备用电池\n一件挡风外套")},"Word",16,true)?;
    let movie = root.join("海岸 · 日落.mp4");
    std::fs::write(&movie, include_bytes!("../assets/coast.mp4"))?;
    put(
        RawClip {
            paths: vec![movie.to_string_lossy().into_owned()],
            ..Default::default()
        },
        "explorer",
        28,
        false,
    )?;
    let note = root.join("春季摄影计划.md");
    std::fs::write(&note, "# 春季摄影计划\n\n海边日落、山间晨雾和城市夜景。\n")?;
    put(
        RawClip {
            paths: vec![note.to_string_lossy().into_owned()],
            ..Default::default()
        },
        "explorer",
        35,
        false,
    )?;
    put(text("cargo run --release --locked"), "Code", 68, false)?;
    put(text("#7CE2BD"), "Figma", 90, true)?;
    put(text("https://gpui.rs/"), "msedge", 134, false)?;
    put(
        text("在海岸线的尽头，有一座很小的白色灯塔。"),
        "notepad",
        240,
        false,
    )?;
    put(
        text("☀️  明天 06:18 日出，提前半小时出门。"),
        "Weixin",
        1080,
        false,
    )?;
    Ok(())
}
