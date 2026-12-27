use std::path::Path;

use image::{DynamicImage, RgbaImage};

pub const STANDARD_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp"];

pub const RAW_EXTS: &[&str] = &[
    "dng",
    "cr2",
    "cr3",
    "crw",
    "nef",
    "nrw",
    "arw",
    "sr2",
    "srf",
    "raf",
    "rw2",
    "rwl",
    "orf",
    "ori",
    "pef",
    "srw",
    "mrw",
    "mdc",
    "iiq",
    "mos",
    "3fr",
    "fff",
    "dcr",
    "kdc",
    "erf",
    "mef",
    "sti",
    "x3f",
    "ari",
    "gpr",
    "lri",
];

pub struct RawDecoded {
    pub image: RgbaImage,
    pub partial: bool,
}

pub fn is_raw_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let lower = e.to_ascii_lowercase();
            RAW_EXTS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

pub fn has_supported_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let lower = e.to_ascii_lowercase();
            STANDARD_EXTS.contains(&lower.as_str()) || RAW_EXTS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

pub fn all_dialog_exts() -> Vec<&'static str> {
    STANDARD_EXTS
        .iter()
        .chain(RAW_EXTS.iter())
        .copied()
        .collect()
}

pub fn ctx_menu_exts() -> Vec<String> {
    all_dialog_exts()
        .into_iter()
        .map(|ext| format!(".{ext}"))
        .collect()
}

pub fn decode_raw_rgba(path: &Path) -> Result<RawDecoded, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("не удалось прочитать файл: {e}"))?;
    let raw = fcs_raw::decode(&bytes).map_err(|e| format!("RAW: {e}"))?;
    let partial = raw.partial;
    let orientation = raw.orientation;
    let developed = raw
        .develop()
        .map_err(|e| format!("не удалось проявить RAW: {e}"))?;
    let rgb = image::RgbImage::from_raw(
        developed.width as u32,
        developed.height as u32,
        developed.pixels,
    )
    .ok_or_else(|| "RAW: некорректный размер кадра после проявки".to_string())?;
    let mut dyn_img = DynamicImage::ImageRgb8(rgb);
    if let Some(orient) = image::metadata::Orientation::from_exif(orientation.min(8) as u8) {
        dyn_img.apply_orientation(orient);
    }
    Ok(RawDecoded {
        image: dyn_img.to_rgba8(),
        partial,
    })
}
