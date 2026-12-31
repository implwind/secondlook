#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod branding;
mod clipboard_img;
mod color_picker;
mod full_res;
mod horizon;
mod glass;
mod glass_widgets;
mod icc;
mod i18n;
mod ios_widgets;
mod loading;
mod logging;
mod raw_support;
mod seg;
mod settings;
mod suggest;
mod tips;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2, pos2, vec2,
};
use image::{DynamicImage, ImageDecoder, RgbaImage};

use analysis::{
    ALERT, Feedback, INK, MUTED, accent, accent_ink_for, draw_analysis_card, draw_delta_panel,
    paint_histogram, set_accent,
};
use full_res::{CpuMipChain, HiBuf, NativeTex};
use i18n::{tr, trf};
use rayon::prelude::*;
use settings::{AppSettings, Language};
use tips::SlTip;

const MAX_PREVIEW_SIDE: u32 = 2048;
const GRAY_MAX_SIDE: u32 = 1280;
const BLUR_PYRAMID_MAX_SIDE: u32 = 420;
const GLASS_BLUR_MAX_SIDE: u32 = 768;
const DIFF_MAX_SIDE: u32 = 1024;
const MAX_PARALLEL_DECODES: usize = 3;

const SLOT_A_COLOR: Color32 = Color32::from_rgb(0x7b, 0xa7, 0xf0);
const SLOT_B_COLOR: Color32 = Color32::from_rgb(0xa2, 0x84, 0xdb);

#[derive(Clone)]
struct Shot {
    name: String,
    texture: TextureHandle,
    texture_nearest: TextureHandle,
    glass_blur: Option<Arc<glass::GlassTexture>>,
    gray: TextureHandle,
    blurs: Vec<TextureHandle>,
    clip_sh: TextureHandle,
    clip_hi: TextureHandle,
    rgba: RgbaImage,
    original_size: (u32, u32),
    source_path: PathBuf,
    feedback: Feedback,
    full_hi: Option<Arc<HiBuf>>,
    full_tex: Option<Arc<NativeTex>>,
    horizon_tilt: Option<f32>,
    straighten_deg: f32,
    clean_preview: RgbaImage,
    clean_full_hi: Option<Arc<HiBuf>>,
}

struct PairFullPart {
    key: [i32; 5],
    hi: HiBuf,
    mips: CpuMipChain,
}

struct PairPreviewMsg {
    req_id: u64,
    key: [i32; 5],
    rgba: RgbaImage,
    feedback: Feedback,
    clip_sh: RgbaImage,
    clip_hi: RgbaImage,
    gray: RgbaImage,
    glass_blur: Option<RgbaImage>,
    full_part: Option<PairFullPart>,
}

#[derive(Clone)]
struct LoupeFrame {
    tex: egui::TextureId,
    tex_near: egui::TextureId,
    draw_rect: Rect,
    uv: Rect,
    pane_rect: Rect,
    slot: usize,
}

struct DecodedShot {
    name: String,
    original_size: (u32, u32),
    preview: RgbaImage,
    glass_blur: Option<RgbaImage>,
    gray: RgbaImage,
    blurs: Vec<RgbaImage>,
    clip_masks: analysis::ClipMasks,
    source_path: PathBuf,
    feedback: Feedback,
    partial_raw: bool,
    full_hi: Option<HiBuf>,
    full_mips: Option<CpuMipChain>,
    horizon_tilt: Option<f32>,
}

#[derive(Clone)]
struct DisplayTex {
    linear: egui::TextureId,
    nearest: egui::TextureId,
    fit_tex: egui::TextureId,
    fit_w_px: f32,
    fit_h_px: f32,
    w: f32,
    h: f32,
    respect_nearest_zoom: bool,
    hi: Option<Arc<HiBuf>>,
}

struct FullEvTex {
    base_tex_id: egui::TextureId,
    key: [i32; 5],
    tex: Arc<NativeTex>,
    hi: Arc<HiBuf>,
}

struct EvPreview {
    base_tex: egui::TextureId,
    key: [i32; 5],
    tex: TextureHandle,
    tex_near: TextureHandle,
    rgba: RgbaImage,
    feedback: Feedback,
    clip_sh: TextureHandle,
    clip_hi: TextureHandle,
}

struct EvResp {
    base_tex: egui::TextureId,
    key: [i32; 5],
    rgba: RgbaImage,
    feedback: Feedback,
    clip: analysis::ClipMasks,
}

struct LevelDone {
    source_path: PathBuf,
    new_deg: f32,
    rgba: RgbaImage,
    full: Option<(HiBuf, CpuMipChain)>,
}

struct FullEvMsg {
    req_id: u64,
    base_tex_id: egui::TextureId,
    key: [i32; 5],
    data: Option<(HiBuf, CpuMipChain)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DiffKey {
    a_id: egui::TextureId,
    b_id: egui::TextureId,
    a_ptr: usize,
    b_ptr: usize,
    gain_key: u32,
    gen_key: u64,
}

struct DiffFullMsg {
    req_id: u64,
    key: DiffKey,
    data: Option<CpuMipChain>,
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smootherstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn luma_to_rgba(luma: &image::GrayImage) -> RgbaImage {
    image::DynamicImage::ImageLuma8(luma.clone()).into_rgba8()
}

struct DecodeGate {
    count: Mutex<usize>,
    cv: Condvar,
}

struct GatePermit {
    gate: Arc<DecodeGate>,
}

impl Drop for GatePermit {
    fn drop(&mut self) {
        let mut count = self.gate.count.lock().unwrap_or_else(|e| e.into_inner());
        *count = count.saturating_sub(1);
        self.gate.cv.notify_all();
    }
}

fn acquire_gate(gate: &Arc<DecodeGate>) -> GatePermit {
    let mut count = gate.count.lock().unwrap_or_else(|e| e.into_inner());
    while *count >= MAX_PARALLEL_DECODES {
        count = gate
            .cv
            .wait(count)
            .unwrap_or_else(|e| e.into_inner());
    }
    *count += 1;
    GatePermit { gate: gate.clone() }
}

fn load_oriented_rgba(path: &Path) -> Result<RgbaImage, String> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().ok();
    let icc = decoder.icc_profile().ok().flatten();
    let mut dyn_img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(orientation) = orientation {
        dyn_img.apply_orientation(orientation);
    }
    let mut rgba = dyn_img.to_rgba8();
    if let Some(ic) = icc.as_deref() {
        let (w, h) = rgba.dimensions();
        icc::to_rgba8_srgb_in_place(ic, rgba.as_mut(), w, h);
    }
    Ok(rgba)
}

fn decode_source_rgba(path: &Path) -> Result<(RgbaImage, bool), String> {
    if raw_support::is_raw_path(path) {
        let decoded_raw = raw_support::decode_raw_rgba(path)?;
        Ok((decoded_raw.image, decoded_raw.partial))
    } else if raw_support::is_heic_path(path) {
        Ok((raw_support::decode_heic_rgba(path)?, false))
    } else {
        match load_oriented_rgba(path) {
            Ok(img) => Ok((img, false)),
            Err(err) => match raw_support::decode_raw_rgba(path) {
                Ok(decoded_raw) => Ok((decoded_raw.image, decoded_raw.partial)),
                Err(_) => Err(err),
            },
        }
    }
}

fn unique_tiff_path(src: &Path) -> PathBuf {
    let parent = src.parent().unwrap_or_else(|| Path::new(""));
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".to_string());
    let first = parent.join(format!("{stem}.tif"));
    if !first.exists() {
        return first;
    }
    for n in 1..10_000u32 {
        let cand = parent.join(format!("{stem} ({n}).tif"));
        if !cand.exists() {
            return cand;
        }
    }
    parent.join(format!("{stem}_{}.tif", std::process::id()))
}

fn rgb16_vec_to_rgba16(w: u32, h: u32, rgb: &[u16], al: &[u16]) -> Vec<u16> {
    let n = ((w as usize) * (h as usize)).min(al.len()).min(rgb.len() / 3);
    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        out.extend_from_slice(&[rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2], al[i]]);
    }
    out
}

fn hi_to_dynamic(hi: raw_support::HiImage, params: &PreviewParams) -> (DynamicImage, u16) {
    use raw_support::HiImage;
    let src_bits = hi.bit_depth();
    match hi {
        HiImage::Rgb8 { w, h, data } => {
            let mut rgba = Vec::with_capacity(data.len() / 3 * 4);
            for px in data.chunks_exact(3) {
                rgba.extend_from_slice(px);
                rgba.push(255);
            }
            let mut img = RgbaImage::from_raw(w, h, rgba).unwrap_or_else(|| RgbaImage::new(w, h));
            if preview_params_active(params) {
                img = apply_preview_rgba(&img, params);
            }
            (DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(img).to_rgb8()), src_bits)
        }
        HiImage::Rgba8 { w, h, data } => {
            let mut img = RgbaImage::from_raw(w, h, data).unwrap_or_else(|| RgbaImage::new(w, h));
            if preview_params_active(params) {
                img = apply_preview_rgba(&img, params);
            }
            (DynamicImage::ImageRgba8(img), src_bits)
        }
        HiImage::Rgb16 { w, h, data } => {
            let out = if preview_params_active(params) { apply_preview_rgb16(&data, params) } else { data };
            let buf = image::ImageBuffer::<image::Rgb<u16>, Vec<u16>>::from_raw(w, h, out)
                .unwrap_or_else(|| image::ImageBuffer::new(w, h));
            (DynamicImage::ImageRgb16(buf), src_bits)
        }
        HiImage::Rgba16 { w, h, data } => {
            let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
            let mut al = Vec::with_capacity((w as usize) * (h as usize));
            for px in data.chunks_exact(4) {
                rgb.extend_from_slice(&px[..3]);
                al.push(px[3]);
            }
            let out = if preview_params_active(params) { apply_preview_rgb16(&rgb, params) } else { rgb };
            let rgba = rgb16_vec_to_rgba16(w, h, &out, &al);
            let buf = image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_raw(w, h, rgba)
                .unwrap_or_else(|| image::ImageBuffer::new(w, h));
            (DynamicImage::ImageRgba16(buf), src_bits)
        }
    }
}

fn save_tiff(dyn_img: DynamicImage, path: &Path) -> Result<(), String> {
    use tiff::encoder::colortype::{RGB16, RGB8};
    use tiff::tags::{ExtraSamples, Tag};
    let file = std::fs::File::create(path).map_err(|e| format!("TIFF: {e}"))?;
    let writer = std::io::BufWriter::new(file);
    let mut enc = tiff::encoder::TiffEncoder::new(writer)
        .map_err(|e| format!("TIFF: {e}"))?
        .with_compression(tiff::encoder::Compression::Lzw);
    let icc = icc::srgb_icc_bytes();
    match dyn_img {
        DynamicImage::ImageRgb16(buf) => {
            let (w, h) = (buf.width(), buf.height());
            let mut im = enc.new_image::<RGB16>(w, h).map_err(|e| format!("TIFF: {e}"))?;
            if let Some(ic) = icc.as_deref() {
                im.encoder().write_tag(Tag::IccProfile, ic).map_err(|e| format!("TIFF icc: {e}"))?;
            }
            im.write_data(buf.as_raw()).map_err(|e| format!("TIFF: {e}"))
        }
        DynamicImage::ImageRgba16(buf) => {
            let (w, h) = (buf.width(), buf.height());
            let mut im = enc.new_image::<RGB16>(w, h).map_err(|e| format!("TIFF: {e}"))?;
            im.extra_samples(&[ExtraSamples::UnassociatedAlpha]).map_err(|e| format!("TIFF alpha: {e}"))?;
            if let Some(ic) = icc.as_deref() {
                im.encoder().write_tag(Tag::IccProfile, ic).map_err(|e| format!("TIFF icc: {e}"))?;
            }
            im.write_data(buf.as_raw()).map_err(|e| format!("TIFF: {e}"))
        }
        DynamicImage::ImageRgba8(buf) => {
            let (w, h) = (buf.width(), buf.height());
            let mut im = enc.new_image::<RGB8>(w, h).map_err(|e| format!("TIFF: {e}"))?;
            im.extra_samples(&[ExtraSamples::UnassociatedAlpha]).map_err(|e| format!("TIFF alpha: {e}"))?;
            if let Some(ic) = icc.as_deref() {
                im.encoder().write_tag(Tag::IccProfile, ic).map_err(|e| format!("TIFF icc: {e}"))?;
            }
            im.write_data(buf.as_raw()).map_err(|e| format!("TIFF: {e}"))
        }
        other => {
            let rgb = other.to_rgb8();
            let (w, h) = (rgb.width(), rgb.height());
            let mut im = enc.new_image::<RGB8>(w, h).map_err(|e| format!("TIFF: {e}"))?;
            if let Some(ic) = icc.as_deref() {
                im.encoder().write_tag(Tag::IccProfile, ic).map_err(|e| format!("TIFF icc: {e}"))?;
            }
            im.write_data(rgb.as_raw()).map_err(|e| format!("TIFF: {e}"))
        }
    }
}

fn save_png_file(dyn_img: DynamicImage, path: &Path) -> Result<u16, String> {
    use image::ImageEncoder;
    let f = std::fs::File::create(path).map_err(|e| format!("PNG: {e}"))?;
    let mut enc = image::codecs::png::PngEncoder::new(std::io::BufWriter::new(f));
    if let Some(ic) = icc::srgb_icc_bytes() {
        let _ = enc.set_icc_profile(ic);
    }
    let bits = if matches!(dyn_img, DynamicImage::ImageRgb16(_) | DynamicImage::ImageRgba16(_)) { 16 } else { 8 };
    let res = match dyn_img {
        DynamicImage::ImageRgb16(b) => enc.write_image(bytemuck::cast_slice(b.as_raw()), b.width(), b.height(), image::ExtendedColorType::Rgb16),
        DynamicImage::ImageRgba16(b) => enc.write_image(bytemuck::cast_slice(b.as_raw()), b.width(), b.height(), image::ExtendedColorType::Rgba16),
        DynamicImage::ImageRgba8(b) => enc.write_image(b.as_raw(), b.width(), b.height(), image::ExtendedColorType::Rgba8),
        other => { let b = other.to_rgb8(); enc.write_image(b.as_raw(), b.width(), b.height(), image::ExtendedColorType::Rgb8) },
    };
    res.map(|_| bits).map_err(|e| format!("PNG: {e}"))
}


fn save_jpg_file(dyn_img: DynamicImage, path: &Path) -> Result<u16, String> {
    use image::ImageEncoder;
    let rgb = dyn_img.to_rgb8();
    let (w, h) = (rgb.width(), rgb.height());
    let f = std::fs::File::create(path).map_err(|e| format!("JPEG: {e}"))?;
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), 95);
    if let Some(ic) = icc::srgb_icc_bytes() {
        let _ = enc.set_icc_profile(ic);
    }
    enc.write_image(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8).map_err(|e| format!("JPEG: {e}"))?;
    Ok(8)
}

fn save_image(dyn_img: DynamicImage, path: &Path) -> Result<u16, String> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("png").to_ascii_lowercase();
    match ext.as_str() {
        "tif" | "tiff" => {
            let is16 = matches!(dyn_img, DynamicImage::ImageRgb16(_) | DynamicImage::ImageRgba16(_));
            let bits = if is16 { 16 } else { 8 };
            save_tiff(dyn_img, path)?;
            Ok(bits)
        }
        "jpg" | "jpeg" => save_jpg_file(dyn_img, path),
        _ => save_png_file(dyn_img, path),
    }
}fn decode_shot(path: &Path, gate: &Arc<DecodeGate>, max_tex: u32) -> Result<DecodedShot, String> {
    let _permit = acquire_gate(gate);
    let (preview, partial_raw, original_size, full_hi, full_mips) = if cfg!(feature = "pro") {
        let hf = raw_support::decode_hi_frame16(path)?;
        logging::log(&format!(
            "decode_shot hi16 {}x{} src_bits={} path={}",
            hf.w,
            hf.h,
            hf.bits,
            path.display()
        ));
        let hi = HiBuf {
            w: hf.w,
            h: hf.h,
            rgb: hf.rgb,
            alpha: hf.alpha,
        };
        let original_size = (hi.w, hi.h);
        let preview = hi.rgba8_preview(MAX_PREVIEW_SIDE);
        drop(_permit);
        let mips = CpuMipChain::from_rgb16(&hi.rgb, hi.w, hi.h, max_tex, true);
        (preview, hf.partial, original_size, Some(hi), Some(mips))
    } else {
        let (rgba, partial_raw) = decode_source_rgba(path)?;
        let original_size = rgba.dimensions();
        let preview = if original_size.0 > MAX_PREVIEW_SIDE || original_size.1 > MAX_PREVIEW_SIDE {
            let (pw, ph) = analysis::fit_within(
                original_size.0,
                original_size.1,
                MAX_PREVIEW_SIDE,
                MAX_PREVIEW_SIDE,
            );
            image::imageops::resize(&rgba, pw, ph, image::imageops::FilterType::Triangle)
        } else {
            rgba
        };
        drop(_permit);
        (preview, partial_raw, original_size, None, None)
    };
    let feedback = Feedback::from_rgba(&preview);

    let (gw, gh) = analysis::fit_within(
        preview.width(),
        preview.height(),
        GRAY_MAX_SIDE,
        GRAY_MAX_SIDE,
    );
    let luma_preview = image::imageops::grayscale(&preview);
    let gray = luma_to_rgba(&image::imageops::resize(
        &luma_preview,
        gw,
        gh,
        image::imageops::FilterType::Triangle,
    ));

    let (bw, bh) = analysis::fit_within(
        preview.width(),
        preview.height(),
        BLUR_PYRAMID_MAX_SIDE,
        BLUR_PYRAMID_MAX_SIDE,
    );
    let blur_base =
        image::imageops::resize(&luma_preview, bw, bh, image::imageops::FilterType::Triangle);
    let sigma_scale = bw.max(bh) as f32 / GRAY_MAX_SIDE as f32;
    let clip_masks = analysis::build_clip_masks(&preview);
    let blurs = [4.0, 9.0, 18.0]
        .iter()
        .map(|sigma| luma_to_rgba(&image::imageops::blur(&blur_base, *sigma * sigma_scale)))
        .collect();

    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "кадр".to_string());

    let glass_blur = if glass::is_enabled() {
        let (gw, gh) = analysis::fit_within(
            preview.width(),
            preview.height(),
            GLASS_BLUR_MAX_SIDE,
            GLASS_BLUR_MAX_SIDE,
        );
        let small =
            image::imageops::resize(&preview, gw.max(1), gh.max(1), image::imageops::FilterType::Triangle);
        Some(image::imageops::blur(&small, 1.8))
    } else {
        None
    };

    let horizon_tilt = horizon::detect_horizon_tilt(&preview);
    Ok(DecodedShot {
        name,
        original_size,
        preview,
        glass_blur,
        gray,
        blurs,
        clip_masks,
        source_path: path.to_path_buf(),
        feedback,
        partial_raw,
        full_hi,
        full_mips,
        horizon_tilt,
    })
}

enum WorkerMsg {
    Picked {
        paths: Vec<PathBuf>,
        prefer_second: bool,
    },
    Loaded {
        decoded: Box<DecodedShot>,
        slot_second: bool,
        req_id: u64,
    },
    Failed {
        path: PathBuf,
        err: String,
        panicked: bool,
    },
    ExportStarted,
    ExportDone {
        saved: Option<PathBuf>,
        bits: u16,
        fmt: String,
        err: Option<String>,
    },
    TiffConvertStarted,
    TiffConvertDone {
        ok8: usize,
        ok16: usize,
        failed: usize,
        first_err: Option<String>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompareView {
    SideBySide,
    Wipe,
    Difference,
}

#[derive(Clone, Copy)]
struct ViewTransform {
    zoom: f32,
    pan: Vec2,
}

impl Default for ViewTransform {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
        }
    }
}

impl ViewTransform {
    fn reset(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
    }

    fn apply_wheel(
        &mut self,
        ui: &egui::Ui,
        hovered: bool,
        hover_pos: Option<Pos2>,
        pane_rect: Rect,
    ) {
        if !hovered {
            return;
        }
        let factor = ui.input(|i| {
            let z = i.zoom_delta();
            if (z - 1.0).abs() > 1e-4 {
                z.clamp(0.8, 1.25)
            } else {
                let dy = i.smooth_scroll_delta.y;
                if dy.abs() > 0.01 {
                    (dy * 0.0018).exp()
                } else {
                    1.0
                }
            }
        });
        if (factor - 1.0).abs() > 1e-4 {
            let old_zoom = self.zoom;
            let new_zoom = (self.zoom * factor).clamp(1.0, 12.0);
            if let Some(ptr) = hover_pos {
                let ratio = new_zoom / old_zoom;
                self.pan = self.pan * ratio + (ptr - pane_rect.center()) * (1.0 - ratio);
            }
            self.zoom = new_zoom;
        }
    }

    fn handle_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        pane_rect: Rect,
        base_size: Vec2,
        input_blocked: bool,
    ) {
        if !input_blocked {
            self.apply_wheel(ui, response.hovered(), response.hover_pos(), pane_rect);
            if response.double_clicked() {
                self.reset();
            }
            if response.dragged() {
                self.pan += response.drag_delta();
            }
        }
        if self.zoom <= 1.0005 {
            self.reset();
        } else {
            let draw_size = base_size * self.zoom;
            let max_pan = (draw_size - pane_rect.size()) / 2.0 + Vec2::splat(48.0);
            self.pan.x = self.pan.x.clamp(-max_pan.x.max(0.0), max_pan.x.max(0.0));
            self.pan.y = self.pan.y.clamp(-max_pan.y.max(0.0), max_pan.y.max(0.0));
        }
    }
}


const IPC_ADDR: &str = if cfg!(feature = "pro") {
    "127.0.0.1:41734"
} else {
    "127.0.0.1:41733"
};

fn path_has_image_ext(path: &Path) -> bool {
    raw_support::has_supported_ext(path)
}

fn ctx_menu_verb_name() -> &'static str {
    if cfg!(feature = "pro") {
        "secondlook_pro"
    } else {
        "secondlook"
    }
}

fn ctx_menu_subkey_rel(ext: &str) -> String {
    format!(
        "Software\\Classes\\SystemFileAssociations\\{ext}\\shell\\{}",
        ctx_menu_verb_name()
    )
}

fn win_reg_read_string(subkey_rel: &str, name: &str) -> Option<String> {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            subkey: *const u16,
            options: u32,
            sam: u32,
            result: *mut isize,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: isize,
            value_name: *const u16,
            reserved: *mut u32,
            ty: *mut u32,
            data: *mut u8,
            cb_data: *mut u32,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }
    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    const KEY_READ: u32 = 0x2_0019;

    let path_w = to_wide(subkey_rel);
    let mut key_handle: isize = 0;
    let rc = unsafe { RegOpenKeyExW(HKCU, path_w.as_ptr(), 0, KEY_READ, &mut key_handle) };
    if rc != 0 || key_handle == 0 {
        return None;
    }

    let result: Option<String> = unsafe {
        let name_w = if name.is_empty() {
            Vec::new()
        } else {
            to_wide(name)
        };
        let name_ptr = if name.is_empty() {
            std::ptr::null()
        } else {
            name_w.as_ptr()
        };
        let mut cb: u32 = 0;
        let mut ty: u32 = 0;
        let rc0 = RegQueryValueExW(
            key_handle,
            name_ptr,
            std::ptr::null_mut(),
            &mut ty,
            std::ptr::null_mut(),
            &mut cb,
        );
        if rc0 != 0 || cb > 65_536 {
            None
        } else if cb == 0 {
            Some(String::new())
        } else {
            let mut buf = vec![0u16; (cb as usize / 2) + 2];
            let mut cb_io = (buf.len() * 2) as u32;
            let rc1 = RegQueryValueExW(
                key_handle,
                name_ptr,
                std::ptr::null_mut(),
                &mut ty,
                buf.as_mut_ptr() as *mut u8,
                &mut cb_io,
            );
            if rc1 != 0 || (ty != 1 && ty != 2) {
                None
            } else {
                let len_u16 = (cb_io as usize / 2).min(buf.len());
                let nul = buf[..len_u16]
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(len_u16);
                String::from_utf16(&buf[..nul]).ok()
            }
        }
    };

    unsafe { RegCloseKey(key_handle) };
    result
}

fn ctx_menu_is_registered() -> bool {
    win_reg_read_string(&ctx_menu_subkey_rel(".jpg"), "MultiSelectModel").is_some()
}

fn ctx_menu_points_to_current_exe() -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => p.to_string_lossy().replace('/', "\\"),
        Err(_) => return true,
    };
    for probe_ext in [".jpg", ".cr3", ".dng"] {
        let sub = format!("{}\\command", ctx_menu_subkey_rel(probe_ext));
        let ok = win_reg_read_string(&sub, "")
            .map(|v| v.to_lowercase().contains(&exe.to_lowercase()))
            .unwrap_or(false);
        if !ok {
            return false;
        }
    }
    true
}

fn ctx_menu_label_matches(lang: Language) -> bool {
    win_reg_read_string(&ctx_menu_subkey_rel(".jpg"), "")
        .map(|v| v.contains(tr(lang, "st_ctx_menu_label")))
        .unwrap_or(false)
}

fn to_wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn hkcu_subkey(subkey: &str) -> String {
    format!("Software\\Classes\\{subkey}")
}

fn win_reg_set_string(subkey: &str, name: &str, value: &str) -> Result<(), String> {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(
            hkey: isize,
            subkey: *const u16,
            reserved: u32,
            class: *mut u16,
            options: u32,
            sam: u32,
            sa: *mut core::ffi::c_void,
            result: *mut isize,
            disposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            hkey: isize,
            name: *const u16,
            reserved: u32,
            ty: u32,
            data: *const u8,
            data_len: u32,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }
    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    const KEY_WRITE: u32 = 0x2_0006;

    let mut prefix = String::new();
    for part in subkey.split('\\') {
        if !prefix.is_empty() {
            prefix.push('\\');
        }
        prefix.push_str(part);
        let prefix_w = to_wide(&prefix);
        let mut level_handle: isize = 0;
        let rc = unsafe {
            RegCreateKeyExW(
                HKCU,
                prefix_w.as_ptr(),
                0,
                std::ptr::null_mut(),
                0,
                KEY_WRITE,
                std::ptr::null_mut(),
                &mut level_handle,
                std::ptr::null_mut(),
            )
        };
        if rc != 0 {
            return Err(format!("RegCreateKeyExW({prefix}): код ошибки {rc}"));
        }
        unsafe { RegCloseKey(level_handle) };
    }
    let mut handle: isize = 0;
    let path_w = to_wide(subkey);
    let rc = unsafe {
        RegCreateKeyExW(
            HKCU,
            path_w.as_ptr(),
            0,
            std::ptr::null_mut(),
            0,
            KEY_WRITE,
            std::ptr::null_mut(),
            &mut handle,
            std::ptr::null_mut(),
        )
    };
    if rc != 0 {
        return Err(format!("RegCreateKeyExW({subkey}): код ошибки {rc}"));
    }
    let name_w = to_wide(name);
    let val_w = to_wide(value);
    let rc2 = unsafe {
        RegSetValueExW(
            handle,
            name_w.as_ptr(),
            0,
            1,
            val_w.as_ptr() as *const u8,
            (val_w.len() * 2) as u32,
        )
    };
    unsafe { RegCloseKey(handle) };
    if rc2 != 0 {
        return Err(format!("RegSetValueExW({subkey}): код ошибки {rc2}"));
    }
    Ok(())
}

fn win_reg_delete_tree(subkey: &str) {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegDeleteTreeW(hkey: isize, subkey: *const u16) -> i32;
    }
    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    let path_w = to_wide(subkey);
    unsafe {
        RegDeleteTreeW(HKCU, path_w.as_ptr());
    }
}

fn ctx_menu_set_registered(register: bool, lang: Language) -> Result<(), String> {
    let exts = raw_support::ctx_menu_exts();
    if register {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_str = exe.to_string_lossy().replace('/', "\\");
        let icon_val = format!("\"{exe_str}\"");
        let cmd_val = format!("\"{exe_str}\" \"%1\"");
        let menu_label = tr(lang, "st_ctx_menu_label");

        for ext in exts {
            let sub = hkcu_subkey(&format!(
                "SystemFileAssociations\\{ext}\\shell\\{}",
                ctx_menu_verb_name()
            ));
            win_reg_set_string(&sub, "", menu_label)?;
            win_reg_set_string(&sub, "Icon", &icon_val)?;
            win_reg_set_string(&sub, "MultiSelectModel", "Player")?;
            win_reg_set_string(&format!("{sub}\\command"), "", &cmd_val)?;
        }
    } else {
        for ext in exts {
            let sub = hkcu_subkey(&format!(
                "SystemFileAssociations\\{ext}\\shell\\{}",
                ctx_menu_verb_name()
            ));
            win_reg_delete_tree(&sub);
        }
    }
    notify_shell_assoc_changed();
    Ok(())
}

fn notify_shell_assoc_changed() {
    #[cfg(windows)]
    unsafe {
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn SHChangeNotify(event_id: i32, flags: u32, item1: *const core::ffi::c_void, item2: *const core::ffi::c_void);
        }
        const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
        const SHCNF_IDLIST: u32 = 0x0000;
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, core::ptr::null(), core::ptr::null());
    }
}

enum AppStatus {
    Initial,
    LoadingOne,
    LoadingB,
    LoadingTwo,
    BadDrop,
    Loaded {
        name: String,
        w: u32,
        h: u32,
        partial: bool,
    },
    ColorCopied(String),
    FrameCopied,
    FrameCopyErr(String),
    Exporting,
    ConvertingTiff,
    Exported {
        name: String,
        bits: u16,
        fmt: String,
    },
    ExportFailed(String),
    TiffConverted {
        ok8: usize,
        ok16: usize,
        failed: usize,
        first_err: Option<String>,
    },
    DecodeFailed {
        name: String,
        err: String,
    },
    DecodePanic {
        name: String,
    },
    ThreadError(String),
}

impl AppStatus {
    fn text(&self, lang: Language) -> String {
        match self {
            Self::Initial => tr(lang, "st_initial").to_string(),
            Self::LoadingOne => tr(lang, "st_load_one").to_string(),
            Self::LoadingB => tr(lang, "st_load_b").to_string(),
            Self::LoadingTwo => tr(lang, "st_load_two").to_string(),
            Self::BadDrop => tr(lang, "st_bad_drop").to_string(),
            Self::Loaded {
                name,
                w,
                h,
                partial,
            } => {
                let key = if *partial {
                    "st_loaded_partial"
                } else {
                    "st_loaded"
                };
                trf(
                    lang,
                    key,
                    &[
                        ("name", name),
                        ("w", &w.to_string()),
                        ("h", &h.to_string()),
                    ],
                )
            }
            Self::ColorCopied(hex) => trf(lang, "st_color_copied", &[("hex", hex)]),
            Self::Exporting => tr(lang, "st_exporting").to_string(),
            Self::ConvertingTiff => tr(lang, "st_converting_tiff").to_string(),
            Self::Exported { name, bits, fmt } => trf(
                lang,
                "st_exported",
                &[("name", name), ("bits", &bits.to_string()), ("fmt", fmt)],
            ),
            Self::FrameCopied => tr(lang, "st_frame_copied").to_string(),
            Self::FrameCopyErr(e) => trf(lang, "st_frame_copy_err", &[("err", e)]),
            Self::ExportFailed(err) => trf(lang, "st_export_err", &[("err", err)]),
            Self::TiffConverted {
                ok8,
                ok16,
                failed,
                first_err,
            } => {
                if *failed == 0 && (*ok8 > 0 || *ok16 > 0) {
                    trf(
                        lang,
                        "st_tiff_ok",
                        &[("ok16", &ok16.to_string()), ("ok8", &ok8.to_string())],
                    )
                } else if *ok8 > 0 || *ok16 > 0 {
                    trf(
                        lang,
                        "st_tiff_partial",
                        &[
                            ("ok16", &ok16.to_string()),
                            ("ok8", &ok8.to_string()),
                            ("failed", &failed.to_string()),
                        ],
                    )
                } else {
                    trf(
                        lang,
                        "st_tiff_failed",
                        &[("err", first_err.as_deref().unwrap_or(""))],
                    )
                }
            }
            Self::DecodeFailed { name, err } => trf(
                lang,
                "st_decode_failed",
                &[("name", name), ("err", err)],
            ),
            Self::DecodePanic { name } => trf(lang, "st_decode_panic", &[("name", name)]),
            Self::ThreadError(err) => trf(lang, "st_thread_err", &[("err", err)]),
        }
    }
}

enum SettingsNote {
    ResetDone,
    ConfigDeleted(usize),
    ConfigError(String),
    CtxAdded,
    CtxRemoved,
    CtxError(String),
}

impl SettingsNote {
    fn is_error(&self) -> bool {
        matches!(self, Self::ConfigError(_) | Self::CtxError(_))
    }

    fn text(&self, lang: Language) -> String {
        match self {
            Self::ResetDone => tr(lang, "reset_done").to_string(),
            Self::ConfigDeleted(n) => {
                trf(lang, "del_cfg_done", &[("n", &n.to_string())])
            }
            Self::ConfigError(e) => trf(lang, "del_cfg_err", &[("err", e)]),
            Self::CtxAdded => tr(lang, "ctx_note_added").to_string(),
            Self::CtxRemoved => tr(lang, "ctx_note_removed").to_string(),
            Self::CtxError(e) => trf(lang, "ctx_note_err", &[("err", e)]),
        }
    }
}

#[derive(Clone, Debug)]
struct SettingsDropState {
    prev_open: bool,
    menu_anim: f32,
    menu_vel: f32,
    menu_time: f32,
    cat_open: [bool; 5],
    open_anim: [f32; 5],
    open_vel: [f32; 5],
    panel_h: [f32; 5],
    panel_h_vel: [f32; 5],
    btn_rect: Option<Rect>,
    center_w_cur: f32,
    center_w_vel: f32,
    split_cur: f32,
    split_vel: f32,
    scroll_l: ColScroll,
    scroll_m: ColScroll,
    scroll_r: ColScroll,
    scroll_compact: ColScroll,
    btn_anim: f32,
    btn_vel: f32,
    btn_hover: f32,
    btn_hover_vel: f32,
}

impl Default for SettingsDropState {
    fn default() -> Self {
        Self {
            prev_open: false,
            menu_anim: 0.0,
            menu_vel: 0.0,
            menu_time: 0.0,
            cat_open: [true; 5],
            open_anim: [0.0; 5],
            open_vel: [0.0; 5],
            panel_h: [0.0; 5],
            panel_h_vel: [0.0; 5],
            btn_rect: None,
            center_w_cur: 520.0,
            center_w_vel: 0.0,
            split_cur: 0.0,
            split_vel: 0.0,
            scroll_l: ColScroll::default(),
            scroll_m: ColScroll::default(),
            scroll_r: ColScroll::default(),
            scroll_compact: ColScroll::default(),
            btn_anim: 0.0,
            btn_vel: 0.0,
            btn_hover: 0.0,
            btn_hover_vel: 0.0,
        }
    }
}

struct SecondLookApp {
    shot_a: Option<Shot>,
    shot_b: Option<Shot>,
    compare_seg: seg::SegMorph,
    compare_mode: bool,
    compare_view: CompareView,
    diff_gain: f32,
    diff_cache: Option<(
        egui::TextureId,
        egui::TextureId,
        (u32, u64),
        TextureHandle,
        Option<Arc<glass::GlassTexture>>,
        TextureHandle,
    )>,
    wipe_pos: f32,
    view_a: ViewTransform,
    view_b: ViewTransform,
    view_diff: ViewTransform,
    clip_hi_overlay: bool,
    clip_sh_overlay: bool,
    bottom_panel_collapsed: bool,
    bottom_tab_t: f32,
    bottom_tab_vel: f32,
    bottom_tab_hover: f32,
    bottom_tab_hover_vel: f32,
    bottom_tab_home_rect: Option<Rect>,
    right_panel_collapsed: bool,
    review_tab_t: f32,
    review_tab_vel: f32,
    review_tab_home_rect: Option<Rect>,
    review_tab_dock_rect: Option<Rect>,
    ctx_menu_registered: bool,
    settings: AppSettings,
    settings_open: bool,
    settings_dd: SettingsDropState,
    prev_center_scene: Option<glass::GlassScene>,
    confirm_delete_until: Option<Instant>,
    note: Option<SettingsNote>,
    in_flight_paths: Vec<PathBuf>,
    ipc_listener: Option<TcpListener>,
    ipc_pending_paths: Vec<PathBuf>,
    ipc_flush_at: Option<Instant>,
    slot_gen_a: u64,
    slot_gen_b: u64,
    slot_target_a: Option<PathBuf>,
    slot_target_b: Option<PathBuf>,
    fullscreen: bool,
    splash_started: Instant,
    splash_done: bool,
    loading_fx: loading::LoadingAnimation,
    status: AppStatus,
    empty_tip_idx: usize,
    empty_tip_seed: u64,
    picking: bool,
    loading: usize,
    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
    gate: Arc<DecodeGate>,
    dock_show: f32,
    dock_show_vel: f32,
    dock_btn_hover: [f32; 6],
    dock_btn_hover_vel: [f32; 6],
    dock_btn_rects: [Rect; 6],
    dock_ui_rects: Vec<Rect>,
    center_pane_rect: Option<Rect>,
    loupe_frames: Vec<LoupeFrame>,
    loupe_on: bool,
    loupe_t: f32,
    loupe_vel: f32,
    loupe_mag_target: f32,
    loupe_mag_cur: f32,
    loupe_mag_vel: f32,
    loupe_panel_t: f32,
    loupe_panel_vel: f32,
    loupe_in_t: f32,
    loupe_in_vel: f32,
    loupe_pop_font_s: f32,
    loupe_last_rgb: [u8; 3],
    loupe_size_target: f32,
    loupe_size_cur: f32,
    loupe_size_vel: f32,
    loupe_pos_cur: Pos2,
    loupe_pos_vel: Vec2,
    loupe_pos_init: bool,
    loupe_last_tex: Option<egui::TextureId>,
    loupe_last_draw: Rect,
    loupe_last_uv: Rect,
    loupe_last_slot: usize,
    dock_popup: Option<usize>,
    adj_pop_t: [f32; 5],
    adj_pop_vel: [f32; 5],
    adj_in_t: [f32; 5],
    adj_in_vel: [f32; 5],
    adj_pop_font_s: [f32; 5],
    preview_vals: [f32; 5],
    preview_pair: bool,
    preview_pair_in_a: bool,
    preview_pair_opt_out: bool,
    pair_prev_tx: Sender<PairPreviewMsg>,
    pair_prev_rx: Receiver<PairPreviewMsg>,
    pair_prev_busy: bool,
    pair_prev_req_id: u64,
    pair_prev_done_key: [i32; 5],
    preview_pair_idle_since: Option<Instant>,
    preview_pair_closing: bool,
    edit_split_t: f32,
    edit_split_vel: f32,
    export_busy: bool,
    tiff_busy: bool,
    ev_preview: Option<EvPreview>,
    ev_gen: u64,
    apply_target: Option<[f32; 5]>,
    apply_vel: [f32; 5],
    level_tx: Sender<LevelDone>,
    level_rx: Receiver<LevelDone>,
    minimap_rect: Option<Rect>,
    ev_in_flight: bool,
    ev_tx: Sender<EvResp>,
    ev_rx: Receiver<EvResp>,
    render_state: Option<eframe::egui_wgpu::RenderState>,
    max_tex_side: u32,
    full_ev_tx: Sender<FullEvMsg>,
    full_ev_rx: Receiver<FullEvMsg>,
    full_ev_busy: bool,
    full_ev_req_id: u64,
    full_ev_tex: Option<FullEvTex>,
    full_ev_seen_key: [i32; 5],
    full_ev_req_key: Option<([i32; 5], egui::TextureId)>,
    full_ev_change_at: Instant,
    pair_prev_full_key: [i32; 5],
    pair_prev_seen_key: [i32; 5],
    pair_prev_change_at: Instant,
    diff_full_tx: Sender<DiffFullMsg>,
    diff_full_rx: Receiver<DiffFullMsg>,
    diff_full_busy: bool,
    diff_full_req_id: u64,
    diff_full_req_key: Option<DiffKey>,
    diff_full_tex: Option<(DiffKey, Arc<NativeTex>)>,
    settings_backdrop_tex: Option<(Arc<glass::GlassTexture>, Arc<glass::GlassTexture>)>,
    settings_glass_scene: Option<glass::GlassScene>,
    tint_picker: color_picker::PickerState,
    accent_picker: color_picker::PickerState,
    demo_picker_st: color_picker::PickerState,
    demo_picker_rgb: [u8; 3],
    demo_picker_alpha: f32,
    demo_toggle: bool,
    demo_slider: f32,
}



fn next_rand_u64(state: &mut u64) -> u64 {
    let mut x = *state;
    if x == 0 {
        x = 0x9e37_79b9_7f4a_7c15;
    }
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

fn fit_rect(pane: Rect, tex_size: Vec2, zoom: f32) -> (Rect, Vec2) {
    let inner = pane.shrink(6.0);
    let scale = (inner.width() / tex_size.x)
        .min(inner.height() / tex_size.y)
        .max(0.01);
    let base_size = tex_size * scale;
    let draw_rect = Rect::from_center_size(pane.center(), base_size * zoom);
    (draw_rect, base_size)
}

fn view_draw_rect(pane: Rect, base_size: Vec2, view: &ViewTransform) -> Rect {
    Rect::from_center_size(pane.center() + view.pan, base_size * view.zoom)
}

fn tex_size(tex: &TextureHandle) -> Vec2 {
    Vec2::new(tex.resolution()[0] as f32, tex.resolution()[1] as f32)
}

fn paint_minimap_widget(ui_root: &mut egui::Ui, pane: Rect, base: Vec2, view: &mut ViewTransform, tex_id: egui::TextureId) -> Option<Rect> {
        if view.zoom <= 1.05 || pane.width() < 260.0 || pane.height() < 220.0 {
            return None;
        }
        let sc = (165.0 / base.x.max(1.0)).min(108.0 / base.y.max(1.0));
        let (iw, ih) = (base.x * sc, base.y * sc);
        let card = Rect::from_min_size(pos2(pane.left() + 14.0, pane.bottom() - ih - 64.0), vec2(iw + 12.0, ih + 12.0));
        let inner = card.shrink(6.0);
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("minimap_fg_layer"));
        ui_root.scope_builder(egui::UiBuilder::new().layer_id(layer).max_rect(pane), |ui| {
            ui.set_clip_rect(pane);
            let resp = ui.interact(card, egui::Id::unique("minimap_box"), Sense::click_and_drag());
            if glass::is_enabled() {
                glass::paint(ui.painter(), card, None, egui::Id::unique("minimap_glass"), 1.0);
            } else {
                ui.painter().rect_filled(card, 8.0, Color32::from_rgba_unmultiplied(18, 19, 23, 230));
                ui.painter().rect_stroke(card, 8.0, Stroke::new(1.0, Color32::from_white_alpha(45)), egui::StrokeKind::Inside);
            }
            ui.painter().image(tex_id, inner, full_uv(), Color32::WHITE);
            let dr = view_draw_rect(pane, base, view);
            let u0 = ((pane.left() - dr.left()) / dr.width().max(1.0)).clamp(0.0, 1.0);
            let v0 = ((pane.top() - dr.top()) / dr.height().max(1.0)).clamp(0.0, 1.0);
            let u1 = ((pane.right() - dr.left()) / dr.width().max(1.0)).clamp(0.0, 1.0);
            let v1 = ((pane.bottom() - dr.top()) / dr.height().max(1.0)).clamp(0.0, 1.0);
            let vp = Rect::from_min_max(
                pos2(inner.left() + u0 * inner.width(), inner.top() + v0 * inner.height()),
                pos2(inner.left() + u1 * inner.width(), inner.top() + v1 * inner.height()),
            );
            ui.painter().rect_filled(vp, 0.0, accent().gamma_multiply(0.18));
            ui.painter().rect_stroke(vp, 2.0, Stroke::new(2.0, accent()), egui::StrokeKind::Inside);
            if resp.dragged() || resp.clicked() {
                if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                    let u = ((p.x - inner.left()) / inner.width().max(1.0)).clamp(0.0, 1.0);
                    let v = ((p.y - inner.top()) / inner.height().max(1.0)).clamp(0.0, 1.0);
                    view.pan = vec2((0.5 - u) * base.x * view.zoom, (0.5 - v) * base.y * view.zoom);
                    let mp = ((base * view.zoom - pane.size()) * 0.5 + Vec2::splat(48.0)).max(Vec2::ZERO);
                    view.pan.x = view.pan.x.clamp(-mp.x, mp.x);
                    view.pan.y = view.pan.y.clamp(-mp.y, mp.y);
                    ui.ctx().request_repaint();
                }
            }
        });
    Some(card)
}


fn paint_shot(
    ui: &egui::Ui,
    shot: &Shot,
    draw_rect: Rect,
    uv: Rect,
    clip_rect: Rect,
    loading_amount: f32,
    clip_hi_on: bool,
    clip_sh_on: bool,
    nearest_on: bool,
    sel: &DisplayTex,
    clips: Option<(egui::TextureId, egui::TextureId)>,
) {
    let clip_sh_tex = clips.map(|c| c.0).unwrap_or_else(|| shot.clip_sh.id());
    let clip_hi_tex = clips.map(|c| c.1).unwrap_or_else(|| shot.clip_hi.id());
    let nearest_on = nearest_on && loading_amount <= 0.001 && sel.respect_nearest_zoom;
    let ppp = ui.ctx().pixels_per_point().max(0.25);
    let fits_preview = draw_rect.width() * ppp <= sel.fit_w_px * 1.05
        && draw_rect.height() * ppp <= sel.fit_h_px * 1.05;
    let tex_id = if nearest_on {
        sel.nearest
    } else if fits_preview {
        sel.fit_tex
    } else {
        sel.linear
    };
    let painter = ui.painter().with_clip_rect(clip_rect);
    painter.image(tex_id, draw_rect, uv, Color32::WHITE);
    if loading_amount <= 0.001 {
        if clip_sh_on {
            painter.image(clip_sh_tex, draw_rect, uv, Color32::WHITE);
        }
        if clip_hi_on {
            painter.image(clip_hi_tex, draw_rect, uv, Color32::WHITE);
        }
        return;
    }

    let sat_t = smoothstep(loading_amount / 0.78);
    let blur_t = 0.5 - 0.5 * (std::f32::consts::PI * loading_amount.clamp(0.0, 1.0)).cos();

    let mut gray_w = 0.0f32;
    let mut blur_weights = vec![0.0f32; shot.blurs.len()];
    if blur_t <= 0.0 || shot.blurs.is_empty() {
        gray_w = sat_t;
    } else {
        let segments = shot.blurs.len() as f32;
        let pos = blur_t * segments;
        if pos >= segments {
            blur_weights[shot.blurs.len() - 1] = blur_t;
        } else {
            let seg = pos.floor() as usize;
            let frac = smootherstep(pos - seg as f32);
            if seg == 0 {
                gray_w = sat_t * blur_t * (1.0 - frac);
                blur_weights[0] = blur_t * frac;
            } else {
                blur_weights[seg - 1] = blur_t * (1.0 - frac);
                blur_weights[seg] = blur_t * frac;
            }
        }
    }

    let mut overlays: Vec<(egui::TextureId, f32)> = Vec::new();
    if gray_w > 0.0005 {
        overlays.push((shot.gray.id(), gray_w));
    }
    for (level, &w) in blur_weights.iter().enumerate() {
        if w > 0.0005 {
            overlays.push((shot.blurs[level].id(), w));
        }
    }

    let mut alphas = vec![0.0f32; overlays.len()];
    let mut tail = 0.0f32;
    for i in (0..overlays.len()).rev() {
        let w = overlays[i].1;
        let a = (w / (1.0 - tail)).clamp(0.0, 1.0);
        alphas[i] = a;
        tail += w;
    }

    for ((tex, _), a) in overlays.into_iter().zip(alphas) {
        painter.image(
            tex,
            draw_rect,
            uv,
            Color32::from_white_alpha((a * 255.0).round() as u8),
        );
    }
    if clip_sh_on {
        painter.image(clip_sh_tex, draw_rect, uv, Color32::WHITE);
    }
    if clip_hi_on {
        painter.image(clip_hi_tex, draw_rect, uv, Color32::WHITE);
    }
}

fn full_uv() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

fn paint_chip_at(
    painter: &egui::Painter,
    top_left: Pos2,
    text: &str,
    accent: Option<Color32>,
    alpha: f32,
    glass_scene: Option<&glass::GlassScene>,
    glass_tag: &'static str,
) -> Rect {
    let font = FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(text.to_string(), font, INK);
    let pad = Vec2::new(9.0, 5.0);
    let size =
        galley.size() + pad * 2.0 + Vec2::new(if accent.is_some() { 12.0 } else { 0.0 }, 0.0);
    let rect = Rect::from_min_size(top_left, size);
    if glass::is_enabled() {
        glass::paint(painter, rect, glass_scene, egui::Id::unique(glass_tag), alpha);
    } else {
        painter.rect_filled(
            rect,
            6.0,
            Color32::from_rgba_unmultiplied(13, 14, 17, settings::ui_bg_alpha((210.0 * alpha) as u8)),
        );
    }
    let mut text_x = rect.left() + pad.x;
    if let Some(accent) = accent {
        let bar = Rect::from_center_size(
            pos2(rect.left() + 10.0, rect.center().y),
            Vec2::new(4.0, 13.0),
        );
        painter.rect_filled(bar, 2.0, accent.gamma_multiply(alpha));
        text_x += 12.0;
    }
    painter.add(egui::Shape::galley(
        pos2(text_x, rect.center().y - galley.size().y / 2.0),
        galley,
        INK.gamma_multiply(alpha),
    ));
    rect
}

fn paint_chip_right(
    painter: &egui::Painter,
    top_right: Pos2,
    text: &str,
    accent: Option<Color32>,
    glass_scene: Option<&glass::GlassScene>,
    glass_tag: &'static str,
) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.0), INK);
    let width = galley.size().x + 18.0 + if accent.is_some() { 12.0 } else { 0.0 };
    paint_chip_at(
        painter,
        pos2(top_right.x - width, top_right.y),
        text,
        accent,
        1.0,
        glass_scene,
        glass_tag,
    )
}

fn paint_chip_bottom(
    painter: &egui::Painter,
    center_x: f32,
    bottom_y: f32,
    text: &str,
    alpha: f32,
    glass_scene: Option<&glass::GlassScene>,
    glass_tag: &'static str,
) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(11.5), MUTED);
    let width = galley.size().x + 22.0;
    let left = center_x - width / 2.0;
    let top = bottom_y - (galley.size().y + 10.0);
    paint_chip_at(painter, pos2(left, top), text, None, alpha, glass_scene, glass_tag);
}

fn sample_rgba_nearest(img: &RgbaImage, u: f32, v: f32) -> [u8; 3] {
    let w = img.width().max(1);
    let h = img.height().max(1);
    let x = ((u * w as f32) as i64).clamp(0, w as i64 - 1) as u32;
    let y = ((v * h as f32) as i64).clamp(0, h as i64 - 1) as u32;
    let px = img.get_pixel(x, y).0;
    [px[0], px[1], px[2]]
}

fn sample_shot_rgb(shot: &Shot, u: f32, v: f32, hi: Option<&HiBuf>) -> [u8; 3] {
    if let Some(hi) = hi {
        return hi.sample_u8(u, v);
    }
    let w = shot.rgba.width().max(1);
    let h = shot.rgba.height().max(1);
    let x = ((u * w as f32) as i64).clamp(0, w as i64 - 1) as u32;
    let y = ((v * h as f32) as i64).clamp(0, h as i64 - 1) as u32;
    let px = shot.rgba.get_pixel(x, y).0;
    [px[0], px[1], px[2]]
}

fn sample_shot_u16(shot: &Shot, u: f32, v: f32, hi: Option<&HiBuf>) -> [u16; 3] {
    if let Some(hi) = hi {
        let w = hi.w.max(1);
        let h = hi.h.max(1);
        let x = ((u * w as f32) as i64).clamp(0, w as i64 - 1) as usize;
        let y = ((v * h as f32) as i64).clamp(0, h as i64 - 1) as usize;
        let i = (y * w as usize + x) * 3;
        if i + 2 < hi.rgb.len() {
            return [hi.rgb[i], hi.rgb[i + 1], hi.rgb[i + 2]];
        }
    }
    let rgb = sample_shot_rgb(shot, u, v, None);
    [
        rgb[0] as u16 * 257,
        rgb[1] as u16 * 257,
        rgb[2] as u16 * 257,
    ]
}

fn paint_color_probe(
    ui: &egui::Ui,
    pane_rect: Rect,
    draw_rect: Rect,
    uv: Rect,
    pos_opt: Option<Pos2>,
    main_shot: &Shot,
    main_label: &str,
    other: Option<(&Shot, &str)>,
    glass_scene: Option<&glass::GlassScene>,
    main_hi: Option<&HiBuf>,
    other_hi: Option<&HiBuf>,
    main_prev: Option<&RgbaImage>,
    other_prev: Option<&RgbaImage>,
) -> Option<String> {
    let pos = pos_opt?;
    if !draw_rect.contains(pos) || !pane_rect.contains(pos) || draw_rect.width() < 4.0 {
        return None;
    }
    let fx = ((pos.x - draw_rect.min.x) / draw_rect.width()).clamp(0.0, 1.0);
    let fy = ((pos.y - draw_rect.min.y) / draw_rect.height()).clamp(0.0, 1.0);
    let u = uv.min.x + fx * (uv.max.x - uv.min.x);
    let v = uv.min.y + fy * (uv.max.y - uv.min.y);

    let [r1, g1, b1] = main_prev.map(|m| sample_rgba_nearest(m, u, v)).unwrap_or_else(|| sample_shot_rgb(main_shot, u, v, main_hi));
    let main_hex = format!("#{r1:02X}{g1:02X}{b1:02X}");

    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("color_probe_fg_layer"))).with_clip_rect(pane_rect);
    let cur_rad = (glass::radius() * 0.12).clamp(0.0, 5.0);
    painter.rect_stroke(
        Rect::from_center_size(pos, Vec2::splat(14.0)),
        cur_rad,
        Stroke::new(2.5, Color32::from_rgba_unmultiplied(0, 0, 0, 150)),
        egui::StrokeKind::Middle,
    );
    painter.rect_stroke(
        Rect::from_center_size(pos, Vec2::splat(14.0)),
        cur_rad,
        Stroke::new(1.0, Color32::WHITE),
        egui::StrokeKind::Middle,
    );

    let rows = if other.is_some() { 2 } else { 1 };
    let card_w = 208.0;
    let card_h = 12.0 + rows as f32 * 36.0;
    let inner = pane_rect.shrink(6.0);
    let mut origin = pos + Vec2::new(18.0, 18.0);
    if origin.x + card_w > inner.right() {
        origin.x = pos.x - card_w - 18.0;
    }
    if origin.y + card_h > inner.bottom() {
        origin.y = pos.y - card_h - 18.0;
    }
    origin.x = origin.x.min((inner.right() - card_w).max(inner.left())).max(inner.left());
    origin.y = origin.y.min((inner.bottom() - card_h).max(inner.top())).max(inner.top());
    let card = Rect::from_min_size(origin, Vec2::new(card_w, card_h));

    if glass::is_enabled() {
        glass::paint(
            &painter,
            card,
            glass_scene,
            egui::Id::unique("color_probe_card").with(main_label),
            1.0,
        );
    } else {
        painter.rect_filled(card, 8.0, Color32::from_rgba_unmultiplied(18, 19, 23, settings::ui_bg_alpha(244)));
        painter.rect_stroke(
            card,
            8.0,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
            egui::StrokeKind::Inside,
        );
    }

    draw_probe_row(&painter, card, 0, main_label, [r1, g1, b1]);
    if let Some((oshot, olabel)) = other {
        let [r2, g2, b2] = other_prev.map(|m| sample_rgba_nearest(m, u, v)).unwrap_or_else(|| sample_shot_rgb(oshot, u, v, other_hi));
        draw_probe_row(&painter, card, 1, olabel, [r2, g2, b2]);
    }

    Some(main_hex)
}

fn draw_probe_row(painter: &egui::Painter, card: Rect, idx: usize, label: &str, rgb: [u8; 3]) {
    let top = card.top() + 6.0 + idx as f32 * 36.0;
    let sw = Rect::from_min_size(pos2(card.left() + 8.0, top + 4.0), Vec2::new(26.0, 26.0));
    let sw_rad = (glass::radius() * 0.25).clamp(0.0, 10.0);
    painter.rect_filled(sw, sw_rad, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    painter.rect_stroke(
        sw,
        sw_rad,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 90)),
        egui::StrokeKind::Middle,
    );
    painter.text(
        pos2(sw.right() + 8.0, top + 9.0),
        egui::Align2::LEFT_CENTER,
        format!("{label}  {} {} {}", rgb[0], rgb[1], rgb[2]),
        FontId::monospace(11.0),
        INK,
    );
    let lum = ((0.2126 * rgb[0] as f32 + 0.7152 * rgb[1] as f32 + 0.0722 * rgb[2] as f32) / 2.55).round() as u32;
    painter.text(
        pos2(sw.right() + 8.0, top + 25.0),
        egui::Align2::LEFT_CENTER,
        format!("#{:02X}{:02X}{:02X} · {}%", rgb[0], rgb[1], rgb[2], lum),
        FontId::monospace(10.0),
        MUTED,
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdjustKind {
    Ev = 0,
    Wb = 1,
    Vibrance = 2,
    Sat = 3,
    Contrast = 4,
}

impl AdjustKind {
    fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug)]
struct PreviewParams {
    ev: f32,
    wb: f32,
    vibr: f32,
    sat: f32,
    con: f32,
}

impl Default for PreviewParams {
    fn default() -> Self {
        Self {
            ev: 0.0,
            wb: 0.0,
            vibr: 100.0,
            sat: 100.0,
            con: 100.0,
        }
    }
}

fn adjust_default(kind: AdjustKind) -> f32 {
    match kind {
        AdjustKind::Ev => 0.0,
        AdjustKind::Wb => 0.0,
        AdjustKind::Vibrance | AdjustKind::Sat | AdjustKind::Contrast => 100.0,
    }
}

fn adjust_range(kind: AdjustKind) -> (f32, f32) {
    match kind {
        AdjustKind::Ev => (-2.0, 2.0),
        AdjustKind::Wb => (-2500.0, 2500.0),
        AdjustKind::Vibrance | AdjustKind::Sat | AdjustKind::Contrast => (0.0, 200.0),
    }
}

fn adjust_decimals(kind: AdjustKind) -> usize {
    match kind {
        AdjustKind::Ev => 2,
        _ => 0,
    }
}

fn adjust_suffix(kind: AdjustKind) -> &'static str {
    match kind {
        AdjustKind::Ev | AdjustKind::Wb => "",
        _ => "%",
    }
}

fn adjust_plus(kind: AdjustKind) -> bool {
    matches!(kind, AdjustKind::Ev | AdjustKind::Wb)
}

fn adjust_round(kind: AdjustKind, v: f32) -> f32 {
    let (min, max) = adjust_range(kind);
    let d = adjust_decimals(kind);
    let f = 10f32.powi(d as i32);
    (v * f).round().clamp(min * f, max * f) / f
}

fn preview_params_active(p: &PreviewParams) -> bool {
    p.ev.abs() > 0.0005
        || p.wb.abs() > 0.5
        || (p.vibr - 100.0).abs() > 0.05
        || (p.sat - 100.0).abs() > 0.05
        || (p.con - 100.0).abs() > 0.05
}

fn preview_from_vals(vals: &[f32; 5]) -> PreviewParams {
    PreviewParams {
        ev: vals[0],
        wb: vals[1],
        vibr: vals[2],
        sat: vals[3],
        con: vals[4],
    }
}

fn apply_preview_rgba(src: &RgbaImage, p: &PreviewParams) -> RgbaImage {
    let mut sr = [0u8; 256];
    let mut sg = [0u8; 256];
    let mut sb = [0u8; 256];

    let ev_gain = 2.0f32.powf(p.ev);
    let wb_t = (p.wb / 2500.0).clamp(-1.5, 1.5);
    let gr = (0.23 * wb_t).exp() * ev_gain;
    let gg = (0.035 * wb_t).exp() * ev_gain;
    let gb = (-0.24 * wb_t).exp() * ev_gain;
    let ck = (p.con / 100.0).max(0.02);
    let do_contrast = (ck - 1.0).abs() > 1e-4;

    for i in 0..256usize {
        let s = i as f32 / 255.0;
        let lin = if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        };
        for (gain, out) in [(gr, &mut sr), (gg, &mut sg), (gb, &mut sb)] {
            let mut v = lin * gain;
            if do_contrast {
                v = 0.18 * (v.max(1e-5) / 0.18).powf(ck);
            }
            let v = v.clamp(0.0, 1.0);
            let os = if v <= 0.0031308 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            out[i] = (os * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }

    let sat_f = (p.sat / 100.0).max(0.0);
    let vib_f = (p.vibr / 100.0).max(0.0);
    let do_sat = (sat_f - 1.0).abs() > 1e-4 || (vib_f - 1.0).abs() > 1e-4;

    let mut out = src.clone();
    if !do_sat {
        for px in out.pixels_mut() {
            px.0[0] = sr[px.0[0] as usize];
            px.0[1] = sg[px.0[1] as usize];
            px.0[2] = sb[px.0[2] as usize];
        }
        return out;
    }

    for px in out.pixels_mut() {
        let r0 = sr[px.0[0] as usize] as f32;
        let g0 = sg[px.0[1] as usize] as f32;
        let b0 = sb[px.0[2] as usize] as f32;
        let mx = r0.max(g0).max(b0);
        let mn = r0.min(g0).min(b0);
        let s_frac = if mx > 0.5 { (mx - mn) / mx } else { 0.0 };
        let luma = 0.299 * r0 + 0.587 * g0 + 0.114 * b0;
        let vib_k = (1.0 + (vib_f - 1.0) * (1.0 - s_frac)).max(0.0);
        let k = sat_f * vib_k;
        px.0[0] = (luma + (r0 - luma) * k).round().clamp(0.0, 255.0) as u8;
        px.0[1] = (luma + (g0 - luma) * k).round().clamp(0.0, 255.0) as u8;
        px.0[2] = (luma + (b0 - luma) * k).round().clamp(0.0, 255.0) as u8;
    }
    out
}

fn apply_preview_rgb16(src: &[u16], p: &PreviewParams) -> Vec<u16> {
    let ev_gain = 2.0f32.powf(p.ev);
    let wb_t = (p.wb / 2500.0).clamp(-1.5, 1.5);
    let gr = (0.23 * wb_t).exp() * ev_gain;
    let gg = (0.035 * wb_t).exp() * ev_gain;
    let gb = (-0.24 * wb_t).exp() * ev_gain;
    let ck = (p.con / 100.0).max(0.02);
    let do_contrast = (ck - 1.0).abs() > 1e-4;

    let build_lut = |gain: f32| -> Vec<u16> {
        let mut lut = vec![0u16; 65536];
        for (i, out) in lut.iter_mut().enumerate() {
            let s = i as f32 / 65535.0;
            let lin = if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            };
            let mut v = lin * gain;
            if do_contrast {
                v = 0.18 * (v.max(1e-5) / 0.18).powf(ck);
            }
            let v = v.clamp(0.0, 1.0);
            let os = if v <= 0.0031308 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            *out = (os * 65535.0).round().clamp(0.0, 65535.0) as u16;
        }
        lut
    };
    let sr = build_lut(gr);
    let sg = build_lut(gg);
    let sb = build_lut(gb);

    let sat_f = (p.sat / 100.0).max(0.0);
    let vib_f = (p.vibr / 100.0).max(0.0);
    let do_sat = (sat_f - 1.0).abs() > 1e-4 || (vib_f - 1.0).abs() > 1e-4;

    let mut out = vec![0u16; src.len()];
    out.par_chunks_mut(4095)
        .zip(src.par_chunks(4095))
        .for_each(|(o, s)| {
            if !do_sat {
                for (op, px) in o.chunks_exact_mut(3).zip(s.chunks_exact(3)) {
                    op[0] = sr[px[0] as usize];
                    op[1] = sg[px[1] as usize];
                    op[2] = sb[px[2] as usize];
                }
            } else {
                for (op, px) in o.chunks_exact_mut(3).zip(s.chunks_exact(3)) {
                    let r0 = sr[px[0] as usize] as f32;
                    let g0 = sg[px[1] as usize] as f32;
                    let b0 = sb[px[2] as usize] as f32;
                    let mx = r0.max(g0).max(b0);
                    let mn = r0.min(g0).min(b0);
                    let s_frac = if mx > 128.5 { (mx - mn) / mx } else { 0.0 };
                    let luma = 0.299 * r0 + 0.587 * g0 + 0.114 * b0;
                    let vib_k = (1.0 + (vib_f - 1.0) * (1.0 - s_frac)).max(0.0);
                    let k = sat_f * vib_k;
                    op[0] = (luma + (r0 - luma) * k).round().clamp(0.0, 65535.0) as u16;
                    op[1] = (luma + (g0 - luma) * k).round().clamp(0.0, 65535.0) as u16;
                    op[2] = (luma + (b0 - luma) * k).round().clamp(0.0, 65535.0) as u16;
                }
            }
        });
    out
}

fn preview_metric(img: &RgbaImage, kind: AdjustKind) -> f32 {
    let n = (img.width() * img.height()).max(1) as f32;
    match kind {
        AdjustKind::Ev => {
            let mut s = 0.0f32;
            for px in img.pixels() {
                s += 0.2126 * px.0[0] as f32 + 0.7152 * px.0[1] as f32 + 0.0722 * px.0[2] as f32;
            }
            s / n
        }
        AdjustKind::Wb => {
            let mut r_sum = 0.0f32;
            let mut b_sum = 0.0f32;
            for px in img.pixels() {
                r_sum += px.0[0] as f32 + 1.0;
                b_sum += px.0[2] as f32 + 1.0;
            }
            r_sum / b_sum.max(1.0)
        }
        AdjustKind::Vibrance | AdjustKind::Sat => {
            let mut s = 0.0f32;
            for px in img.pixels() {
                let mx = px.0[0].max(px.0[1]).max(px.0[2]) as f32;
                let mn = px.0[0].min(px.0[1]).min(px.0[2]) as f32;
                if mx > 0.5 {
                    s += (mx - mn) / mx;
                }
            }
            s / n
        }
        AdjustKind::Contrast => {
            let mut sum = 0.0f32;
            let mut sum2 = 0.0f32;
            for px in img.pixels() {
                let l = 0.2126 * px.0[0] as f32 + 0.7152 * px.0[1] as f32 + 0.0722 * px.0[2] as f32;
                sum += l;
                sum2 += l * l;
            }
            let mean = sum / n;
            ((sum2 / n - mean * mean).max(0.0)).sqrt()
        }
    }
}

fn match_a_preview_value(small_a: &RgbaImage, small_b: &RgbaImage, base: &PreviewParams, kind: AdjustKind) -> f32 {
    let target = preview_metric(small_a, kind);
    let (lo0, hi0) = adjust_range(kind);

    let metric_at = |x: f32| -> f32 {
        let mut p = *base;
        match kind {
            AdjustKind::Ev => p.ev = x,
            AdjustKind::Wb => p.wb = x,
            AdjustKind::Vibrance => p.vibr = x,
            AdjustKind::Sat => p.sat = x,
            AdjustKind::Contrast => p.con = x,
        }
        let out = apply_preview_rgba(small_b, &p);
        preview_metric(&out, kind)
    };

    let m_lo = metric_at(lo0);
    let m_hi = metric_at(hi0);
    let increasing = m_hi >= m_lo;
    if (increasing && target <= m_lo) || (!increasing && target >= m_lo) {
        return adjust_round(kind, lo0);
    }
    if (increasing && target >= m_hi) || (!increasing && target <= m_hi) {
        return adjust_round(kind, hi0);
    }

    let mut lo = lo0;
    let mut hi = hi0;
    for _ in 0..15 {
        let mid = 0.5 * (lo + hi);
        let mm = metric_at(mid);
        if (mm < target) == increasing {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    adjust_round(kind, 0.5 * (lo + hi))
}

#[cfg(windows)]
fn capture_client_area() -> Option<RgbaImage> {
    #[repr(C)]
    struct PointW {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct RectW {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BmiHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_xpels: i32,
        bi_ypels: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Bmi {
        header: BmiHeader,
        colors: [u32; 3],
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(cb: unsafe extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetParent(hwnd: isize) -> isize;
        fn ClientToScreen(hwnd: isize, pt: *mut PointW) -> i32;
        fn GetClientRect(hwnd: isize, rc: *mut RectW) -> i32;
        fn GetDC(hwnd: isize) -> isize;
        fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(hdc: isize) -> isize;
        fn CreateCompatibleBitmap(hdc: isize, w: i32, h: i32) -> isize;
        fn SelectObject(hdc: isize, obj: isize) -> isize;
        fn BitBlt(hdc: isize, x: i32, y: i32, w: i32, h: i32, src: isize, x1: i32, y1: i32, rop: u32) -> i32;
        fn GetDIBits(hdc: isize, bmp: isize, start: u32, lines: u32, bits: *mut u8, bmi: *mut Bmi, usage: u32) -> i32;
        fn DeleteObject(obj: isize) -> i32;
        fn DeleteDC(hdc: isize) -> i32;
    }

    unsafe extern "system" fn enum_cb(hwnd: isize, lparam: isize) -> i32 {
        unsafe {
            let out = &mut *(lparam as *mut (u32, isize));
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == out.0 && IsWindowVisible(hwnd) != 0 && GetParent(hwnd) == 0 {
                let mut rc = RectW { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                if rc.right - rc.left > 100 && rc.bottom - rc.top > 100 {
                    out.1 = hwnd;
                    return 0;
                }
            }
            1
        }
    }

    let my_pid = std::process::id();
    let mut found: (u32, isize) = (my_pid, 0);
    unsafe {
        EnumWindows(enum_cb, &mut found as *mut _ as isize);
        let hwnd = found.1;
        if hwnd == 0 {
            return None;
        }
        let mut rc = RectW { left: 0, top: 0, right: 0, bottom: 0 };
        GetClientRect(hwnd, &mut rc);
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        let mut pt = PointW { x: 0, y: 0 };
        ClientToScreen(hwnd, &mut pt);

        let screen_dc = GetDC(0);
        if screen_dc == 0 {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        if mem_dc == 0 || bmp == 0 {
            if bmp != 0 {
                DeleteObject(bmp);
            }
            if mem_dc != 0 {
                DeleteDC(mem_dc);
            }
            ReleaseDC(0, screen_dc);
            return None;
        }
        let old_obj = SelectObject(mem_dc, bmp);
        let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, pt.x, pt.y, 0x00CC0020);

        let mut bmi = Bmi {
            header: BmiHeader {
                bi_size: std::mem::size_of::<BmiHeader>() as u32,
                bi_width: w,
                bi_height: -h,
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: 0,
                bi_size_image: (w * h * 4) as u32,
                bi_xpels: 0,
                bi_ypels: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            colors: [0; 3],
        };
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        let lines = if ok != 0 {
            GetDIBits(mem_dc, bmp, 0, h as u32, buf.as_mut_ptr(), &mut bmi, 0)
        } else {
            0
        };

        SelectObject(mem_dc, old_obj);
        DeleteObject(bmp);
        DeleteDC(mem_dc);
        ReleaseDC(0, screen_dc);

        if lines != h {
            return None;
        }
        let mut img = RgbaImage::from_raw(w as u32, h as u32, buf)?;
        for px in img.pixels_mut() {
            let b = px.0[0];
            px.0[0] = px.0[2];
            px.0[2] = b;
            px.0[3] = 255;
        }
        Some(img)
    }
}

#[cfg(not(windows))]
fn capture_client_area() -> Option<RgbaImage> {
    None
}


fn compute_diff_texture(
    ctx: &egui::Context,
    a_img: &RgbaImage,
    b_img: &RgbaImage,
    gain: f32,
) -> (TextureHandle, TextureHandle, Option<Arc<glass::GlassTexture>>) {
    let max_w = a_img.width().max(b_img.width());
    let max_h = a_img.height().max(b_img.height());
    let (w, h) = analysis::fit_within(max_w, max_h, DIFF_MAX_SIDE, DIFF_MAX_SIDE);
    let ra = image::imageops::resize(a_img, w, h, image::imageops::FilterType::Triangle);
    let rb = image::imageops::resize(b_img, w, h, image::imageops::FilterType::Triangle);
    let mut out = RgbaImage::new(w, h);
    for ((pa, pb), po) in ra.pixels().zip(rb.pixels()).zip(out.pixels_mut()) {
        for c in 0..3 {
            po[c] = ((pb[c] as f32 - pa[c] as f32).abs() * gain).clamp(0.0, 255.0) as u8;
        }
        po[3] = 255;
    }
    let glass_tex = if glass::is_enabled() {
        let (gw, gh) = analysis::fit_within(w, h, GLASS_BLUR_MAX_SIDE, GLASS_BLUR_MAX_SIDE);
        let small =
            image::imageops::resize(&out, gw.max(1), gh.max(1), image::imageops::FilterType::Triangle);
        let blurred = image::imageops::blur(&small, 1.8);
        glass::GlassTexture::from_rgba(&blurred)
    } else {
        None
    };
    let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], out.as_raw());
    let tex = ctx.load_texture("secondlook_difference", color_img.clone(), TextureOptions::LINEAR);
    let tex_near = ctx.load_texture(
        "secondlook_difference / nearest",
        color_img,
        TextureOptions::NEAREST,
    );
    (tex, tex_near, glass_tex)
}

impl SecondLookApp {
    fn new(cc: &eframe::CreationContext<'_>, initial_paths: Vec<PathBuf>, ipc_listener: Option<TcpListener>) -> Self {
        if let Some(rs) = &cc.wgpu_render_state {
            glass::init(rs);
        }
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        cc.egui_ctx.all_styles_mut(|style| {
            style.interaction.selectable_labels = false;
            style.interaction.multi_widget_text_select = false;
            if cfg!(feature = "pro") {
                style.animation_time = 0.0;
                style.scroll_animation = egui::style::ScrollAnimation::none();
            }
        });
        let (tx, rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let (level_tx, level_rx) = mpsc::channel();
        let (pair_prev_tx, pair_prev_rx) = mpsc::channel();
        let (full_ev_tx, full_ev_rx) = mpsc::channel();
        let (diff_full_tx, diff_full_rx) = mpsc::channel();
        let settings = AppSettings::load();
    glass::set_perf_mode(!settings.beautiful_animations);
        glass::sync_params(&settings.glass);
        glass::sync_params(&settings.glass);
        let init_accent = Color32::from_rgb(
            settings.accent_color[0],
            settings.accent_color[1],
            settings.accent_color[2],
        );
        set_accent(init_accent);
        apply_accent_style(&cc.egui_ctx, init_accent);
        let mut tip_seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15)
            ^ ((std::process::id() as u64) << 17)
            ^ 0xa076_1d64_78bd_642f;
        let empty_tip_idx = (next_rand_u64(&mut tip_seed) as usize) % i18n::EMPTY_TIPS_COUNT;
        let mut app = Self {
            shot_a: None,
            shot_b: None,
            compare_seg: seg::SegMorph::default(),
            compare_mode: false,
            compare_view: CompareView::SideBySide,
            diff_gain: 4.0,
            diff_cache: None,
            wipe_pos: 0.5,
            view_a: ViewTransform::default(),
            view_b: ViewTransform::default(),
            view_diff: ViewTransform::default(),
            clip_hi_overlay: false,
            clip_sh_overlay: false,
            bottom_panel_collapsed: false,
            bottom_tab_t: 0.0,
            bottom_tab_vel: 0.0,
            bottom_tab_hover: 0.0,
            bottom_tab_hover_vel: 0.0,
            bottom_tab_home_rect: None,
            right_panel_collapsed: false,
            review_tab_t: 0.0,
            review_tab_vel: 0.0,
            review_tab_home_rect: None,
            review_tab_dock_rect: None,
            ctx_menu_registered: ctx_menu_is_registered(),
            splash_done: !settings.beautiful_animations,
            settings,
            settings_open: false,
            settings_backdrop_tex: None,
            settings_glass_scene: None,
            tint_picker: color_picker::PickerState::default(),
            accent_picker: color_picker::PickerState::default(),
            demo_picker_st: color_picker::PickerState::default(),
            demo_picker_rgb: [0xcd, 0xbd, 0xf0],
            demo_picker_alpha: 0.65,
            demo_toggle: true,
            demo_slider: 50.0,
            settings_dd: SettingsDropState::default(),
            prev_center_scene: None,
            confirm_delete_until: None,
            note: None,
            in_flight_paths: Vec::new(),
            ipc_listener,
            ipc_pending_paths: Vec::new(),
            ipc_flush_at: None,
            slot_gen_a: 0,
            slot_gen_b: 0,
            slot_target_a: None,
            slot_target_b: None,
            fullscreen: false,
            splash_started: Instant::now(),
            loading_fx: loading::LoadingAnimation::new(),
            status: AppStatus::Initial,
            empty_tip_idx,
            empty_tip_seed: tip_seed,
            picking: false,
            loading: 0,
            tx,
            rx,
            gate: Arc::new(DecodeGate {
                count: Mutex::new(0),
                cv: Condvar::new(),
            }),
            dock_show: 0.0,
            dock_show_vel: 0.0,
            dock_btn_hover: [0.0; 6],
            dock_btn_hover_vel: [0.0; 6],
            dock_btn_rects: [Rect::NOTHING; 6],
            dock_ui_rects: Vec::new(),
            center_pane_rect: None,
            loupe_frames: Vec::new(),
            loupe_on: false,
            loupe_t: 0.0,
            loupe_vel: 0.0,
            loupe_mag_target: 3.0,
            loupe_mag_cur: 3.0,
            loupe_mag_vel: 0.0,
            loupe_panel_t: 0.0,
            loupe_panel_vel: 0.0,
            loupe_in_t: 0.0,
            loupe_in_vel: 0.0,
            loupe_pop_font_s: 0.0,
            loupe_last_rgb: [128, 128, 128],
            loupe_size_target: 184.0,
            loupe_size_cur: 184.0,
            loupe_size_vel: 0.0,
            loupe_pos_cur: pos2(0.0, 0.0),
            loupe_pos_vel: Vec2::ZERO,
            loupe_pos_init: false,
            loupe_last_tex: None,
            loupe_last_draw: Rect::NOTHING,
            loupe_last_uv: full_uv(),
            loupe_last_slot: 0,
            dock_popup: None,
            adj_pop_t: [0.0; 5],
            adj_pop_vel: [0.0; 5],
            adj_in_t: [0.0; 5],
            adj_in_vel: [0.0; 5],
            adj_pop_font_s: [0.0; 5],
            preview_vals: [0.0, 0.0, 100.0, 100.0, 100.0],
            preview_pair: false,
            preview_pair_in_a: false,
            preview_pair_opt_out: false,
            pair_prev_tx,
            pair_prev_rx,
            pair_prev_busy: false,
            pair_prev_req_id: 0,
            pair_prev_done_key: [i32::MIN; 5],
            preview_pair_idle_since: None,
            preview_pair_closing: false,
            edit_split_t: 0.0,
            edit_split_vel: 0.0,
            export_busy: false,
            tiff_busy: false,
            ev_preview: None,
            ev_gen: 0,
            apply_target: None,
            apply_vel: [0.0; 5],
            level_tx,
            level_rx,
            minimap_rect: None,
            ev_in_flight: false,
            ev_tx,
            ev_rx,
            render_state: cc.wgpu_render_state.clone(),
            max_tex_side: cc
                .wgpu_render_state
                .as_ref()
                .map(|rs| rs.device.limits().max_texture_dimension_2d)
                .unwrap_or(8192)
                .max(8192),
            full_ev_tx,
            full_ev_rx,
            full_ev_busy: false,
            full_ev_req_id: 0,
            full_ev_tex: None,
            full_ev_seen_key: [i32::MIN; 5],
            full_ev_req_key: None,
            full_ev_change_at: Instant::now(),
            pair_prev_full_key: [i32::MIN; 5],
            pair_prev_seen_key: [i32::MIN; 5],
            pair_prev_change_at: Instant::now(),
            diff_full_tx,
            diff_full_rx,
            diff_full_busy: false,
            diff_full_req_id: 0,
            diff_full_req_key: None,
            diff_full_tex: None,
        };
        if !initial_paths.is_empty() {
            app.ipc_pending_paths = initial_paths;
            app.ipc_flush_at = Some(Instant::now() + Duration::from_millis(280));
        }
        if app.ctx_menu_registered
            && (!ctx_menu_points_to_current_exe()
                || !ctx_menu_label_matches(app.settings.language))
        {
            let _ = ctx_menu_set_registered(true, app.settings.language);
        }
        app
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            logging::log(&format!("failed to save settings: {e}"));
        }
    }

    fn paint_empty_screen(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.language;
        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());

        let tip_color = Color32::from_rgb(0xd6, 0xd7, 0xde);
        let tip_font = FontId::proportional(13.0);
        let wrap_w = (full.width() - 120.0).clamp(200.0, 700.0);
        let make_tip_galley = |text: &str| {
            ui.painter().layout(text.to_string(), tip_font.clone(), tip_color, wrap_w)
        };
        let calc_card = |g: &egui::Galley| {
            let w = (g.size().x + 36.0).min((full.width() - 24.0).max(100.0));
            let h = g.size().y + 44.0;
            Rect::from_min_size(
                pos2((full.center().x - w * 0.5).round(), (full.bottom() - h - 26.0).round()),
                Vec2::new(w, h),
            )
        };

        let mut tip_galley = make_tip_galley(i18n::empty_tip(lang, self.empty_tip_idx));
        let mut card_rect = calc_card(&tip_galley);

        let area_resp = ui.interact(full, ui.scope_id().with("empty_open_area"), Sense::click());
        let tip_resp = ui.interact(card_rect, ui.scope_id().with("empty_tip_card"), Sense::click());
        if tip_resp.clicked() {
            let n = i18n::EMPTY_TIPS_COUNT.max(2);
            let offset = 1 + (next_rand_u64(&mut self.empty_tip_seed) as usize % (n - 1));
            self.empty_tip_idx = (self.empty_tip_idx + offset) % i18n::EMPTY_TIPS_COUNT;
            tip_galley = make_tip_galley(i18n::empty_tip(lang, self.empty_tip_idx));
            card_rect = calc_card(&tip_galley);
        }

        let p = ui.painter();
        let label_text = tr(lang, "empty_tip_label");
        if glass::is_enabled() {
            glass::paint(p, card_rect, None, egui::Id::unique("empty_tip_glass_card"), 1.0);
        } else {
            p.rect_filled(card_rect, 10.0, Color32::from_rgb(23, 24, 30));
            p.rect_stroke(
                card_rect,
                10.0,
                Stroke::new(
                    1.0,
                    if tip_resp.hovered() {
                        accent().gamma_multiply(0.65)
                    } else {
                        Color32::from_rgba_unmultiplied(accent().r(), accent().g(), accent().b(), 38)
                    },
                ),
                egui::StrokeKind::Inside,
            );
        }
        p.text(
            pos2(card_rect.center().x, card_rect.top() + 11.0),
            egui::Align2::CENTER_TOP,
            label_text,
            FontId::proportional(10.5),
            accent(),
        );
        p.galley(
            pos2(card_rect.left() + 18.0, card_rect.top() + 31.0),
            tip_galley,
            tip_color,
        );
        let tip_hovered = tip_resp.hovered();
        tip_resp.sl_tip(tr(lang, "empty_tip_next"));

        let mut cy = full.center().y - 22.0;
        for (i, line) in tr(lang, "empty_center").split('\n').enumerate() {
            let (size, color) = if i == 0 { (15.5, INK) } else { (12.5, MUTED) };
            let r = p.text(
                pos2(full.center().x, cy),
                egui::Align2::CENTER_CENTER,
                line,
                FontId::proportional(size),
                color,
            );
            cy = r.bottom() + 12.0;
        }

        let ptr_in_card = ui
            .ctx()
            .input(|i| i.pointer.interact_pos())
            .map(|pos| card_rect.contains(pos))
            .unwrap_or(false);
        if area_resp.double_clicked() && !ptr_in_card {
            self.start_open(false);
        }
        if tip_hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    fn start_open(&mut self, prefer_second: bool) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        let lang = self.settings.language;
        thread::spawn(move || {
            let all_exts = raw_support::all_dialog_exts();
            let raw_exts: Vec<&str> = raw_support::RAW_EXTS.to_vec();
            let std_exts: Vec<&str> = raw_support::STANDARD_EXTS.to_vec();
            let paths = rfd::FileDialog::new()
                .add_filter(tr(lang, "dlg_all"), &all_exts)
                .add_filter(tr(lang, "dlg_raw"), &raw_exts)
                .add_filter(tr(lang, "dlg_std"), &std_exts)
                .add_filter(tr(lang, "dlg_any"), &["*"])
                .pick_files()
                .unwrap_or_default();
            let _ = tx.send(WorkerMsg::Picked {
                paths,
                prefer_second,
            });
        });
    }

    fn spawn_decode(&mut self, path: PathBuf, slot_second: bool, keep_adjustments: bool) {
        if self.preview_pair {
            self.teardown_preview_pair();
        }
        if !keep_adjustments {
            self.reset_adjustments();
        }
        self.loading += 1;
        if slot_second {
            self.slot_target_b = Some(path.clone());
        } else {
            self.slot_target_a = Some(path.clone());
        }
        let req_id = if slot_second {
            self.slot_gen_b += 1;
            self.slot_gen_b
        } else {
            self.slot_gen_a += 1;
            self.slot_gen_a
        };
        logging::log(&format!(
            "spawn_decode slot={} req_id={req_id} path={}",
            if slot_second { "B" } else { "A" },
            path.display()
        ));
        self.in_flight_paths.push(path.clone());
        self.loading_fx.wake();
        let tx = self.tx.clone();
        let gate = self.gate.clone();
        let max_tex = self.max_tex_side;
        let path_on_err = path.clone();
        let spawn_res = thread::Builder::new()
            .name(format!("decode-{}", if slot_second { "B" } else { "A" }))
            .spawn(move || {
                let started = Instant::now();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    decode_shot(&path, &gate, max_tex)
                }));
                match result {
                    Ok(Ok(decoded)) => {
                        logging::log(&format!(
                            "decode ok req_id={req_id} {}x{} in {:?} path={}",
                            decoded.original_size.0,
                            decoded.original_size.1,
                            started.elapsed(),
                            path.display()
                        ));
                        let _ = tx.send(WorkerMsg::Loaded {
                            decoded: Box::new(decoded),
                            slot_second,
                            req_id,
                        });
                    }
                    Ok(Err(err)) => {
                        logging::log(&format!(
                            "decode err req_id={req_id} in {:?} path={}: {err}",
                            started.elapsed(),
                            path.display()
                        ));
                        let _ = tx.send(WorkerMsg::Failed {
                            path: path.clone(),
                            err,
                            panicked: false,
                        });
                    }
                    Err(payload) => {
                        let pmsg = logging::panic_message(&payload);
                        logging::log(&format!(
                            "decode PANIC caught req_id={req_id} path={}: {pmsg}",
                            path.display()
                        ));
                        let _ = tx.send(WorkerMsg::Failed {
                            path: path.clone(),
                            err: pmsg,
                            panicked: true,
                        });
                    }
                }
            });
        if let Err(err) = spawn_res {
            self.loading = self.loading.saturating_sub(1);
            self.in_flight_paths.retain(|p| p != &path_on_err);
            logging::log(&format!("decode thread spawn failed: {err}"));
            self.status = AppStatus::ThreadError(err.to_string());
        }
    }

    fn is_supported_file(path: &Path) -> bool {
        path.is_file() && path_has_image_ext(path)
    }

    fn expand_paths(raw_paths: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for path in raw_paths {
            if path.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&path) {
                    let mut files: Vec<PathBuf> = entries
                        .filter_map(|e| e.ok().map(|entry| entry.path()))
                        .filter(|p| Self::is_supported_file(p))
                        .collect();
                    files.sort();
                    out.extend(files.into_iter().take(2));
                }
            } else if Self::is_supported_file(&path) {
                out.push(path);
            }
            if out.len() >= 2 {
                break;
            }
        }
        out
    }

    fn enqueue_paths(&mut self, raw_paths: Vec<PathBuf>, prefer_second: bool) {
        let paths = Self::expand_paths(raw_paths);
        if paths.is_empty() {
            self.status = AppStatus::BadDrop;
            return;
        }
        let count = paths.len();
        for (idx, path) in paths.into_iter().enumerate() {
            let slot_second = if count >= 2 { idx == 1 } else { prefer_second };
            self.spawn_decode(path, slot_second, false);
        }
        self.status = if count >= 2 {
            AppStatus::LoadingTwo
        } else if prefer_second {
            AppStatus::LoadingB
        } else {
            AppStatus::LoadingOne
        };
    }

    fn clear_b(&mut self) {
        if self.preview_pair {
            self.teardown_preview_pair();
        }
        self.shot_b = None;
        self.compare_mode = false;
        self.diff_cache = None;
        self.reset_adjustments();
    }

    fn reset_adjustments(&mut self) {
        self.preview_vals = [0.0, 0.0, 100.0, 100.0, 100.0];
        self.apply_target = None;
        self.apply_vel = [0.0; 5];
        self.preview_pair_opt_out = false;
        self.preview_pair_idle_since = None;
        self.ev_preview = None;
        self.full_ev_tex = None;
    }

    fn navigate_folder(&mut self, forward: bool, into_second: bool) {
        let anchor = if into_second {
            self.slot_target_b
                .clone()
                .or_else(|| self.shot_b.as_ref().map(|s| s.source_path.clone()))
                .or_else(|| self.slot_target_a.clone())
                .or_else(|| self.shot_a.as_ref().map(|s| s.source_path.clone()))
        } else {
            self.slot_target_a
                .clone()
                .or_else(|| self.shot_a.as_ref().map(|s| s.source_path.clone()))
        };
        let Some(anchor) = anchor else {
            logging::log(&format!("navigate forward={forward} into_b={into_second}: no anchor"));
            return;
        };
        let Some(dir) = anchor.parent() else {
            logging::log(&format!("navigate: anchor has no parent: {}", anchor.display()));
            return;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            logging::log(&format!("navigate: read_dir failed for {}", dir.display()));
            return;
        };
        let mut files: Vec<(String, PathBuf)> = entries
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| Self::is_supported_file(p))
            .map(|p| {
                let key = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                (key, p)
            })
            .collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        if files.len() < 2 {
            logging::log(&format!(
                "navigate: <2 supported files in {}",
                dir.display()
            ));
            return;
        }
        let pos = files
            .iter()
            .position(|(_, p)| p.file_name() == anchor.file_name())
            .unwrap_or(0);
        let next = if forward {
            (pos + 1) % files.len()
        } else {
            (pos + files.len() - 1) % files.len()
        };
        logging::log(&format!(
            "navigate forward={forward} into_b={into_second} pos={pos}/{files_len} next={next} -> {}",
            files[next].1.display(),
            files_len = files.len()
        ));
        self.spawn_decode(files[next].1.clone(), into_second, true);
    }

    fn poll_ipc(&mut self, ctx: &egui::Context) {
        let mut streams = Vec::new();
        if let Some(listener) = self.ipc_listener.as_ref() {
            for _ in 0..32 {
                match listener.accept() {
                    Ok((stream, _)) => streams.push(stream),
                    Err(_) => break,
                }
            }
        }

        for stream in streams {
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
            let mut text = String::new();
            let mut limited = stream.take(65_536);
            if limited.read_to_string(&mut text).is_ok() {
                for line in text.lines() {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    let path = PathBuf::from(line);
                    if path_has_image_ext(&path) && !self.ipc_pending_paths.contains(&path) {
                        self.ipc_pending_paths.push(path);
                    }
                }
            }
            self.ipc_flush_at = Some(Instant::now() + Duration::from_millis(220));
        }

        if let Some(deadline) = self.ipc_flush_at {
            if Instant::now() >= deadline {
                self.ipc_flush_at = None;
                let paths = std::mem::take(&mut self.ipc_pending_paths);
                if !paths.is_empty() {
                    self.enqueue_paths(paths, false);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
    }

    fn paint_review_tab(&mut self, root_ui: &mut egui::Ui, ctx: &egui::Context, lang: Language) {
        let Some(home_rect) = self.review_tab_home_rect else {
            return;
        };
        let screen = ctx.content_rect();
        let dock_rect = self.review_tab_dock_rect.unwrap_or_else(|| {
            let fallback_center = pos2(
                screen.right() - 18.0,
                home_rect.center().y - 12.0 + 62.0 + 50.0,
            );
            Rect::from_center_size(fallback_center, Vec2::new(24.0, 100.0))
        });

        let target = if self.right_panel_collapsed { 1.0 } else { 0.0 };
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        if glass::perf_mode() {
            self.review_tab_t = target;
            self.review_tab_vel = 0.0;
        } else if dt > 0.0 {
            let k = 165.0;
            let c = 21.0;
            let steps = ((dt * 240.0).ceil() as usize).clamp(1, 16);
            let h = dt / steps as f32;
            for _ in 0..steps {
                let accel = -k * (self.review_tab_t - target) - c * self.review_tab_vel;
                self.review_tab_vel += accel * h;
                self.review_tab_t += self.review_tab_vel * h;
            }
        }
        if (self.review_tab_t - target).abs() > 0.001 || self.review_tab_vel.abs() > 0.01 {
            ctx.request_repaint();
        }

        let s = self.review_tab_t.clamp(-0.10, 1.10);
        let sc = s.clamp(0.0, 1.0);
        let u = 1.0 - s;
        let p0 = home_rect.center();
        let p2 = dock_rect.center();
        let ctrl = pos2(p0.x + (p2.x - p0.x) * 0.16, p2.y);
        let cx = u * u * p0.x + 2.0 * u * s * ctrl.x + s * s * p2.x;
        let cy = u * u * p0.y + 2.0 * u * s * ctrl.y + s * s * p2.y;
        let ease_io = |x: f32| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        let width_t = ease_io(s / 0.72);
        let height_t = ease_io((s - 0.60) / 0.40);
        let w = (home_rect.width() * (1.0 - width_t) + 24.0 * width_t).max(12.0);
        let h = (home_rect.height() * (1.0 - height_t) + 100.0 * height_t).max(12.0);
        let pill_rect = Rect::from_center_size(pos2(cx, cy), Vec2::new(w, h));
        let rad = (w.min(h) * 0.5).min(10.0 * (1.0 - height_t) + 12.0 * height_t).max(2.0);

        let tab_label = tr(lang, "panel_title");
        let layer_id = egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique("review_tab_overlay_layer"),
        );
        let max_rect = pill_rect.expand(20.0);

        let out = root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(max_rect),
            |ui| {
                ui.set_clip_rect(max_rect);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let resp = ui.interact(
                    pill_rect,
                    egui::Id::unique("review_tab_floating_btn"),
                    Sense::click(),
                );
                let hovered = resp.hovered();
                let painter = ui.painter();

                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(rad),
                        ..glass::ShapeOverrides::default()
                    };
                    painter.add(glass::make_shape_over(
                        pill_rect,
                        None,
                        egui::Id::unique("review_tab_glass"),
                        1.0,
                        over,
                    ));
                } else {
                    let bg = if hovered {
                        Color32::from_rgb(44, 46, 54)
                    } else {
                        Color32::from_rgb(33, 35, 41)
                    };
                    painter.rect_filled(pill_rect, rad, bg);
                    painter.rect_stroke(
                        pill_rect,
                        rad,
                        Stroke::new(
                            1.0,
                            accent().gamma_multiply(if hovered { 0.85 } else { 0.4 }),
                        ),
                        egui::StrokeKind::Inside,
                    );
                }

                let arrow_center_t = ease_io(s / 0.34);
                let ax = (pill_rect.right() - 15.0) * (1.0 - arrow_center_t) + pill_rect.center().x * arrow_center_t;
                let text_alpha = (1.0 - sc / 0.42).clamp(0.0, 1.0);
                if text_alpha > 0.01 {
                    let clip_right = (ax - 7.0).max(pill_rect.left() + 2.0).min(pill_rect.right() - 2.0);
                    let text_clip = Rect::from_min_max(
                        pos2(pill_rect.left() + 2.0, pill_rect.top()),
                        pos2(clip_right, pill_rect.bottom()),
                    );
                    painter.with_clip_rect(text_clip).text(
                        pos2(pill_rect.left() + 14.0, pill_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        tab_label,
                        FontId::proportional(11.5),
                        INK.gamma_multiply(text_alpha),
                    );
                }
                let ay = pill_rect.center().y * (1.0 - height_t) + (pill_rect.top() + 18.0) * height_t;
                let ang = (sc * 1.6).clamp(0.0, 1.0) * std::f32::consts::PI;
                let (sin_a, cos_a) = ang.sin_cos();
                let base_pts = [(3.0f32, 0.0f32), (-3.5, -4.5), (-3.5, 4.5)];
                let pts: Vec<Pos2> = base_pts
                    .iter()
                    .map(|(px, py)| {
                        pos2(
                            ax + px * cos_a - py * sin_a,
                            ay + px * sin_a + py * cos_a,
                        )
                    })
                    .collect();
                painter.add(egui::Shape::convex_polygon(pts, accent(), Stroke::NONE));

                let strip_alpha = ((height_t - 0.45) / 0.55).clamp(0.0, 1.0);
                if strip_alpha > 0.01 {
                    let scx = pill_rect.center().x;
                    let sp = painter.with_clip_rect(pill_rect.shrink(1.0));
                    for idx in 0..3 {
                        let ly = (pill_rect.top() + 42.0 + idx as f32 * 9.0).round();
                        let col = if idx == 0 {
                            accent().gamma_multiply(strip_alpha)
                        } else {
                            INK.gamma_multiply(strip_alpha * 0.8)
                        };
                        sp.line_segment([pos2(scx - 5.5, ly), pos2(scx + 5.5, ly)], Stroke::new(1.8, col));
                    }
                }

                let tip = if sc < 0.5 {
                    tr(lang, "right_collapse_tip")
                } else {
                    tr(lang, "right_expand_tip")
                };
                let resp = if hovered {
                    resp.sl_tip(tip)
                } else {
                    resp
                };
                resp.clicked()
            },
        );

        if out.inner {
            self.right_panel_collapsed = !self.right_panel_collapsed;
            ctx.request_repaint();
        }
    }


    fn morph_arc(a: Rect, b: Rect, t: f32, arc: f32) -> Rect {
        let s = t.clamp(-0.14, 1.24);
        let u = 1.0 - s;
        let p0 = a.center();
        let p2 = b.center();
        let ctrl = pos2((p0.x + p2.x) * 0.5 + arc, (p0.y + p2.y) * 0.5 - 22.0);
        let cx = u * u * p0.x + 2.0 * u * s * ctrl.x + s * s * p2.x;
        let cy = u * u * p0.y + 2.0 * u * s * ctrl.y + s * s * p2.y;
        let w = (a.width() + (b.width() - a.width()) * s).max(10.0);
        let h = (a.height() + (b.height() - a.height()) * s).max(8.0);
        Rect::from_center_size(pos2(cx, cy), vec2(w, h))
    }

    fn toggle_loupe_tool(&mut self) {
        if self.shot_a.is_none() {
            return;
        }
        if self.loupe_on {
            if self.dock_popup == Some(5) {
                self.loupe_on = false;
                self.dock_popup = None;
            } else {
                self.dock_popup = Some(5);
            }
        } else {
            self.loupe_on = true;
            self.loupe_pos_init = false;
            self.loupe_last_tex = None;
            self.dock_popup = Some(5);
        }
    }

    fn poll_ev_results(&mut self, ctx: &egui::Context) {
        let mut latest = None;
        while let Ok(msg) = self.ev_rx.try_recv() {
            self.ev_in_flight = false;
            latest = Some(msg);
        }
        let Some(msg) = latest else { return; };
        let rgba = msg.rgba;
        let img = ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
        let tex = ctx.load_texture("secondlook_adjust_preview", img.clone(), TextureOptions::LINEAR);
        let tex_near = ctx.load_texture("secondlook_adjust_preview / nearest", img, TextureOptions::NEAREST);
        let clip_sh = ctx.load_texture("secondlook_preview_clip_sh", ColorImage::from_rgba_unmultiplied([msg.clip.shadow.width() as usize, msg.clip.shadow.height() as usize], msg.clip.shadow.as_raw()), TextureOptions::LINEAR);
        let clip_hi = ctx.load_texture("secondlook_preview_clip_hi", ColorImage::from_rgba_unmultiplied([msg.clip.highlight.width() as usize, msg.clip.highlight.height() as usize], msg.clip.highlight.as_raw()), TextureOptions::LINEAR);
        self.ev_preview = Some(EvPreview { base_tex: msg.base_tex, key: msg.key, tex, tex_near, rgba, feedback: msg.feedback, clip_sh, clip_hi });
        self.ev_gen = self.ev_gen.wrapping_add(1);
        self.diff_cache = None;
        ctx.request_repaint();
    }
    fn adjusts_shot_b(&self) -> bool {
        self.compare_mode && self.shot_b.is_some()
    }

    fn adjust_target_shot(&self) -> Option<&Shot> {
        if self.preview_pair {
            if self.preview_pair_in_a {
                self.shot_a.as_ref()
            } else {
                self.shot_b.as_ref()
            }
        } else if self.adjusts_shot_b() {
            self.shot_b.as_ref().or(self.shot_a.as_ref())
        } else {
            self.shot_a.as_ref().or(self.shot_b.as_ref())
        }
    }

    fn swap_slots(&mut self) {
        std::mem::swap(&mut self.shot_a, &mut self.shot_b);
        self.diff_cache = None;
        if self.preview_pair {
            self.preview_pair_in_a = !self.preview_pair_in_a;
        }
    }

    fn teardown_preview_pair(&mut self) {
        if !self.preview_pair {
            return;
        }
        if self.preview_pair_in_a {
            self.shot_a = self.shot_b.take();
        } else {
            self.shot_b = None;
        }
        self.preview_pair = false;
        self.preview_pair_in_a = false;
        self.preview_pair_closing = false;
        self.compare_mode = false;
        self.diff_cache = None;
        self.pair_prev_req_id = self.pair_prev_req_id.wrapping_add(1);
        self.preview_pair_idle_since = None;
        self.edit_split_t = 0.0;
        self.edit_split_vel = 0.0;
    }

    fn spawn_preview_pair(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let Some(a) = self.shot_a.as_ref() else {
            return;
        };
        let mut b = a.clone();
        b.full_tex = None;
        b.full_hi = None;
        let init_rgba = apply_preview_rgba(&b.rgba, &preview_from_vals(&self.preview_vals));
        b.texture = ctx.load_texture(
            "secondlook_pair_preview",
            ColorImage::from_rgba_unmultiplied(
                [init_rgba.width() as usize, init_rgba.height() as usize],
                init_rgba.as_raw(),
            ),
            TextureOptions::LINEAR,
        );
        b.texture_nearest = ctx.load_texture(
            "secondlook_pair_preview / nearest",
            ColorImage::from_rgba_unmultiplied(
                [init_rgba.width() as usize, init_rgba.height() as usize],
                init_rgba.as_raw(),
            ),
            TextureOptions::NEAREST,
        );
        b.rgba = init_rgba;
        self.view_b = self.view_a;
        self.edit_split_t = 0.0;
        self.edit_split_vel = 0.0;
        self.preview_pair_closing = false;
        b.name = format!("{} ({})", a.name, tr(lang, "edited_suffix"));
        self.shot_b = Some(b);
        self.preview_pair = true;
        self.preview_pair_in_a = false;
        self.compare_mode = true;
        self.diff_cache = None;
        self.ev_preview = None;
        self.pair_prev_done_key = [i32::MIN; 5];
        self.pair_prev_full_key = [i32::MIN; 5];
        self.full_ev_tex = None;
        self.pair_prev_req_id = self.pair_prev_req_id.wrapping_add(1);
        self.preview_pair_idle_since = None;
    }

    fn sync_preview_pair(&mut self, ctx: &egui::Context) {
        const IDLE_DELAY: Duration = Duration::from_millis(800);

        let pointer_down = ctx.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
        let params_active = preview_params_active(&preview_from_vals(&self.preview_vals));

        if self.preview_pair {
            let orig_ok = if self.preview_pair_in_a {
                self.shot_b.is_some()
            } else {
                self.shot_a.is_some()
            };
            let edit_ok = if self.preview_pair_in_a {
                self.shot_a.is_some()
            } else {
                self.shot_b.is_some()
            };
            let enabled_ok = self.settings.preview_as_pair
                && self.compare_mode
                && orig_ok
                && edit_ok;

            if !enabled_ok {
                if !self.compare_mode {
                    self.preview_pair_opt_out = true;
                }
                self.teardown_preview_pair();
                return;
            }

            if self.preview_pair_closing
                && !params_active
                && self.edit_split_t <= 0.004
                && self.edit_split_vel.abs() < 0.05
            {
                self.teardown_preview_pair();
                return;
            }

            if params_active || pointer_down {
                self.preview_pair_idle_since = None;
                self.preview_pair_closing = false;
            } else {
                let now = Instant::now();
                let since = *self.preview_pair_idle_since.get_or_insert(now);
                if now.duration_since(since) >= IDLE_DELAY || self.preview_pair_closing {
                    self.preview_pair_closing = true;
                }
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            return;
        }

        self.preview_pair_idle_since = None;
        let want_spawn = self.settings.preview_as_pair
            && !self.preview_pair_opt_out
            && !self.settings_open
            && self.shot_a.is_some()
            && self.shot_b.is_none()
            && params_active;

        if want_spawn {
            self.spawn_preview_pair(ctx);
        }
    }

    fn ensure_preview_pair(&mut self, ctx: &egui::Context) {
        if !self.preview_pair || self.pair_prev_busy {
            return;
        }
        let p = preview_from_vals(&self.preview_vals);
        let key = [
            (p.ev * 100.0).round() as i32,
            p.wb.round() as i32,
            p.vibr.round() as i32,
            p.sat.round() as i32,
            p.con.round() as i32,
        ];
        if key != self.pair_prev_seen_key {
            self.pair_prev_seen_key = key;
            self.pair_prev_change_at = Instant::now();
        }
        let include_full = cfg!(feature = "pro")
            && !ctx.input(|i| i.pointer.button_down(egui::PointerButton::Primary))
            && Instant::now().duration_since(self.pair_prev_change_at) >= Duration::from_millis(120);
        let need_fast = self.pair_prev_done_key != key;
        let need_full = cfg!(feature = "pro") && self.pair_prev_full_key != key && include_full;
        if !need_fast && !need_full {
            return;
        }
        let orig = if self.preview_pair_in_a {
            self.shot_b.as_ref()
        } else {
            self.shot_a.as_ref()
        };
        let Some(rgba) = orig.map(|s| s.rgba.clone()) else {
            return;
        };
        let orig_hi = orig.and_then(|s| s.full_hi.clone());
        let max_tex = self.max_tex_side;
        self.pair_prev_busy = true;
        self.pair_prev_req_id += 1;
        let req_id = self.pair_prev_req_id;
        let tx = self.pair_prev_tx.clone();
        thread::spawn(move || {
            let out = apply_preview_rgba(&rgba, &p);
            let feedback = Feedback::from_rgba(&out);
            let clip = analysis::build_clip_masks(&out);
            let (gw, gh) = analysis::fit_within(
                out.width(),
                out.height(),
                GRAY_MAX_SIDE,
                GRAY_MAX_SIDE,
            );
            let luma = image::imageops::grayscale(&out);
            let gray = luma_to_rgba(&image::imageops::resize(
                &luma,
                gw,
                gh,
                image::imageops::FilterType::Triangle,
            ));
            let glass_blur = if glass::is_enabled() {
                let (gw, gh) = analysis::fit_within(
                    out.width(),
                    out.height(),
                    GLASS_BLUR_MAX_SIDE,
                    GLASS_BLUR_MAX_SIDE,
                );
                let small = image::imageops::resize(
                    &out,
                    gw.max(1),
                    gh.max(1),
                    image::imageops::FilterType::Triangle,
                );
                Some(image::imageops::blur(&small, 1.8))
            } else {
                None
            };
            let full_part = if need_full {
                orig_hi.as_ref().map(|hi| {
                    let rgb16 = apply_preview_rgb16(&hi.rgb, &p);
                    let mips = CpuMipChain::from_rgb16(&rgb16, hi.w, hi.h, max_tex, true);
                    PairFullPart {
                        key,
                        hi: HiBuf {
                            w: hi.w,
                            h: hi.h,
                            rgb: rgb16,
                            alpha: hi.alpha.clone(),
                        },
                        mips,
                    }
                })
            } else {
                None
            };
            let _ = tx.send(PairPreviewMsg {
                req_id,
                key,
                rgba: out,
                feedback,
                clip_sh: clip.shadow,
                clip_hi: clip.highlight,
                gray,
                glass_blur,
                full_part,
            });
        });
    }

    fn poll_pair_preview(&mut self, ctx: &egui::Context) {
        let mut latest = None;
        while let Ok(msg) = self.pair_prev_rx.try_recv() {
            self.pair_prev_busy = false;
            if msg.req_id == self.pair_prev_req_id {
                latest = Some(msg);
            }
        }
        let Some(msg) = latest else {
            return;
        };
        if !self.preview_pair {
            return;
        }
        let PairPreviewMsg {
            key,
            rgba,
            feedback,
            clip_sh,
            clip_hi,
            gray,
            glass_blur,
            full_part,
            ..
        } = msg;
        let tex = ctx.load_texture(
            "secondlook_pair_preview",
            ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            ),
            TextureOptions::LINEAR,
        );
        let tex_near = ctx.load_texture(
            "secondlook_pair_preview / nearest",
            ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            ),
            TextureOptions::NEAREST,
        );
        let gray_tex = ctx.load_texture(
            "secondlook_pair_preview / gray",
            ColorImage::from_rgba_unmultiplied(
                [gray.width() as usize, gray.height() as usize],
                gray.as_raw(),
            ),
            TextureOptions::LINEAR,
        );
        let clip_sh_tex = ctx.load_texture(
            "secondlook_pair_preview / clip_sh",
            ColorImage::from_rgba_unmultiplied(
                [clip_sh.width() as usize, clip_sh.height() as usize],
                clip_sh.as_raw(),
            ),
            TextureOptions::LINEAR,
        );
        let clip_hi_tex = ctx.load_texture(
            "secondlook_pair_preview / clip_hi",
            ColorImage::from_rgba_unmultiplied(
                [clip_hi.width() as usize, clip_hi.height() as usize],
                clip_hi.as_raw(),
            ),
            TextureOptions::LINEAR,
        );
        let glass_tex = glass_blur.and_then(|b| glass::GlassTexture::from_rgba(&b));
        let new_full_tex = full_part.as_ref().and_then(|part| {
            self.render_state
                .as_ref()
                .and_then(|rs| NativeTex::from_mips(rs, &part.mips).map(Arc::new))
        });
        let new_full_part_key = full_part.as_ref().map(|part| part.key);
        let new_full_hi = full_part.map(|part| Arc::new(part.hi));
        let target = if self.preview_pair_in_a {
            self.shot_a.as_mut()
        } else {
            self.shot_b.as_mut()
        };
        let Some(shot) = target else {
            return;
        };
        shot.texture = tex;
        shot.texture_nearest = tex_near;
        shot.gray = gray_tex;
        shot.clip_sh = clip_sh_tex;
        shot.clip_hi = clip_hi_tex;
        shot.rgba = rgba;
        shot.feedback = feedback;
        shot.glass_blur = glass_tex;
        if new_full_tex.is_some() && new_full_hi.is_some() {
            if let Some(ft) = &new_full_tex {
                logging::log(&format!(
                    "preview-pair full-res texture applied: gpu={}x{} bits=16",
                    ft.w, ft.h
                ));
            }
            shot.full_tex = new_full_tex;
            shot.full_hi = new_full_hi;
            self.pair_prev_full_key = new_full_part_key.unwrap_or(key);
        }
        self.pair_prev_done_key = key;
        self.diff_cache = None;
        ctx.request_repaint();
    }

    fn preview_key_of(p: &PreviewParams) -> [i32; 5] {
        [
            (p.ev * 100.0).round() as i32,
            p.wb.round() as i32,
            p.vibr.round() as i32,
            p.sat.round() as i32,
            p.con.round() as i32,
        ]
    }

    fn select_display_tex(&self, shot: &Shot) -> DisplayTex {
        let base_id = shot.texture.id();
        let near_id = shot.texture_nearest.id();
        let res = shot.texture.resolution();
        let base_w = res[0] as f32;
        let base_h = res[1] as f32;

        if cfg!(feature = "pro") {
            if !self.preview_pair {
                let p = preview_from_vals(&self.preview_vals);
                let key = Self::preview_key_of(&p);
                if preview_params_active(&p) {
                    if let Some(fb) = &self.full_ev_tex {
                        if fb.base_tex_id == base_id && fb.key == key {
                            let (fit_id, fit_w, fit_h) = match self.ev_preview.as_ref() {
                                Some(e) if e.base_tex == base_id && e.key == key => {
                                    let r = e.tex.resolution();
                                    (e.tex.id(), r[0] as f32, r[1] as f32)
                                }
                                _ => (base_id, base_w, base_h),
                            };
                            return DisplayTex {
                                linear: fb.tex.linear_id,
                                nearest: fb.tex.nearest_id,
                                fit_tex: fit_id,
                                fit_w_px: fit_w,
                                fit_h_px: fit_h,
                                w: fb.tex.w as f32,
                                h: fb.tex.h as f32,
                                respect_nearest_zoom: true,
                                hi: Some(fb.hi.clone()),
                            };
                        }
                    }
                    if let Some(t) = self.ev_texture_for(shot) {
                        let near = self
                            .ev_texture_nearest_for(shot)
                            .map(|h| h.id())
                            .unwrap_or(t.id());
                        let tr = t.resolution();
                        return DisplayTex {
                            linear: t.id(),
                            nearest: near,
                            fit_tex: t.id(),
                            fit_w_px: tr[0] as f32,
                            fit_h_px: tr[1] as f32,
                            w: tr[0] as f32,
                            h: tr[1] as f32,
                            respect_nearest_zoom: false,
                            hi: None,
                        };
                    }
                }
            }
            let full_ok = shot.full_hi.as_ref().map(|h| h.alpha.is_none()).unwrap_or(false)
                && (!self.preview_pair || self.pair_prev_full_key == Self::preview_key_of(&preview_from_vals(&self.preview_vals)));
            if let Some(ft) = shot.full_tex.as_ref().filter(|_| full_ok) {
                return DisplayTex {
                    linear: ft.linear_id,
                    nearest: ft.nearest_id,
                    fit_tex: base_id,
                    fit_w_px: base_w,
                    fit_h_px: base_h,
                    w: ft.w as f32,
                    h: ft.h as f32,
                    respect_nearest_zoom: true,
                    hi: if self.preview_pair { None } else { shot.full_hi.clone() },
                };
            }
            return DisplayTex {
                linear: base_id,
                nearest: near_id,
                fit_tex: base_id,
                fit_w_px: base_w,
                fit_h_px: base_h,
                w: base_w,
                h: base_h,
                respect_nearest_zoom: true,
                hi: if self.preview_pair { None } else { shot.full_hi.clone() },
            };
        }

        if let Some(t) = self.ev_texture_for(shot) {
            let near = self
                .ev_texture_nearest_for(shot)
                .map(|h| h.id())
                .unwrap_or(t.id());
            let tr = t.resolution();
            return DisplayTex {
                linear: t.id(),
                nearest: near,
                fit_tex: t.id(),
                fit_w_px: tr[0] as f32,
                fit_h_px: tr[1] as f32,
                w: tr[0] as f32,
                h: tr[1] as f32,
                respect_nearest_zoom: false,
                hi: None,
            };
        }
        DisplayTex {
            linear: base_id,
            nearest: near_id,
            fit_tex: base_id,
            fit_w_px: base_w,
            fit_h_px: base_h,
            w: base_w,
            h: base_h,
            respect_nearest_zoom: true,
            hi: None,
        }
    }

    fn poll_full_ev(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.full_ev_rx.try_recv() {
            self.full_ev_busy = false;
            if msg.req_id != self.full_ev_req_id || self.preview_pair {
                continue;
            }
            let p = preview_from_vals(&self.preview_vals);
            let cur_key = Self::preview_key_of(&p);
            let target_base = if self.compare_mode && self.shot_b.is_some() {
                self.shot_b.as_ref().map(|s| s.texture.id())
            } else {
                self.shot_a.as_ref().map(|s| s.texture.id())
            };
            if target_base != Some(msg.base_tex_id)
                || cur_key != msg.key
                || !preview_params_active(&p)
            {
                continue;
            }
            if let (Some(rs), Some((hi, mips))) = (&self.render_state, msg.data)
                && let Some(nt) = NativeTex::from_mips(rs, &mips)
            {
                logging::log(&format!(
                    "full-res graded texture applied: gpu={}x{} src={}x{} bits=16",
                    nt.w, nt.h, hi.w, hi.h
                ));
                self.full_ev_tex = Some(FullEvTex {
                    base_tex_id: msg.base_tex_id,
                    key: msg.key,
                    tex: Arc::new(nt),
                    hi: Arc::new(hi),
                });
                ctx.request_repaint();
            }
        }
    }

    fn ensure_full_ev_preview(&mut self, ctx: &egui::Context) {
        if !cfg!(feature = "pro") {
            return;
        }
        if self.preview_pair {
            self.full_ev_tex = None;
            return;
        }
        let shot = if self.compare_mode && self.shot_b.is_some() {
            self.shot_b.as_ref()
        } else {
            self.shot_a.as_ref()
        };
        let Some(shot) = shot else {
            self.full_ev_tex = None;
            return;
        };
        let p = preview_from_vals(&self.preview_vals);
        let key = Self::preview_key_of(&p);
        if key != self.full_ev_seen_key {
            self.full_ev_seen_key = key;
            self.full_ev_change_at = Instant::now();
        }
        let base_id = shot.texture.id();
        if let Some(fb) = &self.full_ev_tex
            && (fb.base_tex_id != base_id || fb.key != key)
        {
            self.full_ev_tex = None;
        }
        if !preview_params_active(&p) {
            return;
        }
        if self.full_ev_req_key == Some((key, base_id)) {
            return;
        }
        if self.full_ev_busy
            || ctx.input(|i| i.pointer.button_down(egui::PointerButton::Primary))
            || Instant::now().duration_since(self.full_ev_change_at) < Duration::from_millis(140)
        {
            return;
        }
        let Some(hi) = shot.full_hi.clone() else {
            return;
        };
        let max_tex = self.max_tex_side;
        self.full_ev_busy = true;
        self.full_ev_req_key = Some((key, base_id));
        self.full_ev_req_id = self.full_ev_req_id.wrapping_add(1);
        let req_id = self.full_ev_req_id;
        let tx = self.full_ev_tx.clone();
        thread::spawn(move || {
            let data = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let out = apply_preview_rgb16(&hi.rgb, &p);
                let mips = CpuMipChain::from_rgb16(&out, hi.w, hi.h, max_tex, true);
                (
                    HiBuf {
                        w: hi.w,
                        h: hi.h,
                        rgb: out,
                        alpha: hi.alpha.clone(),
                    },
                    mips,
                )
            }))
            .ok();
            let _ = tx.send(FullEvMsg {
                req_id,
                base_tex_id: base_id,
                key,
                data,
            });
        });
    }

    fn resize_rgb16(src: &[u16], w: u32, h: u32, dw: u32, dh: u32) -> Vec<u16> {
        if w == dw && h == dh {
            return src.to_vec();
        }
        match image::ImageBuffer::<image::Rgb<u16>, Vec<u16>>::from_raw(w, h, src.to_vec()) {
            Some(buf) => {
                image::imageops::resize(&buf, dw, dh, image::imageops::FilterType::Triangle)
                    .into_raw()
            }
            None => vec![0u16; (dw as usize) * (dh as usize) * 3],
        }
    }

    fn current_diff_key(&self, a: &Shot, b: &Shot) -> Option<DiffKey> {
        if !cfg!(feature = "pro") || !self.compare_mode || !matches!(self.compare_view, CompareView::Difference)
        {
            return None;
        }
        let sa = self.select_display_tex(a);
        let sb = self.select_display_tex(b);
        let ha = sa.hi.as_ref()?;
        let hb = sb.hi.as_ref()?;
        Some(DiffKey {
            a_id: a.texture.id(),
            b_id: b.texture.id(),
            a_ptr: Arc::as_ptr(ha) as usize,
            b_ptr: Arc::as_ptr(hb) as usize,
            gain_key: (self.diff_gain * 10.0).round() as u32,
            gen_key: self.ev_gen,
        })
    }

    fn native_diff_for(&self, a: &Shot, b: &Shot) -> Option<Arc<NativeTex>> {
        let key = self.current_diff_key(a, b)?;
        self.diff_full_tex
            .as_ref()
            .and_then(|(k, tex)| if *k == key { Some(tex.clone()) } else { None })
    }

    fn poll_full_diff(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.diff_full_rx.try_recv() {
            self.diff_full_busy = false;
            if msg.req_id != self.diff_full_req_id {
                continue;
            }
            if let (Some(rs), Some(mips)) = (&self.render_state, msg.data)
                && let Some(nt) = NativeTex::from_mips(rs, &mips)
            {
                logging::log(&format!(
                    "full-res difference texture applied: gpu={}x{}",
                    nt.w, nt.h
                ));
                self.diff_full_tex = Some((msg.key, Arc::new(nt)));
                ctx.request_repaint();
            }
        }
    }

    fn ensure_full_diff(&mut self) {
        if !cfg!(feature = "pro") {
            return;
        }
        let (Some(a), Some(b)) = (self.shot_a.as_ref(), self.shot_b.as_ref()) else {
            return;
        };
        let Some(key) = self.current_diff_key(a, b) else {
            return;
        };
        if self.diff_full_req_key == Some(key) || self.diff_full_busy {
            return;
        }
        let sel_a = self.select_display_tex(a);
        let sel_b = self.select_display_tex(b);
        let (Some(ha), Some(hb)) = (sel_a.hi.clone(), sel_b.hi.clone()) else {
            return;
        };
        let max_tex = self.max_tex_side;
        let gain = self.diff_gain;
        self.diff_full_busy = true;
        self.diff_full_req_key = Some(key);
        self.diff_full_req_id = self.diff_full_req_id.wrapping_add(1);
        let req_id = self.diff_full_req_id;
        let tx = self.diff_full_tx.clone();
        thread::spawn(move || {
            let data = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (dw, dh) = full_res::fit_dims(ha.w.max(hb.w), ha.h.max(hb.h), max_tex);
                let diff: Vec<u16> = if ha.w == hb.w && ha.h == hb.h && dw == ha.w && dh == ha.h {
                    ha.rgb
                        .par_iter()
                        .zip(hb.rgb.par_iter())
                        .map(|(&x, &y)| {
                            ((x as f32 - y as f32).abs() * gain)
                                .clamp(0.0, 65535.0)
                                .round() as u16
                        })
                        .collect()
                } else {
                    let av = SecondLookApp::resize_rgb16(&ha.rgb, ha.w, ha.h, dw, dh);
                    let bv = SecondLookApp::resize_rgb16(&hb.rgb, hb.w, hb.h, dw, dh);
                    av.par_iter()
                        .zip(bv.par_iter())
                        .map(|(&x, &y)| {
                            ((x as f32 - y as f32).abs() * gain)
                                .clamp(0.0, 65535.0)
                                .round() as u16
                        })
                        .collect()
                };
                CpuMipChain::from_rgb16(&diff, dw, dh, max_tex, false)
            }))
            .ok();
            let _ = tx.send(DiffFullMsg { req_id, key, data });
        });
    }

    fn start_export(&mut self) {
        if self.export_busy {
            return;
        }
        let Some(shot) = self.adjust_target_shot() else {
            return;
        };
        let src_path = shot.source_path.clone();
        let params = preview_from_vals(&self.preview_vals);
        let angle = shot.straighten_deg;
        let stem = src_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "image".to_string());
        let file_name = format!("{stem}_edited.png");
        let dir = src_path.parent().map(|p| p.to_path_buf());
        let tx = self.tx.clone();
        self.export_busy = true;
        let spawn_res = thread::Builder::new().name("export-image".to_string()).spawn(move || {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut dlg = rfd::FileDialog::new().add_filter("PNG", &["png"]).add_filter("JPEG", &["jpg", "jpeg"]).add_filter("TIFF", &["tif", "tiff"]).set_file_name(&file_name);
                if let Some(d) = &dir {
                    dlg = dlg.set_directory(d);
                }
                let Some(mut save_path) = dlg.save_file() else { return Ok(None); };
                if save_path.extension().is_none() {
                    save_path.set_extension("png");
                }
                let ext_l = save_path.extension().and_then(|s| s.to_str()).unwrap_or("png").to_ascii_lowercase();
                let fmt = match ext_l.as_str() { "tif" | "tiff" => "TIFF", "jpg" | "jpeg" => "JPEG", _ => "PNG" }.to_string();
                let _ = tx.send(WorkerMsg::ExportStarted);
                let hi = raw_support::decode_hi_rgba(&src_path)?;
                let (mut img, _) = hi_to_dynamic(hi, &params);
                if angle.abs() > 0.01 {
                    img = horizon::straighten_dynamic(&img, angle);
                }
                let bits = save_image(img, &save_path)?;
                logging::log(&format!("exported {}-bit {} {} <- {}", bits, fmt, save_path.display(), src_path.display()));
                Ok(Some((save_path, bits, fmt)))
            }));
            match res {
                Ok(Ok(Some((saved, bits, fmt)))) => { let _ = tx.send(WorkerMsg::ExportDone { saved: Some(saved), bits, fmt, err: None }); }
                Ok(Ok(None)) => { let _ = tx.send(WorkerMsg::ExportDone { saved: None, bits: 0, fmt: String::new(), err: None }); }
                Ok(Err(err)) => { let _ = tx.send(WorkerMsg::ExportDone { saved: None, bits: 0, fmt: String::new(), err: Some(err) }); }
                Err(payload) => { let _ = tx.send(WorkerMsg::ExportDone { saved: None, bits: 0, fmt: String::new(), err: Some(format!("panic: {}", logging::panic_message(&payload))) }); }
            }
        });
        if let Err(e) = spawn_res {
            self.export_busy = false;
            self.status = AppStatus::ExportFailed(e.to_string());
        }
    }

    fn start_tiff_convert(&mut self) {
        if self.tiff_busy {
            return;
        }
        let mut paths: Vec<PathBuf> = Vec::new();
        for shot in [self.shot_a.as_ref(), self.shot_b.as_ref()].into_iter().flatten() {
            let ext = shot.source_path.extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase());
            if raw_support::is_heic_path(&shot.source_path)
                || raw_support::is_raw_path(&shot.source_path)
                || matches!(ext.as_deref(), Some("png") | Some("tif") | Some("tiff"))
                && !paths.contains(&shot.source_path)
            {
                paths.push(shot.source_path.clone());
            }
        }
        let direct = !paths.is_empty();
        let tx = self.tx.clone();
        let lang = self.settings.language;
        self.tiff_busy = true;
        let spawn_res = thread::Builder::new()
            .name("to-tiff".to_string())
            .spawn(move || {
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if !direct {
                        let exts = raw_support::all_dialog_exts();
                        paths = rfd::FileDialog::new()
                            .add_filter(tr(lang, "dlg_all"), &exts)
                            .pick_files()
                            .unwrap_or_default();
                    }
                    if paths.is_empty() {
                        return (0, 0, 0, None);
                    }
                    let _ = tx.send(WorkerMsg::TiffConvertStarted);
                    let default_params = PreviewParams::default();
                    let mut ok8 = 0usize;
                    let mut ok16 = 0usize;
                    let mut failed = 0usize;
                    let mut first_err: Option<String> = None;
                    for p in paths {
                        let out_res = raw_support::decode_hi_rgba(&p).and_then(|hi| {
                            let out_path = unique_tiff_path(&p);
                            let (img, bits) = hi_to_dynamic(hi, &default_params);
                            save_tiff(img, &out_path)?;
                            Ok((out_path, bits))
                        });
                        match out_res {
                            Ok((out_path, bits)) => {
                                if bits == 16 {
                                    ok16 += 1;
                                } else {
                                    ok8 += 1;
                                }
                                logging::log(&format!(
                                    "converted {bits}-bit TIFF {} -> {}",
                                    bits,
                                    out_path.display()
                                ));
                            }
                            Err(err) => {
                                failed += 1;
                                logging::log(&format!(
                                    "TIFF convert failed {}: {err}",
                                    p.display()
                                ));
                                if first_err.is_none() {
                                    first_err = Some(err);
                                }
                            }
                        }
                    }
                    (ok8, ok16, failed, first_err)
                }));
                match res {
                    Ok((ok8, ok16, failed, first_err)) => {
                        let _ = tx.send(WorkerMsg::TiffConvertDone {
                            ok8,
                            ok16,
                            failed,
                            first_err,
                        });
                    }
                    Err(payload) => {
                        let _ = tx.send(WorkerMsg::TiffConvertDone {
                            ok8: 0,
                            ok16: 0,
                            failed: 1,
                            first_err: Some(format!(
                                "panic: {}",
                                logging::panic_message(&payload)
                            )),
                        });
                    }
                }
            });
        if let Err(err) = spawn_res {
            self.tiff_busy = false;
            self.status = AppStatus::ExportFailed(err.to_string());
        }
    }

    fn ensure_ev_preview(&mut self, ctx: &egui::Context) {
        if self.preview_pair { return; }
        let p = preview_from_vals(&self.preview_vals);
        if !preview_params_active(&p) { return; }
        let shot = if self.compare_mode && self.shot_b.is_some() { self.shot_b.as_ref() } else { self.shot_a.as_ref() };
        let Some(shot) = shot else { return; };
        let base_tex = shot.texture.id();
        let key = Self::preview_key_of(&p);
        let have = self.ev_preview.as_ref().map(|e| e.base_tex == base_tex && e.key == key).unwrap_or(false);
        if have || self.ev_in_flight { return; }
        self.ev_in_flight = true;
        let rgba = shot.rgba.clone();
        let tx = self.ev_tx.clone();
        thread::spawn(move || {
            let out = apply_preview_rgba(&rgba, &p);
            let feedback = Feedback::from_rgba(&out);
            let clip = analysis::build_clip_masks(&out);
            let _ = tx.send(EvResp { base_tex, key, rgba: out, feedback, clip });
        });
        ctx.request_repaint_after(Duration::from_millis(16));
    }
    fn ev_texture_for(&self, shot: &Shot) -> Option<TextureHandle> {
        if !preview_params_active(&preview_from_vals(&self.preview_vals)) { return None; }
        self.ev_preview.as_ref().filter(|e| e.base_tex == shot.texture.id()).map(|e| e.tex.clone())
    }
    fn ev_texture_nearest_for(&self, shot: &Shot) -> Option<TextureHandle> {
        if !preview_params_active(&preview_from_vals(&self.preview_vals)) { return None; }
        self.ev_preview.as_ref().filter(|e| e.base_tex == shot.texture.id()).map(|e| e.tex_near.clone())
    }
    fn edit_preview_rgba_for(&self, shot: &Shot) -> Option<&RgbaImage> {
        if self.preview_pair || !preview_params_active(&preview_from_vals(&self.preview_vals)) { return None; }
        let target = if self.compare_mode && self.shot_b.is_some() { self.shot_b.as_ref() } else { self.shot_a.as_ref() };
        let target = target?;
        if !std::ptr::eq(target, shot) { return None; }
        self.ev_preview.as_ref().filter(|e| e.base_tex == shot.texture.id()).map(|e| &e.rgba)
    }
    fn preview_clips_for(&self, shot: &Shot) -> Option<(egui::TextureId, egui::TextureId)> {
        if self.edit_preview_rgba_for(shot).is_some() {
            return self.ev_preview.as_ref().filter(|e| e.base_tex == shot.texture.id()).map(|e| (e.clip_sh.id(), e.clip_hi.id()));
        }
        None
    }

    fn diff_input_rgba<'a>(&'a self, s: &'a Shot) -> &'a RgbaImage {
        self.edit_preview_rgba_for(s).unwrap_or(&s.rgba)
    }

    fn effective_feedback(&self, shot: &Shot) -> Feedback {
        if self.edit_preview_rgba_for(shot).is_some() {
            if let Some(ev) = self.ev_preview.as_ref() {
                return ev.feedback.clone();
            }
        }
        shot.feedback.clone()
    }
    fn do_match_a(&mut self, kind: AdjustKind) {
        let (Some(a), Some(b)) = (self.shot_a.as_ref(), self.shot_b.as_ref()) else {
            return;
        };
        let small_a = image::imageops::thumbnail(&a.rgba, 192, 192);
        let small_b = image::imageops::thumbnail(&b.rgba, 192, 192);
        let base = preview_from_vals(&self.preview_vals);
        let v = match_a_preview_value(&small_a, &small_b, &base, kind);
        self.preview_vals[kind.idx()] = v;
    }

    fn preview_badge_text(&self) -> Option<String> {
        let p = preview_from_vals(&self.preview_vals);
        if !preview_params_active(&p) {
            return None;
        }
        let lang = self.settings.language;
        let mut parts: Vec<String> = Vec::new();
        if p.ev.abs() > 0.0005 {
            parts.push(format!("EV {:+.2}", p.ev));
        }
        if p.wb.abs() > 0.5 {
            parts.push(format!("{} {:+.0}K", tr(lang, "dock_wb"), p.wb));
        }
        if (p.vibr - 100.0).abs() > 0.05 {
            parts.push(format!("{} {:.0}%", tr(lang, "badge_vib"), p.vibr));
        }
        if (p.sat - 100.0).abs() > 0.05 {
            parts.push(format!("{} {:.0}%", tr(lang, "badge_sat"), p.sat));
        }
        if (p.con - 100.0).abs() > 0.05 {
            parts.push(format!("{} {:.0}%", tr(lang, "badge_con"), p.con));
        }
        if parts.is_empty() { None } else { Some(parts.join("  ·  ")) }
    }

    fn paint_loupe(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        scene: Option<&glass::GlassScene>,
    ) {
        let perf = glass::perf_mode();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let pane_rect = self.center_pane_rect.unwrap_or_else(|| ctx.content_rect());
        let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
        let over_dock = pointer_pos
            .map(|p| self.dock_ui_rects.iter().any(|r| r.contains(p)) || self.minimap_rect.map(|r| r.contains(p)).unwrap_or(false))
            .unwrap_or(false);
        let want_visible = self.loupe_on
            && !self.settings_open
            && self.settings_dd.menu_anim < 0.05
            && !over_dock
            && pointer_pos.map(|p| pane_rect.contains(p)).unwrap_or(false);

        let btn_home = self.dock_btn_rects[0];
        let dock_pt = if btn_home.width() > 4.0 && btn_home.height() > 4.0 {
            btn_home.center()
        } else {
            pos2(pane_rect.center().x, pane_rect.top() + 28.0)
        };

        let target_t = if want_visible { 1.0 } else { 0.0 };
        if perf {
            self.loupe_t = target_t;
            self.loupe_vel = 0.0;
            self.loupe_mag_cur = self.loupe_mag_target;
            self.loupe_mag_vel = 0.0;
            self.loupe_size_cur = self.loupe_size_target;
            self.loupe_size_vel = 0.0;
        } else {
            let (kt, ct) = if want_visible { (235.0f32, 19.0f32) } else { (290.0f32, 25.0f32) };
            step_dd_spring(&mut self.loupe_t, &mut self.loupe_vel, target_t, kt, ct, dt);
            step_dd_spring(&mut self.loupe_mag_cur, &mut self.loupe_mag_vel, self.loupe_mag_target, 280.0, 25.0, dt);
            step_dd_spring(&mut self.loupe_size_cur, &mut self.loupe_size_vel, self.loupe_size_target, 300.0, 26.0, dt);
        }

        let target_pos = if want_visible {
            pointer_pos.unwrap_or(dock_pt)
        } else {
            dock_pt
        };
        if !self.loupe_pos_init {
            self.loupe_pos_init = true;
            self.loupe_pos_cur = dock_pt;
            self.loupe_pos_vel = Vec2::ZERO;
        }
        if perf {
            self.loupe_pos_cur = target_pos;
            self.loupe_pos_vel = Vec2::ZERO;
        } else {
            let kp = 960.0f32;
            let cp = 2.0 * kp.sqrt() * 0.86;
            let dtp = dt.clamp(0.0, 0.04);
            let steps = ((dtp * 240.0).ceil() as usize).clamp(1, 12);
            let h = dtp / steps as f32;
            for _ in 0..steps {
                let ax = -kp * (self.loupe_pos_cur.x - target_pos.x) - cp * self.loupe_pos_vel.x;
                let ay = -kp * (self.loupe_pos_cur.y - target_pos.y) - cp * self.loupe_pos_vel.y;
                self.loupe_pos_vel.x += ax * h;
                self.loupe_pos_vel.y += ay * h;
                self.loupe_pos_cur.x += self.loupe_pos_vel.x * h;
                self.loupe_pos_cur.y += self.loupe_pos_vel.y * h;
            }
        }

        if self.loupe_t < 0.008 {
            if !want_visible {
                self.loupe_t = 0.0;
                self.loupe_vel = 0.0;
            }
            if (self.loupe_t - target_t).abs() > 0.004 || want_visible {
                ctx.request_repaint();
            }
            return;
        }

        let lc = self.loupe_pos_cur;

        let exact = self
            .loupe_frames
            .iter()
            .find(|f| f.pane_rect.contains(lc) && f.draw_rect.contains(lc))
            .or_else(|| {
                self.loupe_frames
                    .iter()
                    .find(|f| f.pane_rect.contains(lc))
            });

        if let Some(frame) = exact {
            self.loupe_last_slot = frame.slot;
            self.loupe_last_tex = Some(if self.settings.loupe_pixel {
                frame.tex_near
            } else {
                frame.tex
            });
            self.loupe_last_draw = frame.draw_rect;
            self.loupe_last_uv = frame.uv;
        }

        let (Some(tex_id), dr, uv) = (
            self.loupe_last_tex,
            self.loupe_last_draw,
            self.loupe_last_uv,
        ) else {
            if self.loupe_t > 0.01 {
                ctx.request_repaint();
            }
            return;
        };
        if dr.width() < 4.0 || dr.height() < 4.0 {
            return;
        }

        let fx = ((lc.x - dr.min.x) / dr.width()).clamp(0.0, 1.0);
        let fy = ((lc.y - dr.min.y) / dr.height()).clamp(0.0, 1.0);
        let u0 = uv.min.x + fx * uv.width();
        let v0 = uv.min.y + fy * uv.height();



        let t_vis = self.loupe_t;
        let ease = t_vis.clamp(0.0, 1.0);
        let base_r = (self.loupe_size_cur * 0.5).clamp(24.0, 240.0);
        let scale_r = (0.18 + 0.82 * t_vis).max(0.08);
        let r_img = base_r * scale_r;
        let r_ring = r_img + (12.0 * scale_r).max(5.0);
        let screen = ctx.content_rect();
        let clip_all = pane_rect.intersect(screen);
        if clip_all.width() < 10.0 || clip_all.height() < 10.0 {
            return;
        }
        let layer_id = egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique("loupe_overlay_layer"),
        );

        let mag = self.loupe_mag_cur.clamp(1.0, 24.0);
        root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(clip_all),
            |ui| {
                ui.set_clip_rect(clip_all);
                let painter = ui.painter();

                let ring_rect = Rect::from_center_size(lc, Vec2::splat(r_ring * 2.0));
                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(r_ring),
                        brightness: Some(1.12),
                        ..glass::ShapeOverrides::default()
                    };
                    painter.add(glass::make_shape_over_clipped(
                        ring_rect,
                        scene,
                        egui::Id::unique("loupe_glass_ring"),
                        ease,
                        over,
                        Some(clip_all),
                    ));
                } else {
                    painter.circle_filled(
                        lc,
                        r_ring,
                        Color32::from_rgba_unmultiplied(20, 21, 26, settings::ui_bg_alpha((235.0 * ease) as u8)),
                    );
                    painter.circle_stroke(
                        lc,
                        r_ring,
                        Stroke::new(1.4, accent().gamma_multiply(0.6 * ease)),
                    );
                }

                let mut mesh = egui::Mesh::with_texture(tex_id);
                let vcol = Color32::from_white_alpha((255.0 * ease).round() as u8);
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: lc,
                    uv: pos2(u0, v0),
                    color: vcol,
                });
                let segs = 72usize;
                for k in 0..=segs {
                    let a = k as f32 / segs as f32 * std::f32::consts::TAU;
                    let (sa, ca) = a.sin_cos();
                    let dx = ca * r_img;
                    let dy = sa * r_img;
                    let u = u0 + (dx / mag) / dr.width().max(1.0) * uv.width();
                    let v = v0 + (dy / mag) / dr.height().max(1.0) * uv.height();
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: pos2(lc.x + dx, lc.y + dy),
                        uv: pos2(u, v),
                        color: vcol,
                    });
                }
                for k in 0..segs {
                    mesh.indices.push(0);
                    mesh.indices.push((k + 1) as u32);
                    mesh.indices.push((k + 2) as u32);
                }
                painter.add(egui::Shape::mesh(mesh));

                painter.circle_stroke(
                    lc,
                    r_img,
                    Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, (110.0 * ease) as u8)),
                );

                for (ox, oy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    let p_a = pos2(lc.x + ox * 5.0, lc.y + oy * 5.0);
                    let p_b = pos2(lc.x + ox * 10.5, lc.y + oy * 10.5);
                    painter.line_segment(
                        [p_a, p_b],
                        Stroke::new(2.4, Color32::from_rgba_unmultiplied(0, 0, 0, (170.0 * ease) as u8)),
                    );
                    painter.line_segment(
                        [p_a, p_b],
                        Stroke::new(1.1, Color32::from_rgba_unmultiplied(255, 255, 255, (230.0 * ease) as u8)),
                    );
                }
            },
        );

        if !perf
            && ((self.loupe_t - target_t).abs() > 0.004
                || self.loupe_vel.abs() > 0.01
                || (self.loupe_mag_cur - self.loupe_mag_target).abs() > 0.005
                || self.loupe_mag_vel.abs() > 0.01
                || (self.loupe_size_cur - self.loupe_size_target).abs() > 0.05
                || self.loupe_size_vel.abs() > 0.1
                || want_visible)
        {
            ctx.request_repaint();
        }

        if self.loupe_last_slot == 2 {
            if let (Some(a), Some(b)) = (self.shot_a.as_ref(), self.shot_b.as_ref()) {
                let ha = self.select_display_tex(a).hi;
                let hb = self.select_display_tex(b).hi;
                let pa = self.edit_preview_rgba_for(a).map(|m| { let c = sample_rgba_nearest(m, u0, v0); [c[0] as u16 * 257, c[1] as u16 * 257, c[2] as u16 * 257] }).unwrap_or_else(|| sample_shot_u16(a, u0, v0, ha.as_deref()));
                let pb = self.edit_preview_rgba_for(b).map(|m| { let c = sample_rgba_nearest(m, u0, v0); [c[0] as u16 * 257, c[1] as u16 * 257, c[2] as u16 * 257] }).unwrap_or_else(|| sample_shot_u16(b, u0, v0, hb.as_deref()));
                let g = self.diff_gain;
                self.loupe_last_rgb = [
                    ((pb[0] as f32 - pa[0] as f32).abs() * g / 257.0).clamp(0.0, 255.0) as u8,
                    ((pb[1] as f32 - pa[1] as f32).abs() * g / 257.0).clamp(0.0, 255.0) as u8,
                    ((pb[2] as f32 - pa[2] as f32).abs() * g / 257.0).clamp(0.0, 255.0) as u8,
                ];
            }
        } else {
            let shot_rgb_src = if self.loupe_last_slot == 1 {
                self.shot_b.as_ref()
            } else {
                self.shot_a.as_ref()
            };
            if let Some(sh) = shot_rgb_src {
                let hi = self.select_display_tex(sh).hi;
                self.loupe_last_rgb = self.edit_preview_rgba_for(sh).map(|m| sample_rgba_nearest(m, u0, v0)).unwrap_or_else(|| sample_shot_rgb(sh, u0, v0, hi.as_deref()));
            }
        }
    }

    fn step_apply_suggestions(&mut self, ctx: &egui::Context) {
        let Some(tgt) = self.apply_target else { return; };
        if ctx.input(|i| i.pointer.button_down(egui::PointerButton::Primary)) {
            self.apply_target = None;
            return;
        }
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.04);
        let kinds = [AdjustKind::Ev, AdjustKind::Wb, AdjustKind::Vibrance, AdjustKind::Sat, AdjustKind::Contrast];
        let mut done = true;
        for k in 0..5 {
            let (lo, hi) = adjust_range(kinds[k]);
            let acc = (tgt[k] - self.preview_vals[k]) * 260.0 - self.apply_vel[k] * 28.0;
            self.apply_vel[k] += acc * dt;
            self.preview_vals[k] = (self.preview_vals[k] + self.apply_vel[k] * dt).max(lo).min(hi);
            if (self.preview_vals[k] - tgt[k]).abs() > 0.02 || self.apply_vel[k].abs() > 0.05 {
                done = false;
            }
        }
        if done || glass::perf_mode() {
            self.preview_vals = tgt;
            self.apply_target = None;
            self.apply_vel = [0.0; 5];
        }
        self.preview_pair_opt_out = false;
        ctx.request_repaint();
    }

    fn copy_current_frame_to_clipboard(&mut self) {
        let Some(shot) = self.adjust_target_shot() else { return; };
        let mut img = shot.rgba.clone();
        let p = preview_from_vals(&self.preview_vals);
        if preview_params_active(&p) {
            img = apply_preview_rgba(&img, &p);
        }
        match clipboard_img::copy_rgba_to_clipboard(&img) {
            Ok(()) => self.status = AppStatus::FrameCopied,
            Err(e) => self.status = AppStatus::FrameCopyErr(e),
        }
    }

    fn request_straighten(&mut self, new_deg: f32) {
        let Some(shot) = self.adjust_target_shot() else { return; };
        let target = if new_deg.abs() < 0.05 { 0.0 } else { new_deg };
        if (target - shot.straighten_deg).abs() < 0.005 {
            return;
        }
        let clean_prev = shot.clean_preview.clone();
        let clean_hi = if cfg!(feature = "pro") { shot.clean_full_hi.clone() } else { None };
        let source_path = shot.source_path.clone();
        let max_tex = self.max_tex_side;
        let tx = self.level_tx.clone();
        thread::spawn(move || {
            let rot = horizon::rotate_rgba_crop(&clean_prev, target);
            let full = clean_hi.map(|hi| {
                let rh = horizon::rotate_hi(&hi, target);
                let mips = CpuMipChain::from_rgb16(&rh.rgb, rh.w, rh.h, max_tex, true);
                (rh, mips)
            });
            let _ = tx.send(LevelDone { source_path, new_deg: target, rgba: rot, full });
        });
        logging::log(&format!("straighten from clean source: target_deg={target:.2}"));
    }

    fn poll_level_results(&mut self, ctx: &egui::Context) {
        let mut items = Vec::new();
        while let Ok(msg) = self.level_rx.try_recv() {
            items.push(msg);
        }
        if items.is_empty() {
            return;
        }
        let rs_opt = self.render_state.clone();
        for msg in items {
            let LevelDone { source_path, new_deg, rgba, mut full } = msg;
            for s in self.shot_a.iter_mut().chain(self.shot_b.iter_mut()) {
                if s.source_path != source_path {
                    continue;
                }
                let (w, h) = (rgba.width() as usize, rgba.height() as usize);
                let ci = ColorImage::from_rgba_unmultiplied([w, h], rgba.as_raw());
                s.texture = ctx.load_texture("secondlook_leveled", ci.clone(), TextureOptions::LINEAR);
                s.texture_nearest = ctx.load_texture("secondlook_leveled near", ci, TextureOptions::NEAREST);
                s.feedback = Feedback::from_rgba(&rgba);
                let cm = analysis::build_clip_masks(&rgba);
                s.clip_sh = ctx.load_texture("sl_lev_sh", ColorImage::from_rgba_unmultiplied([cm.shadow.width() as usize, cm.shadow.height() as usize], cm.shadow.as_raw()), TextureOptions::LINEAR);
                s.clip_hi = ctx.load_texture("sl_lev_hi", ColorImage::from_rgba_unmultiplied([cm.highlight.width() as usize, cm.highlight.height() as usize], cm.highlight.as_raw()), TextureOptions::LINEAR);
                s.rgba = rgba.clone();
                s.straighten_deg = new_deg;
                if let (Some(rs), Some((hi, mips))) = (&rs_opt, full.take()) {
                    if let Some(nt) = NativeTex::from_mips(rs, &mips) {
                        s.full_hi = Some(Arc::new(hi));
                        s.full_tex = Some(Arc::new(nt));
                    }
                }
            }
        }
        self.ev_preview = None;
        self.full_ev_tex = None;
        self.diff_cache = None;
        self.diff_full_tex = None;
        self.pair_prev_full_key = [i32::MIN; 5];
        self.ev_gen = self.ev_gen.wrapping_add(1);
        ctx.request_repaint();
    }

    fn paint_tool_dock(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        lang: Language,
        scene: Option<&glass::GlassScene>,
    ) {
        let perf = glass::perf_mode();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let pane_rect = self.center_pane_rect.unwrap_or_else(|| ctx.content_rect());
        let has_shot = self.shot_a.is_some();
        let target_show = if has_shot { 1.0 } else { 0.0 };
        if perf {
            self.dock_show = target_show;
            self.dock_show_vel = 0.0;
        } else {
            step_dd_spring(&mut self.dock_show, &mut self.dock_show_vel, target_show, 240.0, 25.0, dt);
        }
        let show_t = self.dock_show.clamp(0.0, 1.0);

        let allow_interact = !self.settings_open && self.settings_dd.menu_anim < 0.05 && show_t > 0.6;

        if !has_shot && show_t < 0.01 {
            self.dock_ui_rects.clear();
            self.dock_show = 0.0;
            return;
        }

        let items = [
            tr(lang, "dock_mag"),
            tr(lang, "dock_ev_b"),
            tr(lang, "dock_wb"),
            tr(lang, "dock_vibr"),
            tr(lang, "dock_sat"),
            tr(lang, "dock_con"),
        ];
        let tips = if self.adjusts_shot_b() && !self.preview_pair {
            [
                tr(lang, "dock_mag_tip"),
                tr(lang, "dock_ev_b_tip"),
                tr(lang, "dock_wb_tip"),
                tr(lang, "dock_vibr_tip"),
                tr(lang, "dock_sat_tip"),
                tr(lang, "dock_con_tip"),
            ]
        } else {
            [
                tr(lang, "dock_mag_tip"),
                tr(lang, "dock_ev_one_tip"),
                tr(lang, "dock_wb_one_tip"),
                tr(lang, "dock_vibr_one_tip"),
                tr(lang, "dock_sat_one_tip"),
                tr(lang, "dock_con_one_tip"),
            ]
        };
        let font = FontId::proportional(11.5);
        let btn_h = 28.0f32;
        let dock_h = 38.0f32;
        let pad = 5.0f32;
        let gap = 4.0f32;
        let mut bw = [0.0f32; 6];
        for i in 0..6 {
            let tw = root_ui
                .painter()
                .layout_no_wrap(items[i].to_string(), font.clone(), INK)
                .size()
                .x;
            bw[i] = (tw + 22.0).ceil().max(44.0);
        }
        let total_w = pad * 2.0 + bw.iter().sum::<f32>() + gap * 5.0;
        let cx = pane_rect.center().x;
        let top_y = pane_rect.top() + 10.0 - (1.0 - show_t) * 44.0;
        let dock_rect = Rect::from_center_size(
            pos2(cx, top_y + dock_h * 0.5),
            Vec2::new(total_w, dock_h),
        );

        let mut btn_rects = [Rect::NOTHING; 6];
        let mut bx = dock_rect.left() + pad;
        for i in 0..6 {
            btn_rects[i] = Rect::from_min_size(
                pos2(bx, dock_rect.top() + (dock_h - btn_h) * 0.5),
                Vec2::new(bw[i], btn_h),
            );
            bx += bw[i] + gap;
        }
        self.dock_btn_rects = btn_rects;

        let actives = [
            self.loupe_on,
            self.preview_vals[0].abs() > 0.0005 || self.dock_popup == Some(0),
            self.preview_vals[1].abs() > 0.5 || self.dock_popup == Some(1),
            (self.preview_vals[2] - 100.0).abs() > 0.05 || self.dock_popup == Some(2),
            (self.preview_vals[3] - 100.0).abs() > 0.05 || self.dock_popup == Some(3),
            (self.preview_vals[4] - 100.0).abs() > 0.05 || self.dock_popup == Some(4),
        ];
        let enableds = [has_shot; 6];
        let screen = ctx.content_rect();
        let layer_id = egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique("tool_dock_overlay_layer"),
        );

        let mut dock_busy = false;
        let out = root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(screen),
            |ui| {
                ui.set_clip_rect(screen);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let painter = ui.painter();
                let alpha = show_t.clamp(0.0, 1.0);
                let rad = dock_rect.height() * 0.5;

                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(rad),
                        brightness: Some(0.85),
                        ..glass::ShapeOverrides::default()
                    };
                    painter.add(glass::make_shape_over_clipped(
                        dock_rect,
                        scene,
                        egui::Id::unique("tool_dock_glass"),
                        alpha,
                        over,
                        Some(screen),
                    ));
                } else {
                    painter.rect_filled(
                        dock_rect,
                        rad,
                        color_alpha_mul(Color32::from_rgb(24, 25, 31), settings::ui_bg_op(alpha)),
                    );
                    painter.rect_stroke(
                        dock_rect,
                        rad,
                        Stroke::new(1.0, color_alpha_mul(Color32::WHITE, 0.10 * alpha)),
                        egui::StrokeKind::Inside,
                    );
                }

                let mut clicked_idx: Option<usize> = None;
                let mut rclicked_idx: Option<usize> = None;
                for i in 0..6 {
                    let r = btn_rects[i];
                    let enabled = enableds[i];
                    let sense = if allow_interact && enabled { Sense::click() } else { Sense::hover() };
                    let id = egui::Id::unique("tool_dock_btn").with(i);
                    let resp = ui.interact(r, id, sense);
                    let hov = resp.hovered() && enabled && allow_interact;
                    let t_hov = if hov { 1.0 } else { 0.0 };
                    if perf {
                        self.dock_btn_hover[i] = t_hov;
                    } else {
                        step_dd_spring(
                            &mut self.dock_btn_hover[i],
                            &mut self.dock_btn_hover_vel[i],
                            t_hov,
                            380.0,
                            28.0,
                            dt,
                        );
                    }
                    if (self.dock_btn_hover[i] - t_hov).abs() > 0.01 || self.dock_btn_hover_vel[i].abs() > 0.02 {
                        dock_busy = true;
                    }
                    let hov_c = self.dock_btn_hover[i].clamp(0.0, 1.0);

                    let btn_rad = r.height() * 0.5;
                    if actives[i] {
                        painter.rect_filled(r, btn_rad, accent().gamma_multiply(0.26 * alpha));
                        painter.rect_stroke(
                            r.shrink(0.5),
                            btn_rad,
                            Stroke::new(1.0, accent().gamma_multiply((0.55 + 0.2 * hov_c) * alpha)),
                            egui::StrokeKind::Inside,
                        );
                    } else if hov_c > 0.02 {
                        painter.rect_filled(r, btn_rad, Color32::from_white_alpha((22.0 * hov_c * alpha) as u8));
                    }

                    let txt_col = if !enabled {
                        color_alpha_mul(MUTED, alpha * 0.45)
                    } else if actives[i] || hov_c > 0.4 {
                        color_alpha_mul(Color32::WHITE, alpha)
                    } else {
                        color_alpha_mul(INK, alpha * 0.92)
                    };
                    painter.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        items[i],
                        font.clone(),
                        txt_col,
                    );

                    let pop_idx = if i == 0 { 5 } else { i - 1 };
                    let show_dock_tip = hov && self.dock_popup != Some(pop_idx);
                    let resp = if show_dock_tip { resp.sl_tip(tips[i]) } else { resp };
                    if allow_interact
                        && enabled
                        && resp.is_pointer_button_down_on()
                        && ui.input(|inp| inp.pointer.button_pressed(egui::PointerButton::Primary))
                    {
                        clicked_idx = Some(i);
                    }
                    if allow_interact
                        && enabled
                        && ui.input(|inp| {
                            inp.pointer.button_pressed(egui::PointerButton::Secondary)
                                && inp.pointer.hover_pos().is_some_and(|p| r.contains(p))
                        })
                    {
                        rclicked_idx = Some(i);
                    }
                }
                (clicked_idx, rclicked_idx)
            },
        );

        match out.inner.0 {
            Some(0) => self.toggle_loupe_tool(),
            Some(1) => {
                self.dock_popup = if self.dock_popup == Some(0) { None } else { Some(0) };
            }
            Some(2) => {
                self.dock_popup = if self.dock_popup == Some(1) { None } else { Some(1) };
            }
            Some(3) => {
                self.dock_popup = if self.dock_popup == Some(2) { None } else { Some(2) };
            }
            Some(4) => {
                self.dock_popup = if self.dock_popup == Some(3) { None } else { Some(3) };
            }
            Some(5) => {
                self.dock_popup = if self.dock_popup == Some(4) { None } else { Some(4) };
            }
            _ => {}
        }

        if let Some(ri) = out.inner.1 {
            if ri == 0 {
                self.loupe_on = false;
                if self.dock_popup == Some(5) {
                    self.dock_popup = None;
                }
            } else if (1..=5).contains(&ri) {
                let kind = match ri - 1 {
                    0 => AdjustKind::Ev,
                    1 => AdjustKind::Wb,
                    2 => AdjustKind::Vibrance,
                    3 => AdjustKind::Sat,
                    _ => AdjustKind::Contrast,
                };
                let ki = kind.idx();
                self.preview_vals[ki] = adjust_default(kind);
                self.preview_pair_opt_out = false;
                if self.dock_popup == Some(ki) {
                    self.dock_popup = None;
                }
            }
        }

        let mut blockers = Vec::new();
        if has_shot && show_t > 0.15 {
            blockers.push(dock_rect);
        }
        if let Some(r) = self.paint_loupe_popup(root_ui, ctx, lang, scene, layer_id, allow_interact) {
            blockers.push(r);
        }
        let order = [AdjustKind::Ev, AdjustKind::Wb, AdjustKind::Vibrance, AdjustKind::Sat, AdjustKind::Contrast];
        let mut ordered: Vec<AdjustKind> = order.iter().copied().filter(|k| self.dock_popup != Some(k.idx())).collect();
        for k in order.iter().copied().filter(|k| self.dock_popup == Some(k.idx())) {
            ordered.push(k);
        }
        for k in ordered {
            if let Some(r) = self.paint_adjust_popup(root_ui, ctx, lang, scene, layer_id, allow_interact, k) {
                blockers.push(r);
            }
        }
        self.dock_ui_rects = blockers;

        if !perf && (dock_busy || (self.dock_show - target_show).abs() > 0.001 || self.dock_show_vel.abs() > 0.01) {
            ctx.request_repaint();
        }
    }

    fn paint_loupe_popup(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        lang: Language,
        scene: Option<&glass::GlassScene>,
        layer_id: egui::LayerId,
        allow_interact: bool,
    ) -> Option<Rect> {
        let perf = glass::perf_mode();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let open_now = self.dock_popup == Some(5) && self.loupe_on;
        let target = if open_now { 1.0 } else { 0.0 };
        let pop_ov = self.settings.glass.pop_overshoot;
        let ts_spring = self.settings.glass.pop_text_scale_spring;
        if perf {
            self.loupe_panel_t = target;
            self.loupe_panel_vel = 0.0;
            self.loupe_in_t = target;
            self.loupe_in_vel = 0.0;
            self.loupe_pop_font_s = target;
        } else {
            if pop_ov {
                step_dd_spring(&mut self.loupe_panel_t, &mut self.loupe_panel_vel, target, 310.0, 21.0, dt);
                step_dd_spring(&mut self.loupe_in_t, &mut self.loupe_in_vel, target, 205.0, 9.2, dt);
            } else {
                let ck_c = 2.0 * 300.0f32.sqrt() * 1.04;
                let ck_i = 2.0 * 240.0f32.sqrt() * 1.04;
                step_dd_spring(&mut self.loupe_panel_t, &mut self.loupe_panel_vel, target, 300.0, ck_c, dt);
                step_dd_spring(&mut self.loupe_in_t, &mut self.loupe_in_vel, target, 240.0, ck_i, dt);
            }
            self.loupe_pop_font_s += (target - self.loupe_pop_font_s) * (1.0 - (-dt * 15.0).exp());
        }

        let tm = self.loupe_panel_t;
        let tin = self.loupe_in_t;
        let interactive = open_now && allow_interact && tm.clamp(0.0, 1.0) > 0.5 && tin.clamp(0.0, 1.0) > 0.5;
        let t_cl = tm.clamp(0.0, 1.05);
        if t_cl < 0.01 && target < 0.5 {
            self.loupe_panel_t = 0.0;
            self.loupe_panel_vel = 0.0;
            self.loupe_in_t = 0.0;
            self.loupe_in_vel = 0.0;
            self.loupe_pop_font_s = 0.0;
            return None;
        }

        let screen = ctx.content_rect();
        let anchor = self.dock_btn_rects[0];
        let pw = 348.0f32;
        let ph = 168.0f32;
        let px0 = (anchor.center().x - pw * 0.5)
            .clamp(screen.left() + 12.0, (screen.right() - pw - 12.0).max(screen.left() + 12.0));
        let py0 = (anchor.bottom() + 14.0).min((screen.bottom() - ph - 12.0).max(screen.top() + 12.0));
        let full_target = Rect::from_min_size(pos2(px0, py0), Vec2::new(pw, ph));

        let cur = if perf {
            if open_now { full_target } else { anchor }
        } else {
            Self::morph_arc(anchor, full_target, if pop_ov { tm } else { tm.clamp(0.0, 1.0) }, 36.0)
        };
        let rad = (anchor.height() * 0.5 * (1.0 - t_cl) + 16.0 * t_cl).min(cur.height() * 0.5).min(cur.width() * 0.5).max(4.0);
        let alpha = (t_cl * 1.8).clamp(0.0, 1.0);

        let sm_t = ((tin - 0.22) / 0.50).clamp(0.0, 1.0);
        let content_a = (sm_t * sm_t * (3.0 - 2.0 * sm_t)) * (tm * 2.0).clamp(0.0, 1.0);

        let inner_w = full_target.width() - 28.0;
        let hr_full = Rect::from_min_size(pos2(full_target.left() + 14.0, full_target.top() + 10.0), Vec2::new(inner_w, 20.0));
        let r1_full = Rect::from_min_max(
            pos2(hr_full.left(), hr_full.bottom() + 4.0),
            pos2(hr_full.right(), hr_full.bottom() + 4.0 + 26.0),
        );
        let r2_full = Rect::from_min_max(
            pos2(r1_full.left(), r1_full.bottom() + 4.0),
            pos2(r1_full.right(), r1_full.bottom() + 4.0 + 26.0),
        );
        let rpx_full = Rect::from_min_max(
            pos2(r2_full.left(), r2_full.bottom() + 4.0),
            pos2(r2_full.right(), r2_full.bottom() + 4.0 + 26.0),
        );
        let rr_full = Rect::from_min_max(
            pos2(rpx_full.left(), rpx_full.bottom() + 6.0),
            pos2(rpx_full.right(), rpx_full.bottom() + 6.0 + 22.0),
        );
        let close_full = Rect::from_center_size(
            pos2(full_target.right() - 20.0, full_target.top() + 20.0),
            Vec2::splat(22.0),
        );

        let inner_off = vec2(
            (cur.center().x - full_target.center().x).round(),
            (cur.center().y - full_target.center().y).round(),
        );
        let hr = hr_full.translate(inner_off);
        let r1 = r1_full.translate(inner_off);
        let r2 = r2_full.translate(inner_off);
        let rpx = rpx_full.translate(inner_off);
        let rr = rr_full.translate(inner_off);
        let close_r = close_full.translate(inner_off);

        let rgb = self.loupe_last_rgb;
        let sw_rad = (glass::radius() * 0.25).clamp(0.0, 8.0);

        let mut close_clicked = false;
        let mut pixel_toggled = false;
        root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(screen),
            |ui| {
                ui.set_clip_rect(screen);
                ui.spacing_mut().item_spacing.y = 0.0;
                if interactive {
                    let _blk = ui.interact(
                        cur,
                        egui::Id::unique("loupe_pop_blocker"),
                        Sense::click_and_drag(),
                    );
                }
                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(rad),
                        brightness: Some(0.62),
                        ..glass::ShapeOverrides::default()
                    };
                    ui.painter().add(glass::make_shape_over_clipped(
                        cur,
                        scene,
                        egui::Id::unique("loupe_pop_glass"),
                        alpha,
                        over,
                        Some(screen),
                    ));
                } else {
                    ui.painter().rect_filled(
                        cur,
                        rad,
                        color_alpha_mul(Color32::from_rgb(22, 23, 29), settings::ui_bg_op(alpha)),
                    );
                }

                if content_a > 0.005 {
                    ui.set_opacity(content_a);
                    ui.painter().text(
                        pos2(hr.center().x, hr.center().y),
                        egui::Align2::CENTER_CENTER,
                        tr(lang, "mag_title"),
                        FontId::proportional(12.5),
                        Color32::WHITE,
                    );

                    let cr = ui.interact(
                        close_r,
                        egui::Id::unique("loupe_pop_close"),
                        if interactive && content_a > 0.25 { Sense::click() } else { Sense::hover() },
                    );
                    let xc = close_r.center();
                    let xr = 3.5f32;
                    let col = if interactive && cr.hovered() { INK } else { MUTED };
                    let st = Stroke::new(1.4, col);
                    ui.painter().line_segment([pos2(xc.x - xr, xc.y - xr), pos2(xc.x + xr, xc.y + xr)], st);
                    ui.painter().line_segment([pos2(xc.x - xr, xc.y + xr), pos2(xc.x + xr, xc.y - xr)], st);
                    if interactive
                        && cr.is_pointer_button_down_on()
                        && ui.input(|inp| inp.pointer.button_pressed(egui::PointerButton::Primary))
                    {
                        close_clicked = true;
                    }

                    labeled_slider_in_rect(ui, r1, lang, tr(lang, "mag_mag_label"), "", egui::Id::unique("loupe_mag_slider"), &mut self.loupe_mag_target, 2.0, 12.0, 1, 3.0, "", false, Some(screen), 1.0, 1.0, interactive);
                    labeled_slider_in_rect(ui, r2, lang, tr(lang, "mag_size_label"), "", egui::Id::unique("loupe_size_slider"), &mut self.loupe_size_target, 90.0, 360.0, 0, 184.0, "", false, Some(screen), 1.0, 1.0, interactive);

                    {
                        let mut cui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(rpx)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        cui.set_clip_rect(screen);
                        cui.spacing_mut().item_spacing.y = 0.0;
                        if ios_widgets::ios_toggle_row_opts_enabled(
                            &mut cui,
                            egui::Id::unique("loupe_pixel_toggle"),
                            tr(lang, "loupe_pixel_cb"),
                            "",
                            &mut self.settings.loupe_pixel,
                            Some(screen),
                            interactive,
                        ) {
                            pixel_toggled = true;
                        }
                    }

                    let sw_sz = 20.0f32;
                    let sw = Rect::from_center_size(
                        pos2(rr.left() + sw_sz * 0.5 + 1.0, rr.center().y),
                        Vec2::splat(sw_sz),
                    );
                    ui.painter().rect_filled(
                        sw,
                        sw_rad,
                        Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                    );
                    ui.painter().rect_stroke(
                        sw,
                        sw_rad,
                        Stroke::new(1.0, Color32::from_white_alpha(77)),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        pos2(sw.right() + 10.0, rr.center().y),
                        egui::Align2::LEFT_CENTER,
                        format!(
                            "#{:02X}{:02X}{:02X}  ·  {} {} {}",
                            rgb[0], rgb[1], rgb[2], rgb[0], rgb[1], rgb[2]
                        ),
                        FontId::monospace(11.0),
                        INK,
                    );
                }
            },
        );

        if close_clicked {
            self.loupe_on = false;
            self.dock_popup = None;
        }
        if pixel_toggled {
            self.save_settings();
        }
        if !perf
            && ((self.loupe_panel_t - target).abs() > 0.001
                || self.loupe_panel_vel.abs() > 0.01
                || (self.loupe_in_t - target).abs() > 0.001
                || self.loupe_in_vel.abs() > 0.01
                || (!ts_spring && (self.loupe_pop_font_s - target).abs() > 0.002))
        {
            ctx.request_repaint();
        }

        Some(cur)
    }

    fn paint_adjust_popup(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        lang: Language,
        scene: Option<&glass::GlassScene>,
        layer_id: egui::LayerId,
        allow_interact: bool,
        kind: AdjustKind,
    ) -> Option<Rect> {
        let k_idx = kind.idx();
        let perf = glass::perf_mode();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let open_now = self.dock_popup == Some(k_idx) && self.shot_a.is_some();
        let pair_edit = self.adjusts_shot_b() && !self.preview_pair;
        let target = if open_now { 1.0 } else { 0.0 };
        let pop_ov = self.settings.glass.pop_overshoot;
        let ts_spring = self.settings.glass.pop_text_scale_spring;
        if perf {
            self.adj_pop_t[k_idx] = target;
            self.adj_pop_vel[k_idx] = 0.0;
            self.adj_in_t[k_idx] = target;
            self.adj_in_vel[k_idx] = 0.0;
            self.adj_pop_font_s[k_idx] = target;
        } else {
            if pop_ov {
                step_dd_spring(&mut self.adj_pop_t[k_idx], &mut self.adj_pop_vel[k_idx], target, 310.0, 21.0, dt);
                step_dd_spring(&mut self.adj_in_t[k_idx], &mut self.adj_in_vel[k_idx], target, 205.0, 9.2, dt);
            } else {
                let ck_c = 2.0 * 300.0f32.sqrt() * 1.04;
                let ck_i = 2.0 * 240.0f32.sqrt() * 1.04;
                step_dd_spring(&mut self.adj_pop_t[k_idx], &mut self.adj_pop_vel[k_idx], target, 300.0, ck_c, dt);
                step_dd_spring(&mut self.adj_in_t[k_idx], &mut self.adj_in_vel[k_idx], target, 240.0, ck_i, dt);
            }
            self.adj_pop_font_s[k_idx] += (target - self.adj_pop_font_s[k_idx]) * (1.0 - (-dt * 15.0).exp());
        }

        let tm = self.adj_pop_t[k_idx];
        let tin = self.adj_in_t[k_idx];
        let interactive = open_now && allow_interact && tm.clamp(0.0, 1.0) > 0.5 && tin.clamp(0.0, 1.0) > 0.5;
        let t_cl = tm.clamp(0.0, 1.05);
        if t_cl < 0.01 && target < 0.5 {
            self.adj_pop_t[k_idx] = 0.0;
            self.adj_pop_vel[k_idx] = 0.0;
            self.adj_in_t[k_idx] = 0.0;
            self.adj_in_vel[k_idx] = 0.0;
            self.adj_pop_font_s[k_idx] = 0.0;
            return None;
        }

        let (title_key, lbl_key, hint_key) = if pair_edit {
            match kind {
                AdjustKind::Ev => ("ev_title", "ev_slider_lbl", "ev_hint"),
                AdjustKind::Wb => ("wb_title", "wb_slider_lbl", "wb_hint"),
                AdjustKind::Vibrance => ("vibr_title", "vibr_slider_lbl", "vibr_hint"),
                AdjustKind::Sat => ("sat_title", "sat_slider_lbl", "sat_hint"),
                AdjustKind::Contrast => ("con_title", "con_slider_lbl", "con_hint"),
            }
        } else {
            match kind {
                AdjustKind::Ev => ("ev_title_one", "ev_slider_lbl", "ev_hint"),
                AdjustKind::Wb => ("wb_title_one", "wb_slider_lbl", "wb_hint"),
                AdjustKind::Vibrance => ("vibr_title_one", "vibr_slider_lbl", "vibr_hint"),
                AdjustKind::Sat => ("sat_title_one", "sat_slider_lbl", "sat_hint"),
                AdjustKind::Contrast => ("con_title_one", "con_slider_lbl", "con_hint"),
            }
        };
        let hint_text = tr(lang, hint_key).to_string();
        let pw = 364.0f32;
        let inner_w = pw - 28.0;
        let hint_galley = root_ui.painter().layout(hint_text.clone(), FontId::proportional(10.5), MUTED, inner_w);
        let hint_h = (hint_galley.size().y + 2.0).ceil().max(15.0);

        let ph = 12.0 + 20.0 + 4.0 + 26.0 + 8.0 + hint_h + 10.0 + 30.0 + 10.0;
        let screen = ctx.content_rect();
        let anchor = self.dock_btn_rects[k_idx + 1];
        let px0 = (anchor.center().x - pw * 0.5)
            .clamp(screen.left() + 12.0, (screen.right() - pw - 12.0).max(screen.left() + 12.0));
        let py0 = (anchor.bottom() + 14.0).min((screen.bottom() - ph - 12.0).max(screen.top() + 12.0));
        let full_target = Rect::from_min_size(pos2(px0, py0), Vec2::new(pw, ph));

        let cur = if perf {
            if open_now { full_target } else { anchor }
        } else {
            Self::morph_arc(anchor, full_target, if pop_ov { tm } else { tm.clamp(0.0, 1.0) }, if k_idx % 2 == 0 { 28.0 } else { -28.0 })
        };
        let rad = (anchor.height() * 0.5 * (1.0 - t_cl) + 16.0 * t_cl).min(cur.height() * 0.5).min(cur.width() * 0.5).max(4.0);
        let alpha = (t_cl * 1.8).clamp(0.0, 1.0);

        let sm_t = ((tin - 0.22) / 0.50).clamp(0.0, 1.0);
        let content_a = (sm_t * sm_t * (3.0 - 2.0 * sm_t)) * (tm * 2.0).clamp(0.0, 1.0);

        let hr_full = Rect::from_min_size(pos2(full_target.left() + 14.0, full_target.top() + 10.0), Vec2::new(inner_w, 20.0));
        let sr_full = Rect::from_min_max(
            pos2(hr_full.left(), hr_full.bottom() + 4.0),
            pos2(hr_full.right(), hr_full.bottom() + 4.0 + 26.0),
        );
        let hr2_full = Rect::from_min_size(
            pos2(sr_full.left(), sr_full.bottom() + 8.0),
            Vec2::new(inner_w, hint_h),
        );
        let row_full = Rect::from_min_size(
            pos2(hr2_full.left(), hr2_full.bottom() + 10.0),
            Vec2::new(inner_w, 30.0),
        );
        let r1_full = Rect::from_min_max(row_full.min, pos2(row_full.center().x - 5.0, row_full.bottom()));
        let r2_full = Rect::from_min_max(pos2(row_full.center().x + 5.0, row_full.top()), row_full.max);
        let close_full = Rect::from_center_size(
            pos2(full_target.right() - 20.0, full_target.top() + 20.0),
            Vec2::splat(22.0),
        );

        let inner_off = vec2(
            (cur.center().x - full_target.center().x).round(),
            (cur.center().y - full_target.center().y).round(),
        );
        let hr = hr_full.translate(inner_off);
        let sr = sr_full.translate(inner_off);
        let hr2 = hr2_full.translate(inner_off);
        let row = row_full.translate(inner_off);
        let r1 = r1_full.translate(inner_off);
        let r2 = r2_full.translate(inner_off);
        let close_r = close_full.translate(inner_off);

        let mut close_clicked = false;
        let mut match_clicked = false;
        let mut reset_clicked = false;
        let min_v = adjust_range(kind).0;
        let max_v = adjust_range(kind).1;
        let def_v = adjust_default(kind);
        let dec_v = adjust_decimals(kind);
        let suf_v = adjust_suffix(kind);
        let plus_v = adjust_plus(kind);

        root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(screen),
            |ui| {
                ui.set_clip_rect(screen);
                ui.spacing_mut().item_spacing.y = 0.0;
                if interactive {
                    let _blk = ui.interact(
                        cur,
                        egui::Id::unique("adj_pop_blocker").with(k_idx),
                        Sense::click_and_drag(),
                    );
                }
                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(rad),
                        brightness: Some(0.62),
                        ..glass::ShapeOverrides::default()
                    };
                    ui.painter().add(glass::make_shape_over_clipped(
                        cur,
                        scene,
                        egui::Id::unique("adj_pop_glass").with(k_idx),
                        alpha,
                        over,
                        Some(screen),
                    ));
                } else {
                    ui.painter().rect_filled(
                        cur,
                        rad,
                        color_alpha_mul(Color32::from_rgb(22, 23, 29), settings::ui_bg_op(alpha)),
                    );
                }

                if content_a > 0.005 {
                    ui.set_opacity(content_a);
                    ui.painter().text(
                        pos2(hr.center().x, hr.center().y),
                        egui::Align2::CENTER_CENTER,
                        tr(lang, title_key),
                        FontId::proportional(12.5),
                        Color32::WHITE,
                    );

                    let cr = ui.interact(
                        close_r,
                        egui::Id::unique("adj_pop_close").with(k_idx),
                        if interactive && content_a > 0.25 { Sense::click() } else { Sense::hover() },
                    );
                    let xc = close_r.center();
                    let xr = 3.5f32;
                    let col = if interactive && cr.hovered() { INK } else { MUTED };
                    let st = Stroke::new(1.4, col);
                    ui.painter().line_segment([pos2(xc.x - xr, xc.y - xr), pos2(xc.x + xr, xc.y + xr)], st);
                    ui.painter().line_segment([pos2(xc.x - xr, xc.y + xr), pos2(xc.x + xr, xc.y - xr)], st);
                    if interactive
                        && cr.is_pointer_button_down_on()
                        && ui.input(|inp| inp.pointer.button_pressed(egui::PointerButton::Primary))
                    {
                        close_clicked = true;
                    }

                    let slider_changed = labeled_slider_in_rect(ui, sr, lang, tr(lang, lbl_key), "", egui::Id::unique("adj_b_slider").with(k_idx), &mut self.preview_vals[k_idx], min_v, max_v, dec_v, def_v, suf_v, plus_v, Some(screen), 1.0, 1.0, interactive);
                    if slider_changed {
                        self.preview_pair_opt_out = false;
                    }

                    ui.painter().galley(
                        hr2.min,
                        hint_galley.clone(),
                        MUTED,
                    );

                    if pair_edit {
                        let o1 = {
                            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(r1).layout(egui::Layout::left_to_right(egui::Align::Center)));
                            cui.set_clip_rect(screen);
                            glass_widgets::glass_button_clipped_opts(
                                &mut cui,
                                r1.width(),
                                r1.height(),
                                egui::Id::unique("adj_match_a_btn").with(k_idx),
                                tr(lang, "ev_match_a"),
                                scene,
                                true,
                                false,
                                Some(screen),
                                interactive,
                            )
                        };
                        let o2 = {
                            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(r2).layout(egui::Layout::left_to_right(egui::Align::Center)));
                            cui.set_clip_rect(screen);
                            glass_widgets::glass_button_clipped_opts(
                                &mut cui,
                                r2.width(),
                                r2.height(),
                                egui::Id::unique("adj_reset_btn").with(k_idx),
                                tr(lang, "ev_reset"),
                                scene,
                                false,
                                false,
                                Some(screen),
                                interactive,
                            )
                        };
                        if o1.pressed() {
                            match_clicked = true;
                        }
                        if o2.pressed() {
                            reset_clicked = true;
                        }
                    } else {
                        let o = {
                            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
                            cui.set_clip_rect(screen);
                            glass_widgets::glass_button_clipped_opts(
                                &mut cui,
                                row.width(),
                                row.height(),
                                egui::Id::unique("adj_reset_btn").with(k_idx),
                                tr(lang, "ev_reset"),
                                scene,
                                false,
                                false,
                                Some(screen),
                                interactive,
                            )
                        };
                        if o.pressed() {
                            reset_clicked = true;
                        }
                    }
                }
            },
        );

        if close_clicked {
            self.dock_popup = None;
        }
        if match_clicked {
            self.do_match_a(kind);
            self.preview_pair_opt_out = false;
        }
        if reset_clicked {
            self.preview_vals[k_idx] = adjust_default(kind);
            self.preview_pair_opt_out = false;
        }
        if !perf
            && ((self.adj_pop_t[k_idx] - target).abs() > 0.001
                || self.adj_pop_vel[k_idx].abs() > 0.01
                || (self.adj_in_t[k_idx] - target).abs() > 0.001
                || self.adj_in_vel[k_idx].abs() > 0.01
                || (!ts_spring && (self.adj_pop_font_s[k_idx] - target).abs() > 0.002))
        {
            ctx.request_repaint();
        }

        Some(cur)
    }
    fn paint_bottom_tab(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        lang: Language,
        scene: Option<&glass::GlassScene>,
    ) {
        if !self.compare_mode || self.shot_a.is_none() || self.shot_b.is_none() || (self.preview_pair && self.edit_split_t < 0.6) {
            return;
        }

        let screen = ctx.content_rect();
        let home = self.bottom_tab_home_rect.unwrap_or_else(|| {
            let tab_text = tr(lang, "bottom_tab");
            let tw = root_ui
                .painter()
                .layout_no_wrap(tab_text.to_string(), FontId::proportional(11.5), INK)
                .size()
                .x;
            Rect::from_center_size(
                pos2(screen.center().x, screen.bottom() - 248.0),
                Vec2::new(tw + 52.0, 24.0),
            )
        });
        let dock = Rect::from_center_size(
            pos2(screen.center().x, screen.bottom() - 16.0),
            Vec2::new(68.0, 20.0),
        );

        let target = if self.bottom_panel_collapsed { 1.0 } else { 0.0 };
        let dt = ctx.input(|i| i.stable_dt).min(0.05);

        if glass::perf_mode() {
            self.bottom_tab_t = target;
            self.bottom_tab_vel = 0.0;
        } else {
            let steps = ((dt * 240.0).ceil() as usize).clamp(1, 16);
            let hstep = dt / steps as f32;
            for _ in 0..steps {
                let a = -170.0 * (self.bottom_tab_t - target) - 22.0 * self.bottom_tab_vel;
                self.bottom_tab_vel += a * hstep;
                self.bottom_tab_t += self.bottom_tab_vel * hstep;
            }
        }

        let s = self.bottom_tab_t.clamp(-0.08, 1.08);
        let sc = s.clamp(0.0, 1.0);
        let u = 1.0 - s;
        let p0 = home.center();
        let p2 = dock.center();
        let ctrl = pos2(p0.x + 78.0, p0.y + (p2.y - p0.y) * 0.86);
        let cx = u * u * p0.x + 2.0 * u * s * ctrl.x + s * s * p2.x;
        let cy = u * u * p0.y + 2.0 * u * s * ctrl.y + s * s * p2.y;

        let ease_io = |x: f32| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        let width_t = ease_io(s / 0.70);
        let height_t = ease_io((s - 0.35) / 0.65);
        let w_base = (home.width() * (1.0 - width_t) + dock.width() * width_t).max(24.0);
        let h_base = (home.height() * (1.0 - height_t) + dock.height() * height_t).max(10.0);

        let target_hov = if target > 0.5 { 1.0 } else { 0.0 };
        let hover_w = 34.0 * self.bottom_tab_hover * target_hov * height_t;
        let hover_h = 4.0 * self.bottom_tab_hover * target_hov * height_t;
        let w = w_base + hover_w;
        let h = h_base + hover_h;
        let pill_rect = Rect::from_center_size(pos2(cx, cy - 2.5 * self.bottom_tab_hover * height_t * target_hov), Vec2::new(w, h));
        let rad = pill_rect.height() * 0.5;

        let layer_id = egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique("bottom_tab_overlay_layer"),
        );
        let max_rect = pill_rect.expand(28.0);

        let out = root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(max_rect),
            |ui| {
                ui.set_clip_rect(max_rect);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let resp = ui.interact(
                    pill_rect,
                    egui::Id::unique("bottom_tab_floating_btn"),
                    Sense::click(),
                );
                let hovered = resp.hovered();
                let painter = ui.painter();

                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(rad),
                        brightness: Some(1.2),
                        rim_alpha: Some((glass::params().rim_alpha + if hovered { 0.14 } else { 0.04 }).min(0.85)),
                        ..glass::ShapeOverrides::default()
                    };
                    painter.add(glass::make_shape_over(
                        pill_rect,
                        scene,
                        egui::Id::unique("bottom_tab_glass"),
                        1.0,
                        over,
                    ));
                } else {
                    let bg = if hovered {
                        Color32::from_rgb(44, 46, 54)
                    } else {
                        Color32::from_rgb(33, 35, 41)
                    };
                    painter.rect_filled(pill_rect, rad, bg);
                    painter.rect_stroke(
                        pill_rect,
                        rad,
                        Stroke::new(1.0, accent().gamma_multiply(if hovered { 0.85 } else { 0.4 })),
                        egui::StrokeKind::Inside,
                    );
                }

                let text_alpha = (1.0 - sc / 0.40).clamp(0.0, 1.0);
                if text_alpha > 0.01 {
                    let text_clip = pill_rect.shrink2(Vec2::new(4.0, 1.5));
                    if text_clip.width() > 8.0 {
                        painter.with_clip_rect(text_clip).text(
                            pos2(pill_rect.left() + 14.0, pill_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            tr(lang, "bottom_tab"),
                            FontId::proportional(11.5),
                            INK.gamma_multiply(text_alpha),
                        );
                    }
                }

                let arrow_home = pos2(home.right() - 16.0, home.center().y);
                let arrow_target = pos2(dock.center().x, dock.center().y);
                let move_t = ease_io(s / 0.55);
                let ax = arrow_home.x * (1.0 - move_t) + arrow_target.x * move_t;
                let ay = arrow_home.y * (1.0 - move_t) + (pill_rect.center().y) * move_t;
                let ang = sc * std::f32::consts::PI;
                let (sin_a, cos_a) = ang.sin_cos();
                let base_pts = [(0.0f32, 4.0f32), (-4.8, -3.0), (4.8, -3.0)];
                let pts: Vec<Pos2> = base_pts
                    .iter()
                    .map(|(px, py)| {
                        pos2(ax + px * cos_a - py * sin_a, ay + px * sin_a + py * cos_a)
                    })
                    .collect();
                painter.add(egui::Shape::convex_polygon(pts, accent(), Stroke::NONE));

                let tip = if self.bottom_panel_collapsed {
                    tr(lang, "bottom_expand_tip")
                } else {
                    tr(lang, "bottom_collapse_tip")
                };
                let resp = if hovered { resp.sl_tip(tip) } else { resp };
                (resp.clicked(), hovered)
            },
        );

        if glass::perf_mode() {
            self.bottom_tab_hover = 0.0;
            self.bottom_tab_hover_vel = 0.0;
        } else {
            step_dd_spring(
                &mut self.bottom_tab_hover,
                &mut self.bottom_tab_hover_vel,
                if out.inner.1 { 1.0 } else { 0.0 },
                380.0,
                28.0,
                dt,
            );
        }

        if out.inner.0 {
            self.bottom_panel_collapsed = !self.bottom_panel_collapsed;
            ctx.request_repaint();
        }

        if (self.bottom_tab_t - target).abs() > 0.001
            || self.bottom_tab_vel.abs() > 0.01
            || self.bottom_tab_hover.abs() > 0.01
        {
            ctx.request_repaint();
        }
    }

    fn paint_settings_morph_button(
        &mut self,
        root_ui: &mut egui::Ui,
        _scene: Option<&glass::GlassScene>,
        lang: Language,
    ) {
        let perf = glass::perf_mode();
        let screen = root_ui.ctx().content_rect();
        let home = self.settings_dd.btn_rect.unwrap_or_else(|| {
            Rect::from_center_size(pos2(screen.right() - 60.0, screen.top() + 18.0), Vec2::new(100.0, 26.0))
        });
        let label_set = tr(lang, "settings");
        let label_back = tr(lang, "back_btn");

        let layer_id = egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("settings_dropdown_overlay_layer"),
        );

        if perf {
            self.settings_dd.btn_anim = if self.settings_open { 1.0 } else { 0.0 };
            self.settings_dd.btn_vel = 0.0;
            self.settings_dd.btn_hover = 0.0;
            self.settings_dd.btn_hover_vel = 0.0;

            let out = root_ui.scope_builder(
                egui::UiBuilder::new().layer_id(layer_id).max_rect(screen),
                |ui| {
                    ui.set_clip_rect(screen);
                    let rect = home;
                    let resp = ui.interact(rect, egui::Id::unique("settings_perf_btn_hit"), Sense::click());
                    let hovered = resp.hovered();
                    let bg = if self.settings_open {
                        Color32::from_rgb(42, 39, 53)
                    } else if hovered {
                        Color32::from_rgb(44, 46, 54)
                    } else {
                        Color32::from_rgb(31, 33, 39)
                    };
                    ui.painter().rect_filled(rect, rect.height() * 0.5, bg);
                    ui.painter().rect_stroke(rect, rect.height() * 0.5, Stroke::new(1.0, accent().gamma_multiply(0.35)), egui::StrokeKind::Inside);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        if self.settings_open { label_back } else { label_set },
                        FontId::proportional(12.0),
                        INK,
                    );
                    resp.clicked()
                },
            );
            if out.inner {
                self.settings_open = !self.settings_open;
                self.note = None;
                self.confirm_delete_until = None;
            }
            return;
        }

        let dt = root_ui.input(|i| i.stable_dt).min(0.05);
        let target = if self.settings_open { 1.0 } else { 0.0 };
        step_dd_spring(&mut self.settings_dd.btn_anim, &mut self.settings_dd.btn_vel, target, 265.0, 23.5, dt);

        let font_set = FontId::proportional(12.5);
        let font_back = FontId::proportional(13.0);
        let g_set = root_ui.painter().layout_no_wrap(label_set.to_string(), font_set, INK);
        let g_back = root_ui.painter().layout_no_wrap(label_back.to_string(), font_back, INK);

        let s = self.settings_dd.btn_anim;
        let sc = s.clamp(0.0, 1.0);

        let w_set = (g_set.size().x + 46.0).max(90.0);
        let w_back = (g_back.size().x + 46.0).max(80.0);
        let w_base = (w_set * (1.0 - sc) + w_back * sc).max(72.0);
        let grow = (1.0 + 0.17 * s) * (1.0 + 0.025 * self.settings_dd.btn_hover.clamp(0.0, 1.0));
        let w = w_base * (1.0 + 0.05 * s) * (1.0 + 0.012 * self.settings_dd.btn_hover);
        let h = (26.0 * grow).max(20.0);
        let drop_y = 13.5 * s;
        let right_edge = home.right().min(screen.right() - 8.0);
        let cx = right_edge - w * 0.5;
        let cy = home.center().y + drop_y;
        let rect = Rect::from_center_size(pos2(cx, cy), Vec2::new(w, h));
        let radius = rect.height() * 0.5;
        let bg_scene = self.settings_glass_scene.clone();

        let out = root_ui.scope_builder(
            egui::UiBuilder::new()
                .layer_id(layer_id)
                .max_rect(screen)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_clip_rect(screen);
                let resp = ui.interact(
                    rect,
                    egui::Id::unique("settings_morph_btn_hit"),
                    Sense::click(),
                );
                let hovered = resp.hovered();
                let painter = ui.painter();

                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(radius),
                        rim_alpha: Some((glass::params().rim_alpha + 0.22 * sc + if hovered { 0.16 } else { 0.0 }).min(0.85)),
                        ..glass::ShapeOverrides::default()
                    };
                    painter.add(glass::make_shape_over_clipped(
                        rect,
                        bg_scene.as_ref(),
                        egui::Id::unique("settings_morph_btn_glass"),
                        1.0,
                        over,
                        Some(screen),
                    ));
                } else {
                    let bg_off = if hovered {
                        Color32::from_rgb(44, 46, 54)
                    } else {
                        Color32::from_rgb(31, 33, 39)
                    };
                    let bg_on = Color32::from_rgb(42, 39, 53);
                    let bg = if sc < 0.5 { bg_off } else { bg_on };
                    painter.rect_filled(rect, radius, bg);
                    painter.rect_stroke(
                        rect,
                        radius,
                        Stroke::new(
                            1.0,
                            if sc > 0.2 || hovered {
                                accent().gamma_multiply((0.35 + 0.4 * sc).max(if hovered { 0.55 } else { 0.0 }))
                            } else {
                                Color32::from_white_alpha(16)
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                }

                let ink = Color32::from_rgb(238, 239, 244);
                let cy_c = rect.center().y;

                let gear_alpha = (1.0 - sc / 0.48).clamp(0.0, 1.0);
                if gear_alpha > 0.01 {
                    let gx = rect.left() + 15.5;
                    let gy = cy_c - (1.0 - gear_alpha) * 3.0;
                    paint_gear_icon_rot(
                        painter,
                        pos2(gx, gy),
                        s * 2.4,
                        (1.0 - sc * 0.22).max(0.6),
                        color_alpha_mul(ink, gear_alpha * 0.9),
                    );
                }

                let arr_raw = ((sc - 0.34) / 0.56).clamp(0.0, 1.0);
                let arr_e = 1.0 - (1.0 - arr_raw).powi(3);
                if arr_e > 0.01 {
                    let ax = rect.left() + 15.0 - (1.0 - arr_e) * 5.0;
                    let col = color_alpha_mul(INK, arr_e);
                    let st = Stroke::new(1.7, col);
                    painter.line_segment([pos2(ax - 4.8, cy_c), pos2(ax + 5.4, cy_c)], st);
                    painter.line_segment([pos2(ax - 4.8, cy_c), pos2(ax + 0.4, cy_c - 4.2)], st);
                    painter.line_segment([pos2(ax - 4.8, cy_c), pos2(ax + 0.4, cy_c + 4.2)], st);
                }

                let txt_clip = Rect::from_min_max(
                    pos2(rect.left() + 24.0, rect.top() + 1.5),
                    pos2(rect.right() - 6.0, rect.bottom() - 1.5),
                );
                let txt_cx = txt_clip.center().x;
                let tp = painter.with_clip_rect(txt_clip);

                if sc < 0.56 {
                    let out_t = (s / 0.50).clamp(0.0, 1.0);
                    let sm = out_t * out_t * (3.0 - 2.0 * out_t);
                    let alpha = (1.0 - out_t).clamp(0.0, 1.0);
                    if alpha > 0.01 {
                        let y_off = -sm * 12.0;
                        tp.text(
                            pos2(txt_cx, cy_c + y_off),
                            egui::Align2::CENTER_CENTER,
                            label_set,
                            FontId::proportional(12.5),
                            color_alpha_mul(INK, alpha),
                        );
                    }
                }

                if s > 0.22 {
                    let in_raw = ((s - 0.24) / 0.74).clamp(0.0, 1.0);
                    let in_e = 1.0 - (1.0 - in_raw).powi(3);
                    let alpha = (in_raw * 1.6).clamp(0.0, 1.0);
                    if alpha > 0.01 {
                        let y_off = (1.0 - in_e) * 12.0;
                        tp.text(
                            pos2(txt_cx, cy_c + y_off),
                            egui::Align2::CENTER_CENTER,
                            label_back,
                            FontId::proportional(13.0),
                            color_alpha_mul(ink, alpha),
                        );
                    }
                }

                let tip = if self.settings_open {
                    tr(lang, "back_btn_tip")
                } else {
                    tr(lang, "settings_btn_tip")
                };
                let btn_down_now = ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
                let resp = if hovered && !btn_down_now { resp.sl_tip(tip) } else { resp };
                (resp.clicked(), hovered)
            },
        );

        let (clicked, hovered_now) = out.inner;
        step_dd_spring(
            &mut self.settings_dd.btn_hover,
            &mut self.settings_dd.btn_hover_vel,
            if hovered_now { 1.0 } else { 0.0 },
            380.0,
            28.0,
            dt,
        );

        if clicked {
            self.settings_open = !self.settings_open;
            self.note = None;
            self.confirm_delete_until = None;
        }

        if (self.settings_dd.btn_anim - target).abs() > 0.001
            || self.settings_dd.btn_vel.abs() > 0.01
            || (self.settings_dd.btn_hover - if hovered_now { 1.0 } else { 0.0 }).abs() > 0.01
        {
            root_ui.ctx().request_repaint();
        }
    }

    fn paint_settings_backdrop(&mut self, root_ui: &mut egui::Ui, _scene: Option<&glass::GlassScene>) {
        let perf = glass::perf_mode();
        let dt = root_ui.input(|i| i.stable_dt).min(0.05);

        if self.settings_open && !self.settings_dd.prev_open {
            self.settings_dd.cat_open = [true; 5];
            self.settings_dd.menu_time = 0.0;
            for sc in [
                &mut self.settings_dd.scroll_l,
                &mut self.settings_dd.scroll_m,
                &mut self.settings_dd.scroll_r,
                &mut self.settings_dd.scroll_compact,
            ] {
                sc.pos = 0.0;
                sc.target = 0.0;
                sc.vel = 0.0;
            }
            self.settings_glass_scene = Some(glass::GlassScene {
                base_bg: Color32::from_rgb(24, 25, 31),
                layer0: None,
                layer1: None,
                chips: [None, None],
            });
            if glass::is_enabled() && let Some(raw) = capture_client_area() {
                let (w0, h0) = raw.dimensions();
                let sw = (w0 / 3).max(1);
                let sh = (h0 / 3).max(1);
                let small = image::imageops::resize(&raw, sw, sh, image::imageops::FilterType::Triangle);
                let soft_small = image::imageops::blur(&small, 1.4);
                let heavy_small = image::imageops::blur(&soft_small, 8.5);
                if let (Some(soft_t), Some(heavy_t)) = (
                    glass::GlassTexture::from_rgba(&soft_small),
                    glass::GlassTexture::from_rgba(&heavy_small),
                ) {
                    let scr = root_ui.ctx().content_rect();
                    let full_uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    self.settings_glass_scene = Some(glass::GlassScene {
                        base_bg: Color32::from_rgb(22, 23, 29),
                        layer0: Some(glass::GlassLayer {
                            tex: heavy_t.clone(),
                            draw_rect: scr,
                            uv: full_uv,
                            visible: scr,
                        }),
                        layer1: None,
                        chips: [None, None],
                    });
                    self.settings_backdrop_tex = Some((soft_t, heavy_t));
                }
            }
        }
        self.settings_dd.prev_open = self.settings_open;
        if self.settings_open {
            self.settings_dd.menu_time += dt;
        }

        let target_menu = if self.settings_open { 1.0 } else { 0.0 };
        if perf {
            self.settings_dd.menu_anim = target_menu;
            self.settings_dd.menu_vel = 0.0;
        } else {
            step_dd_spring(&mut self.settings_dd.menu_anim, &mut self.settings_dd.menu_vel, target_menu, 250.0, 28.0, dt);
        }

        let amt = self.settings_dd.menu_anim.clamp(0.0, 1.0);
        if amt > 0.002 {
            let screen = root_ui.ctx().content_rect();
            let layer_id = egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("settings_backdrop_fx_layer"),
            );
            let pair = self.settings_backdrop_tex.clone();
            root_ui.scope_builder(
                egui::UiBuilder::new().layer_id(layer_id).max_rect(screen),
                |ui| {
                    ui.set_clip_rect(screen);
                    if let Some((soft_t, heavy_t)) = pair.as_ref() {
                        glass::paint_screen_backdrop(
                            ui.painter(),
                            screen,
                            soft_t,
                            heavy_t,
                            egui::Id::unique("settings_backdrop_fx_shape"),
                            amt,
                        );
                    } else {
                        ui.painter().rect_filled(
                            screen,
                            0.0,
                            Color32::from_rgba_unmultiplied(10, 11, 15, (175.0 * amt) as u8),
                        );
                    }
                },
            );
            if !perf && (self.settings_dd.menu_anim - target_menu).abs() > 0.001 {
                root_ui.ctx().request_repaint();
            }
        } else if !self.settings_open && self.settings_dd.menu_anim != 0.0 {
            self.settings_dd.menu_anim = 0.0;
            self.settings_dd.menu_vel = 0.0;
        }
    }

    fn paint_settings(&mut self, root_ui: &mut egui::Ui, ctx: &egui::Context, _scene: Option<&glass::GlassScene>) {
        let perf = glass::perf_mode();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let vis = self.settings_dd.menu_anim.clamp(0.0, 1.0);
        let target_menu = if self.settings_open { 1.0 } else { 0.0 };

        if !self.settings_open && vis < 0.004 {
            let had_residual = self.settings_dd.panel_h.iter().any(|h| *h > 0.01);
            self.settings_dd.panel_h = [0.0; 5];
            self.settings_dd.panel_h_vel = [0.0; 5];
            self.settings_dd.open_anim = [0.0; 5];
            self.settings_dd.open_vel = [0.0; 5];
            if had_residual {
                ctx.request_repaint();
            }
            return;
        }

        let screen = ctx.content_rect();
        let (area, side_w, _col_gap, center_full_w, compact_w) = settings_area_and_widths(screen);

        let lang_now = self.settings.language;
        let labels = [
            tr(lang_now, "dd_language"),
            tr(lang_now, "dd_mode"),
            tr(lang_now, "dd_glass"),
            tr(lang_now, "dd_explorer"),
            tr(lang_now, "dd_tools"),
        ];

        const HEADER_H: f32 = 36.0;
        let side_inner_w = (side_w - 24.0).max(100.0);

        let desc_h_mode = desc_wrapped_height(root_ui, lang_now, side_inner_w - 16.0, 11.5);
        let mut body_h = [0.0f32; 5];
        body_h[0] = 36.0;
        let pro_hint_h = if cfg!(feature = "pro") {
            root_ui.painter().layout(tr(lang_now, "pro_perf_hint").to_string(), FontId::proportional(11.0), MUTED, (side_inner_w - 16.0).max(40.0)).size().y.ceil() + 6.0
        } else { 0.0 };
        body_h[1] = if cfg!(feature = "pro") {
            pro_hint_h + 136.0
                + if self.settings.pro_style.sw_new_view { 104.0 } else { 0.0 }
                + if self.settings.pro_style.sl_new_view { 104.0 } else { 0.0 }
        } else {
            38.0 + 8.0 + desc_h_mode
        };

        let ctx_note = self.note.as_ref().filter(|n| {
            matches!(n, SettingsNote::CtxAdded | SettingsNote::CtxRemoved | SettingsNote::CtxError(_))
        });
        let ctx_note_h = note_slot_height(root_ui, lang_now, side_inner_w, false, ctx_note, 11.5);
        body_h[3] = 18.0 + 8.0 + 32.0 + 6.0 + ctx_note_h;

        let confirming = self.confirm_delete_until.is_some();
        let tools_note = self.note.as_ref().filter(|n| {
            !matches!(n, SettingsNote::CtxAdded | SettingsNote::CtxRemoved | SettingsNote::CtxError(_))
        });
        let tools_note_h = note_slot_height(root_ui, lang_now, side_inner_w, confirming, tools_note, 11.5);
        body_h[4] = 144.0 + tools_note_h;

        let mut full_hs = [0.0f32; 5];
        for i in [0usize, 1, 3, 4] {
            full_hs[i] = 54.0 + body_h[i];
        }
        let glass_flag_early = self.settings.glass.enabled && !perf;
        if glass_flag_early {
            full_hs[2] = area.height().max(300.0);
        } else if cfg!(feature = "pro") {
            let picker_extra = self.accent_picker.anim * color_picker::body_full_height(false);
            full_hs[2] = (145.0 + picker_extra).min(area.height()).max(120.0);
        } else {
            let comp_inner_w = (compact_w - 44.0).min(440.0).max(120.0);
            let hint_txt = if cfg!(feature = "pro") { tr(lang_now, "pro_perf_hint") } else if perf { tr(lang_now, "glass_perf_hint") } else { tr(lang_now, "glass_off_hint") };
            let hg = root_ui.painter().layout(hint_txt.to_string(), FontId::proportional(11.5), MUTED, comp_inner_w);
            let hh = hg.size().y.ceil() + 10.0;
            let picker_extra = self.accent_picker.anim * color_picker::body_full_height(false);
            let toggle_block_h = if cfg!(feature = "pro") { 0.0 } else { 34.0 };
            full_hs[2] = (HEADER_H + 10.0 + hh + 8.0 + toggle_block_h + (23.0 + 26.0 + 26.0 + 4.0 + picker_extra) + 20.0)
                .min(area.height())
                .max(200.0);
        }

        if cfg!(feature = "pro") {
            full_hs[1] = full_hs[1].min((area.height() - full_hs[0] - 14.0).max(200.0));
        }
        let mut panel_busy = false;
        for i in 0..5 {
            let want_open = self.settings_open && self.settings_dd.cat_open[i];
            let target_base = if want_open { full_hs[i] } else { HEADER_H };
            if perf {
                self.settings_dd.panel_h[i] = target_base;
                self.settings_dd.panel_h_vel[i] = 0.0;
                self.settings_dd.open_anim[i] = if want_open { 1.0 } else { 0.0 };
                self.settings_dd.open_vel[i] = 0.0;
            } else {
                let kh = 420.0f32;
                let ch = if want_open {
                    2.0 * kh.sqrt() * 0.88
                } else {
                    2.0 * kh.sqrt() * 1.10
                };
                step_dd_spring(
                    &mut self.settings_dd.panel_h[i],
                    &mut self.settings_dd.panel_h_vel[i],
                    target_base,
                    kh,
                    ch,
                    dt,
                );
                self.settings_dd.panel_h[i] = self.settings_dd.panel_h[i].max(2.0);
                step_dd_spring(
                    &mut self.settings_dd.open_anim[i],
                    &mut self.settings_dd.open_vel[i],
                    if want_open { 1.0 } else { 0.0 },
                    330.0,
                    27.0,
                    dt,
                );
            }
            let cur_h_i = self.settings_dd.panel_h[i] * vis;
            if (self.settings_dd.panel_h[i] - target_base).abs() > 0.4 || self.settings_dd.panel_h_vel[i].abs() > 2.0 || cur_h_i < 0.0 {
                panel_busy = true;
            }
        }

        let glass_flag = glass_flag_early;
        let want_cw = if glass_flag { center_full_w } else { compact_w };
        let want_split = if glass_flag { 1.0 } else { 0.0 };
        if perf {
            self.settings_dd.center_w_cur = want_cw;
            self.settings_dd.center_w_vel = 0.0;
            self.settings_dd.split_cur = want_split;
            self.settings_dd.split_vel = 0.0;
        } else {
            step_dd_spring(&mut self.settings_dd.center_w_cur, &mut self.settings_dd.center_w_vel, want_cw, 230.0, 2.0 * 230.0f32.sqrt() * 0.92, dt);
            step_dd_spring(&mut self.settings_dd.split_cur, &mut self.settings_dd.split_vel, want_split, 250.0, 2.0 * 250.0f32.sqrt() * 0.92, dt);
        }

        let cur_hs = [
            self.settings_dd.panel_h[0] * vis,
            self.settings_dd.panel_h[1] * vis,
            self.settings_dd.panel_h[2] * vis,
            self.settings_dd.panel_h[3] * vis,
            self.settings_dd.panel_h[4] * vis,
        ];
        let cur_cw = self.settings_dd.center_w_cur.clamp(120.0, center_full_w * 1.08);

        let menu_busy = !perf
            && ((self.settings_dd.menu_anim - target_menu).abs() > 0.001
                || self.settings_dd.menu_vel.abs() > 0.01
                || (self.settings_dd.center_w_cur - want_cw).abs() > 0.3
                || self.settings_dd.center_w_vel.abs() > 0.5
                || (self.settings_dd.split_cur - want_split).abs() > 0.001
                || self.settings_dd.split_vel.abs() > 0.005
                || (0..5).any(|i| {
                    self.settings_dd.open_vel[i].abs() > 0.01
                        || (self.settings_dd.open_anim[i] - if self.settings_open && self.settings_dd.cat_open[i] { 1.0 } else { 0.0 }).abs() > 0.001
                }));
        let any_anim = menu_busy || panel_busy;

        let layer_id = egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("settings_dropdown_overlay_layer"),
        );

        let settings_scene = self.settings_glass_scene.clone();
        let card_scene = settings_scene.as_ref();
        let mut accent_dirty_global = false;
        let mut glass_dirty_global = false;

        let backdrop_clicked = root_ui.scope_builder(
            egui::UiBuilder::new()
                .layer_id(layer_id)
                .max_rect(screen)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_clip_rect(screen);
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                let catcher = ui.interact(
                    screen,
                    egui::Id::unique("settings_dropdown_backdrop_catcher"),
                    Sense::click_and_drag(),
                );

                let col_x_left = area.left();
                let col_x_right = area.right() - side_w;

                let mut positions = [pos2(0.0, 0.0); 5];
                if glass_flag {
                    positions[0] = pos2(col_x_left, area.top());
                    positions[3] = pos2(col_x_right, area.top());
                    positions[1] = pos2(col_x_left, area.bottom() - full_hs[1]);
                    positions[4] = pos2(col_x_right, area.bottom() - full_hs[4]);
                    positions[2] = pos2(area.center().x - cur_cw * 0.5, area.top());
                } else {
                    let v_gap = 10.0f32;
                    let lx = area.left();
                    let rx = (area.right() - side_w).max(lx);
                    let top_y = area.top();
                    positions[0] = pos2(lx, top_y);
                    positions[1] = pos2(lx, top_y + cur_hs[0] + v_gap);
                    positions[2] = pos2(area.center().x - cur_cw * 0.5, top_y);
                    positions[3] = pos2(rx, top_y);
                    positions[4] = pos2(rx, top_y + cur_hs[3] + v_gap);
                }

                for &i in &[0usize, 1, 3, 4, 2] {
                    let h_vis = cur_hs[i];
                    if h_vis < 1.5 || vis < 0.01 {
                        continue;
                    }
                    let oa = self.settings_dd.open_anim[i].clamp(0.0, 1.0);
                    let alpha = vis.clamp(0.0, 1.0);
                    let is_bottom_anchored = glass_flag && (i == 1 || i == 4);
                    let enter_dy = (1.0 - vis) * if is_bottom_anchored { 10.0 } else { -10.0 };
                    let px = positions[i].x;
                    let py = positions[i].y + enter_dy;
                    let max_h_avail = (screen.bottom() - py - 4.0).max(8.0);
                    let cur_h = h_vis.min(max_h_avail);
                    if cur_h < 1.0 {
                        continue;
                    }

                    let panel_w = if i == 2 {
                        cur_cw.min((screen.right() - px - 4.0).max(80.0))
                    } else {
                        side_w.min((screen.right() - px - 4.0).max(40.0))
                    };
                    let panel_rect = Rect::from_min_size(pos2(px, py), Vec2::new(panel_w, cur_h));
                    let glass_id = egui::Id::unique("settings_dd_panel_glass").with(i);
                    let hdr_id = egui::Id::unique("settings_card_hdr").with(i);

                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(panel_rect)
                            .layout(egui::Layout::top_down(egui::Align::Center)),
                        |ui| {
                            ui.set_clip_rect(panel_rect.intersect(screen));
                            ui.spacing_mut().item_spacing.y = 0.0;

                            let _card_block = ui.interact(
                                panel_rect,
                                egui::Id::unique("settings_card_block").with(i),
                                Sense::click(),
                            );

                            if glass::is_enabled() {
                                let over = glass::ShapeOverrides {
                                    brightness: Some(0.42),
                                    ..glass::ShapeOverrides::default()
                                };
                                ui.painter().add(glass::make_shape_over_clipped(
                                    panel_rect,
                                    card_scene,
                                    glass_id,
                                    alpha,
                                    over,
                                    Some(screen),
                                ));
                            } else {
                                let rad = glass::radius().clamp(0.0, 40.0).min(cur_h * 0.5).min(panel_w * 0.5);
                                ui.painter().rect_filled(
                                    panel_rect,
                                    rad,
                                    Color32::from_rgba_unmultiplied(23, 24, 29, settings::ui_bg_alpha((248.0 * alpha) as u8)),
                                );
                                ui.painter().rect_stroke(
                                    panel_rect,
                                    rad,
                                    Stroke::new(1.0, Color32::from_white_alpha((22.0 * alpha) as u8)),
                                    egui::StrokeKind::Inside,
                                );
                            }

                            let hdr_h_vis = HEADER_H.min(cur_h);
                            let header_rect = Rect::from_min_max(
                                panel_rect.min,
                                pos2(panel_rect.right(), panel_rect.top() + hdr_h_vis),
                            );
                            let header_resp = ui.interact(header_rect, hdr_id, Sense::click());
                            if header_resp.clicked() {
                                self.settings_dd.cat_open[i] = !self.settings_dd.cat_open[i];
                            }

                            let is_open_now = self.settings_dd.cat_open[i];
                            let hdr_txt_col = if header_resp.hovered() {
                                accent().gamma_multiply(alpha)
                            } else if is_open_now {
                                color_alpha_mul(Color32::WHITE, alpha)
                            } else {
                                color_alpha_mul(INK, alpha * 0.9)
                            };
                            if hdr_h_vis > 16.0 {
                                ui.painter().with_clip_rect(header_rect.shrink2(Vec2::new(30.0, 0.0))).text(
                                    pos2(panel_rect.center().x, panel_rect.top() + hdr_h_vis * 0.5),
                                    egui::Align2::CENTER_CENTER,
                                    labels[i],
                                    FontId::proportional(12.5),
                                    hdr_txt_col,
                                );
                                let tri_y = panel_rect.top() + hdr_h_vis * 0.5;
                                draw_small_triangle(
                                    ui.painter(),
                                    pos2(panel_rect.right() - 18.0, tri_y),
                                    self.settings_dd.open_anim[i] * std::f32::consts::PI,
                                    4.2,
                                    accent().gamma_multiply(alpha),
                                );
                            }

                            let div_y = panel_rect.top() + HEADER_H;
                            if panel_rect.bottom() - div_y > 6.0 {
                                ui.painter().line_segment(
                                    [
                                        pos2(panel_rect.left() + 12.0, div_y),
                                        pos2(panel_rect.right() - 12.0, div_y),
                                    ],
                                    Stroke::new(1.0, Color32::from_white_alpha((16.0 * oa * alpha).round() as u8)),
                                );
                            }

                            if cur_h > HEADER_H + 8.0 {
                                let content_clip = Rect::from_min_max(
                                    pos2(panel_rect.left(), panel_rect.top() + HEADER_H + 1.0),
                                    pos2(panel_rect.right(), panel_rect.bottom() - 2.0),
                                )
                                .intersect(screen);
                                let content_top = panel_rect.top() + HEADER_H + 6.0;

                                if i != 2 {
                                    let full_rect = Rect::from_min_size(
                                        pos2(panel_rect.left() + 12.0, content_top),
                                        Vec2::new(side_inner_w, (body_h[i] + 60.0).max(content_clip.height())),
                                    );
                                    let content_alpha = (oa * vis).clamp(0.0, 1.0);
                                    ui.scope_builder(
                                        egui::UiBuilder::new()
                                            .max_rect(full_rect)
                                            .layout(egui::Layout::top_down(egui::Align::Center)),
                                        |ui| {
                                            ui.set_clip_rect(content_clip);
                                            ui.spacing_mut().item_spacing.y = 0.0;

                                            match i {
                                                0 => {
                                                    let cur_idx = if self.settings.language == Language::Ru { 0 } else { 1 };
                                                    let picked = glass_widgets::glass_seg_2_opts(
                                                        ui,
                                                        side_inner_w - 12.0,
                                                        36.0,
                                                        egui::Id::unique("settings_seg_lang"),
                                                        ["Русский", "English"],
                                                        cur_idx,
                                                        card_scene,
                                                        Some(content_clip),
                                                    );
                                                    let next_lang = match picked {
                                                        Some(0) => Language::Ru,
                                                        Some(1) => Language::En,
                                                        _ => self.settings.language,
                                                    };
                                                    if next_lang != self.settings.language {
                                                        self.settings.language = next_lang;
                                                        self.save_settings();
                                                        logging::log(&format!("language switched to {}", next_lang.code()));
                                                        if self.ctx_menu_registered {
                                                            let _ = ctx_menu_set_registered(true, next_lang);
                                                        }
                                                    }
                                                }
                                                1 => {
                                                    let lang = self.settings.language;
                                                    if cfg!(feature = "pro") {
                                                        let pr = snap_center_rect(ui, side_inner_w - 16.0, pro_hint_h);
                                                        ui.put(pr, egui::Label::new(egui::RichText::new(tr(lang, "pro_perf_hint")).size(11.0).color(color_alpha_mul(MUTED, content_alpha))).wrap().halign(egui::Align::Center));
                                                    } else {
                                                        let prev_anim = self.settings.beautiful_animations;
                                                        let cur_idx = if self.settings.beautiful_animations { 0 } else { 1 };
                                                        if let Some(p) = glass_widgets::glass_seg_2_opts(
                                                            ui,
                                                            side_inner_w - 12.0,
                                                            38.0,
                                                            egui::Id::unique("settings_seg_mode"),
                                                            [tr(lang, "mode_beautiful"), tr(lang, "mode_perf")],
                                                            cur_idx,
                                                            card_scene,
                                                            Some(content_clip),
                                                        ) {
                                                            self.settings.beautiful_animations = p == 0;
                                                        }
                                                        if prev_anim != self.settings.beautiful_animations {
                                                            self.save_settings();
                                                            if !self.settings.beautiful_animations {
                                                                self.splash_done = true;
                                                            }
                                                            let b = self.settings.beautiful_animations;
                                                            ui.ctx().all_styles_mut(|s| {
                                                                s.animation_time = if b { 0.2 } else { 0.0 };
                                                                s.scroll_animation = if b { egui::style::ScrollAnimation::default() } else { egui::style::ScrollAnimation::none() };
                                                            });
                                                            logging::log(&format!("beautiful_animations set to {}", self.settings.beautiful_animations));
                                                        }
                                                    }
                                                    if !cfg!(feature = "pro") {
                                                    ui.add_space(8.0);
                                                    let mode_desc = if cfg!(feature = "pro") { "pro_perf_hint" } else if self.settings.beautiful_animations {
                                                        "mode_beautiful_desc"
                                                    } else {
                                                        "mode_perf_desc"
                                                    };
                                                    let dr = snap_center_rect(ui, side_inner_w - 16.0, desc_h_mode);
                                                    ui.put(
                                                        dr,
                                                        egui::Label::new(
                                                            egui::RichText::new(tr(lang, mode_desc))
                                                                .size(11.5)
                                                                .color(color_alpha_mul(MUTED, content_alpha)),
                                                        )
                                                        .wrap()
                                                        .halign(egui::Align::Center),
                                                    );
                                                    }
                                                    if cfg!(feature = "pro") {
                                                        let pro_switch_row = |ui: &mut egui::Ui, id: &str, label: &str, tip: &str, value: &mut bool| -> bool {
                                                            let row_r = glass_row(ui, side_inner_w - 12.0, 34.0);
                                                            let ps = settings::pro_style();
                                                            let sw_tw = if ps.sw_new_view { ps.sw_track_w.clamp(28.0, 68.0) } else { 32.0f32 };
                                                            let sw_th = if ps.sw_new_view { ps.sw_track_h.clamp(16.0, 24.0) } else { 20.0f32 };
                                                            let track_r = Rect::from_center_size(
                                                                pos2(row_r.right() - sw_tw * 0.5 - 2.0, row_r.center().y),
                                                                Vec2::new(sw_tw, sw_th),
                                                            );
                                                            let lbl_r = Rect::from_min_max(row_r.min, pos2(track_r.left() - 8.0, row_r.bottom()));
                                                            let lbl_col = color_alpha_mul(INK, content_alpha);
                                                            let lbl_galley = ui.painter().layout(
                                                                label.to_string(),
                                                                FontId::proportional(11.5),
                                                                lbl_col,
                                                                (lbl_r.width() - 2.0).max(40.0),
                                                            );
                                                            let lbl_y = (row_r.center().y - lbl_galley.size().y * 0.5).round();
                                                            ui.painter().galley(pos2(lbl_r.left(), lbl_y), lbl_galley, lbl_col);
                                                            ios_widgets::toggle_at(ui, track_r, egui::Id::unique(id), value, tip, Some(content_clip), true)
                                                        };

                                                        ui.add_space(10.0);
                                                        let mut no_tr = self.settings.no_ui_transparency;
                                                        if pro_switch_row(ui, "settings_no_transparency", tr(lang, "no_transparency_cb"), tr(lang, "no_transparency_tip"), &mut no_tr) {
                                                            self.settings.no_ui_transparency = no_tr;
                                                            settings::set_no_ui_transparency(no_tr);
                                                            self.save_settings();
                                                        }

                                                        ui.add_space(8.0);
                                                        let mut sw_nv = self.settings.pro_style.sw_new_view;
                                                        if pro_switch_row(ui, "pro_sw_new_view", tr(lang, "sw_new_view_lbl"), tr(lang, "sw_new_view_tip"), &mut sw_nv) {
                                                            self.settings.pro_style.sw_new_view = sw_nv;
                                                            settings::set_pro_style(self.settings.pro_style);
                                                            self.save_settings();
                                                        }
                                                        ui.add_space(4.0);
                                                        if self.settings.pro_style.sw_new_view {
                                                            let mut dirty = false;
                                                            dirty |= col_slider_f32(ui, side_inner_w - 12.0, 58.0, lang, "psw_w", "pro_sw_params_tip", &mut self.settings.pro_style.sw_track_w, 28.0, 68.0, 0, 38.0, "", Some(content_clip));
                                                            dirty |= col_slider_f32(ui, side_inner_w - 12.0, 58.0, lang, "psw_h", "pro_sw_params_tip", &mut self.settings.pro_style.sw_track_h, 16.0, 24.0, 0, 20.0, "", Some(content_clip));
                                                            dirty |= col_slider_f32(ui, side_inner_w - 12.0, 58.0, lang, "psw_r", "pro_sw_params_tip", &mut self.settings.pro_style.sw_knob_ratio, 1.0, 2.4, 2, 1.45, "", Some(content_clip));
                                                            dirty |= col_slider_f32(ui, side_inner_w - 12.0, 58.0, lang, "psw_g", "pro_sw_params_tip", &mut self.settings.pro_style.sw_pad, 1.0, 4.0, 0, 2.0, "", Some(content_clip));
                                                            if dirty {
                                                                self.settings.pro_style.sanitize();
                                                                settings::set_pro_style(self.settings.pro_style);
                                                                self.save_settings();
                                                            }
                                                        }

                                                        ui.add_space(8.0);
                                                        let mut sl_nv = self.settings.pro_style.sl_new_view;
                                                        if pro_switch_row(ui, "pro_sl_new_view", tr(lang, "sl_new_view_lbl"), tr(lang, "sl_new_view_tip"), &mut sl_nv) {
                                                            self.settings.pro_style.sl_new_view = sl_nv;
                                                            settings::set_pro_style(self.settings.pro_style);
                                                            self.save_settings();
                                                        }
                                                        ui.add_space(4.0);
                                                        if self.settings.pro_style.sl_new_view {
                                                            let mut dirty = false;
                                                            dirty |= col_slider_f32(ui, side_inner_w - 12.0, 58.0, lang, "psl_t", "pro_sl_params_tip", &mut self.settings.pro_style.sl_track_h, 3.0, 12.0, 0, 5.0, "", Some(content_clip));
                                                            dirty |= col_slider_f32(ui, side_inner_w - 12.0, 58.0, lang, "psl_w", "pro_sl_params_tip", &mut self.settings.pro_style.sl_knob_w, 12.0, 40.0, 0, 18.0, "", Some(content_clip));
                                                            dirty |= col_slider_f32(ui, side_inner_w - 12.0, 58.0, lang, "psl_h", "pro_sl_params_tip", &mut self.settings.pro_style.sl_knob_h, 10.0, 24.0, 0, 16.0, "", Some(content_clip));
                                                            dirty |= col_slider_f32(ui, side_inner_w - 12.0, 58.0, lang, "psl_r", "pro_sl_params_tip", &mut self.settings.pro_style.sl_knob_rad, 0.0, 12.0, 0, 8.0, "", Some(content_clip));
                                                            if dirty {
                                                                self.settings.pro_style.sanitize();
                                                                settings::set_pro_style(self.settings.pro_style);
                                                                self.save_settings();
                                                            }
                                                        }
                                                    }
                                                }
                                                3 => {
                                                    let lang = self.settings.language;
                                                    let r = snap_center_rect(ui, side_inner_w, 18.0);
                                                    ui.put(
                                                        r,
                                                        egui::Label::new(
                                                            egui::RichText::new(if self.ctx_menu_registered {
                                                                tr(lang, "ctx_state_on")
                                                            } else {
                                                                tr(lang, "ctx_state_off")
                                                            })
                                                            .size(11.5)
                                                            .color(MUTED),
                                                        )
                                                        .truncate()
                                                        .halign(egui::Align::Center),
                                                    );
                                                    ui.add_space(8.0);
                                                    let ctx_btn_text = if self.ctx_menu_registered {
                                                        tr(lang, "ctx_remove_btn")
                                                    } else {
                                                        tr(lang, "ctx_add_btn")
                                                    };
                                                    if glass_widgets::glass_button_clipped(
                                                        ui,
                                                        side_inner_w - 28.0,
                                                        32.0,
                                                        egui::Id::unique("settings_ctx_menu_btn"),
                                                        ctx_btn_text,
                                                        card_scene,
                                                        !self.ctx_menu_registered,
                                                        false,
                                                        Some(content_clip),
                                                    )
                                                    .sl_tip(tr(lang, "ctx_tip"))
                                                    .clicked()
                                                    {
                                                        let target = !self.ctx_menu_registered;
                                                        match ctx_menu_set_registered(target, lang) {
                                                            Ok(()) => {
                                                                self.ctx_menu_registered = ctx_menu_is_registered();
                                                                self.note = Some(if self.ctx_menu_registered {
                                                                    SettingsNote::CtxAdded
                                                                } else {
                                                                    SettingsNote::CtxRemoved
                                                                });
                                                            }
                                                            Err(err) => {
                                                                self.note = Some(SettingsNote::CtxError(err));
                                                            }
                                                        }
                                                        self.confirm_delete_until = None;
                                                    }
                                                    ui.add_space(6.0);
                                                    let ctx_note = self.note.as_ref().filter(|n| {
                                                        matches!(n, SettingsNote::CtxAdded | SettingsNote::CtxRemoved | SettingsNote::CtxError(_))
                                                    });
                                                    let note_h = note_slot_height(ui, lang, side_inner_w, false, ctx_note, 11.5);
                                                    let nr = snap_center_rect(ui, side_inner_w, note_h);
                                                    if let Some(n) = ctx_note {
                                                        ui.put(
                                                            nr,
                                                            egui::Label::new(
                                                                egui::RichText::new(n.text(lang))
                                                                    .size(11.5)
                                                                    .color(if n.is_error() { ALERT } else { INK }),
                                                            )
                                                            .wrap()
                                                            .halign(egui::Align::Center),
                                                        );
                                                    }
                                                }
                                                _ => {
                                                    let lang = self.settings.language;
                                                    let logs_path = logging::log_dir().display().to_string();
                                                    if glass_widgets::glass_button_clipped(
                                                        ui,
                                                        side_inner_w - 28.0,
                                                        32.0,
                                                        egui::Id::unique("settings_open_logs_btn"),
                                                        tr(lang, "open_logs_btn"),
                                                        card_scene,
                                                        false,
                                                        false,
                                                        Some(content_clip),
                                                    )
                                                    .sl_tip(trf(lang, "open_logs_tip", &[("path", &logs_path)]))
                                                    .clicked()
                                                    {
                                                        logging::log("user opened logs folder from settings");
                                                        let _ = std::process::Command::new("explorer").arg(logging::log_dir()).spawn();
                                                    }
                                                    ui.add_space(8.0);
                                                    if glass_widgets::glass_button_clipped(
                                                        ui,
                                                        side_inner_w - 28.0,
                                                        32.0,
                                                        egui::Id::unique("settings_reset_all_btn"),
                                                        tr(lang, "reset_btn"),
                                                        card_scene,
                                                        false,
                                                        false,
                                                        Some(content_clip),
                                                    )
                                                    .sl_tip(tr(lang, "reset_tip"))
                                                    .clicked()
                                                    {
                                                        { let keep_lang = self.settings.language; self.settings = AppSettings::default(); self.settings.language = keep_lang; }
                                                        self.splash_done = true;
                                                        self.save_settings();
                                                        self.confirm_delete_until = None;
                                                        let l2 = self.settings.language;
                                                        if self.ctx_menu_registered {
                                                            let _ = ctx_menu_set_registered(true, l2);
                                                        }
                                                        self.note = Some(SettingsNote::ResetDone);
                                                        glass::sync_params(&self.settings.glass);
                                                        let ac = Color32::from_rgb(
                                                            self.settings.accent_color[0],
                                                            self.settings.accent_color[1],
                                                            self.settings.accent_color[2],
                                                        );
                                                        set_accent(ac);
                                                        apply_accent_style(ctx, ac);
                                                        logging::log("settings reset to defaults (saved)");
                                                    }
                                                    ui.add_space(8.0);
                                                    if self.confirm_delete_until.map(|until| Instant::now() >= until).unwrap_or(false) {
                                                        self.confirm_delete_until = None;
                                                    }
                                                    let confirming = self.confirm_delete_until.is_some();
                                                    let cfg_dir_str = settings::config_dir().display().to_string();
                                                    if glass_widgets::glass_button_clipped(
                                                        ui,
                                                        side_inner_w - 28.0,
                                                        32.0,
                                                        egui::Id::unique("settings_delete_cfg_btn"),
                                                        tr(lang, "del_cfg_btn"),
                                                        card_scene,
                                                        confirming,
                                                        true,
                                                        Some(content_clip),
                                                    )
                                                    .sl_tip(trf(lang, "del_cfg_tip", &[("path", &cfg_dir_str)]))
                                                    .clicked()
                                                    {
                                                        if confirming {
                                                            self.confirm_delete_until = None;
                                                            match AppSettings::delete_all_files() {
                                                                Ok(n) => {
                                                                    { let keep_lang = self.settings.language; self.settings = AppSettings::default(); self.settings.language = keep_lang; }
                                                                    self.splash_done = true;
                                                                    self.note = Some(SettingsNote::ConfigDeleted(n));
                                                                    glass::sync_params(&self.settings.glass);
                                                                    let ac = Color32::from_rgb(
                                                                        self.settings.accent_color[0],
                                                                        self.settings.accent_color[1],
                                                                        self.settings.accent_color[2],
                                                                    );
                                                                    set_accent(ac);
                                                                    apply_accent_style(ctx, ac);
                                                                    logging::log(&format!("deleted {n} config files; in-memory settings reset without saving"));
                                                                }
                                                                Err(e) => {
                                                                    logging::log(&format!("config delete failed: {e}"));
                                                                    self.note = Some(SettingsNote::ConfigError(e.to_string()));
                                                                }
                                                            }
                                                        } else {
                                                            self.confirm_delete_until = Some(Instant::now() + Duration::from_secs(4));
                                                            self.note = None;
                                                        }
                                                    }
                                                    if confirming {
                                                        ctx.request_repaint_after(Duration::from_millis(200));
                                                    }
                                                    ui.add_space(8.0);
                                                    let tools_note = self.note.as_ref().filter(|n| {
                                                        !matches!(n, SettingsNote::CtxAdded | SettingsNote::CtxRemoved | SettingsNote::CtxError(_))
                                                    });
                                                    let note_h = note_slot_height(ui, lang, side_inner_w, confirming, tools_note, 11.5);
                                                    let nr = snap_center_rect(ui, side_inner_w, note_h);
                                                    let note_line = if confirming {
                                                        Some((tr(lang, "del_cfg_confirm").to_string(), ALERT))
                                                    } else {
                                                        tools_note.map(|n| (n.text(lang), if n.is_error() { ALERT } else { INK }))
                                                    };
                                                    if let Some((text, col)) = note_line {
                                                        ui.put(
                                                            nr,
                                                            egui::Label::new(egui::RichText::new(text).size(11.5).color(col))
                                                                .wrap()
                                                                .halign(egui::Align::Center),
                                                        );
                                                    }
                                                    ui.add_space(6.0);
                                                    let cfg_text = trf(
                                                        lang,
                                                        "config_path_hint",
                                                        &[("path", &settings::config_file().display().to_string())],
                                                    );
                                                    let cr = snap_center_rect(ui, side_inner_w, 18.0);
                                                    let cfg_resp = ui.put(
                                                        cr,
                                                        egui::Label::new(egui::RichText::new(cfg_text).size(10.5).color(MUTED)).truncate(),
                                                    );
                                                    cfg_resp.sl_tip(settings::config_file().display().to_string());
                                                }
                                            }
                                        },
                                    );
                                } else {
                                    // Центральная панель стекла: компактная или 3 секции в слотах
                                    let inner_l = area.center().x - panel_rect.width() * 0.5 + 10.0;
                                    let inner_r = area.center().x + panel_rect.width() * 0.5 - 10.0;
                                    let inner_w_total = (inner_r - inner_l).max(60.0);
                                    let m_mid = (inner_l + inner_r) * 0.5;
                                    let left_bound = (inner_l + inner_w_total / 3.0).max(inner_l);
                                    let right_bound = (inner_r - inner_w_total / 3.0).min(inner_r);

                                    let split_t = self.settings_dd.split_cur.clamp(0.0, 1.0);
                                    let b0 = m_mid + (left_bound - m_mid) * split_t;
                                    let b1 = m_mid + (right_bound - m_mid) * split_t;
                                    let slots_x = [
                                        (inner_l, b0),
                                        (b0, b1),
                                        (b1, inner_r),
                                    ];

                                    let slot_titles = [tr(lang_now, "sec_widgets"), tr(lang_now, "sec_common"), tr(lang_now, "sec_physics")];
                                    let view_top = panel_rect.top() + HEADER_H + 26.0;
                                    let view_bot = (panel_rect.bottom() - 8.0).max(view_top + 20.0);

                                    if glass_flag {
                                    for ci in 0..3usize {
                                        let (sx0, sx1) = slots_x[ci];
                                        let slot_w = sx1 - sx0;
                                        if slot_w < 34.0 {
                                            continue;
                                        }
                                        let vr = Rect::from_min_max(
                                            pos2(sx0 + 2.0, view_top),
                                            pos2(sx1 - 2.0, view_bot),
                                        );
                                        let slot_clip = vr.intersect(content_clip).intersect(panel_rect).intersect(screen);

                                        ui.painter().with_clip_rect(content_clip).text(
                                            pos2((sx0 + sx1) * 0.5, panel_rect.top() + HEADER_H + 14.0),
                                            egui::Align2::CENTER_CENTER,
                                            slot_titles[ci],
                                            FontId::proportional(11.5),
                                            color_alpha_mul(Color32::WHITE, (alpha * oa).clamp(0.0, 1.0)),
                                        );

                                        if ci == 0 {
                                            draw_col_scroll(ui, &mut self.settings_dd.scroll_l, vr, slot_clip, dt, |ui, cl| {
                                                if glass_col_widgets(
                                                    ui,
                                                    lang_now,
                                                    (cl.map(|r| r.width()).unwrap_or(vr.width()) - 16.0).max(70.0),
                                                    &mut self.settings.glass,
                                                    &mut self.demo_toggle,
                                                    &mut self.demo_slider,
                                                    &mut self.demo_picker_rgb,
                                                    &mut self.demo_picker_alpha,
                                                    &mut self.demo_picker_st,
                                                    card_scene,
                                                    cl,
                                                ) {
                                                    glass_dirty_global = true;
                                                }
                                            });
                                        } else if ci == 1 {
                                            let cw_inner = (vr.width() - 16.0).max(70.0);
                                            draw_col_scroll(ui, &mut self.settings_dd.scroll_m, vr, slot_clip, dt, |ui, cl| {
                                                if accent_section_widgets(
                                                    ui,
                                                    lang_now,
                                                    cw_inner,
                                                    &mut self.settings.accent_color,
                                                    &mut self.accent_picker,
                                                    card_scene,
                                                    cl,
                                                ) {
                                                    accent_dirty_global = true;
                                                }
                                                ui.add_space(4.0);
                                                if glass_col_common(
                                                    ui,
                                                    lang_now,
                                                    cw_inner,
                                                    &mut self.settings.glass,
                                                    &mut self.tint_picker,
                                                    card_scene,
                                                    cl,
                                                ) {
                                                    glass_dirty_global = true;
                                                }
                                            });
                                        } else {
                                            draw_col_scroll(ui, &mut self.settings_dd.scroll_r, vr, slot_clip, dt, |ui, cl| {
                                                if glass_col_physics(
                                                    ui,
                                                    lang_now,
                                                    (cl.map(|r| r.width()).unwrap_or(vr.width()) - 16.0).max(70.0),
                                                    &mut self.settings.glass,
                                                    card_scene,
                                                    cl,
                                                ) {
                                                    glass_dirty_global = true;
                                                }
                                            });
                                        }
                                    }

                                    if split_t > 0.85 {
                                        let line_a = ((split_t - 0.85) / 0.15).clamp(0.0, 1.0) * 16.0 * alpha;
                                        for bx in [b0, b1] {
                                            ui.painter().with_clip_rect(content_clip).line_segment(
                                                [pos2(bx, panel_rect.top() + HEADER_H + 4.0), pos2(bx, panel_rect.bottom() - 6.0)],
                                                Stroke::new(1.0, Color32::from_white_alpha(line_a as u8)),
                                            );
                                        }
                                    }
                                    } else {
                                        let comp_w = (panel_rect.width() - 32.0).min(460.0).max(120.0);
                                        let comp_rect = Rect::from_min_size(
                                            pos2(area.center().x - comp_w * 0.5, content_top),
                                            Vec2::new(comp_w, (content_clip.bottom() - content_top - 6.0).max(40.0)),
                                        );
                                        ui.scope_builder(
                                            egui::UiBuilder::new()
                                                .max_rect(comp_rect)
                                                .layout(egui::Layout::top_down(egui::Align::Center)),
                                            |ui| {
                                                ui.set_clip_rect(content_clip);
                                                ui.spacing_mut().item_spacing.y = 0.0;
                                                let mut g_dirty = false;
                                                if !cfg!(feature = "pro") {
                                                let hint_txt = if cfg!(feature = "pro") { tr(lang_now, "pro_perf_hint") } else if perf { tr(lang_now, "glass_perf_hint") } else { tr(lang_now, "glass_off_hint") };
                                                let hg = ui.painter().layout(hint_txt.to_string(), FontId::proportional(11.5), MUTED, (comp_w - 4.0).max(80.0));
                                                let hh = (hg.size().y.ceil() + 6.0).max(20.0);
                                                let r0 = glass_row(ui, comp_w - 4.0, hh);
                                                ui.put(
                                                    r0,
                                                    egui::Label::new(egui::RichText::new(hint_txt).size(11.5).color(MUTED)).wrap().halign(egui::Align::Center),
                                                );
                                                }
                                                if cfg!(feature = "pro") {
                                                    ui.add_space(4.0);
                                                } else {
                                                    ui.add_space(6.0);
                                                    let r_en = glass_row(ui, comp_w - 4.0, 28.0);
                                                    ui.scope_builder(egui::UiBuilder::new().max_rect(r_en), |ui| {
                                                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                                                        if ios_widgets::ios_toggle_row_opts(
                                                            ui,
                                                            egui::Id::unique("settings_dd_glass_toggle"),
                                                            tr(lang_now, "glass_enable_cb"),
                                                            tr(lang_now, "glass_cb_tip"),
                                                            &mut self.settings.glass.enabled,
                                                            Some(content_clip),
                                                        ) {
                                                            g_dirty = true;
                                                        }
                                                    });
                                                    ui.add_space(6.0);
                                                }
                                                if accent_section_widgets(
                                                    ui,
                                                    lang_now,
                                                    (comp_w - 8.0).max(80.0),
                                                    &mut self.settings.accent_color,
                                                    &mut self.accent_picker,
                                                    card_scene,
                                                    Some(content_clip),
                                                ) {
                                                    accent_dirty_global = true;
                                                }
                                                if g_dirty {
                                                    glass_dirty_global = true;
                                                }
                                            },
                                        );
                                    }
                                }
                            }
                        },
                    );
                }


                catcher.clicked()
            },
        );

        if glass_dirty_global {
            glass::sync_params(&self.settings.glass);
            self.save_settings();
            ctx.request_repaint();
        }
        if accent_dirty_global {
            let ac = Color32::from_rgb(
                self.settings.accent_color[0],
                self.settings.accent_color[1],
                self.settings.accent_color[2],
            );
            set_accent(ac);
            apply_accent_style(ctx, ac);
            self.save_settings();
            ctx.request_repaint();
        }

        if backdrop_clicked.inner {
            self.settings_open = false;
            self.confirm_delete_until = None;
        }

        if any_anim {
            ctx.request_repaint();
        }
    }


    fn poll_workers(&mut self, ctx: &egui::Context) {
        let mut got_msg = false;
        while let Ok(msg) = self.rx.try_recv() {
            got_msg = true;
            match msg {
                WorkerMsg::Picked {
                    paths,
                    prefer_second,
                } => {
                    self.picking = false;
                    self.enqueue_paths(paths, prefer_second);
                }
                WorkerMsg::Loaded {
                    decoded,
                    slot_second,
                    req_id,
                } => {
                    self.loading = self.loading.saturating_sub(1);
                    self.in_flight_paths
                        .retain(|p| p != &decoded.source_path);
                    let current_gen = if slot_second {
                        self.slot_gen_b
                    } else {
                        self.slot_gen_a
                    };
                    if req_id != current_gen {
                        logging::log(&format!(
                            "Loaded req_id={req_id} ignored (stale, current_gen={current_gen})"
                        ));
                        continue;
                    }
                    logging::log(&format!(
                        "applying Loaded req_id={req_id} slot_b={slot_second} name={} tex={}x{} preview_len={}",
                        decoded.name,
                        decoded.preview.width(),
                        decoded.preview.height(),
                        decoded.preview.as_raw().len()
                    ));
                    let w = decoded.preview.width() as usize;
                    let h = decoded.preview.height() as usize;
                    let color_image =
                        ColorImage::from_rgba_unmultiplied([w, h], decoded.preview.as_raw());
                    let texture = ctx.load_texture(
                        decoded.name.clone(),
                        color_image.clone(),
                        TextureOptions::LINEAR,
                    );
                    let texture_nearest = ctx.load_texture(
                        format!("{} / nearest", decoded.name),
                        color_image,
                        TextureOptions::NEAREST,
                    );
                    let gw = decoded.gray.width() as usize;
                    let gh = decoded.gray.height() as usize;
                    let gray = ctx.load_texture(
                        format!("{} / gray", decoded.name),
                        ColorImage::from_rgba_unmultiplied([gw, gh], decoded.gray.as_raw()),
                        TextureOptions::LINEAR,
                    );
                    let blurs = decoded
                        .blurs
                        .iter()
                        .enumerate()
                        .map(|(level, img)| {
                            ctx.load_texture(
                                format!("{} / blur {level}", decoded.name),
                                ColorImage::from_rgba_unmultiplied(
                                    [img.width() as usize, img.height() as usize],
                                    img.as_raw(),
                                ),
                                TextureOptions::LINEAR,
                            )
                        })
                        .collect();
                    let clip_sh = ctx.load_texture(
                        format!("{} / clip shadows", decoded.name),
                        ColorImage::from_rgba_unmultiplied(
                            [decoded.clip_masks.shadow.width() as usize, decoded.clip_masks.shadow.height() as usize],
                            decoded.clip_masks.shadow.as_raw(),
                        ),
                        TextureOptions::LINEAR,
                    );
                    let clip_hi = ctx.load_texture(
                        format!("{} / clip highlights", decoded.name),
                        ColorImage::from_rgba_unmultiplied(
                            [decoded.clip_masks.highlight.width() as usize, decoded.clip_masks.highlight.height() as usize],
                            decoded.clip_masks.highlight.as_raw(),
                        ),
                        TextureOptions::LINEAR,
                    );
                    let glass_blur = decoded.glass_blur.and_then(|b| glass::GlassTexture::from_rgba(&b));
                    let full_tex = match (&self.render_state, decoded.full_mips.as_ref()) {
                        (Some(rs), Some(mips)) => NativeTex::from_mips(rs, mips).map(Arc::new),
                        _ => None,
                    };
                    if let Some(ft) = &full_tex {
                        logging::log(&format!(
                            "native full-res texture ready: gpu={}x{} src={}x{} mips~{} bits=16",
                            ft.w,
                            ft.h,
                            decoded.original_size.0,
                            decoded.original_size.1,
                            (32 - ft.w.max(ft.h).leading_zeros())
                        ));
                    }
                    let full_hi = decoded.full_hi.map(|h| Arc::new(h));
                    let clean_preview = decoded.preview.clone();
                    let clean_full_hi = full_hi.clone();
                    let shot = Shot {
                        name: decoded.name,
                        texture,
                        texture_nearest,
                        glass_blur,
                        gray,
                        blurs,
                        clip_sh,
                        clip_hi,
                        rgba: decoded.preview,
                        original_size: decoded.original_size,
                        source_path: decoded.source_path,
                        feedback: decoded.feedback,
                        full_hi,
                        full_tex,
                        horizon_tilt: decoded.horizon_tilt,
                        straighten_deg: 0.0,
                        clean_preview,
                        clean_full_hi,
                    };
                    self.status = AppStatus::Loaded {
                        name: shot.name.clone(),
                        w: shot.original_size.0,
                        h: shot.original_size.1,
                        partial: decoded.partial_raw,
                    };
                    if self.preview_pair {
                        self.teardown_preview_pair();
                    }
                    if slot_second {
                        self.shot_b = Some(shot);
                        self.compare_mode = true;
                    } else {
                        self.shot_a = Some(shot);
                    }
                    self.diff_cache = None;
                    self.view_diff.reset();
                    self.full_ev_tex = None;
                    self.diff_full_tex = None;
                    self.diff_full_req_key = None;
                }
                WorkerMsg::Failed {
                    path,
                    err,
                    panicked,
                } => {
                    logging::log(&format!(
                        "WorkerMsg::Failed path={} err={}",
                        path.display(),
                        err
                    ));
                    self.loading = self.loading.saturating_sub(1);
                    self.in_flight_paths.retain(|p| p != &path);
                    let name = path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string());
                    self.status = if panicked {
                        AppStatus::DecodePanic { name }
                    } else {
                        AppStatus::DecodeFailed { name, err }
                    };
                }
                WorkerMsg::ExportStarted => {
                    self.status = AppStatus::Exporting;
                }
                WorkerMsg::ExportDone {
                    saved,
                    bits,
                    fmt,
                    err,
                } => {
                    self.export_busy = false;
                    if let Some(err) = err {
                        self.status = AppStatus::ExportFailed(err);
                    } else if let Some(path) = saved {
                        let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
                        self.status = AppStatus::Exported { name, bits, fmt };
                    }
                }
                WorkerMsg::TiffConvertStarted => {
                    self.status = AppStatus::ConvertingTiff;
                }
                WorkerMsg::TiffConvertDone {
                    ok8,
                    ok16,
                    failed,
                    first_err,
                } => {
                    self.tiff_busy = false;
                    if ok8 > 0 || ok16 > 0 || failed > 0 {
                        self.status = AppStatus::TiffConverted {
                            ok8,
                            ok16,
                            failed,
                            first_err,
                        };
                    }
                }
            }
        }
        if got_msg {
            ctx.request_repaint();
        }
        if self.loading > 0 || self.picking || self.export_busy || self.tiff_busy {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}

fn step_dd_spring(value: &mut f32, vel: &mut f32, target: f32, k: f32, c: f32, dt: f32) {
    let dt = dt.clamp(0.0, 0.05);
    if dt <= 0.0 {
        return;
    }
    let steps = ((dt * 240.0).ceil() as usize).clamp(1, 16);
    let h = dt / steps as f32;
    for _ in 0..steps {
        let a = -k * (*value - target) - c * *vel;
        *vel += a * h;
        *value += *vel * h;
    }
}

fn color_alpha_mul(c: Color32, a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * a).round() as u8)
}

fn draw_small_triangle(p: &egui::Painter, center: Pos2, angle_rad: f32, size: f32, col: Color32) {
    let (s, c) = angle_rad.sin_cos();
    let base = [(0.0, size * 0.8), (-size * 0.78, -size * 0.55), (size * 0.78, -size * 0.55)];
    let pts: Vec<Pos2> = base
        .iter()
        .map(|(x, y)| pos2(center.x + x * c - y * s, center.y + x * s + y * c))
        .collect();
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

const ACCENT_PRESETS: [[u8; 3]; 8] = [
    [0xcd, 0xbd, 0xf0],
    [0xa2, 0x84, 0xdb],
    [0x9f, 0xe3, 0xc0],
    [0x9c, 0xcb, 0xf2],
    [0xf5, 0xc3, 0x9b],
    [0xf2, 0xa1, 0xa1],
    [0xef, 0xb3, 0xd4],
    [0xd4, 0xeb, 0xa1],
];

fn accent_section_widgets(
    ui: &mut egui::Ui,
    lang: Language,
    content_w: f32,
    accent_rgb: &mut [u8; 3],
    picker_st: &mut color_picker::PickerState,
    scene: Option<&glass::GlassScene>,
    clip_limit: Option<Rect>,
) -> bool {
    let mut changed = false;
    glass_group_header(ui, tr(lang, "accent_section"), content_w);

    let row = glass_row(ui, content_w, 26.0);
    let btn_w = 62.0f32.min(content_w * 0.3);
    let presets_area_w = (row.width() - btn_w - 12.0).max(120.0);
    let step = (presets_area_w / 8.0).min(27.0).max(18.0);
    let block_w = step * 7.0 + 20.0;
    let x0 = (row.center().x - (block_w + 10.0 + btn_w) * 0.5).max(row.left());

    for (i, pcol) in ACCENT_PRESETS.iter().enumerate() {
        let c = pos2(x0 + 10.0 + i as f32 * step, row.center().y);
        let hit = Rect::from_center_size(c, Vec2::splat((step - 2.0).max(16.0)));
        let resp = ui.interact(hit, egui::Id::unique("accent_preset_dot").with(i), Sense::click());
        let selected = *accent_rgb == *pcol;
        let rad = if resp.hovered() { 9.5 } else { 8.5 };
        ui.painter().circle_filled(c, rad, Color32::from_rgb(pcol[0], pcol[1], pcol[2]));
        if selected {
            ui.painter().circle_stroke(c, 11.5, Stroke::new(1.6, Color32::WHITE));
        } else {
            ui.painter().circle_stroke(c, rad, Stroke::new(1.0, Color32::from_white_alpha(40)));
        }
        if resp.clicked() {
            *accent_rgb = *pcol;
            changed = true;
        }
        resp.sl_tip(tr(lang, "accent_presets_tip"));
    }

    let reset_r = Rect::from_min_max(
        pos2((x0 + block_w + 10.0).min(row.right() - btn_w), row.top() + 1.0),
        pos2((x0 + block_w + 10.0 + btn_w).min(row.right()), row.bottom() - 1.0),
    );
    if reset_r.width() > 30.0 {
        let o = ui.scope_builder(egui::UiBuilder::new().max_rect(reset_r), |ui| {
            glass_widgets::glass_button_clipped(
                ui,
                reset_r.width(),
                24.0,
                egui::Id::unique("accent_reset_small_btn"),
                tr(lang, "ev_reset"),
                scene,
                false,
                false,
                clip_limit,
            )
            .sl_tip(tr(lang, "accent_reset_tip"))
        });
        if o.inner.clicked() {
            *accent_rgb = [0xcd, 0xbd, 0xf0];
            changed = true;
        }
    }
    let outcome = color_picker::show_color_picker(
        ui,
        picker_st,
        "accent_color_picker",
        tr(lang, "accent_custom_lbl"),
        accent_rgb,
        None,
        (content_w - 12.0).max(80.0),
        80.0,
        scene,
        clip_limit,
    );
    if outcome.changed {
        changed = true;
    }
    ui.add_space(4.0);
    changed
}

fn apply_accent_style(ctx: &egui::Context, ac: Color32) {
    ctx.all_styles_mut(|style| {
        style.visuals.selection.bg_fill = ac;
        style.visuals.selection.stroke = Stroke::new(1.0, accent_ink_for(ac));
        style.visuals.slider_trailing_fill = true;
    });
}

fn painter_tab_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(11.5), INK)
        .size()
        .x
        + 52.0
}

fn desc_wrapped_height(ui: &egui::Ui, lang: Language, w: f32, size: f32) -> f32 {
    let f = FontId::proportional(size);
    let mut max_h = 18.0f32;
    for key in ["mode_beautiful_desc", "mode_perf_desc", "pro_perf_hint"] {
        for l in [lang, if lang == Language::Ru { Language::En } else { Language::Ru }] {
            let g = ui.painter().layout(tr(l, key).to_string(), f.clone(), MUTED, w);
            max_h = max_h.max(g.size().y);
        }
    }
    (max_h + 8.0).ceil()
}

fn note_slot_height(ui: &egui::Ui, lang: Language, w: f32, confirming: bool, note: Option<&SettingsNote>, size: f32) -> f32 {
    let f = FontId::proportional(size);
    let text = if confirming {
        tr(lang, "del_cfg_confirm").to_string()
    } else if let Some(n) = note {
        n.text(lang)
    } else {
        return 12.0;
    };
    let g = ui.painter().layout(text, f, MUTED, w);
    (g.size().y + 8.0).ceil().max(20.0)
}

fn paint_gear_icon_rot(painter: &egui::Painter, center: Pos2, angle: f32, scale: f32, color: Color32) {
    if color.a() <= 2 {
        return;
    }
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0 + angle;
        let dir = Vec2::angled(a);
        painter.line_segment(
            [center + dir * (3.6 * scale), center + dir * (5.5 * scale)],
            Stroke::new(2.2 * scale, color),
        );
    }
    painter.circle_stroke(center, 3.2 * scale, Stroke::new(2.3 * scale, color));
}

fn snap_center_rect(ui: &mut egui::Ui, w: f32, h: f32) -> Rect {
    let ppp = ui.ctx().pixels_per_point().max(0.25);
    let avail = ui.available_rect_before_wrap();
    let w = w.round();
    let h = h.round();
    let x = ((avail.left() + (avail.width() - w) * 0.5) * ppp).round() / ppp;
    let y = (avail.top() * ppp).round() / ppp;
    let r = Rect::from_min_size(pos2(x, y), Vec2::new(w, h));
    ui.allocate_rect(r, Sense::hover());
    r
}

fn glass_row(ui: &mut egui::Ui, w: f32, h: f32) -> Rect {
    let ppp = ui.ctx().pixels_per_point().max(0.25);
    let avail = ui.available_rect_before_wrap();
    let rw = w.min(avail.width());
    let x = ((avail.center().x - rw * 0.5) * ppp).round() / ppp;
    let y = (avail.top() * ppp).round() / ppp;
    let r = Rect::from_min_size(pos2(x, y), Vec2::new(rw, h));
    ui.allocate_rect(r, Sense::hover());
    r
}

fn glass_group_header(ui: &mut egui::Ui, text: &str, w: f32) {
    ui.add_space(5.0);
    let r = glass_row(ui, w, 18.0);
    ui.painter().with_clip_rect(ui.clip_rect()).text(
        pos2(r.left() + 2.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(11.5),
        Color32::from_rgb(232, 234, 240),
    );
}

fn draw_label_left(ui: &egui::Ui, label_rect: Rect, label: &str, color: Color32, max_w: f32) {
    let mut fs = 11.5f32;
    let p = ui.painter();
    let g0 = p.layout_no_wrap(label.to_string(), FontId::proportional(fs), color);
    if g0.size().x > max_w - 6.0 {
        fs = (fs * (max_w - 6.0).max(20.0) / g0.size().x).max(8.5);
    }
    p.with_clip_rect(label_rect).text(
        pos2(label_rect.left(), label_rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(fs),
        color,
    );
}

#[allow(clippy::too_many_arguments)]
fn labeled_slider_in_rect(
    ui: &mut egui::Ui,
    r: Rect,
    _lang: Language,
    label: &str,
    tip: &str,
    id: egui::Id,
    val: &mut f32,
    min: f32,
    max: f32,
    decimals: usize,
    default_val: f32,
    suffix: &'static str,
    plus: bool,
    clip_limit: Option<Rect>,
    text_scale: f32,
    text_alpha: f32,
    enabled: bool,
) -> bool {
    let base_lw = (ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(11.5), INK).size().x + 6.0)
        .clamp(0.0, (r.width() * 0.44).max(50.0));
    let label_rect = Rect::from_min_max(r.min, pos2((r.left() + base_lw).min(r.right()), r.bottom()));
    let base_fs = (11.5 * text_scale).clamp(5.0, 16.0);
    let tw0 = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(base_fs), INK).size().x;
    let avail_lw = (label_w_inner(base_lw, r.width())).max(18.0);
    let fs = if tw0 > avail_lw {
        (base_fs * avail_lw / tw0.max(1.0)).max(5.0)
    } else {
        base_fs
    };
    ui.painter().text(
        pos2(label_rect.left(), label_rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(fs),
        color_alpha_mul(INK, text_alpha),
    );
    if enabled && !tip.is_empty() {
        ui.interact(label_rect, id.with("label_tip"), Sense::hover())
            .sl_tip(tip);
    }
    let slider_rect = Rect::from_min_max(pos2(label_rect.right() + 8.0, r.top()), r.max);
    ios_widgets::ios_slider_at(
        ui,
        slider_rect,
        id,
        val,
        min,
        max,
        decimals,
        ios_widgets::SliderOpts {
            default_val,
            plus,
            suffix,
            clip_limit,
            text_scale,
            enabled,
        },
    )
}

fn label_w_inner(label_w: f32, _w: f32) -> f32 {
    (label_w - 6.0).max(16.0)
}

fn measure_label_w(ui: &egui::Ui, lang: Language, keys: &[&str], w: f32) -> f32 {
    let font = FontId::proportional(11.5);
    let mut mx = 0.0f32;
    for k in keys {
        let tw = ui.painter().layout_no_wrap(tr(lang, k).to_string(), font.clone(), INK).size().x;
        mx = mx.max(tw);
    }
    (mx + 8.0).clamp(52.0, (w * 0.42).max(52.0))
}

#[allow(clippy::too_many_arguments)]
fn col_slider_f32(
    ui: &mut egui::Ui,
    w: f32,
    label_w: f32,
    lang: Language,
    key: &str,
    tip_key: &str,
    val: &mut f32,
    min: f32,
    max: f32,
    decimals: usize,
    default_val: f32,
    suffix: &'static str,
    clip_limit: Option<Rect>,
) -> bool {
    let r = glass_row(ui, w, 26.0);
    let lw = label_w.min(r.width() - 72.0).max(30.0);
    let label_rect = Rect::from_min_max(r.min, pos2(r.left() + lw, r.bottom()));
    draw_label_left(ui, label_rect, tr(lang, key), INK, lw);
    let tip = tr(lang, tip_key);
    if !tip.is_empty() {
        ui.interact(label_rect, egui::Id::unique("col_lbl_tip").with(key), Sense::hover())
            .sl_tip(tip);
    }
    let slider_rect = Rect::from_min_max(pos2(label_rect.right() + 8.0, r.top()), r.max);
    ios_widgets::ios_slider_at(
        ui,
        slider_rect,
        egui::Id::unique("col_glass_slider").with(key),
        val,
        min,
        max,
        decimals,
        ios_widgets::SliderOpts {
            default_val,
            plus: false,
            suffix,
            clip_limit,
            text_scale: 1.0,
            enabled: true,
        },
    )
}

fn col_slider_u32(
    ui: &mut egui::Ui,
    w: f32,
    label_w: f32,
    lang: Language,
    key: &str,
    tip_key: &str,
    val: &mut u32,
    min: u32,
    max: u32,
    default_val: u32,
    clip_limit: Option<Rect>,
) -> bool {
    let mut f = *val as f32;
    let changed = col_slider_f32(ui, w, label_w, lang, key, tip_key, &mut f, min as f32, max as f32, 0, default_val as f32, "", clip_limit);
    if changed {
        *val = f.round().clamp(min as f32, max as f32) as u32;
    }
    changed
}

#[allow(clippy::too_many_arguments)]
fn glass_col_widgets(
    ui: &mut egui::Ui,
    lang: Language,
    w: f32,
    gp: &mut settings::GlassParams,
    demo_toggle: &mut bool,
    demo_slider: &mut f32,
    demo_picker_rgb: &mut [u8; 3],
    demo_picker_alpha: &mut f32,
    demo_picker_st: &mut color_picker::PickerState,
    scene: Option<&glass::GlassScene>,
    clip_limit: Option<Rect>,
) -> bool {
    let mut changed = false;
    let def = settings::GlassParams::default();
    let lw = measure_label_w(
        ui,
        lang,
        &[
            "w_sw_w", "w_sw_lens", "w_sl_w", "w_sl_h", "w_sl_scale", "w_sl_track", "w_pk_alpha", "w_pk_lens",
        ],
        w,
    );

    glass_group_header(ui, tr(lang, "widgets_sw_sec"), w);
    changed |= col_slider_f32(ui, w, lw, lang, "w_sw_w", "w_sw_w_tip", &mut gp.sw_thumb_w, 1.0, 1.9, 2, def.sw_thumb_w, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "w_sw_lens", "w_sw_lens_tip", &mut gp.sw_lens_scale, 0.8, 1.9, 2, def.sw_lens_scale, "", clip_limit);

    let r_dt = glass_row(ui, w, 26.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(r_dt), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ios_widgets::ios_toggle_row_opts(
            ui,
            egui::Id::unique("demo_toggle_switch"),
            tr(lang, "demo_toggle_lbl"),
            tr(lang, "w_sw_lens_tip"),
            demo_toggle,
            clip_limit,
        );
    });

    glass_group_header(ui, tr(lang, "widgets_sl_sec"), w);
    changed |= col_slider_f32(ui, w, lw, lang, "w_sl_w", "w_sl_w_tip", &mut gp.sl_knob_w, 16.0, 36.0, 0, def.sl_knob_w, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "w_sl_h", "w_sl_h_tip", &mut gp.sl_knob_h, 9.0, 22.0, 0, def.sl_knob_h, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "w_sl_scale", "w_sl_scale_tip", &mut gp.sl_knob_scale, 1.0, 2.2, 2, def.sl_knob_scale, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "w_sl_track", "w_sl_track_tip", &mut gp.slider_track_h, 3.0, 7.0, 1, def.slider_track_h, "", clip_limit);

    let r_ds = glass_row(ui, w, 26.0);
    labeled_slider_in_rect(
        ui,
        r_ds,
        lang,
        tr(lang, "demo_slider_lbl"),
        tr(lang, "w_sl_scale_tip"),
        egui::Id::unique("demo_slider_test"),
        demo_slider,
        0.0,
        100.0,
        0,
        50.0,
        "",
        false,
        clip_limit,
        1.0,
        1.0,
        true,
    );

    glass_group_header(ui, tr(lang, "widgets_pk_sec"), w);
    let r_pk = glass_row(ui, w, 26.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(r_pk), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if ios_widgets::ios_toggle_row_opts(
            ui,
            egui::Id::unique("demo_picker_glass_toggle"),
            tr(lang, "w_pk_glass"),
            tr(lang, "w_pk_glass_tip"),
            &mut gp.picker_glass,
            clip_limit,
        ) {
            changed = true;
        }
    });
    changed |= col_slider_f32(ui, w, lw, lang, "w_pk_alpha", "w_pk_alpha_tip", &mut gp.picker_alpha, 0.2, 1.4, 2, def.picker_alpha, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "w_pk_lens", "w_pk_lens_tip", &mut gp.picker_lens, 0.6, 1.8, 2, def.picker_lens, "", clip_limit);

    ui.add_space(4.0);
    let pk_out = color_picker::show_color_picker(
        ui,
        demo_picker_st,
        "demo_picker_widget",
        tr(lang, "demo_picker_lbl"),
        demo_picker_rgb,
        Some(demo_picker_alpha),
        w - 12.0,
        lw,
        scene,
        clip_limit,
    );
    let _ = pk_out.changed;
    changed
}

fn glass_col_common(
    ui: &mut egui::Ui,
    lang: Language,
    w: f32,
    gp: &mut settings::GlassParams,
    tint_picker_st: &mut color_picker::PickerState,
    scene: Option<&glass::GlassScene>,
    clip_limit: Option<Rect>,
) -> bool {
    let mut changed = false;
    let def = settings::GlassParams::default();
    let lw = measure_label_w(
        ui,
        lang,
        &[
            "g_radius", "g_bevel", "g_rim_width", "g_refraction", "g_dispersion", "g_center_ca",
            "g_blur_radius", "g_blur_samples", "g_tint_alpha", "g_saturation", "g_vibrance",
            "g_brightness", "g_contrast", "g_rim_alpha", "g_highlight", "g_highlight_offset",
            "g_highlight_width", "g_inner_shade", "g_sheen", "g_light_angle", "g_shadow",
            "g_shadow_blur", "g_shadow_offset", "g_adaptive_target_luma",
        ],
        w,
    );

    let r_en = glass_row(ui, w, 26.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(r_en), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if ios_widgets::ios_toggle_row_opts(
            ui,
            egui::Id::unique("settings_dd_glass_toggle"),
            tr(lang, "glass_enable_cb"),
            tr(lang, "glass_cb_tip"),
            &mut gp.enabled,
            clip_limit,
        ) {
            changed = true;
        }
    });

    let r_rst = glass_row(ui, w, 32.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(r_rst), |ui| {
        if glass_widgets::glass_button_clipped(
            ui,
            w - 20.0,
            30.0,
            egui::Id::unique("settings_glass_reset_btn"),
            tr(lang, "glass_reset_btn"),
            scene,
            false,
            false,
            clip_limit,
        )
        .sl_tip(tr(lang, "glass_reset_tip"))
        .clicked()
        {
            let en = gp.enabled;
            *gp = settings::GlassParams::default();
            gp.enabled = en;
            changed = true;
        }
    });

    glass_group_header(ui, tr(lang, "glass_grp_shape"), w);
    gp.radius = gp.radius.round();
    changed |= col_slider_f32(ui, w, lw, lang, "g_radius", "g_radius_tip", &mut gp.radius, 0.0, 40.0, 0, def.radius, "", clip_limit);
    gp.radius = gp.radius.round();
    changed |= col_slider_f32(ui, w, lw, lang, "g_bevel", "g_bevel_tip", &mut gp.bevel, 1.0, 50.0, 1, def.bevel, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_rim_width", "g_rim_width_tip", &mut gp.rim_width, 0.2, 3.0, 2, def.rim_width, "", clip_limit);

    glass_group_header(ui, tr(lang, "glass_grp_optics"), w);
    changed |= col_slider_f32(ui, w, lw, lang, "g_refraction", "g_refraction_tip", &mut gp.refraction, 0.0, 20.0, 1, def.refraction, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_dispersion", "g_dispersion_tip", &mut gp.dispersion, 0.0, 0.5, 3, def.dispersion, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_center_ca", "g_center_ca_tip", &mut gp.center_ca, 0.0, 5.0, 2, def.center_ca, "", clip_limit);

    glass_group_header(ui, tr(lang, "glass_grp_blur"), w);
    changed |= col_slider_f32(ui, w, lw, lang, "g_blur_radius", "g_blur_radius_tip", &mut gp.blur_radius, 0.0, 20.0, 2, def.blur_radius, "", clip_limit);
    changed |= col_slider_u32(ui, w, lw, lang, "g_blur_samples", "g_blur_samples_tip", &mut gp.blur_samples, 1, 32, def.blur_samples, clip_limit);

    glass_group_header(ui, tr(lang, "glass_grp_tint"), w);
    let pk = color_picker::show_color_picker(
        ui,
        tint_picker_st,
        "glass_tint_color_picker",
        tr(lang, "glass_tint_color"),
        &mut gp.tint,
        Some(&mut gp.tint_alpha),
        w - 12.0,
        lw,
        scene,
        clip_limit,
    );
    if pk.changed {
        changed = true;
    }
    ui.add_space(2.0);
    changed |= col_slider_f32(ui, w, lw, lang, "g_tint_alpha", "g_tint_alpha_tip", &mut gp.tint_alpha, 0.0, 1.0, 2, def.tint_alpha, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_vibrance", "g_vibrance_tip", &mut gp.vibrance, 0.0, 2.0, 2, def.vibrance, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_brightness", "g_brightness_tip", &mut gp.brightness, 0.2, 1.8, 2, def.brightness, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_contrast", "g_contrast_tip", &mut gp.contrast, 0.2, 2.0, 2, def.contrast, "", clip_limit);
    let r_ad = glass_row(ui, w, 26.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(r_ad), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if ios_widgets::ios_toggle_row_opts(
            ui,
            egui::Id::unique("settings_dd_g_adaptive"),
            tr(lang, "g_adaptive_cb"),
            tr(lang, "g_adaptive_tip"),
            &mut gp.adaptive_brightness,
            clip_limit,
        ) {
            changed = true;
        }
    });
    changed |= col_slider_f32(ui, w, lw, lang, "g_adaptive_strength", "g_adaptive_strength_tip", &mut gp.adaptive_strength, 0.0, 1.0, 2, def.adaptive_strength, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_adaptive_target_luma", "g_adaptive_target_luma_tip", &mut gp.adaptive_target_luma, 0.15, 0.8, 2, def.adaptive_target_luma, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_saturation", "g_saturation_tip", &mut gp.saturation, 0.0, 2.0, 2, def.saturation, "", clip_limit);

    glass_group_header(ui, tr(lang, "glass_grp_light"), w);
    changed |= col_slider_f32(ui, w, lw, lang, "g_rim_alpha", "g_rim_alpha_tip", &mut gp.rim_alpha, 0.0, 1.0, 2, def.rim_alpha, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_highlight", "g_highlight_tip", &mut gp.highlight, 0.0, 1.5, 2, def.highlight, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_highlight_offset", "g_highlight_offset_tip", &mut gp.highlight_offset, 0.0, 15.0, 1, def.highlight_offset, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_highlight_width", "g_highlight_width_tip", &mut gp.highlight_width, 0.3, 15.0, 1, def.highlight_width, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_inner_shade", "g_inner_shade_tip", &mut gp.inner_shade, 0.0, 0.5, 2, def.inner_shade, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_sheen", "g_sheen_tip", &mut gp.sheen, 0.0, 0.15, 3, def.sheen, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_light_angle", "g_light_angle_tip", &mut gp.light_angle, -180.0, 180.0, 0, def.light_angle, "", clip_limit);

    glass_group_header(ui, tr(lang, "glass_grp_shadow"), w);
    changed |= col_slider_f32(ui, w, lw, lang, "g_shadow", "g_shadow_tip", &mut gp.shadow, 0.0, 1.0, 2, def.shadow, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_shadow_blur", "g_shadow_blur_tip", &mut gp.shadow_blur, 1.0, 30.0, 1, def.shadow_blur, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_shadow_offset", "g_shadow_offset_tip", &mut gp.shadow_offset, 0.0, 20.0, 1, def.shadow_offset, "", clip_limit);

    changed
}

fn glass_col_physics(
    ui: &mut egui::Ui,
    lang: Language,
    w: f32,
    gp: &mut settings::GlassParams,
    scene: Option<&glass::GlassScene>,
    clip_limit: Option<Rect>,
) -> bool {
    let mut changed = false;
    let def = settings::GlassParams::default();
    let lw = measure_label_w(
        ui,
        lang,
        &[
            "p_resist", "p_stretch", "p_spring", "p_damping", "p_follow", "w_seg_pop",
            "g_seg_spring", "g_seg_damping", "g_seg_stretch",
        ],
        w,
    );

    let r_drag = glass_row(ui, w, 26.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(r_drag), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if ios_widgets::ios_toggle_row_opts(
            ui,
            egui::Id::unique("glass_buttons_draggable_toggle"),
            tr(lang, "w_btn_drag"),
            tr(lang, "w_btn_drag_tip"),
            &mut gp.buttons_draggable,
            clip_limit,
        ) {
            changed = true;
        }
    });

    ui.add_space(4.0);
    glass_group_header(ui, tr(lang, "pop_grp_flight"), w);
    let r_pov = glass_row(ui, w, 26.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(r_pov), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if ios_widgets::ios_toggle_row_opts(
            ui,
            egui::Id::unique("pop_overshoot_toggle"),
            tr(lang, "pop_overshoot_lbl"),
            tr(lang, "pop_overshoot_tip"),
            &mut gp.pop_overshoot,
            clip_limit,
        ) {
            changed = true;
        }
    });
    let r_pts = glass_row(ui, w, 26.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(r_pts), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if ios_widgets::ios_toggle_row_opts(
            ui,
            egui::Id::unique("pop_text_scale_spring_toggle"),
            tr(lang, "pop_ts_spring_lbl"),
            tr(lang, "pop_ts_spring_tip"),
            &mut gp.pop_text_scale_spring,
            clip_limit,
        ) {
            changed = true;
        }
    });
    ui.add_space(4.0);
    let hint_text = tr(lang, "demo_btns_hint").to_string();
    let hint_g = ui.painter().layout(hint_text, FontId::proportional(10.5), MUTED, w - 8.0);
    let hint_h = (hint_g.size().y + 4.0).ceil();
    let hr = glass_row(ui, w, hint_h);
    ui.painter().with_clip_rect(ui.clip_rect()).text(
        pos2(hr.left() + 4.0, hr.top() + 2.0),
        egui::Align2::LEFT_TOP,
        tr(lang, "demo_btns_hint"),
        FontId::proportional(10.5),
        MUTED,
    );

    ui.add_space(6.0);
    let bw = ((w - 28.0) * 0.5).max(60.0);
    let r_demo_btns = glass_row(ui, w, 32.0);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(pos2(r_demo_btns.left(), r_demo_btns.top()), Vec2::new(bw + 4.0, 32.0))),
        |ui| {
            glass_widgets::glass_button_clipped(
                ui,
                bw,
                30.0,
                egui::Id::unique("demo_pull_btn_a"),
                tr(lang, "demo_btn_a"),
                scene,
                true,
                false,
                clip_limit,
            );
        },
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                pos2(r_demo_btns.left() + bw + 14.0, r_demo_btns.top()),
                Vec2::new(bw + 4.0, 32.0),
            )),
        |ui| {
            glass_widgets::glass_button_clipped(
                ui,
                bw,
                30.0,
                egui::Id::unique("demo_pull_btn_b"),
                tr(lang, "demo_btn_b"),
                scene,
                false,
                false,
                clip_limit,
            );
        },
    );
    ui.add_space(6.0);

    changed |= col_slider_f32(ui, w, lw, lang, "p_resist", "p_resist_tip", &mut gp.phys_resist, 0.0, 10.0, 2, def.phys_resist, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "p_stretch", "p_stretch_tip", &mut gp.phys_stretch, 0.0, 2.5, 2, def.phys_stretch, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "p_spring", "p_spring_tip", &mut gp.phys_spring_k, 100.0, 900.0, 0, def.phys_spring_k, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "p_damping", "p_damping_tip", &mut gp.phys_damping, 0.45, 1.4, 2, def.phys_damping, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "p_follow", "p_follow_tip", &mut gp.phys_follow_k, 120.0, 1200.0, 0, def.phys_follow_k, "", clip_limit);

    glass_group_header(ui, tr(lang, "glass_grp_seg"), w);
    changed |= col_slider_f32(ui, w, lw, lang, "w_seg_pop", "w_seg_pop_tip", &mut gp.seg_pop, 1.0, 1.9, 2, def.seg_pop, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_seg_spring", "g_seg_spring_tip", &mut gp.seg_spring, 120.0, 1000.0, 0, def.seg_spring, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_seg_damping", "g_seg_damping_tip", &mut gp.seg_damping, 8.0, 80.0, 1, def.seg_damping, "", clip_limit);
    changed |= col_slider_f32(ui, w, lw, lang, "g_seg_stretch", "g_seg_stretch_tip", &mut gp.seg_stretch, 0.0, 3.0, 2, def.seg_stretch, "", clip_limit);

    changed
}

#[derive(Clone, Copy, Debug)]
struct ColScroll {
    pos: f32,
    target: f32,
    vel: f32,
    content_h: f32,
}

impl Default for ColScroll {
    fn default() -> Self {
        Self {
            pos: 0.0,
            target: 0.0,
            vel: 0.0,
            content_h: 900.0,
        }
    }
}

fn settings_area_and_widths(screen: Rect) -> (Rect, f32, f32, f32, f32) {
    let area = Rect::from_min_max(
        pos2(screen.left() + 20.0, screen.top() + 62.0),
        pos2(
            (screen.right() - 20.0).max(screen.left() + 260.0),
            (screen.bottom() - 22.0).max(screen.top() + 280.0),
        ),
    );
    let col_gap = 14.0f32;
    let side_w = (area.width() * 0.155).clamp(224.0, 282.0);
    let center_full_w = (area.width() - 2.0 * side_w - 2.0 * col_gap).max(300.0);
    let compact_w = (center_full_w * 0.52).clamp(340.0, 560.0).min(center_full_w);
    (area, side_w, col_gap, center_full_w, compact_w)
}

fn draw_col_scroll(
    ui: &mut egui::Ui,
    st: &mut ColScroll,
    view_rect: Rect,
    panel_clip: Rect,
    dt: f32,
    f: impl FnOnce(&mut egui::Ui, Option<Rect>),
) {
    let view_vis = view_rect.intersect(panel_clip);
    if view_vis.width() < 20.0 || view_vis.height() < 12.0 {
        return;
    }
    let perf = glass::perf_mode();
    let max_scroll = (st.content_h - view_vis.height()).max(0.0);

    let wheel_dy = ui.input(|i| {
        if let Some(hp) = i.pointer.hover_pos() {
            if view_vis.contains(hp) {
                return i.smooth_scroll_delta().y;
            }
        }
        0.0
    });
    if wheel_dy.abs() > 0.01 {
        st.target = (st.target - wheel_dy).clamp(0.0, max_scroll);
    } else {
        st.target = st.target.clamp(0.0, max_scroll);
    }
    st.pos = st.pos.clamp(0.0, max_scroll);

    if perf {
        st.pos = st.target;
        st.vel = 0.0;
    } else {
        step_dd_spring(&mut st.pos, &mut st.vel, st.target, 240.0, 29.0, dt);
        if (st.pos - st.target).abs() > 0.05 || st.vel.abs() > 0.5 {
            ui.ctx().request_repaint();
        }
    }

    let ppp = ui.ctx().pixels_per_point().max(0.25);
    let snapped = (st.pos * ppp).round() / ppp;
    let content_w = (view_vis.width() - 14.0).max(60.0);
    let cx = view_vis.left() + (view_vis.width() - content_w) * 0.5;
    let content_top = view_vis.top() - snapped;
    let content_rect = Rect::from_min_size(
        pos2(cx, content_top),
        Vec2::new(content_w, (st.content_h + 300.0).max(view_vis.height())),
    );

    let sresp = ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(content_rect)
            .layout(egui::Layout::top_down(egui::Align::Center)),
        |ui| {
            ui.set_clip_rect(view_vis);
            ui.spacing_mut().item_spacing.y = 0.0;
            f(ui, Some(view_vis));
            ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover());
            ui.min_rect().height()
        },
    );

    let measured = sresp.inner;
    if measured > 40.0 && (measured - st.content_h).abs() > 0.5 {
        st.content_h = measured;
        let ms2 = (st.content_h - view_vis.height()).max(0.0);
        st.target = st.target.clamp(0.0, ms2);
        ui.ctx().request_repaint();
    }

    let max_scroll_after = (st.content_h - view_vis.height()).max(0.0);
    if max_scroll_after > 1.0 && view_vis.height() > 30.0 {
        let sb_h = view_vis.height();
        let thumb_h = ((sb_h / st.content_h.max(1.0)) * sb_h).max(24.0).min(sb_h);
        let frac = (st.pos / max_scroll_after).clamp(0.0, 1.0);
        let ty0 = view_vis.top() + frac * (sb_h - thumb_h);
        let bar_rect = Rect::from_min_max(
            pos2(view_vis.right() - 4.0, ty0),
            pos2(view_vis.right() - 1.0, (ty0 + thumb_h).min(view_vis.bottom())),
        );
        let ac = accent();
        ui.painter().with_clip_rect(view_vis).rect_filled(
            bar_rect,
            1.5,
            Color32::from_rgba_unmultiplied(ac.r(), ac.g(), ac.b(), 140),
        );
    }
}


fn loading_op_text(lang: Language, paths: &[PathBuf]) -> String {
    let any_raw = paths.iter().any(|p| raw_support::is_raw_path(p));
    let key = if any_raw {
        "op_raw"
    } else if paths.len() >= 2 {
        "op_images"
    } else {
        "op_image"
    };
    tr(lang, key).to_string()
}

impl Drop for SecondLookApp {
    fn drop(&mut self) {
        logging::log("SecondLookApp::drop (штатное закрытие приложения)");
    }
}

impl eframe::App for SecondLookApp {
    fn ui(&mut self, root_ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root_ui.ctx().clone();
        if cfg!(feature = "pro") {
            self.settings.beautiful_animations = false;
        }
        settings::set_no_ui_transparency(self.settings.no_ui_transparency);
        settings::set_pro_style(self.settings.pro_style);
        glass::set_perf_mode(!self.settings.beautiful_animations);
        tips::disable_builtin_tooltips(&ctx);
        tips::begin_frame();
        ctx.input(|i| {
            if i.viewport().close_requested() {
                logging::log("viewport close_requested = true");
            }
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers,
                } = ev
                    && *pressed
                    && !*repeat
                {
                    logging::log(&format!(
                        "KeyDown key={key:?} physical={physical_key:?} mods={modifiers:?}"
                    ));
                }
            }
        });
        self.poll_ipc(&ctx);
        if self.ipc_listener.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        self.poll_workers(&ctx);
        self.poll_ev_results(&ctx);
        self.poll_level_results(&ctx);
        self.step_apply_suggestions(&ctx);
        self.poll_pair_preview(&ctx);
        self.poll_full_ev(&ctx);
        self.poll_full_diff(&ctx);
        self.sync_preview_pair(&ctx);
        self.ensure_preview_pair(&ctx);
        self.ensure_ev_preview(&ctx);
        self.ensure_full_ev_preview(&ctx);
        self.ensure_full_diff();

        let lang = self.settings.language;
        if !self.settings.beautiful_animations {
            self.splash_done = true;
        }
        if !self.splash_done {
            let elapsed = self.splash_started.elapsed().as_secs_f32();
            if elapsed >= branding::SPLASH_DURATION_SECONDS {
                self.splash_done = true;
            } else {
                let skip_requested = ctx.input(|input| {
                    input.pointer.any_pressed()
                        || input
                            .events
                            .iter()
                            .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
                });
                if skip_requested {
                    self.splash_done = true;
                    ctx.request_repaint();
                    return;
                }
                branding::paint_splash(&ctx, elapsed, lang);
                ctx.request_repaint();
                if elapsed < branding::SPLASH_HOLD_SECONDS {
                    return;
                }
            }
        }

        let dt = ctx.input(|input| input.stable_dt).min(0.05);
        let ptr_now_for_dock = ctx.input(|i| i.pointer.hover_pos());
        let ptr_over_dock_ui = ptr_now_for_dock
            .map(|p| self.dock_ui_rects.iter().any(|r| r.contains(p)) || self.minimap_rect.map(|r| r.contains(p)).unwrap_or(false))
            .unwrap_or(false);
        let loupe_wheel_capture = self.loupe_on
            && !self.settings_open
            && !ptr_over_dock_ui
            && ptr_now_for_dock
                .map(|p| self.center_pane_rect.map(|r| r.contains(p)).unwrap_or(false))
                .unwrap_or(false);
        if loupe_wheel_capture {
            let wy = ctx.input(|i| i.smooth_scroll_delta.y);
            if wy.abs() > 0.01 {
                self.loupe_mag_target = (self.loupe_mag_target + (wy * 0.012).clamp(-0.6, 0.6)).clamp(2.0, 12.0);
            }
        }
        let input_blocked_central = ptr_over_dock_ui || loupe_wheel_capture;
        self.loading_fx.update(
            self.loading > 0,
            dt,
            self.loading,
            self.settings.beautiful_animations,
        );
        let loading_amount = if self.settings.beautiful_animations {
            self.loading_fx.amount()
        } else {
            0.0
        };

        if !self.settings_open && self.shot_a.is_some() && self.shot_b.is_some() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F)) {
                self.swap_slots();
            }
        }
        if ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::CTRL,
                egui::Key::O,
            ))
        }) {
            self.start_open(false);
        }
        if !self.settings_open && ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers { ctrl: true, shift: true, ..Default::default() }, egui::Key::C))) {
            self.copy_current_frame_to_clipboard();
        }
        if !self.settings_open && self.shot_a.is_some() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::M)) {
                self.toggle_loupe_tool();
            }
        }
        if !self.settings_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::J)) {
            let next = !(self.clip_hi_overlay || self.clip_sh_overlay);
            self.clip_hi_overlay = next;
            self.clip_sh_overlay = next;
        }
        let space_held = !self.settings_open
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
                i.key_down(egui::Key::Space)
            });

        let (hovered_files, dropped_paths, shift_held) = ctx.input(|i| {
            (
                i.raw.hovered_files.len(),
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .collect::<Vec<PathBuf>>(),
                i.modifiers.shift,
            )
        });
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F11)) {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        let escape_pressed =
            !ctx.text_edit_focused() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if escape_pressed {
            if self.settings_open {
                self.settings_open = false;
                self.confirm_delete_until = None;
            } else if self.loupe_on {
                self.loupe_on = false;
                if self.dock_popup == Some(5) {
                    self.dock_popup = None;
                }
            } else if self.dock_popup.is_some() {
                self.dock_popup = None;
            } else if self.loading_fx.is_visible() {
                self.loading_fx.dismiss();
            } else if self.fullscreen {
                self.fullscreen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        }
        let shift_nav = ctx.input(|i| i.modifiers.shift);
        let nav_left = !self.settings_open
            && ctx.input(|i| {
                i.events.iter().any(|ev| matches!(ev, egui::Event::Key { key: egui::Key::ArrowLeft, pressed: true, repeat: false, .. }))
            });
        let nav_right = !self.settings_open
            && ctx.input(|i| {
                i.events.iter().any(|ev| matches!(ev, egui::Event::Key { key: egui::Key::ArrowRight, pressed: true, repeat: false, .. }))
            });
        ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft);
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight);
            i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowLeft);
            i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
        });
        if nav_left {
            self.navigate_folder(false, shift_nav);
        } else if nav_right {
            self.navigate_folder(true, shift_nav);
        }
        let copy_requested = self.settings.color_probe
            && !self.settings_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::C));

        let (hold_hi, hold_sh) = ctx.input(|i| {
            if self.settings_open {
                (false, false)
            } else {
                (i.key_down(egui::Key::K), i.key_down(egui::Key::L))
            }
        });
        if !dropped_paths.is_empty() && !self.settings_open {
            self.enqueue_paths(dropped_paths, shift_held);
        }

        glass::sync_params(&self.settings.glass);
        let ac_now = Color32::from_rgb(
            self.settings.accent_color[0],
            self.settings.accent_color[1],
            self.settings.accent_color[2],
        );
        set_accent(ac_now);
        apply_accent_style(&ctx, ac_now);

        egui::Panel::top("top").show(root_ui, |ui| {
            let lang_now = self.settings.language;
            let tw_set = ui
                .painter()
                .layout_no_wrap(tr(lang_now, "settings").to_string(), FontId::proportional(12.5), INK)
                .size()
                .x;
            let tw_back = ui
                .painter()
                .layout_no_wrap(tr(lang_now, "back_btn").to_string(), FontId::proportional(13.0), INK)
                .size()
                .x;
            let sb_w = (tw_set.max(tw_back) + 46.0).round().max(96.0);
            let sb_h = 26.0f32;
            let avail = ui.available_rect_before_wrap();
            let sb_x = (avail.right() - sb_w - 8.0).round();
            let sb_y = (avail.center().y - sb_h * 0.5).round();
            let sb_rect = Rect::from_min_size(pos2(sb_x, sb_y), Vec2::new(sb_w, sb_h));

            let left_max = pos2((sb_x - 22.0).max(avail.left() + 100.0), avail.bottom());
            let left_rect = Rect::from_min_max(avail.min, left_max);
            ui.allocate_rect(left_rect, Sense::hover());
            ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if ui
                        .add_enabled(!self.picking, egui::Button::new(tr(lang, "open_btn")))
                        .sl_tip(tr(lang, "open_tip"))
                        .clicked()
                    {
                        self.start_open(false);
                    }
                    if ui
                        .add_enabled(!self.picking, egui::Button::new(tr(lang, "add_b_btn")))
                        .sl_tip(tr(lang, "add_b_tip"))
                        .clicked()
                    {
                        self.start_open(true);
                    }
                    if ui
                        .add_enabled(
                            !self.export_busy && self.shot_a.is_some(),
                            egui::Button::new(tr(lang, "export_btn")),
                        )
                        .sl_tip(tr(lang, "export_tip"))
                        .clicked()
                    {
                        self.start_export();
                    }
                    if ui
                        .add_enabled(!self.tiff_busy, egui::Button::new(tr(lang, "tiff_btn")))
                        .sl_tip(tr(lang, "tiff_tip"))
                        .clicked()
                    {
                        self.start_tiff_convert();
                    }

                    if self.shot_b.is_some() {
                        ui.separator();
                        ui.checkbox(&mut self.compare_mode, tr(lang, "compare"));
                        if self.compare_mode {
                            let labels = [
                                tr(lang, "view_side"),
                                tr(lang, "view_wipe"),
                                tr(lang, "view_diff"),
                            ];
                            let tips = [
                                tr(lang, "view_side_tip"),
                                tr(lang, "view_wipe_tip"),
                                tr(lang, "view_diff_tip"),
                            ];
                            let selected = match self.compare_view {
                                CompareView::SideBySide => 0,
                                CompareView::Wipe => 1,
                                CompareView::Difference => 2,
                            };
                            if let Some(idx) = seg::show_seg_selector(
                                ui,
                                egui::Id::unique("compare_view_selector"),
                                labels,
                                tips,
                                selected,
                                &mut self.compare_seg,
                                &self.settings.glass,
                            ) {
                                self.compare_view = match idx {
                                    0 => CompareView::SideBySide,
                                    1 => CompareView::Wipe,
                                    _ => CompareView::Difference,
                                };
                            }
                        }
                        if ui
                            .button("<-> A/B (F)")
                            .sl_tip(tr(lang, "swap_tip"))
                            .clicked()
                        {
                            self.swap_slots();
                        }
                        if ui
                            .button("×")
                            .sl_tip(tr(lang, "close_b_tip"))
                            .clicked()
                        {
                            self.clear_b();
                        }
                        if self.compare_mode && self.compare_view == CompareView::SideBySide {
                            if ui
                                .checkbox(&mut self.settings.sync_zoom, tr(lang, "sync_zoom"))
                                .sl_tip(tr(lang, "sync_zoom_tip"))
                                .changed()
                            {
                                self.save_settings();
                            }
                        }
                    }

                    ui.separator();
                    if self.loading > 0 || self.export_busy || self.tiff_busy {
                        ui.spinner();
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(self.status.text(lang)).size(11.5).color(MUTED),
                        )
                        .truncate(),
                    );
                });
            });
            ui.allocate_rect(sb_rect, Sense::hover());
            self.settings_dd.btn_rect = Some(sb_rect);
        });

        let mut right_expanded = !self.right_panel_collapsed;
        let right_collapsed_panel = egui::Panel::right("right_panel_collapsed")
            .resizable(false)
            .exact_size(32.0);
        let right_expanded_panel = egui::Panel::right("right_panel_expanded")
            .resizable(true)
            .default_size(330.0);

        egui::Panel::show_switched(
            root_ui,
            &mut right_expanded,
            right_collapsed_panel,
            right_expanded_panel,
            |ui, show_cards| {
                if !show_cards {
                    let inner = ui.available_rect_before_wrap();
                    if inner.width() <= 34.0 {
                        let dock_rect = Rect::from_center_size(
                            pos2(inner.center().x.round(), inner.top() + 62.0 + 50.0),
                            Vec2::new(24.0, 100.0),
                        );
                        self.review_tab_dock_rect = Some(dock_rect);
                    }
                    return;
                }

                let inner = ui.available_rect_before_wrap();
                let tab_label = tr(lang, "panel_title");
                let tab_w = painter_tab_width(ui, tab_label);
                let tab_rect = Rect::from_center_size(
                    pos2(inner.center().x, inner.top() + 12.0),
                    Vec2::new(tab_w, 20.0),
                );
                if !self.right_panel_collapsed {
                    self.review_tab_home_rect = Some(tab_rect);
                }

                let content_top = (tab_rect.bottom() + 8.0).round();
                let content_rect = Rect::from_min_max(
                    pos2(inner.left(), content_top),
                    pos2(inner.right(), inner.bottom()),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {

                ui.heading(tr(lang, "panel_title"));
                ui.separator();
                ui.label(
                    egui::RichText::new(tr(lang, "clip_section"))
                        .size(11.5)
                        .color(MUTED),
                );
                ios_widgets::ios_toggle_row(
                    ui,
                    egui::Id::unique("right_toggle_hi"),
                    tr(lang, "m_highlights"),
                    tr(lang, "clip_hi_tip"),
                    &mut self.clip_hi_overlay,
                );
                ios_widgets::ios_toggle_row(
                    ui,
                    egui::Id::unique("right_toggle_sh"),
                    tr(lang, "m_shadows"),
                    tr(lang, "clip_sh_tip"),
                    &mut self.clip_sh_overlay,
                );
                ui.label(
                    egui::RichText::new(tr(lang, "clip_hold_hint"))
                        .size(10.5)
                        .color(MUTED),
                );
                if ios_widgets::ios_toggle_row(
                    ui,
                    egui::Id::unique("right_toggle_probe"),
                    tr(lang, "probe_cb"),
                    tr(lang, "probe_tip"),
                    &mut self.settings.color_probe,
                ) {
                    self.save_settings();
                }
                if ios_widgets::ios_toggle_row(
                    ui,
                    egui::Id::unique("right_toggle_pixel_zoom"),
                    tr(lang, "pixel_zoom_cb"),
                    tr(lang, "pixel_zoom_tip"),
                    &mut self.settings.pixel_zoom,
                ) {
                    self.save_settings();
                }
                if ios_widgets::ios_toggle_row(
                    ui,
                    egui::Id::unique("right_toggle_edit_pair"),
                    tr(lang, "edit_pair_cb"),
                    tr(lang, "edit_pair_tip"),
                    &mut self.settings.preview_as_pair,
                ) {
                    self.save_settings();
                    self.sync_preview_pair(ui.ctx());
                }
                ui.separator();

                if self.shot_a.is_some() {
                    let cur = self.preview_vals;
                    let ranges = [
                        adjust_range(AdjustKind::Ev),
                        adjust_range(AdjustKind::Wb),
                        adjust_range(AdjustKind::Vibrance),
                        adjust_range(AdjustKind::Sat),
                        adjust_range(AdjustKind::Contrast),
                    ];
                    let apply_pair = if self.apply_target.is_none() {
                        self.adjust_target_shot().map(|t| {
                            let tv = suggest::target_vals(&t.feedback, cur, ranges);
                            (suggest::meaningful(&tv, &cur), tv)
                        }).unwrap_or((false, cur))
                    } else { (false, cur) };
                    if apply_pair.0 {
                        let tip = format!("{} — {}", tr(lang, "apply_suggestions_tip"), suggest::summary(lang, &apply_pair.1, &cur));
                        let ac = accent();
                        let btn = egui::Button::new(egui::RichText::new(tr(lang, "apply_suggestions")).color(accent_ink_for(ac))).fill(ac);
                        if ui.add_sized(vec2(ui.available_width().max(40.0), 28.0), btn).sl_tip(tip).clicked() {
                            self.apply_target = Some(apply_pair.1);
                            self.apply_vel = [0.0; 5];
                            self.preview_pair_opt_out = false;
                        }
                        ui.add_space(4.0);
                    }
                    if !self.preview_pair {
                        let st = self.adjust_target_shot().map(|t| (t.horizon_tilt, t.straighten_deg)).unwrap_or((None, 0.0));
                        let can_level = st.0.map(|t| t.abs() >= 0.4).unwrap_or(false);
                        if can_level || st.1.abs() > 0.05 {
                            let label = if st.1.abs() > 0.05 {
                                tr(lang, "level_reset").to_string()
                            } else {
                                format!("{} ({:+.1}°)", tr(lang, "level_btn"), st.0.unwrap_or(0.0))
                            };
                            if ui.add_sized(vec2(ui.available_width().max(40.0), 26.0), egui::Button::new(label)).sl_tip(tr(lang, "level_tip")).clicked() {
                                let nd = if st.1.abs() > 0.05 { 0.0 } else { st.0.unwrap_or(0.0) };
                                self.request_straighten(nd);
                            }
                            ui.add_space(4.0);
                        }
                    }
                    if ui.add_sized(vec2(ui.available_width().max(40.0), 26.0), egui::Button::new(tr(lang, "copy_frame_btn"))).sl_tip(tr(lang, "copy_frame_tip")).clicked() {
                        self.copy_current_frame_to_clipboard();
                    }
                    ui.add_space(4.0);
                }
                let compare_both = self.compare_mode && self.shot_a.is_some() && self.shot_b.is_some();
                if compare_both {
                    let a = self.shot_a.as_ref().unwrap();
                    let b = self.shot_b.as_ref().unwrap();
                    ui.label(
                        egui::RichText::new(tr(lang, "compare_panel_hint"))
                            .size(11.5)
                            .color(MUTED),
                    );
                    ui.add_space(6.0);

                    let fa = self.effective_feedback(a);
                    let fb = self.effective_feedback(b);
                    egui::Grid::new("compare_metrics_grid")
                        .num_columns(4)
                        .spacing(Vec2::new(10.0, 5.0))
                        .striped(true)
                        .show(ui, |ui| {
                            for header in [tr(lang, "grid_metric"), "A", "B", "B−A"] {
                                ui.label(
                                    egui::RichText::new(header).size(11.5).color(accent()).strong(),
                                );
                            }
                            ui.end_row();

                            let rows: [(String, String, String, String); 6] = [
                                (
                                    tr(lang, "m_exposure_ev").to_string(),
                                    format!("{:+.2}", fa.ev_offset()),
                                    format!("{:+.2}", fb.ev_offset()),
                                    format!("{:+.2}", fb.ev_offset() - fa.ev_offset()),
                                ),
                                (
                                    tr(lang, "m_wb").to_string(),
                                    format!("{:.2}", fa.warmth),
                                    format!("{:.2}", fb.warmth),
                                    format!("{:+.2}", fb.warmth - fa.warmth),
                                ),
                                (
                                    tr(lang, "m_contrast").to_string(),
                                    format!("{:.3}", fa.contrast_std),
                                    format!("{:.3}", fb.contrast_std),
                                    format!(
                                        "{:+.3}",
                                        fb.contrast_std - fa.contrast_std
                                    ),
                                ),
                                (
                                    tr(lang, "m_sat").to_string(),
                                    format!("{:.0}%", fa.saturation_mean * 100.0),
                                    format!("{:.0}%", fb.saturation_mean * 100.0),
                                    format!(
                                        "{:+.0}%",
                                        (fb.saturation_mean - fa.saturation_mean)
                                            * 100.0
                                    ),
                                ),
                                (
                                    tr(lang, "m_shadows").to_string(),
                                    format!("{:.2}%", fa.crushed_shadows * 100.0),
                                    format!("{:.2}%", fb.crushed_shadows * 100.0),
                                    format!(
                                        "{:+.2}%",
                                        (fb.crushed_shadows - fa.crushed_shadows)
                                            * 100.0
                                    ),
                                ),
                                (
                                    tr(lang, "m_highlights").to_string(),
                                    format!("{:.2}%", fa.clipped_highlights * 100.0),
                                    format!("{:.2}%", fb.clipped_highlights * 100.0),
                                    format!(
                                        "{:+.2}%",
                                        (fb.clipped_highlights - fa.clipped_highlights)
                                            * 100.0
                                    ),
                                ),
                            ];
                            for (label, va, vb, delta) in rows {
                                ui.label(egui::RichText::new(label).size(11.5).color(MUTED));
                                ui.label(egui::RichText::new(va).size(11.5).color(INK));
                                ui.label(egui::RichText::new(vb).size(11.5).color(INK));
                                ui.label(egui::RichText::new(delta).size(11.5).color(INK));
                                ui.end_row();
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(tr(lang, "grid_note"))
                                .size(10.5)
                                .color(MUTED),
                        );

                    if self.compare_view == CompareView::Difference {
                        ui.separator();
                        ui.label(
                            egui::RichText::new(tr(lang, "diff_how_title"))
                                .size(12.5)
                                .color(accent())
                                .strong(),
                        );
                        ui.label(
                            egui::RichText::new(tr(lang, "diff_how_body"))
                                .size(11.0)
                                .color(INK.gamma_multiply(0.9)),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(tr(lang, "diff_gain_label"))
                                .size(12.0)
                                .color(INK),
                        );
                        ui.horizontal(|ui| {
                            for g in [1.0f32, 2.0, 4.0, 8.0, 16.0] {
                                ui.selectable_value(
                                    &mut self.diff_gain,
                                    g,
                                    format!("{}×", g as u32),
                                )
                                .sl_tip(tr(lang, "diff_gain_tip"));
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(tr(lang, "diff_note"))
                                .size(11.0)
                                .color(MUTED),
                        );
                    }

                    ui.separator();
                    for line in tr(lang, "help_compare").lines() {
                        ui.small(line);
                    }
                } else if let Some(a_ref) = &self.shot_a {
                    let a = if space_held {
                        self.shot_b.as_ref().unwrap_or(a_ref)
                    } else {
                        a_ref
                    };
                    let (hrect, _) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 115.0), Sense::hover());
                    let fb_eff = self.effective_feedback(a);
                    paint_histogram(ui.painter(), hrect, &fb_eff, 1.0);
                    ui.label(
                        egui::RichText::new(tr(lang, "hist_caption"))
                            .size(10.5)
                            .color(MUTED),
                    );
                    ui.add_space(8.0);
                    for line in fb_eff.full_advice(lang) {
                        ui.label(egui::RichText::new(line).size(12.5).color(INK));
                        ui.add_space(6.0);
                    }
                    ui.separator();
                    ui.label(trf(
                        lang,
                        "stat_median_line",
                        &[
                            ("med", &format!("{:.2}", fb_eff.luma_median)),
                            ("mean", &format!("{:.3}", fb_eff.luma_mean_linear)),
                        ],
                    ));
                    ui.label(trf(
                        lang,
                        "stat_contrast_line",
                        &[
                            ("contrast", &format!("{:.3}", fb_eff.contrast_std)),
                            ("sat", &format!("{:.0}", fb_eff.saturation_mean * 100.0)),
                        ],
                    ));
                    if self.shot_b.is_some() {
                        ui.separator();
                        ui.label(
                            egui::RichText::new(tr(lang, "space_hint"))
                                .size(12.0)
                                .color(accent()),
                        );
                        ui.small(tr(lang, "space_note"));
                    }
                } else {
                    ui.label(tr(lang, "empty_right"));
                }
                });
                });
            },
        );
        self.right_panel_collapsed = !right_expanded;

        if self.compare_mode {
            if let (Some(a), Some(b)) = (&self.shot_a, &self.shot_b) {
                'bottom: {
                    let fa = self.effective_feedback(a);
                    let fb = self.effective_feedback(b);
                if self.preview_pair && !self.bottom_panel_collapsed {
                    let open_h = 264.0 * smoothstep(self.edit_split_t.clamp(0.0, 1.0));
                    egui::Panel::bottom("compare_bottom_edit_pair")
                        .resizable(false)
                        .exact_size(open_h)
                        .show(root_ui, |ui| {
                            let inner = ui.available_rect_before_wrap();
                            let tab_text = tr(lang, "bottom_tab");
                            let tab_w = painter_tab_width(ui, tab_text);
                            self.bottom_tab_home_rect = Some(Rect::from_center_size(
                                pos2(inner.center().x, inner.top() + 16.0),
                                Vec2::new(tab_w, 24.0),
                            ));
                            if open_h > 0.5 {
                                let full_inner = Rect::from_min_max(
                                    pos2(inner.left(), inner.bottom() - 264.0),
                                    pos2(inner.right(), inner.bottom()),
                                );
                                let gap = 8.0;
                                let mid_w = (inner.width() * 0.25).clamp(270.0, 330.0);
                                let card_w = ((inner.width() - mid_w - gap * 2.0) / 2.0).max(140.0);
                                let card_top = full_inner.top() + 32.0;
                                let card_bottom = full_inner.bottom() - 3.0;

                                let rect_a = Rect::from_min_max(
                                    pos2(inner.left(), card_top),
                                    pos2(inner.left() + card_w, card_bottom),
                                );
                                let rect_mid = Rect::from_min_max(
                                    pos2(rect_a.right() + gap, card_top),
                                    pos2(rect_a.right() + gap + mid_w, card_bottom),
                                );
                                let rect_b = Rect::from_min_max(
                                    pos2(rect_mid.right() + gap, card_top),
                                    pos2(inner.right(), card_bottom),
                                );

                                ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                                    ui.set_clip_rect(inner);
                                    draw_analysis_card(
                                        ui,
                                        rect_a,
                                        "A",
                                        SLOT_A_COLOR,
                                        &a.name,
                                        a.original_size,
                                        &fa,
                                        lang,
                                        self.prev_center_scene.as_ref(),
                                    );
                                    draw_delta_panel(ui, rect_mid, &fa, &fb, lang, self.prev_center_scene.as_ref());
                                    draw_analysis_card(
                                        ui,
                                        rect_b,
                                        "B",
                                        SLOT_B_COLOR,
                                        &b.name,
                                        b.original_size,
                                        &fb,
                                        lang,
                                        self.prev_center_scene.as_ref(),
                                    );
                                });
                            }
                        });
                    self.bottom_panel_collapsed = false;
                    break 'bottom;
                }
                let mut is_expanded = !self.bottom_panel_collapsed;
                let collapsed_panel = egui::Panel::bottom("compare_bottom_collapsed")
                    .resizable(false)
                    .exact_size(0.0);
                let expanded_panel = egui::Panel::bottom("compare_bottom_expanded")
                    .resizable(false)
                    .exact_size(264.0);

                egui::Panel::show_switched(
                    root_ui,
                    &mut is_expanded,
                    collapsed_panel,
                    expanded_panel,
                    |ui, show_cards| {
                        let inner = ui.available_rect_before_wrap();
                        if show_cards {
                            let tab_text = tr(lang, "bottom_tab");
                            let tab_w = painter_tab_width(ui, tab_text);
                            self.bottom_tab_home_rect = Some(Rect::from_center_size(
                                pos2(inner.center().x, inner.top() + 16.0),
                                Vec2::new(tab_w, 24.0),
                            ));

                            let gap = 8.0;
                            let mid_w = (inner.width() * 0.25).clamp(270.0, 330.0);
                            let card_w = ((inner.width() - mid_w - gap * 2.0) / 2.0).max(140.0);
                            let card_top = inner.top() + 32.0;
                            let card_bottom = inner.bottom() - 3.0;

                            let rect_a = Rect::from_min_max(
                                pos2(inner.left(), card_top),
                                pos2(inner.left() + card_w, card_bottom),
                            );
                            let rect_mid = Rect::from_min_max(
                                pos2(rect_a.right() + gap, card_top),
                                pos2(rect_a.right() + gap + mid_w, card_bottom),
                            );
                            let rect_b = Rect::from_min_max(
                                pos2(rect_mid.right() + gap, card_top),
                                pos2(inner.right(), card_bottom),
                            );

                            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                                draw_analysis_card(
                                    ui,
                                    rect_a,
                                    "A",
                                    SLOT_A_COLOR,
                                    &a.name,
                                    a.original_size,
                                    &fa,
                                    lang,
                                    self.prev_center_scene.as_ref(),
                                );
                                draw_delta_panel(ui, rect_mid, &fa, &fb, lang, self.prev_center_scene.as_ref());
                                draw_analysis_card(
                                    ui,
                                    rect_b,
                                    "B",
                                    SLOT_B_COLOR,
                                    &b.name,
                                    b.original_size,
                                    &fb,
                                    lang,
                                    self.prev_center_scene.as_ref(),
                                );
                            });
                        }
                    },
                );
                self.bottom_panel_collapsed = !is_expanded;
                }
            }
        }

        let mut center_scene: Option<glass::GlassScene> = None;
        let mut mini_rect: Option<Rect> = None;
        egui::CentralPanel::default().show(root_ui, |ui| {
            let panel_bg = ui.visuals().panel_fill;
            let mut view_a = self.view_a;
            let mut view_b = self.view_b;
            let mut view_diff = self.view_diff;
            let clip_hi_on = self.clip_hi_overlay ^ hold_hi;
            let clip_sh_on = self.clip_sh_overlay ^ hold_sh;
            let pointer_pos = if input_blocked_central || self.settings_open { None } else {
                let hp = ctx.input(|i| i.pointer.hover_pos());
                if hp.map(|p| self.minimap_rect.map(|r| r.contains(p)).unwrap_or(false)).unwrap_or(false) { None } else { hp }
            };
            let mut hovered_hex: Option<String> = None;
            self.center_pane_rect = Some(ui.available_rect_before_wrap());
            self.loupe_frames.clear();
            let split_target = if self.preview_pair && !self.preview_pair_closing { 1.0 } else { 0.0 };
            if glass::perf_mode() {
                self.edit_split_t = split_target;
                self.edit_split_vel = 0.0;
            } else {
                step_dd_spring(&mut self.edit_split_t, &mut self.edit_split_vel, split_target, 260.0, 25.0, dt);
            }
            if (self.edit_split_t - split_target).abs() < 0.0005 && self.edit_split_vel.abs() < 0.01 {
                self.edit_split_t = split_target;
                self.edit_split_vel = 0.0;
            } else {
                ctx.request_repaint();
            }
            let sel_a = self.shot_a.as_ref().map(|s| self.select_display_tex(s));
            let sel_b = self.shot_b.as_ref().map(|s| self.select_display_tex(s));
            let pane_sense = if input_blocked_central { Sense::hover() } else { Sense::click_and_drag() };

            match (&self.shot_a, &self.shot_b, self.compare_mode) {
                (Some(a), Some(b), true) => match self.compare_view {
                    CompareView::SideBySide => {
                        let full = ui.available_rect_before_wrap();
                        ui.allocate_rect(full, Sense::hover());
                        let gap = 8.0;
                        let half_w = ((full.width() - gap) / 2.0).max(60.0);
                        let anim_t = if self.preview_pair { self.edit_split_t.clamp(0.0, 1.0) } else { 1.0 };
                        let (r_a, r_b) = if self.preview_pair && anim_t < 0.999 {
                            let e = smoothstep(anim_t);
                            let left_w = (full.width() * (1.0 - e) + half_w * e).min(full.width()).max(40.0);
                            let ra = Rect::from_min_max(
                                full.min,
                                pos2((full.left() + left_w).min(full.right()), full.bottom()),
                            );
                            let rx0 = (ra.right() + gap * e).min(full.right());
                            let rb = Rect::from_min_max(pos2(rx0, full.top()), full.max);
                            (ra, rb)
                        } else {
                            let ra = Rect::from_min_size(full.min, Vec2::new(half_w, full.height()));
                            let rb = Rect::from_min_size(
                                pos2(ra.right() + gap, full.top()),
                                Vec2::new((full.right() - ra.right() - gap).max(60.0), full.height()),
                            );
                            (ra, rb)
                        };

                        let sa = sel_a.as_ref().unwrap();
                        let sb = sel_b.as_ref().unwrap();
                        let (_, base_a) = fit_rect(r_a, Vec2::new(sa.w, sa.h), 1.0);
                        let (_, base_b) = fit_rect(r_b, Vec2::new(sb.w, sb.h), 1.0);
                        let resp_a =
                            ui.interact(r_a, ui.scope_id().with("compare_pane_a"), pane_sense);
                        let resp_b =
                            ui.interact(r_b, ui.scope_id().with("compare_pane_b"), pane_sense);

                        if self.settings.sync_zoom {
                            let mut shared = view_a;
                            shared.handle_input(ui, &resp_a, r_a, base_a, input_blocked_central);
                            shared.handle_input(ui, &resp_b, r_b, base_b, input_blocked_central);
                            view_a = shared;
                            view_b = shared;
                        } else {
                            view_a.handle_input(ui, &resp_a, r_a, base_a, input_blocked_central);
                            view_b.handle_input(ui, &resp_b, r_b, base_b, input_blocked_central);
                        }

                        let draw_a = view_draw_rect(r_a, base_a, &view_a);
                        let draw_b = view_draw_rect(r_b, base_b, &view_b);
                        paint_shot(ui, a, draw_a, full_uv(), r_a, loading_amount, clip_hi_on, clip_sh_on, self.settings.pixel_zoom && view_a.zoom > 1.02, sa, self.preview_clips_for(a));
                        paint_shot(ui, b, draw_b, full_uv(), r_b, loading_amount, clip_hi_on, clip_sh_on, self.settings.pixel_zoom && view_b.zoom > 1.02, sb, self.preview_clips_for(b));
                        self.loupe_frames.push(LoupeFrame {
                            tex: sa.linear,
                            tex_near: sa.nearest,
                            draw_rect: draw_a,
                            uv: full_uv(),
                            pane_rect: r_a,
                            slot: 0,
                        });
                        self.loupe_frames.push(LoupeFrame {
                            tex: sb.linear,
                            tex_near: sb.nearest,
                            draw_rect: draw_b,
                            uv: full_uv(),
                            pane_rect: r_b,
                            slot: 1,
                        });

                        let scene = glass::GlassScene {
                            base_bg: panel_bg,
                            layer0: a.glass_blur.clone().map(|tex| glass::GlassLayer {
                                tex,
                                draw_rect: draw_a,
                                uv: full_uv(),
                                visible: draw_a.intersect(r_a),
                            }),
                            layer1: b.glass_blur.clone().map(|tex| glass::GlassLayer {
                                tex,
                                draw_rect: draw_b,
                                uv: full_uv(),
                                visible: draw_b.intersect(r_b),
                            }),
                            chips: [None, None],
                        };
                        let scene_opt = if scene.layer0.is_some() || scene.layer1.is_some() {
                            Some(&scene)
                        } else {
                            None
                        };

                        paint_chip_at(
                            ui.painter(),
                            r_a.min + Vec2::new(10.0, 10.0),
                            &format!("A · {}", a.name),
                            Some(SLOT_A_COLOR),
                            1.0,
                            scene_opt,
                            "chip_a_side",
                        );
                        if !self.preview_pair || anim_t > 0.02 {
                            let b_chip_label = if self.preview_pair {
                                tr(lang, "chip_edit_preview").to_string()
                            } else {
                                format!("B · {}", b.name)
                            };
                            paint_chip_at(
                                ui.painter(),
                                r_b.min + Vec2::new(10.0, 10.0),
                                &b_chip_label,
                                Some(accent()),
                                anim_t,
                                scene_opt,
                                "chip_b_side",
                            );
                        }
                        if !self.preview_pair || (anim_t > 0.5 && r_b.width() > 200.0) {
                            if let Some(pb) = self.preview_badge_text() {
                                paint_chip_right(
                                    ui.painter(),
                                    pos2(r_b.right() - 10.0, r_b.bottom() - 32.0),
                                    &pb,
                                    Some(accent()),
                                    scene_opt,
                                    "chip_ev_side",
                                );
                            }
                        }
                        if view_a.zoom > 1.02 {
                            paint_chip_at(
                                ui.painter(),
                                pos2(r_a.left() + 10.0, r_a.bottom() - 32.0),
                                &format!("{:.0}%", view_a.zoom * 100.0),
                                None,
                                1.0,
                                scene_opt,
                                "chip_zoom_a",
                            );
                        }
                        if self.settings.color_probe && !self.loupe_on && loading_amount < 0.01 && !(cfg!(feature = "pro") && self.settings_open) {
                            let p = paint_color_probe(ui, r_a, draw_a, full_uv(), pointer_pos, a, "A", Some((b, "B")), scene_opt, sa.hi.as_deref(), sb.hi.as_deref(), self.edit_preview_rgba_for(a), self.edit_preview_rgba_for(b));
                            let q = paint_color_probe(ui, r_b, draw_b, full_uv(), pointer_pos, b, "B", Some((a, "A")), scene_opt, sb.hi.as_deref(), sa.hi.as_deref(), self.edit_preview_rgba_for(b), self.edit_preview_rgba_for(a));
                            hovered_hex = p.or(q);
                        }
                        if loading_amount < 0.01 {
                            let bot_inset = if self.bottom_panel_collapsed { 30.0 } else { 0.0 };
                            paint_chip_bottom(
                                ui.painter(),
                                full.center().x,
                                full.bottom() - 4.0 - bot_inset,
                                tr(lang, "chip_side_hint"),
                                1.0,
                                scene_opt,
                                "chip_hint_side",
                            );
                        }
                        center_scene = Some(scene);
                    }
                    CompareView::Wipe => {
                        let full = ui.available_rect_before_wrap();
                        ui.allocate_rect(full, Sense::hover());
                        let pane = full.shrink(6.0);

                        let sa = sel_a.as_ref().unwrap();
                        let sb = sel_b.as_ref().unwrap();
                        let (_, base_a) = fit_rect(pane, Vec2::new(sa.w, sa.h), 1.0);
                        let (_, base_b) = fit_rect(pane, Vec2::new(sb.w, sb.h), 1.0);

                        let mut split_x = pane.left() + pane.width() * self.wipe_pos;
                        let div_rect = Rect::from_center_size(
                            pos2(split_x, pane.center().y),
                            Vec2::new(34.0, pane.height()),
                        );
                        let div_sense = if input_blocked_central { Sense::hover() } else { Sense::drag() };
                        let div_resp =
                            ui.interact(div_rect, ui.scope_id().with("wipe_divider"), div_sense);
                        let pane_resp =
                            ui.interact(pane, ui.scope_id().with("wipe_pane"), pane_sense);

                        if div_resp.dragged() || div_resp.hovered() {
                            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
                        }
                        if div_resp.dragged() {
                                            if let Some(ptr) = ctx.input(|i| i.pointer.interact_pos()) {
                                self.wipe_pos =
                                    ((ptr.x - pane.left()) / pane.width()).clamp(0.03, 0.97);
                                split_x = pane.left() + pane.width() * self.wipe_pos;
                            }
                        } else if pane_resp.dragged() {
                                            if let Some(ptr) = ctx.input(|i| i.pointer.interact_pos()) {
                                self.wipe_pos =
                                    ((ptr.x - pane.left()) / pane.width()).clamp(0.03, 0.97);
                                split_x = pane.left() + pane.width() * self.wipe_pos;
                            }
                        }

                        let fit_view = ViewTransform::default();
                        let draw_full_b = view_draw_rect(pane, base_b, &fit_view);
                        let draw_full_a = view_draw_rect(pane, base_a, &fit_view);
                        paint_shot(ui, b, draw_full_b, full_uv(), pane, loading_amount, clip_hi_on, clip_sh_on, false, sb, self.preview_clips_for(b));

                        let u_max =
                            ((split_x - draw_full_a.left()) / draw_full_a.width()).clamp(0.0, 1.0);
                        let mut layer_a: Option<glass::GlassLayer> = None;
                        if u_max > 0.0005 {
                            let right_x = draw_full_a.left() + u_max * draw_full_a.width();
                            let rect_a_vis = Rect::from_min_max(
                                draw_full_a.min,
                                pos2(right_x, draw_full_a.bottom()),
                            );
                            let uv_a = Rect::from_min_max(pos2(0.0, 0.0), pos2(u_max, 1.0));
                            paint_shot(ui, a, rect_a_vis, uv_a, pane, loading_amount, clip_hi_on, clip_sh_on, false, sa, self.preview_clips_for(a));
                            layer_a = a.glass_blur.clone().map(|tex| glass::GlassLayer {
                                tex,
                                draw_rect: rect_a_vis,
                                uv: uv_a,
                                visible: rect_a_vis.intersect(pane),
                            });
                        }

                        let scene = glass::GlassScene {
                            base_bg: panel_bg,
                            layer0: b.glass_blur.clone().map(|tex| glass::GlassLayer {
                                tex,
                                draw_rect: draw_full_b,
                                uv: full_uv(),
                                visible: draw_full_b.intersect(pane),
                            }),
                            layer1: layer_a,
                            chips: [None, None],
                        };
                        let scene_opt = if scene.layer0.is_some() || scene.layer1.is_some() {
                            Some(&scene)
                        } else {
                            None
                        };

                        ui.painter().line_segment(
                            [pos2(split_x, pane.top()), pos2(split_x, pane.bottom())],
                            Stroke::new(3.0, Color32::from_rgba_unmultiplied(0, 0, 0, 120)),
                        );
                        ui.painter().line_segment(
                            [pos2(split_x, pane.top()), pos2(split_x, pane.bottom())],
                            Stroke::new(1.4, Color32::WHITE),
                        );

                        let handle_center = pos2(split_x, pane.center().y);
                        let handle_rect = Rect::from_center_size(handle_center, Vec2::splat(34.0));
                        if glass::is_enabled() {
                            glass::paint(
                                ui.painter(),
                                handle_rect,
                                scene_opt,
                                egui::Id::unique("wipe_glass_lens"),
                                1.0,
                            );
                        } else {
                            ui.painter().rect_filled(
                                handle_rect,
                                17.0,
                                Color32::from_rgba_unmultiplied(20, 21, 24, settings::ui_bg_alpha(235)),
                            );
                            ui.painter().rect_stroke(
                                handle_rect,
                                17.0,
                                Stroke::new(1.5, accent()),
                                egui::StrokeKind::Middle,
                            );
                        }
                        ui.painter().text(
                            handle_center,
                            egui::Align2::CENTER_CENTER,
                            "<->",
                            FontId::proportional(12.0),
                            INK,
                        );

                        paint_chip_at(
                            ui.painter(),
                            pane.min + Vec2::new(8.0, 8.0),
                            &format!("A · {}", a.name),
                            Some(SLOT_A_COLOR),
                            1.0,
                            scene_opt,
                            "chip_a_wipe",
                        );
                        paint_chip_right(
                            ui.painter(),
                            pos2(pane.right() - 8.0, pane.top() + 8.0),
                            &format!("B · {}", b.name),
                            Some(SLOT_B_COLOR),
                            scene_opt,
                            "chip_b_wipe",
                        );
                        if let Some(pb) = self.preview_badge_text() {
                            paint_chip_right(
                                ui.painter(),
                                pos2(pane.right() - 10.0, pane.bottom() - 32.0),
                                &pb,
                                Some(accent()),
                                scene_opt,
                                "chip_ev_wipe",
                            );
                        }
                        if self.settings.color_probe && !self.loupe_on && loading_amount < 0.01 && !(cfg!(feature = "pro") && self.settings_open) {
                            let over_a = pointer_pos.map(|p| p.x < split_x).unwrap_or(true);
                            let (ms, ml, os, ol, dr) = if over_a {
                                (a, "A", b, "B", draw_full_a)
                            } else {
                                (b, "B", a, "A", draw_full_b)
                            };
                            let (mhi, ohi) = if over_a {
                                (sa.hi.as_deref(), sb.hi.as_deref())
                            } else {
                                (sb.hi.as_deref(), sa.hi.as_deref())
                            };
                            hovered_hex = paint_color_probe(ui, pane, dr, full_uv(), pointer_pos, ms, ml, Some((os, ol)), scene_opt, mhi, ohi, self.edit_preview_rgba_for(ms), self.edit_preview_rgba_for(os));
                        }
                        if loading_amount < 0.01 {
                            let bot_inset = if self.bottom_panel_collapsed { 30.0 } else { 0.0 };
                            paint_chip_bottom(
                                ui.painter(),
                                pane.center().x,
                                pane.bottom() - 2.0 - bot_inset,
                                tr(lang, "chip_wipe_hint"),
                                1.0,
                                scene_opt,
                                "chip_hint_wipe",
                            );
                        }
                        if u_max > 0.0005 {
                            let split_px = draw_full_a.left() + u_max * draw_full_a.width();
                            let pane_a_vis = Rect::from_min_max(pane.min, pos2(split_px.min(pane.right()), pane.bottom()));
                            self.loupe_frames.push(LoupeFrame {
                                tex: sa.linear,
                                tex_near: sa.nearest,
                                draw_rect: draw_full_a,
                                uv: full_uv(),
                                pane_rect: pane_a_vis,
                                slot: 0,
                            });
                            let pane_b_vis = Rect::from_min_max(pos2(split_px.min(pane.right()), pane.top()), pane.max);
                            self.loupe_frames.push(LoupeFrame {
                                tex: sb.linear,
                                tex_near: sb.nearest,
                                draw_rect: draw_full_b,
                                uv: full_uv(),
                                pane_rect: pane_b_vis,
                                slot: 1,
                            });
                        } else {
                            self.loupe_frames.push(LoupeFrame {
                                tex: sb.linear,
                                tex_near: sb.nearest,
                                draw_rect: draw_full_b,
                                uv: full_uv(),
                                pane_rect: pane,
                                slot: 1,
                            });
                        }
                        center_scene = Some(scene);
                    }
                    CompareView::Difference => {
                        let full = ui.available_rect_before_wrap();
                        ui.allocate_rect(full, Sense::hover());
                        let native_diff = self.native_diff_for(a, b);
                        let gain_key = (self.diff_gain * 10.0).round() as u32;
                        if native_diff.is_none() {
                            let need_update = match &self.diff_cache {
                                Some((ta, tb, gk, _, _, _)) => {
                                    *ta != a.texture.id() || *tb != b.texture.id() || *gk != (gain_key, self.ev_gen)
                                }
                                None => true,
                            };
                            if need_update {
                                let ra_src = self.diff_input_rgba(a);
                                let rb_src = self.diff_input_rgba(b);
                                let (tex, tex_near, gtex) = compute_diff_texture(&ctx, ra_src, rb_src, self.diff_gain);
                                self.diff_cache =
                                    Some((a.texture.id(), b.texture.id(), (gain_key, self.ev_gen), tex, gtex, tex_near));
                            }
                        }
                        let (draw_tex_id, diff_size, dtex, dtn, diff_glass) = if let Some(ft) = &native_diff {
                            let tid = if self.settings.pixel_zoom && view_diff.zoom > 1.02 {
                                ft.nearest_id
                            } else {
                                ft.linear_id
                            };
                            (tid, Vec2::new(ft.w as f32, ft.h as f32), ft.linear_id, ft.nearest_id, None)
                        } else {
                            let cache = self.diff_cache.as_ref().unwrap();
                            let dt = if self.settings.pixel_zoom && view_diff.zoom > 1.02 {
                                cache.5.clone()
                            } else {
                                cache.3.clone()
                            };
                            (dt.id(), tex_size(&dt), cache.3.id(), cache.5.id(), cache.4.clone())
                        };
                        let (_, base) = fit_rect(full, diff_size, 1.0);
                        let resp =
                            ui.interact(full, ui.scope_id().with("diff_pane"), pane_sense);
                        view_diff.handle_input(ui, &resp, full, base, input_blocked_central);
                        let draw_rect = view_draw_rect(full, base, &view_diff);
                        ui.painter().with_clip_rect(full).image(
                            draw_tex_id,
                            draw_rect,
                            full_uv(),
                            Color32::WHITE,
                        );
                        self.loupe_frames.push(LoupeFrame {
                            tex: dtex,
                            tex_near: dtn,
                            draw_rect,
                            uv: full_uv(),
                            pane_rect: full,
                            slot: 2,
                        });
                        mini_rect = paint_minimap_widget(ui, full, base, &mut view_diff, draw_tex_id);
                        let scene = glass::GlassScene {
                            base_bg: panel_bg,
                            layer0: diff_glass.map(|tex| glass::GlassLayer {
                                tex,
                                draw_rect,
                                uv: full_uv(),
                                visible: draw_rect.intersect(full),
                            }),
                            layer1: None,
                            chips: [None, None],
                        };
                        let scene_opt = if scene.layer0.is_some() { Some(&scene) } else { None };
                        paint_chip_at(
                            ui.painter(),
                            full.min + Vec2::new(10.0, 10.0),
                            &trf(
                                lang,
                                "chip_diff_fmt",
                                &[("g", &format!("{}", self.diff_gain as u32))],
                            ),
                            Some(accent()),
                            1.0,
                            scene_opt,
                            "chip_diff_fmt",
                        );
                        if view_diff.zoom > 1.02 {
                            paint_chip_at(
                                ui.painter(),
                                pos2(full.left() + 10.0, full.bottom() - 34.0),
                                &format!("{:.0}%", view_diff.zoom * 100.0),
                                None,
                                1.0,
                                scene_opt,
                                "chip_zoom_diff",
                            );
                        }
                        let bot_inset = if self.bottom_panel_collapsed { 30.0 } else { 0.0 };
                        paint_chip_bottom(
                            ui.painter(),
                            full.center().x,
                            full.bottom() - 6.0 - bot_inset,
                            tr(lang, "chip_diff_bottom"),
                            1.0,
                            scene_opt,
                            "chip_hint_diff",
                        );
                        center_scene = Some(scene);
                    }
                },
                (Some(a), _, _) => {
                    let peek_b = space_held && self.shot_b.is_some();
                    let shown = if peek_b {
                        self.shot_b.as_ref().unwrap()
                    } else {
                        a
                    };
                    let full = ui.available_rect_before_wrap();
                    ui.allocate_rect(full, Sense::hover());
                    let ss = self.select_display_tex(shown);
                    let (_, base) = fit_rect(full, Vec2::new(ss.w, ss.h), 1.0);
                    let resp = ui.interact(full, ui.scope_id().with("single_pane"), pane_sense);
                    view_a.handle_input(ui, &resp, full, base, input_blocked_central);
                    let draw_rect = view_draw_rect(full, base, &view_a);
                    paint_shot(
                        ui,
                        shown,
                        draw_rect,
                        full_uv(),
                        full,
                        loading_amount,
                        clip_hi_on,
                        clip_sh_on,
                        self.settings.pixel_zoom && view_a.zoom > 1.02,
                        &ss,
                        self.preview_clips_for(shown),
                    );
                    if !peek_b {
                        mini_rect = paint_minimap_widget(ui, full, base, &mut view_a, ss.linear);
                    }
                    self.loupe_frames.push(LoupeFrame {
                        tex: ss.linear,
                        tex_near: ss.nearest,
                        draw_rect,
                        uv: full_uv(),
                        pane_rect: full,
                        slot: if peek_b { 1 } else { 0 },
                    });

                    let scene = glass::GlassScene {
                        base_bg: panel_bg,
                        layer0: shown.glass_blur.clone().map(|tex| glass::GlassLayer {
                            tex,
                            draw_rect,
                            uv: full_uv(),
                            visible: draw_rect.intersect(full),
                        }),
                        layer1: None,
                        chips: [None, None],
                    };
                    let scene_opt = if scene.layer0.is_some() { Some(&scene) } else { None };
                    let (badge_text, badge_color) = if peek_b {
                        (
                            trf(lang, "peek_b_fmt", &[("name", &shown.name)]),
                            SLOT_B_COLOR,
                        )
                    } else {
                        (format!("A · {}", shown.name), SLOT_A_COLOR)
                    };
                    paint_chip_at(
                        ui.painter(),
                        full.min + Vec2::new(10.0, 10.0),
                        &badge_text,
                        Some(badge_color),
                        1.0,
                        scene_opt,
                        "chip_single_badge",
                    );
                    if peek_b || !self.adjusts_shot_b() {
                        if let Some(pb) = self.preview_badge_text() {
                            paint_chip_right(
                                ui.painter(),
                                pos2(full.right() - 10.0, full.bottom() - 32.0),
                                &pb,
                                Some(accent()),
                                scene_opt,
                                "chip_ev_single",
                            );
                        }
                    }
                    if view_a.zoom > 1.02 {
                        paint_chip_at(
                            ui.painter(),
                            pos2(full.left() + 10.0, full.bottom() - 32.0),
                            &format!("{:.0}%", view_a.zoom * 100.0),
                            None,
                            1.0,
                            scene_opt,
                            "chip_zoom_single",
                        );
                    }
                    if self.settings.color_probe && !self.loupe_on && loading_amount < 0.01 && !(cfg!(feature = "pro") && self.settings_open) {
                        hovered_hex = paint_color_probe(
                            ui,
                            full,
                            draw_rect,
                            full_uv(),
                            pointer_pos,
                            shown,
                            if peek_b { "B" } else { "A" },
                            None,
                            scene_opt,
                            ss.hi.as_deref(),
                            None,
                            self.edit_preview_rgba_for(shown),
                            None,
                        );
                    }
                    center_scene = Some(scene);
                }
                _ => {
                    self.paint_empty_screen(ui);
                }
            }

            self.view_a = view_a;
            self.minimap_rect = mini_rect;
            self.view_b = view_b;
            self.view_diff = view_diff;
            if copy_requested {
                if let Some(hex) = hovered_hex {
                    ctx.copy_text(hex.clone());
                    self.status = AppStatus::ColorCopied(hex);
                }
            }
        });

        if hovered_files > 0 {
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::unique("secondlook_drop_overlay"))
                .fade_in(false)
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .interactable(false)
                .show(&ctx, |ui| {
                    let p = ui.painter();
                    p.rect_filled(
                        screen,
                        0.0,
                        Color32::from_rgba_unmultiplied(10, 12, 16, 175),
                    );
                    p.rect_stroke(
                        screen.shrink(10.0),
                        12.0,
                        Stroke::new(2.5, accent()),
                        egui::StrokeKind::Inside,
                    );
                    p.text(
                        screen.center(),
                        egui::Align2::CENTER_CENTER,
                        tr(lang, "drop_overlay"),
                        FontId::proportional(20.0),
                        INK,
                    );
                });
        }

        if self.loading_fx.is_visible() {
            let op_text = loading_op_text(lang, &self.in_flight_paths);
            if self.loading_fx.paint(
                &ctx,
                lang,
                self.settings.beautiful_animations,
                &op_text,
                center_scene.as_ref(),
            ) {
                self.loading_fx.dismiss();
            }
        }
        self.paint_loupe(root_ui, &ctx, center_scene.as_ref());
        self.paint_tool_dock(root_ui, &ctx, self.settings.language, center_scene.as_ref());
        self.paint_review_tab(root_ui, &ctx, self.settings.language);
        self.paint_bottom_tab(root_ui, &ctx, self.settings.language, center_scene.as_ref());
        self.paint_settings_backdrop(root_ui, center_scene.as_ref());
        self.paint_settings(root_ui, &ctx, center_scene.as_ref());
        self.paint_settings_morph_button(root_ui, center_scene.as_ref(), self.settings.language);
        self.prev_center_scene = center_scene.clone();
        if self.ev_in_flight || self.pair_prev_busy || self.full_ev_busy || self.diff_full_busy {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if cfg!(feature = "pro") {
            let p = preview_from_vals(&self.preview_vals);
            let k = Self::preview_key_of(&p);
            let pending_pair_full = self.preview_pair
                && (self.pair_prev_done_key != k || self.pair_prev_full_key != k);
            let pending_direct_full = !self.preview_pair
                && preview_params_active(&p)
                && !self
                    .full_ev_tex
                    .as_ref()
                    .map(|fb| fb.key == k)
                    .unwrap_or(false);
            if pending_pair_full || pending_direct_full {
                ctx.request_repaint_after(Duration::from_millis(40));
            }
        }
        if self.loading > 0
            || self.loading_fx.is_visible()
            || (hold_hi || hold_sh)
        {
            if glass::perf_mode() {
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                ctx.request_repaint();
            }
        }
        tips::end_frame(&ctx);
    }
}

enum IpcStartup {
    Primary(TcpListener),
    Forwarded,
    Standalone,
}

fn write_paths_to_primary(stream: &mut TcpStream, paths: &[PathBuf]) -> bool {
    let mut payload = String::new();
    for path in paths {
        payload.push_str(&path.to_string_lossy());
        payload.push('\n');
    }
    stream.write_all(payload.as_bytes()).is_ok() && stream.flush().is_ok()
}

fn acquire_ipc_listener(paths: &[PathBuf]) -> IpcStartup {
    if std::env::var_os("SECONDLOOK_NO_SINGLE_INSTANCE").is_some() {
        return IpcStartup::Standalone;
    }
    if let Ok(l) = TcpListener::bind(IPC_ADDR) {
        let _ = l.set_nonblocking(true);
        return IpcStartup::Primary(l);
    }

    let addr: std::net::SocketAddr = IPC_ADDR.parse().unwrap();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(200)) {
            if write_paths_to_primary(&mut stream, paths) {
                drop(stream);
                return IpcStartup::Forwarded;
            }
        }
        if let Ok(l) = TcpListener::bind(IPC_ADDR) {
            let _ = l.set_nonblocking(true);
            return IpcStartup::Primary(l);
        }
        thread::sleep(Duration::from_millis(100));
    }

    IpcStartup::Standalone
}

fn main() -> eframe::Result<()> {
    logging::init();
    let raw_args: Vec<String> = std::env::args().collect();
    logging::log(&format!("argv = {raw_args:?}"));
    let initial_paths: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| path_has_image_ext(p))
        .collect();

    let listener = match acquire_ipc_listener(&initial_paths) {
        IpcStartup::Primary(l) => Some(l),
        IpcStartup::Forwarded => return Ok(()),
        IpcStartup::Standalone => None,
    };

    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if cfg!(feature = "pro") { "secondlook pro" } else { "secondlook" })
            .with_inner_size([1440.0, 900.0])
            .with_icon(branding::app_icon()),
        ..Default::default()
    };
    if cfg!(feature = "pro")
        && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
    {
        let prev_desc = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut desc = prev_desc(adapter);
            desc.required_limits.max_texture_dimension_2d =
                adapter.limits().max_texture_dimension_2d;
            desc
        });
    }
    eframe::run_native(
        "secondlook",
        options,
        Box::new(move |cc| Ok(Box::new(SecondLookApp::new(cc, initial_paths.clone(), listener)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out_dir() -> PathBuf {
        let d = std::env::temp_dir().join("sl_headless_files");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("testdata").join(name)
    }

    #[test]
    fn export_formats_preserve_bits_alpha_and_icc() {
        let d = out_dir();
        let p10 = fixture("libheif_10bit_alpha.heic");
        let hi = raw_support::decode_hi_rgba(&p10).unwrap();
        let (img, bits) = hi_to_dynamic(hi, &PreviewParams::default());
        assert_eq!(bits, 16);
        assert_eq!((img.width(), img.height()), (96, 64));
        assert!(matches!(img, DynamicImage::ImageRgba16(_)));
        save_image(img.clone(), &d.join("heic10_alpha.tif")).unwrap();
        let rb = image::open(&d.join("heic10_alpha.tif")).unwrap();
        assert!(matches!(rb, DynamicImage::ImageRgba16(_)), "expected 16-bit RGBA readback, got {:?}", rb.color());
        save_image(img.clone(), &d.join("heic10_alpha.png")).unwrap();
        let p_sat = PreviewParams { ev: 0.0, wb: 0.0, vibr: 100.0, sat: 150.0, con: 100.0 };
        let hi2 = raw_support::decode_hi_rgba(&p10).unwrap();
        let (img_sat, _) = hi_to_dynamic(hi2, &p_sat);
        if let (DynamicImage::ImageRgba16(a), DynamicImage::ImageRgba16(b)) = (&img, &img_sat) {
            for y in 0..a.height() {
                for x in 0..a.width() {
                    assert_eq!(a.get_pixel(x, y)[3], b.get_pixel(x, y)[3], "alpha changed at ({},{})", x, y);
                }
            }
        } else {
            panic!("expected 16-bit rgba");
        }
        save_image(img_sat, &d.join("heic10_sat150.tif")).unwrap();

        let gpath = fixture("libheif_grid.heic");
        let gh = raw_support::decode_hi_rgba(&gpath).unwrap();
        let (gimg, gbits) = hi_to_dynamic(gh, &PreviewParams::default());
        assert_eq!(gbits, 8);
        assert_eq!((gimg.width(), gimg.height()), (136, 200));
        save_image(gimg, &d.join("grid8.tif")).unwrap();
        let rb2 = image::open(&d.join("grid8.tif")).unwrap();
        assert_eq!((rb2.width(), rb2.height()), (136, 200));

        let mut g16 = image::ImageBuffer::<image::Rgb<u16>, Vec<u16>>::new(600, 40);
        for y in 0..40 {
            for x in 0..600u32 {
                g16.put_pixel(x, y, image::Rgb([((x * 97 + y * 31) % 65536) as u16, ((x * 13 + y) % 65536) as u16, 65535 - x as u16 * 100]));
            }
        }
        let g16_path = d.join("src16_grad.png");
        DynamicImage::ImageRgb16(g16).save(&g16_path).unwrap();
        let dec = raw_support::decode_hi_rgba(&g16_path).unwrap();
        let (gimg2, gbits2) = hi_to_dynamic(dec, &PreviewParams::default());
        assert_eq!(gbits2, 16);
        save_image(gimg2, &d.join("grad16_lzw.tif")).unwrap();
        let rb3 = image::open(&d.join("grad16_lzw.tif")).unwrap();
        assert!(matches!(rb3, DynamicImage::ImageRgb16(_)), "expected 16-bit RGB TIFF readback");
        for nm in ["libheif_1024.heic", "flat_red_64.heic"] {
            let hp = fixture(nm);
            let hf = raw_support::decode_hi_frame16(&hp).unwrap();
            assert!(hf.w > 0 && hf.h > 0 && hf.rgb.len() == (hf.w * hf.h * 3) as usize);
        }
        let _ = save_jpg_file(DynamicImage::ImageRgb8(g16_to_rgb()), &d.join("out8.jpg"));
        let img_a = RgbaImage::from_pixel(50, 40, image::Rgba([200, 60, 30, 128]));
        save_image(DynamicImage::ImageRgba8(img_a), &d.join("rgba8_exp.png")).unwrap();
    }

    fn g16_to_rgb() -> image::RgbImage {
        image::RgbImage::from_pixel(32, 16, image::Rgb([120, 140, 180]))
    }

    #[test]
    fn preview_alpha_and_vibrance_parity_8_16() {
        let mut src = RgbaImage::new(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                let a = [0u8, 64, 128, 200, 255][((x + y) % 5) as usize];
                src.put_pixel(x, y, image::Rgba([(x * 4) as u8, (y * 3 + 20) as u8, (200 - x * 2) as u8, a]));
            }
        }
        let p = PreviewParams { ev: 0.3, wb: 200.0, vibr: 145.0, sat: 170.0, con: 105.0 };
        let out8 = apply_preview_rgba(&src, &p);
        let mut s16 = Vec::with_capacity(64 * 64 * 3);
        for px in src.pixels() {
            s16.extend_from_slice(&[px[0] as u16 * 257, px[1] as u16 * 257, px[2] as u16 * 257]);
        }
        let out16 = apply_preview_rgb16(&s16, &p);
        for (i, px) in out8.pixels().enumerate() {
            assert_eq!(px[3], src.get_pixel(i as u32 % 64, i as u32 / 64)[3], "alpha must stay identical");
            for c in 0..3 {
                let c16 = ((out16[i * 3 + c] as u32 * 255 + 32767) / 65535) as i32;
                assert!((px[c] as i32 - c16).abs() <= 2, "8 vs 16 diff {} at {}", px[c], c16);
            }
        }
    }

    #[test]
    fn raw_camera_default_crop_preserved() {
        let p = Path::new(r"C:\Users\thewindhimself\Pictures\sony\100MSDCF\DSC09901.ARW");
        if !p.exists() {
            return;
        }
        let hf = raw_support::decode_hi_frame16(&p).unwrap();
        assert_eq!((hf.w, hf.h), (6000, 4000), "camera default crop expected, got uncropped sensor");
        assert!(hf.alpha.is_none());
    }

    #[test]
    fn clipboard_dib_roundtrip_smoke() {
        let img = RgbaImage::from_pixel(6, 2, image::Rgba([200, 40, 90, 255]));
        if clipboard_img::copy_rgba_to_clipboard(&img).is_ok() {
            assert!(clipboard_img::has_clipboard_dib());
        }
    }

    #[test]
    #[ignore]
    fn stress_headless_parallel_decode() {
        let d = out_dir().join("stress_jpg");
        let _ = std::fs::create_dir_all(&d);
        for i in 0..40u32 {
            let p = d.join(format!("s_{i:02}.jpg"));
            if p.exists() {
                continue;
            }
            let mut im = image::RgbImage::new(1800, 1200);
            for y in 0..1200u32 {
                for x in 0..1800u32 {
                    im.put_pixel(x, y, image::Rgb([((x + i * 7) % 255) as u8, ((y + i * 11) % 255) as u8, ((x ^ y) & 255) as u8]));
                }
            }
            im.save_with_format(&p, image::ImageFormat::Jpeg).unwrap();
        }
        let gate = Arc::new(DecodeGate { count: Mutex::new(0), cv: Condvar::new() });
        let next = std::sync::atomic::AtomicUsize::new(0);
        let ok_count = std::sync::atomic::AtomicUsize::new(0);
        let t0 = std::time::Instant::now();
        std::thread::scope(|sc| {
            for _ in 0..4 {
                let d = &d;
                let gate = &gate;
                let next = &next;
                let ok_count = &ok_count;
                sc.spawn(move || {
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if k >= 120 {
                            break;
                        }
                        let path = d.join(format!("s_{:02}.jpg", k % 40));
                        if let Ok(dec) = decode_shot(&path, gate, 8192) {
                            drop(dec);
                            ok_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        }
                    }
                });
            }
        });
        println!("headless decode stress: 120 decodes ok={} in {:.2}s", ok_count.load(std::sync::atomic::Ordering::SeqCst), t0.elapsed().as_secs_f64());
        assert_eq!(ok_count.load(std::sync::atomic::Ordering::SeqCst), 120);
    }
}
