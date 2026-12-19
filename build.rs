use image::codecs::ico::{IcoEncoder, IcoFrame};
use resvg::{tiny_skia, usvg};
use std::{env, fs::File, path::PathBuf};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(private_window_test)");
    println!("cargo:rerun-if-changed=assets");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let tree = usvg::Tree::from_data(include_bytes!("assets/mark.svg"), &usvg::Options::default())
        .unwrap();
    let mut icons = Vec::new();
    for size in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256] {
        let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
        let s = size as f32 / 64.;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(s, s),
            &mut pixmap.as_mut(),
        );
        let rgba = pixmap.take_demultiplied();
        icons.push(IcoFrame::as_png(&rgba, size, size, image::ExtendedColorType::Rgba8).unwrap());
    }
    IcoEncoder::new(File::create(out.join("rlpaste.ico")).unwrap())
        .encode_images(&icons)
        .unwrap();
    let tree = usvg::Tree::from_data(
        include_bytes!("assets/coast.svg"),
        &usvg::Options::default(),
    )
    .unwrap();
    let mut pixmap = tiny_skia::Pixmap::new(960, 600).unwrap();
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    pixmap.save_png(out.join("coast.png")).unwrap();
    embed_resource::compile(
        "assets/app.rc",
        embed_resource::ParamsIncludeDirs(["assets", out.to_str().unwrap()]),
    )
    .manifest_required()
    .unwrap();
}
