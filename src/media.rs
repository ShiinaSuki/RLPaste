use crate::i18n as tr;
use crate::model::{Kind, MAX_FORMAT_BYTES, MIB, RawClip};
use anyhow::{Context, Result, ensure};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, codecs::bmp::BmpDecoder,
};
use std::{
    fs,
    io::Cursor,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};
use windows::{
    Storage::{
        FileProperties::{ThumbnailMode, ThumbnailOptions, ThumbnailType},
        StorageFile,
        Streams::DataReader,
    },
    core::HSTRING,
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW,
    },
    System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalFile {
    pub size: u64,
    pub modified: u64,
    pub regular: bool,
}

pub fn local_file(path: &str) -> Option<LocalFile> {
    inspect_path(path, false)
}

/// Removable media is allowed only when the user explicitly opens a file.
pub fn file_for_open(path: &str) -> Option<LocalFile> {
    inspect_path(path, true)
}

fn inspect_path(path: &str, removable: bool) -> Option<LocalFile> {
    // Avoid opening remote shares, device names, cloud placeholders or junctions
    // just because a program placed a path on the clipboard.
    let bytes = path.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
        || path[2..].contains([':', '\0'])
    {
        return None;
    }
    let root = [bytes[0] as u16, b':' as u16, b'\\' as u16, 0];
    let drive = unsafe { GetDriveTypeW(root.as_ptr()) };
    if !(drive == DRIVE_FIXED || removable && drive == DRIVE_REMOVABLE) {
        return None;
    }
    let mut current = PathBuf::new();
    let mut file = None;
    for part in Path::new(path).components() {
        if matches!(part, Component::ParentDir) {
            return None;
        }
        current.push(part);
        if let Component::Normal(name) = part {
            if !safe_leaf(&name.to_string_lossy()) {
                return None;
            }
            let meta = fs::symlink_metadata(&current).ok()?;
            if meta.file_attributes()
                & (FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_REPARSE_POINT
                    | FILE_ATTRIBUTE_RECALL_ON_OPEN
                    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
                != 0
            {
                return None;
            }
            file = Some(LocalFile {
                size: meta.file_size(),
                modified: meta.last_write_time(),
                regular: meta.is_file(),
            });
        }
    }
    file
}

pub fn safe_leaf(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name
            .chars()
            .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
    {
        return false;
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    !["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|n| {
            n.chars().count() == 1 && n.contains(|c: char| c.is_ascii_digit() || "¹²³".contains(c))
        })
    })
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(24_576);
    limits.max_image_height = Some(24_576);
    limits.max_alloc = Some((192 * MIB) as u64);
    limits
}

pub fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    ensure!(bytes.len() <= MAX_FORMAT_BYTES, tr::image_large());
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(limits());
    Ok(reader.decode()?)
}

pub fn decode_dib(bytes: &[u8]) -> Result<DynamicImage> {
    ensure!(
        (12..=MAX_FORMAT_BYTES).contains(&bytes.len()),
        tr::bad_dib()
    );
    let mut decoder = BmpDecoder::new_without_file_header(Cursor::new(bytes))?;
    decoder.set_limits(limits())?;
    ensure!(
        decoder.total_bytes() <= (192 * MIB) as u64,
        tr::image_large()
    );
    Ok(DynamicImage::from_decoder(decoder)?)
}

pub fn encode_png(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    image.write_to(&mut buf, ImageFormat::Png)?;
    Ok(buf.into_inner())
}

// CF_DIB is a BMP without the 14 byte file header. Generate this fallback
// for apps such as Paint that don't read the registered PNG format.
pub fn encode_dib(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut bmp = Cursor::new(Vec::new());
    let mut rgb = image.to_rgba8();
    for px in rgb.pixels_mut() {
        let a = u16::from(px[3]);
        for c in &mut px.0[..3] {
            *c = ((u16::from(*c) * a + 255 * (255 - a) + 127) / 255) as u8;
        }
    }
    DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(rgb).to_rgb8())
        .write_to(&mut bmp, ImageFormat::Bmp)?;
    let mut bytes = bmp.into_inner();
    ensure!(bytes.len() > 14, tr::bitmap_failure());
    bytes.drain(..14);
    Ok(bytes)
}

pub fn decode_clip(clip: &RawClip) -> Result<DynamicImage> {
    if !clip.png.is_empty()
        && let Ok(image) = decode(&clip.png)
    {
        return Ok(image);
    }
    decode_dib(&clip.dib)
}

pub fn limit_image(image: &DynamicImage, size: u32) -> DynamicImage {
    if image.width() <= size && image.height() <= size {
        image.clone()
    } else {
        image.thumbnail(size, size)
    }
}

