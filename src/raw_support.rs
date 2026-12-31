use std::path::Path;

use image::{DynamicImage, ImageDecoder, RgbaImage};
use rayon::prelude::*;

pub const STANDARD_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "jfif", "webp", "tif", "tiff", "bmp", "heic", "heif", "hif", "gif", "ico",
    "qoi", "tga", "pbm", "pam", "ppm", "pgm", "pnm", "ff", "hdr", "exr",
];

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

pub struct HiFrame16 {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u16>,
    pub partial: bool,
    pub bits: u16,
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
            lower == "heic" || lower == "heif" || lower == "hif"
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

fn rgba16_to_rgb16_parallel(rgba: &[u16], pixels: usize) -> Vec<u16> {
    let mut out = vec![0u16; pixels * 3];
    out.par_chunks_exact_mut(3)
        .zip(rgba.par_chunks_exact(4))
        .for_each(|(o, i)| {
            o[0] = i[0];
            o[1] = i[1];
            o[2] = i[2];
        });
    out
}

fn expand_u8_to_u16_parallel(src: &[u8]) -> Vec<u16> {
    src.par_iter().map(|&v| v as u16 * 257).collect()
}

fn linear_f32_to_srgb_u16(v: f32) -> u16 {
    let s = v.clamp(0.0, 1.0);
    let g = if s <= 0.0031308 {
        s * 12.92
    } else {
        1.055 * s.powf(1.0 / 2.4) - 0.055
    };
    (g * 65535.0).round().clamp(0.0, 65535.0) as u16
}

fn decode_raw16_frame(path: &Path, full_sensor: bool) -> Result<HiFrame16, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("не удалось прочитать файл: {e}"))?;
    let mut raw = fcs_raw::decode(&bytes).map_err(|e| format!("RAW: {e}"))?;
    let partial = raw.partial;
    let orientation = raw.orientation;
    if full_sensor {
        raw.crop = (0, 0, raw.active_area.2, raw.active_area.3);
    }
    let developed = raw
        .develop16()
        .map_err(|e| format!("не удалось проявить RAW в 16 бит: {e}"))?;
    let w = developed.width as u32;
    let h = developed.height as u32;
    let buf: image::ImageBuffer<image::Rgb<u16>, Vec<u16>> =
        image::ImageBuffer::from_raw(w, h, developed.pixels)
            .ok_or_else(|| "RAW: некорректный размер кадра после проявки в 16 бит".to_string())?;
    let mut dyn_img = DynamicImage::ImageRgb16(buf);
    if let Some(orient) = u8::try_from(orientation)
        .ok()
        .and_then(image::metadata::Orientation::from_exif)
    {
        dyn_img.apply_orientation(orient);
    }
    let rgb_img = dyn_img.into_rgb16();
    let (nw, nh) = (rgb_img.width(), rgb_img.height());
    Ok(HiFrame16 {
        w: nw,
        h: nh,
        rgb: rgb_img.into_raw(),
        partial,
        bits: 16,
    })
}

fn decode_heic_hi16(path: &Path) -> Result<HiFrame16, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("HEIC: не удалось прочитать файл: {e}"))?;
    let meta_bits = heif_oxide::read_metadata(&bytes)
        .ok()
        .map(|m| m.bit_depth as u16)
        .unwrap_or(8);
    let decoded = heif_oxide::decode_bytes(&bytes).map_err(|e| format!("HEIC: {e}"))?;
    let w = decoded.width;
    let h = decoded.height;
    let buf_bits = decoded.bit_depth() as u16;
    let pixels = (w as usize) * (h as usize);
    let rgb = match decoded.pixels {
        heif_oxide::Pixels::Rgb16(v) => v,
        heif_oxide::Pixels::Rgba16(v) => rgba16_to_rgb16_parallel(&v, pixels),
        heif_oxide::Pixels::Rgb8(v) => expand_u8_to_u16_parallel(&v),
        heif_oxide::Pixels::Rgba8(v) => {
            let mut out = vec![0u16; pixels * 3];
            out.par_chunks_exact_mut(3)
                .zip(v.par_chunks_exact(4))
                .for_each(|(o, i)| {
                    o[0] = i[0] as u16 * 257;
                    o[1] = i[1] as u16 * 257;
                    o[2] = i[2] as u16 * 257;
                });
            out
        }
    };
    Ok(HiFrame16 {
        w,
        h,
        rgb,
        partial: false,
        bits: meta_bits.max(buf_bits).max(8),
    })
}

