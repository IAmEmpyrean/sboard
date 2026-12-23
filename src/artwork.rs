//! User-selected artwork is normalized to a small, content-addressed thumbnail.
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, ImageReader, Limits, RgbaImage};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};
const MAX_INPUT: u64 = 32 * 1024 * 1024;
pub const SIZE: u32 = 256;
type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn valid(name: &str) -> bool {
    name.split_once('.').is_some_and(|(hash, ext)| {
        hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && matches!(ext, "jpg" | "png")
    })
}
fn path(root: &Path, name: &str) -> Result<PathBuf> {
    if !valid(name) {
        return Err("Invalid artwork filename".into());
    }
    Ok(root.join("artwork").join(name))
}
pub fn import(root: &Path, source: &Path) -> Result<String> {
    let mut f = fs::File::open(source).map_err(err)?;
    if f.metadata().map_err(err)?.len() > MAX_INPUT {
        return Err("Image exceeds 32 MiB".into());
    }
    let mut bytes = Vec::new();
    (&mut f)
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err("Image exceeds 32 MiB".into());
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(err)?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::Bmp)
    ) {
        return Err("Select a PNG, JPEG or BMP image".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(err)?
        .resize_to_fill(SIZE, SIZE, FilterType::Lanczos3)
        .to_rgba8();
    let mut output = Vec::new();
    let ext = if image.pixels().any(|p| p[3] != 255) {
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut output), image::ImageFormat::Png)
            .map_err(err)?;
        "png"
    } else {
        let rgb = image::DynamicImage::ImageRgba8(image).to_rgb8();
        JpegEncoder::new_with_quality(&mut output, 84)
            .encode_image(&rgb)
            .map_err(err)?;
        "jpg"
    };
    let name = format!("{:x}.{ext}", Sha256::digest(&output));
    let target = path(root, &name)?;
    fs::create_dir_all(target.parent().unwrap()).map_err(err)?;
    if !target.exists() {
        // Only one artwork import worker runs at a time; temp name independent of final hash.
        let tmp = target.with_extension(format!("{}.tmp", std::process::id()));
        let result = (|| {
            use std::io::Write;
            let mut f = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&tmp)
                .map_err(err)?;
            f.write_all(&output).map_err(err)?;
            f.sync_all().map_err(err)?;
            drop(f);
            fs::rename(&tmp, &target).map_err(err)
        })();
        let _ = fs::remove_file(tmp);
        result?;
    }
    Ok(name)
}
pub fn load(root: &Path, name: &str) -> Result<RgbaImage> {
    let p = path(root, name)?;
    let file = fs::File::open(p).map_err(err)?;
    if file.metadata().map_err(err)?.len() > 512 * 1024 {
        return Err("Artwork thumbnail is oversized".into());
    }
    let mut reader = ImageReader::new(std::io::BufReader::new(file))
        .with_guessed_format()
        .map_err(err)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(SIZE);
    limits.max_image_height = Some(SIZE);
    limits.max_alloc = Some(2 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(err)?.to_rgba8();
    if image.dimensions() != (SIZE, SIZE) {
        return Err("Invalid artwork dimensions".into());
    }
    Ok(image)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn artwork_resize_compress_and_deduplicate() {
        let root = std::env::temp_dir().join(format!("sboard-artwork-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("wide.png");
        image::RgbImage::from_fn(1600, 900, |x, y| {
            image::Rgb([(x % 255) as u8, (y % 255) as u8, 50])
        })
        .save(&source)
        .unwrap();
        let name = import(&root, &source).unwrap();
        assert!(name.ends_with(".jpg"));
        assert_eq!(load(&root, &name).unwrap().dimensions(), (SIZE, SIZE));
        assert_eq!(import(&root, &source).unwrap(), name);
        assert!(fs::metadata(path(&root, &name).unwrap()).unwrap().len() < 100_000);
        assert!(load(&root, "../source.png").is_err());
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn transparent_artwork_preserved() {
        let root =
            std::env::temp_dir().join(format!("sboard-transparent-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("a.png");
        RgbaImage::from_pixel(100, 100, image::Rgba([1, 2, 3, 100]))
            .save(&source)
            .unwrap();
        let name = import(&root, &source).unwrap();
        assert!(name.ends_with(".png"));
        assert_eq!(load(&root, &name).unwrap().get_pixel(20, 20)[3], 100);
        let _ = fs::remove_dir_all(root);
    }
}