fn shell_thumbnail(path: &str, size: u32) -> Result<DynamicImage> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let thumb = file
        .GetThumbnailAsync(
            ThumbnailMode::SingleItem,
            size,
            ThumbnailOptions::ResizeThumbnail,
        )?
        .join()?;
    ensure!(thumb.Type()? == ThumbnailType::Image, tr::no_cover());
    let len = thumb.Size()?;
    ensure!(len > 0 && len <= (8 * MIB) as u64, tr::bad_thumbnail());
    let reader = DataReader::CreateDataReader(&thumb.GetInputStreamAt(0)?)?;
    let count = reader.LoadAsync(len as u32)?.join()?;
    let mut bytes = vec![0; count as usize];
    reader.ReadBytes(&mut bytes)?;
    decode(&bytes)
}

/// The shell can have thumbnails disabled or return an icon for a real movie.
/// Decode a frame with the system video codec instead of requiring FFmpeg.
pub struct Movie {
    composition: windows::Media::Editing::MediaComposition,
    ticks: i64,
    dimensions: (u32, u32),
}

impl Movie {
    pub fn duration(&self) -> f32 {
        self.ticks as f32 / 10_000_000.
    }

    pub fn open(path: &str) -> Result<Self> {
        use windows::Media::Editing::{MediaClip, MediaComposition};
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        let clip = MediaClip::CreateFromFileAsync(&file)?.join()?;
        let props = clip.GetVideoEncodingProperties()?;
        let dimensions = (props.Width()?, props.Height()?);
        let ticks = clip.OriginalDuration()?.Duration;
        ensure!(
            ticks > 0 && dimensions.0 > 0 && dimensions.1 > 0,
            tr::bad_stream()
        );
        let composition = MediaComposition::new()?;
        composition.Clips()?.Append(&clip)?;
        Ok(Self {
            composition,
            ticks,
            dimensions,
        })
    }

    pub fn at(&self, fraction: f32, edge: u32) -> Result<DynamicImage> {
        use windows::{Foundation::TimeSpan, Media::Editing::VideoFramePrecision};
        let scale = (edge as f64 / self.dimensions.0.max(self.dimensions.1) as f64).min(1.);
        let w = ((self.dimensions.0 as f64 * scale) as i32 & !1).max(2);
        let h = ((self.dimensions.1 as f64 * scale) as i32 & !1).max(2);
        let instant = TimeSpan {
            Duration: ((self.ticks as f64 * fraction.clamp(0., 1.) as f64) as i64)
                .min((self.ticks - 100_000).max(0)),
        };
        let stream = self
            .composition
            .GetThumbnailAsync(instant, w, h, VideoFramePrecision::NearestFrame)?
            .join()?;
        let len = stream.Size()?;
        ensure!(len > 0 && len <= 8 * MIB as u64, tr::frame_error());
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        let count = reader.LoadAsync(len as u32)?.join()?;
        let mut bytes = vec![0; count as usize];
        reader.ReadBytes(&mut bytes)?;
        decode(&bytes)
    }
}

pub fn file_preview(path: &str, kind: Kind, size: u32) -> Result<DynamicImage> {
    let info = local_file(path).context(tr::local_only())?;
    ensure!(info.regular, tr::no_folder_preview());
    if kind == Kind::Video
        && let Ok(cover) = Movie::open(path).and_then(|movie| movie.at(0.17, size))
    {
        return Ok(cover);
    }
    if kind == Kind::Image
        && info.size <= MAX_FORMAT_BYTES as u64
        && let Ok(mut reader) = ImageReader::open(path).and_then(|r| r.with_guessed_format())
    {
        reader.limits(limits());
        if let Ok(image) = reader.decode() {
            return Ok(image);
        }
    }
    shell_thumbnail(path, size)
}

pub fn describe_video(path: &str) -> Result<String> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let info = file.Properties()?.GetVideoPropertiesAsync()?.join()?;
    let seconds = info.Duration()?.Duration / 10_000_000;
    let seconds = seconds.max(0);
    let duration = if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    };
    Ok(format!(
        "{duration} · {} × {}",
        info.Width()?,
        info.Height()?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    #[test]
    fn dib_roundtrip_handles_padding_and_alpha() {
        let mut image = image::RgbaImage::from_pixel(3, 2, image::Rgba([4, 20, 33, 255]));
        image.put_pixel(2, 1, image::Rgba([0, 0, 0, 0]));
        let dib = encode_dib(&DynamicImage::ImageRgba8(image)).unwrap();
        let decoded = decode_dib(&dib).unwrap();
        assert_eq!(decoded.dimensions(), (3, 2));
        assert_eq!(decoded.get_pixel(0, 0).0, [4, 20, 33, 255]);
        assert_eq!(decoded.get_pixel(2, 1).0, [255; 4]);
        assert!(decode_dib(&[0; 100]).is_err());
    }
    #[test]
    fn skip_network_and_reserved_names() {
        assert_eq!(local_file(r"\\malicious\share\file"), None);
        assert_eq!(local_file(r"\\.\PhysicalDrive0"), None);
        for bad in [
            "..",
            "dir\\x.txt",
            "con.txt",
            "conin$",
            "COM1",
            "a:ads",
            "A.",
            "nul ",
        ] {
            assert!(!safe_leaf(bad), "{bad}");
        }
        assert!(safe_leaf("夜景合辑.mp4"));
    }
}