struct StdHi16 {
    w: u32,
    h: u32,
    rgb: Vec<u16>,
    bits: u16,
}

fn decode_std_hi16(path: &Path) -> Result<StdHi16, String> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().ok();
    let icc = decoder.icc_profile().ok().flatten();
    let dyn_img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    let mut dyn_img = dyn_img;
    if let Some(o) = orientation {
        dyn_img.apply_orientation(o);
    }
    let (w, h) = (dyn_img.width(), dyn_img.height());
    let pixels = (w as usize) * (h as usize);

    let (mut rgb, bits) = match dyn_img {
        DynamicImage::ImageRgb16(buf) => (buf.into_raw(), 16u16),
        DynamicImage::ImageRgba16(buf) => (rgba16_to_rgb16_parallel(&buf.into_raw(), pixels), 16),
        DynamicImage::ImageLuma16(buf) => {
            let v = buf.into_raw();
            let mut out = vec![0u16; pixels * 3];
            out.par_chunks_exact_mut(3)
                .zip(v.par_iter())
                .for_each(|(o, &l)| {
                    o[0] = l;
                    o[1] = l;
                    o[2] = l;
                });
            (out, 16)
        }
        DynamicImage::ImageLumaA16(buf) => {
            let v = buf.into_raw();
            let mut out = vec![0u16; pixels * 3];
            out.par_chunks_exact_mut(3)
                .zip(v.par_chunks_exact(2))
                .for_each(|(o, i)| {
                    o[0] = i[0];
                    o[1] = i[0];
                    o[2] = i[0];
                });
            (out, 16)
        }
        DynamicImage::ImageRgb32F(buf) => {
            let v = buf.into_raw();
            let out: Vec<u16> = v.par_iter().map(|&f| linear_f32_to_srgb_u16(f)).collect();
            (out, 16)
        }
        DynamicImage::ImageRgba32F(buf) => {
            let v = buf.into_raw();
            let mut out = vec![0u16; pixels * 3];
            out.par_chunks_exact_mut(3)
                .zip(v.par_chunks_exact(4))
                .for_each(|(o, i)| {
                    o[0] = linear_f32_to_srgb_u16(i[0]);
                    o[1] = linear_f32_to_srgb_u16(i[1]);
                    o[2] = linear_f32_to_srgb_u16(i[2]);
                });
            (out, 16)
        }
        other => {
            let rgb8 = other.to_rgb8();
            let data = rgb8.into_raw();
            (expand_u8_to_u16_parallel(&data), 8)
        }
    };

    if let Some(ic) = icc {
        crate::icc::to_srgb_in_place(&ic, &mut rgb, w, h);
    }

    Ok(StdHi16 { w, h, rgb, bits })
}

pub fn decode_hi_frame16(path: &Path, full_sensor: bool) -> Result<HiFrame16, String> {
    if is_raw_path(path) {
        return decode_raw16_frame(path, full_sensor);
    }
    if is_heic_path(path) {
        return decode_heic_hi16(path);
    }
    match decode_std_hi16(path) {
        Ok(s) => Ok(HiFrame16 {
            w: s.w,
            h: s.h,
            rgb: s.rgb,
            partial: false,
            bits: s.bits,
        }),
        Err(err) => decode_raw16_frame(path, full_sensor).map_err(|_| err),
    }
}

fn decode_raw16_rgb(path: &Path) -> Result<HiImage, String> {
    let f = decode_raw16_frame(path, cfg!(feature = "pro"))?;
    Ok(HiImage::Rgb16 {
        w: f.w,
        h: f.h,
        data: f.rgb,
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
    match decode_std_hi16(path) {
        Ok(s) => {
            if s.bits >= 16 {
                Ok(HiImage::Rgb16 {
                    w: s.w,
                    h: s.h,
                    data: s.rgb,
                })
            } else {
                let data: Vec<u8> = s
                    .rgb
                    .into_iter()
                    .map(|v| ((v as u32 * 255 + 32767) / 65535) as u8)
                    .collect();
                Ok(HiImage::Rgb8 { w: s.w, h: s.h, data })
            }
        }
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
