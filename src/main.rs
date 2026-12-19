#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod media;
mod model;
mod native;
mod rich;
mod sample;
mod service;
mod shell;
mod store;
mod ui;

use anyhow::{Context, Result, bail};
use std::path::PathBuf;

fn main() {
    if let Err(e) = start() {
        eprintln!("RLPaste: {e:#}");
        native::error_dialog(&format!("RLPaste 启动失败\n{e:#}"));
    }
}

fn start() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut override_dir = None;
    let mut hidden = false;
    let mut demo = false;
    let mut sample = false;
    let mut portable = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--hidden") => hidden = true,
            Some("--demo") => {
                demo = true;
                sample = true;
            }
            Some("--demo-empty") => demo = true,
            Some("--portable") => portable = true,
            Some("--data-dir") => {
                override_dir = Some(PathBuf::from(args.next().context("缺少数据目录")?))
            }
            Some("--version") => {
                println!("RLPaste {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => bail!("未知选项 {}", arg.to_string_lossy()),
        }
    }
    let _instance = if !demo {
        let Some(guard) = shell::single_instance(hidden)? else {
            return Ok(());
        };
        Some(guard)
    } else {
        None
    };
    let temp = demo
        .then(|| tempfile::Builder::new().prefix("RLPaste-Demo-").tempdir())
        .transpose()?;
    let exe = std::env::current_exe()?;
    let folder = exe.parent().context("找不到程序目录")?;
    let root = if let Some(dir) = &temp {
        dir.path().to_owned()
    } else if let Some(dir) = override_dir {
        std::path::absolute(dir)?
    } else if portable || folder.join("portable.flag").is_file() {
        folder.join("Data")
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("找不到本地数据目录")?)
            .join("RLPaste")
    };
    let (service, rx) = service::Service::start(&root, temp, sample)?;
    ui::run(service, rx, hidden && !demo);
    Ok(())
}
