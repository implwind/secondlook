use std::path::Path;

use image::{DynamicImage, GenericImageView, ImageDecoder, RgbaImage};

pub const STANDARD_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "heic", "heif"];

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

pub fn is_heic_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let lower = e.to_ascii_lowercase();
            lower == "heic" || lower == "heif"
        })
        .unwrap_or(false)
}

pub fn decode_heic_rgba(path: &Path) -> Result<RgbaImage, String> {
    let decoded = heif_oxide::decode_file(path).map_err(|e| format!("HEIC: {e}"))?;
    RgbaImage::from_raw(decoded.width, decoded.height, decoded.to_rgba8())
        .ok_or_else(|| "HEIC: некорректный размер кадра после декодирования".to_string())
}

pub enum HiImage {
    Rgb8 {
        w: u32,
        h: u32,
        data: Vec<u8>,
    },
    Rgb16 {
        w: u32,
        h: u32,
        data: Vec<u16>,
    },
}

impl HiImage {
    pub fn bit_depth(&self) -> u16 {
        match self {
            Self::Rgb8 { .. } => 8,
            Self::Rgb16 { .. } => 16,
        }
    }
}

fn strip_alpha8(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity((rgba.len() / 4) * 3);
    for px in rgba.chunks_exact(4) {
        out.extend_from_slice(&px[..3]);
    }
    out
}

fn strip_alpha16(rgba: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity((rgba.len() / 4) * 3);
    for px in rgba.chunks_exact(4) {
        out.extend_from_slice(&px[..3]);
    }
    out
}

fn decode_raw16_rgb(path: &Path) -> Result<HiImage, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("не удалось прочитать файл: {e}"))?;
    let raw = fcs_raw::decode(&bytes).map_err(|e| format!("RAW: {e}"))?;
    let orientation = raw.orientation;
    let developed = raw
        .develop16()
        .map_err(|e| format!("не удалось проявить RAW в 16 бит: {e}"))?;
    let w = developed.width as u32;
    let h = developed.height as u32;
    let buf: image::ImageBuffer<image::Rgb<u16>, Vec<u16>> =
        image::ImageBuffer::from_raw(w, h, developed.pixels)
            .ok_or_else(|| "RAW: некорректный размер кадра после проявки в 16 бит".to_string())?;
    let mut dyn_img = DynamicImage::ImageRgb16(buf);
    if let Some(orient) = image::metadata::Orientation::from_exif(orientation.min(8) as u8) {
        dyn_img.apply_orientation(orient);
    }
    let (nw, nh) = dyn_img.dimensions();
    let rgba16 = dyn_img.to_rgba16();
    Ok(HiImage::Rgb16 {
        w: nw,
        h: nh,
        data: strip_alpha16(rgba16.as_raw()),
    })
}

pub fn decode_hi_rgba(path: &Path) -> Result<HiImage, String> {
    if is_raw_path(path) {
        return decode_raw16_rgb(path);
    }
    if is_heic_path(path) {
        let decoded = heif_oxide::decode_file(path).map_err(|e| format!("HEIC: {e}"))?;
        let (w, h) = (decoded.width, decoded.height);
        return Ok(match decoded.pixels {
            heif_oxide::Pixels::Rgb16(v) => HiImage::Rgb16 { w, h, data: v },
            heif_oxide::Pixels::Rgba16(v) => HiImage::Rgb16 {
                w,
                h,
                data: strip_alpha16(&v),
            },
            heif_oxide::Pixels::Rgb8(v) => HiImage::Rgb8 { w, h, data: v },
            heif_oxide::Pixels::Rgba8(v) => HiImage::Rgb8 {
                w,
                h,
                data: strip_alpha8(&v),
            },
        });
    }
    let decode_std = || -> Result<HiImage, String> {
        let reader = image::ImageReader::open(path)
            .map_err(|e| e.to_string())?
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
        let orientation = decoder.orientation().ok();
        let mut dyn_img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
        if let Some(o) = orientation {
            dyn_img.apply_orientation(o);
        }
        let (w, h) = dyn_img.dimensions();
        let is16 = matches!(
            dyn_img.color(),
            image::ColorType::L16
                | image::ColorType::La16
                | image::ColorType::Rgb16
                | image::ColorType::Rgba16
        );
        if is16 {
            let rgba16 = dyn_img.to_rgba16();
            Ok(HiImage::Rgb16 {
                w,
                h,
                data: strip_alpha16(rgba16.as_raw()),
            })
        } else {
            let rgba8 = dyn_img.to_rgba8();
            Ok(HiImage::Rgb8 {
                w,
                h,
                data: strip_alpha8(rgba8.as_raw()),
            })
        }
    };
    match decode_std() {
        Ok(img) => Ok(img),
        Err(err) => decode_raw16_rgb(path).map_err(|_| err),
    }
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
