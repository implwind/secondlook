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
    pub alpha: Option<Vec<u16>>,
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
    Rgba8 {
        w: u32,
        h: u32,
        data: Vec<u8>,
    },
    Rgb16 {
        w: u32,
        h: u32,
        data: Vec<u16>,
    },
    Rgba16 {
        w: u32,
        h: u32,
        data: Vec<u16>,
    },
}

impl HiImage {
    pub fn bit_depth(&self) -> u16 {
        match self {
            Self::Rgb8 { .. } | Self::Rgba8 { .. } => 8,
            Self::Rgb16 { .. } | Self::Rgba16 { .. } => 16,
        }
    }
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

fn decode_raw16_frame(path: &Path) -> Result<HiFrame16, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("не удалось прочитать файл: {e}"))?;
    let raw = fcs_raw::decode(&bytes).map_err(|e| format!("RAW: {e}"))?;
    let partial = raw.partial;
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
        alpha: None,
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
    let (rgb, alpha) = match decoded.pixels {
        heif_oxide::Pixels::Rgb16(v) => (v, None),
        heif_oxide::Pixels::Rgba16(v) => {
            let rgb = rgba16_to_rgb16_parallel(&v, pixels);
            let alpha: Vec<u16> = v.par_chunks_exact(4).map(|i| i[3]).collect();
            (rgb, Some(alpha))
        }
        heif_oxide::Pixels::Rgb8(v) => (expand_u8_to_u16_parallel(&v), None),
        heif_oxide::Pixels::Rgba8(v) => {
            let mut out = vec![0u16; pixels * 3];
            out.par_chunks_exact_mut(3)
                .zip(v.par_chunks_exact(4))
                .for_each(|(o, i)| {
                    o[0] = i[0] as u16 * 257;
                    o[1] = i[1] as u16 * 257;
                    o[2] = i[2] as u16 * 257;
                });
            let alpha: Vec<u16> = v.par_chunks_exact(4).map(|i| i[3] as u16 * 257).collect();
            (out, Some(alpha))
        }
    };
    Ok(HiFrame16 {
        w,
        h,
        rgb,
        alpha,
        partial: false,
        bits: meta_bits.max(buf_bits).max(8),
    })
}

struct StdHi16 {
    w: u32,
    h: u32,
    data: Vec<u16>,
    channels: usize,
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

    let (mut data, channels, bits): (Vec<u16>, usize, u16) = match dyn_img {
        DynamicImage::ImageRgb16(buf) => (buf.into_raw(), 3usize, 16u16),
        DynamicImage::ImageRgba16(buf) => (buf.into_raw(), 4usize, 16u16),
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
            (out, 3, 16)
        }
        DynamicImage::ImageLumaA16(buf) => {
            let v = buf.into_raw();
            let mut out = vec![0u16; pixels * 4];
            out.par_chunks_exact_mut(4)
                .zip(v.par_chunks_exact(2))
                .for_each(|(o, i)| {
                    o[0] = i[0];
                    o[1] = i[0];
                    o[2] = i[0];
                    o[3] = i[1];
                });
            (out, 4, 16)
        }
        DynamicImage::ImageRgb32F(buf) => {
            let v = buf.into_raw();
            let out: Vec<u16> = v.par_iter().map(|&f| linear_f32_to_srgb_u16(f)).collect();
            (out, 3, 16)
        }
        DynamicImage::ImageRgba32F(buf) => {
            let v = buf.into_raw();
            let mut out = vec![0u16; pixels * 4];
            out.par_chunks_exact_mut(4)
                .zip(v.par_chunks_exact(4))
                .for_each(|(o, i)| {
                    o[0] = linear_f32_to_srgb_u16(i[0]);
                    o[1] = linear_f32_to_srgb_u16(i[1]);
                    o[2] = linear_f32_to_srgb_u16(i[2]);
                    o[3] = (i[3].clamp(0.0, 1.0) * 65535.0).round() as u16;
                });
            (out, 4, 16)
        }
        other => {
            let has_alpha = matches!(
                &other,
                DynamicImage::ImageRgba8(_) | DynamicImage::ImageLumaA8(_)
            );
            if has_alpha {
                let rgba8 = other.to_rgba8();
                (expand_u8_to_u16_parallel(&rgba8.into_raw()), 4, 8)
            } else {
                let rgb8 = other.to_rgb8();
                (expand_u8_to_u16_parallel(&rgb8.into_raw()), 3, 8)
            }
        }
    };

    if let Some(ic) = icc {
        if channels == 4 {
            let mut rgb_only = vec![0u16; pixels * 3];
            rgb_only
                .par_chunks_exact_mut(3)
                .zip(data.par_chunks_exact(4))
                .for_each(|(o, i)| {
                    o[0] = i[0];
                    o[1] = i[1];
                    o[2] = i[2];
                });
            crate::icc::to_srgb_in_place(&ic, &mut rgb_only, w, h);
            data.par_chunks_exact_mut(4)
                .zip(rgb_only.par_chunks_exact(3))
                .for_each(|(d, r)| {
                    d[0] = r[0];
                    d[1] = r[1];
                    d[2] = r[2];
                });
        } else {
            crate::icc::to_srgb_in_place(&ic, &mut data, w, h);
        }
    }

    Ok(StdHi16 {
        w,
        h,
        data,
        channels,
        bits,
    })
}

pub fn decode_hi_frame16(path: &Path) -> Result<HiFrame16, String> {
    if is_raw_path(path) {
        return decode_raw16_frame(path);
    }
    if is_heic_path(path) {
        return decode_heic_hi16(path);
    }
    match decode_std_hi16(path) {
        Ok(s) => {
            if s.channels == 4 {
                let pixels = (s.w as usize) * (s.h as usize);
                let mut rgb = vec![0u16; pixels * 3];
                let mut alpha = vec![0u16; pixels];
                rgb.par_chunks_exact_mut(3)
                    .zip(alpha.par_iter_mut())
                    .zip(s.data.par_chunks_exact(4))
                    .for_each(|((o, a), i)| {
                        o[0] = i[0];
                        o[1] = i[1];
                        o[2] = i[2];
                        *a = i[3];
                    });
                Ok(HiFrame16 {
                    w: s.w,
                    h: s.h,
                    rgb,
                    alpha: Some(alpha),
                    partial: false,
                    bits: s.bits,
                })
            } else {
                Ok(HiFrame16 {
                    w: s.w,
                    h: s.h,
                    rgb: s.data,
                    alpha: None,
                    partial: false,
                    bits: s.bits,
                })
            }
        }
        Err(err) => decode_raw16_frame(path).map_err(|_| err),
    }
}

fn decode_raw16_rgb(path: &Path) -> Result<HiImage, String> {
    let f = decode_raw16_frame(path)?;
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
            heif_oxide::Pixels::Rgba16(v) => HiImage::Rgba16 { w, h, data: v },
            heif_oxide::Pixels::Rgb8(v) => HiImage::Rgb8 { w, h, data: v },
            heif_oxide::Pixels::Rgba8(v) => HiImage::Rgba8 { w, h, data: v },
        });
    }
    match decode_std_hi16(path) {
        Ok(s) => {
            if s.bits >= 16 {
                if s.channels == 4 {
                    Ok(HiImage::Rgba16 {
                        w: s.w,
                        h: s.h,
                        data: s.data,
                    })
                } else {
                    Ok(HiImage::Rgb16 {
                        w: s.w,
                        h: s.h,
                        data: s.data,
                    })
                }
            } else {
                let data: Vec<u8> = s
                    .data
                    .into_par_iter()
                    .map(|v| ((v as u32 * 255 + 32767) / 65535) as u8)
                    .collect();
                if s.channels == 4 {
                    Ok(HiImage::Rgba8 { w: s.w, h: s.h, data })
                } else {
                    Ok(HiImage::Rgb8 { w: s.w, h: s.h, data })
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hi_decode_preserves_alpha_16_and_8() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir();
        let base = format!("secondlook_hi_alpha_{}_{stamp}", std::process::id());
        let p16 = dir.join(format!("{base}_16.png"));
        let p8 = dir.join(format!("{base}_8.png"));

        let raw16 = vec![
            1000u16, 2000, 3000, 12345, 4000, 5000, 6000, 54321,
        ];
        let buf16 = image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_raw(2, 1, raw16.clone())
            .expect("valid 16-bit buffer");
        let raw8 = vec![10u8, 20, 30, 77, 40, 50, 60, 201];
        let buf8 = image::RgbaImage::from_raw(2, 1, raw8.clone()).expect("valid 8-bit buffer");

        DynamicImage::ImageRgba16(buf16)
            .save_with_format(&p16, image::ImageFormat::Png)
            .expect("save 16-bit png");
        DynamicImage::ImageRgba8(buf8)
            .save_with_format(&p8, image::ImageFormat::Png)
            .expect("save 8-bit png");

        let result = (|| -> Result<_, String> {
            let hi16 = decode_hi_rgba(&p16)?;
            let hi8 = decode_hi_rgba(&p8)?;
            let std16 = decode_std_hi16(&p16)?;
            let frame16 = decode_hi_frame16(&p16)?;
            Ok((hi16, hi8, std16, frame16))
        })();

        let _ = std::fs::remove_file(&p16);
        let _ = std::fs::remove_file(&p8);

        let (hi16, hi8, std16, frame16) = result.expect("decode test images");

        assert_eq!(hi16.bit_depth(), 16);
        match hi16 {
            HiImage::Rgba16 { w, h, data } => {
                assert_eq!((w, h), (2, 1));
                assert_eq!(data, raw16);
            }
            _ => panic!("expected Rgba16 from 16-bit RGBA png"),
        }

        match hi8 {
            HiImage::Rgba8 { w, h, data } => {
                assert_eq!((w, h), (2, 1));
                assert_eq!(data, raw8);
            }
            _ => panic!("expected Rgba8 from 8-bit RGBA png"),
        }

        assert_eq!(std16.channels, 4);
        assert_eq!(std16.bits, 16);
        assert_eq!(std16.data, raw16);

        assert_eq!(frame16.alpha, Some(vec![12345u16, 54321u16]));
        assert_eq!(frame16.rgb, vec![1000, 2000, 3000, 4000, 5000, 6000]);
        assert_eq!(frame16.bits, 16);
    }
}
