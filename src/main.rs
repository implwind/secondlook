#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod branding;
mod loading;
mod logging;
mod raw_support;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2, pos2,
};
use image::{DynamicImage, ImageDecoder, RgbaImage};

use analysis::{
    ACCENT, Feedback, INK, MUTED, draw_analysis_card, draw_delta_panel, paint_histogram,
};

const MAX_PREVIEW_SIDE: u32 = 2048;
const GRAY_MAX_SIDE: u32 = 1280;
const BLUR_PYRAMID_MAX_SIDE: u32 = 420;
const DIFF_MAX_SIDE: u32 = 1024;
const MAX_PARALLEL_DECODES: usize = 3;

const SLOT_A_COLOR: Color32 = Color32::from_rgb(0x7b, 0xa7, 0xf0);
const SLOT_B_COLOR: Color32 = Color32::from_rgb(0xa2, 0x84, 0xdb);

struct Shot {
    name: String,
    texture: TextureHandle,
    gray: TextureHandle,
    blurs: Vec<TextureHandle>,
    clip_sh: TextureHandle,
    clip_hi: TextureHandle,
    rgba: RgbaImage,
    original_size: (u32, u32),
    source_path: PathBuf,
    feedback: Feedback,
}

struct DecodedShot {
    name: String,
    original_size: (u32, u32),
    preview: RgbaImage,
    gray: RgbaImage,
    blurs: Vec<RgbaImage>,
    clip_masks: analysis::ClipMasks,
    source_path: PathBuf,
    feedback: Feedback,
    partial_raw: bool,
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
    let mut dyn_img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(orientation) = orientation {
        dyn_img.apply_orientation(orientation);
    }
    Ok(dyn_img.to_rgba8())
}

fn decode_shot(path: &Path, gate: &Arc<DecodeGate>) -> Result<DecodedShot, String> {
    let _permit = acquire_gate(gate);
    let (rgba, partial_raw) = if raw_support::is_raw_path(path) {
        let decoded_raw = raw_support::decode_raw_rgba(path)?;
        (decoded_raw.image, decoded_raw.partial)
    } else {
        match load_oriented_rgba(path) {
            Ok(img) => (img, false),
            Err(err) => match raw_support::decode_raw_rgba(path) {
                Ok(decoded_raw) => (decoded_raw.image, decoded_raw.partial),
                Err(_) => return Err(err),
            },
        }
    };
    let original_size = rgba.dimensions();
    let feedback = Feedback::from_rgba(&rgba);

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

    Ok(DecodedShot {
        name,
        original_size,
        preview,
        gray,
        blurs,
        clip_masks,
        source_path: path.to_path_buf(),
        feedback,
        partial_raw,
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
    Failed(String),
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
    ) {
        self.apply_wheel(ui, response.hovered(), response.hover_pos(), pane_rect);
        if response.double_clicked() {
            self.reset();
        }
        if response.dragged() {
            self.pan += response.drag_delta();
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


const IPC_ADDR: &str = "127.0.0.1:41733";

fn path_has_image_ext(path: &Path) -> bool {
    raw_support::has_supported_ext(path)
}

fn reg_command(args: &[&str]) -> std::process::Command {
    let mut cmd = std::process::Command::new("reg");
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn ctx_menu_key(ext: &str) -> String {
    format!("HKCU\\Software\\Classes\\SystemFileAssociations\\{ext}\\shell\\secondlook")
}

fn ctx_menu_is_registered() -> bool {
    let key = ctx_menu_key(".jpg");
    reg_command(&["query", &key, "/v", "MultiSelectModel"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn ctx_menu_points_to_current_exe() -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => p.to_string_lossy().replace('/', "\\"),
        Err(_) => return true,
    };
    for probe_ext in [".jpg", ".cr3", ".dng"] {
        let key = format!("{}\\command", ctx_menu_key(probe_ext));
        let ok = match reg_command(&["query", &key, "/ve"]).output() {
            Ok(out) if out.status.success() => {
                String::from_utf8_lossy(&out.stdout)
                    .to_lowercase()
                    .contains(&exe.to_lowercase())
            }
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn ctx_menu_set_registered(register: bool) -> Result<(), String> {
    if register {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_str = exe.to_string_lossy().replace('/', "\\");
        let icon_val = format!("\"{exe_str}\"");
        let cmd_val = format!("\"{exe_str}\" \"%1\"");

        for ext in raw_support::ctx_menu_exts() {
            let key = ctx_menu_key(&ext);
            let cmd_key = format!("{key}\\command");
            let multi = ["add", &key, "/v", "MultiSelectModel", "/t", "REG_SZ", "/d", "Player", "/f"];
            let steps: [&[&str]; 4] = [
                &["add", &key, "/ve", "/t", "REG_SZ", "/d", "Открыть с помощью secondlook", "/f"],
                &["add", &key, "/v", "Icon", "/t", "REG_SZ", "/d", &icon_val, "/f"],
                &multi,
                &["add", &cmd_key, "/ve", "/t", "REG_SZ", "/d", &cmd_val, "/f"],
            ];
            for args in steps.iter() {
                let out = reg_command(args)
                    .output()
                    .map_err(|e| format!("Не удалось запустить reg.exe: {e}"))?;
                if !out.status.success() {
                    return Err(format!(
                        "Ошибка записи реестра: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    ));
                }
            }
        }
    } else {
        for ext in raw_support::ctx_menu_exts() {
            let key = ctx_menu_key(&ext);
            let _ = reg_command(&["delete", &key, "/f"]).output();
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

struct SecondLookApp {
    shot_a: Option<Shot>,
    shot_b: Option<Shot>,
    compare_mode: bool,
    compare_view: CompareView,
    diff_gain: f32,
    diff_cache: Option<(egui::TextureId, egui::TextureId, u32, TextureHandle)>,
    wipe_pos: f32,
    view_a: ViewTransform,
    view_b: ViewTransform,
    sync_zoom: bool,
    clip_hi_overlay: bool,
    clip_sh_overlay: bool,
    bottom_panel_collapsed: bool,
    ctx_menu_registered: bool,
    ctx_menu_note: String,
    ipc_listener: Option<TcpListener>,
    ipc_pending_paths: Vec<PathBuf>,
    ipc_flush_at: Option<Instant>,
    slot_gen_a: u64,
    slot_gen_b: u64,
    slot_target_a: Option<PathBuf>,
    slot_target_b: Option<PathBuf>,
    color_probe: bool,
    fullscreen: bool,
    splash_started: Instant,
    splash_done: bool,
    loading_fx: loading::LoadingAnimation,
    status: String,
    picking: bool,
    loading: usize,
    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
    gate: Arc<DecodeGate>,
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

fn paint_shot(
    ui: &egui::Ui,
    shot: &Shot,
    draw_rect: Rect,
    uv: Rect,
    clip_rect: Rect,
    loading_amount: f32,
    clip_hi_on: bool,
    clip_sh_on: bool,
) {
    let painter = ui.painter().with_clip_rect(clip_rect);
    painter.image(shot.texture.id(), draw_rect, uv, Color32::WHITE);
    if loading_amount <= 0.001 {
        if clip_sh_on {
            painter.image(shot.clip_sh.id(), draw_rect, uv, Color32::WHITE);
        }
        if clip_hi_on {
            painter.image(shot.clip_hi.id(), draw_rect, uv, Color32::WHITE);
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
        painter.image(shot.clip_sh.id(), draw_rect, uv, Color32::WHITE);
    }
    if clip_hi_on {
        painter.image(shot.clip_hi.id(), draw_rect, uv, Color32::WHITE);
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
) -> Rect {
    let font = FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(text.to_string(), font, INK);
    let pad = Vec2::new(9.0, 5.0);
    let size =
        galley.size() + pad * 2.0 + Vec2::new(if accent.is_some() { 12.0 } else { 0.0 }, 0.0);
    let rect = Rect::from_min_size(top_left, size);
    painter.rect_filled(
        rect,
        6.0,
        Color32::from_rgba_unmultiplied(13, 14, 17, (210.0 * alpha) as u8),
    );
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
) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.0), INK);
    let width = galley.size().x + 18.0 + if accent.is_some() { 12.0 } else { 0.0 };
    paint_chip_at(
        painter,
        pos2(top_right.x - width, top_right.y),
        text,
        accent,
        1.0,
    )
}

fn paint_chip_bottom(
    painter: &egui::Painter,
    center_x: f32,
    bottom_y: f32,
    text: &str,
    alpha: f32,
) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(11.5), MUTED);
    let width = galley.size().x + 22.0;
    let left = center_x - width / 2.0;
    let top = bottom_y - (galley.size().y + 10.0);
    paint_chip_at(painter, pos2(left, top), text, None, alpha);
}

fn sample_shot_rgb(shot: &Shot, u: f32, v: f32) -> [u8; 3] {
    let w = shot.rgba.width().max(1);
    let h = shot.rgba.height().max(1);
    let x = ((u * w as f32) as i64).clamp(0, w as i64 - 1) as u32;
    let y = ((v * h as f32) as i64).clamp(0, h as i64 - 1) as u32;
    let px = shot.rgba.get_pixel(x, y).0;
    [px[0], px[1], px[2]]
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
) -> Option<String> {
    let pos = pos_opt?;
    if !draw_rect.contains(pos) || !pane_rect.contains(pos) || draw_rect.width() < 4.0 {
        return None;
    }
    let fx = ((pos.x - draw_rect.min.x) / draw_rect.width()).clamp(0.0, 1.0);
    let fy = ((pos.y - draw_rect.min.y) / draw_rect.height()).clamp(0.0, 1.0);
    let u = uv.min.x + fx * (uv.max.x - uv.min.x);
    let v = uv.min.y + fy * (uv.max.y - uv.min.y);

    let [r1, g1, b1] = sample_shot_rgb(main_shot, u, v);
    let main_hex = format!("#{r1:02X}{g1:02X}{b1:02X}");

    let painter = ui.painter().with_clip_rect(pane_rect);
    painter.rect_stroke(
        Rect::from_center_size(pos, Vec2::splat(14.0)),
        2.0,
        Stroke::new(2.5, Color32::from_rgba_unmultiplied(0, 0, 0, 150)),
        egui::StrokeKind::Middle,
    );
    painter.rect_stroke(
        Rect::from_center_size(pos, Vec2::splat(14.0)),
        2.0,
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
    origin.x = origin.x.max(inner.left());
    origin.y = origin.y.max(inner.top());
    let card = Rect::from_min_size(origin, Vec2::new(card_w, card_h));

    painter.rect_filled(card, 8.0, Color32::from_rgba_unmultiplied(18, 19, 23, 244));
    painter.rect_stroke(
        card,
        8.0,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
        egui::StrokeKind::Inside,
    );

    draw_probe_row(&painter, card, 0, main_label, [r1, g1, b1]);
    if let Some((oshot, olabel)) = other {
        let [r2, g2, b2] = sample_shot_rgb(oshot, u, v);
        draw_probe_row(&painter, card, 1, olabel, [r2, g2, b2]);
    }

    Some(main_hex)
}

fn draw_probe_row(painter: &egui::Painter, card: Rect, idx: usize, label: &str, rgb: [u8; 3]) {
    let top = card.top() + 6.0 + idx as f32 * 36.0;
    let sw = Rect::from_min_size(pos2(card.left() + 8.0, top + 4.0), Vec2::new(26.0, 26.0));
    painter.rect_filled(sw, 4.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    painter.rect_stroke(
        sw,
        4.0,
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

fn compute_diff_texture(ctx: &egui::Context, a: &Shot, b: &Shot, gain: f32) -> TextureHandle {
    let max_w = a.rgba.width().max(b.rgba.width());
    let max_h = a.rgba.height().max(b.rgba.height());
    let (w, h) = analysis::fit_within(max_w, max_h, DIFF_MAX_SIDE, DIFF_MAX_SIDE);
    let ra = image::imageops::resize(&a.rgba, w, h, image::imageops::FilterType::Triangle);
    let rb = image::imageops::resize(&b.rgba, w, h, image::imageops::FilterType::Triangle);
    let mut out = RgbaImage::new(w, h);
    for ((pa, pb), po) in ra.pixels().zip(rb.pixels()).zip(out.pixels_mut()) {
        for c in 0..3 {
            po[c] = ((pb[c] as f32 - pa[c] as f32).abs() * gain).clamp(0.0, 255.0) as u8;
        }
        po[3] = 255;
    }
    ctx.load_texture(
        "secondlook_difference",
        ColorImage::from_rgba_unmultiplied([w as usize, h as usize], out.as_raw()),
        TextureOptions::LINEAR,
    )
}

impl SecondLookApp {
    fn new(cc: &eframe::CreationContext<'_>, initial_paths: Vec<PathBuf>, ipc_listener: Option<TcpListener>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        cc.egui_ctx.all_styles_mut(|style| {
            style.interaction.selectable_labels = false;
            style.interaction.multi_widget_text_select = false;
        });
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            shot_a: None,
            shot_b: None,
            compare_mode: false,
            compare_view: CompareView::SideBySide,
            diff_gain: 4.0,
            diff_cache: None,
            wipe_pos: 0.5,
            view_a: ViewTransform::default(),
            view_b: ViewTransform::default(),
            sync_zoom: true,
            clip_hi_overlay: false,
            clip_sh_overlay: false,
            bottom_panel_collapsed: false,
            ctx_menu_registered: ctx_menu_is_registered(),
            ctx_menu_note: String::new(),
            ipc_listener,
            ipc_pending_paths: Vec::new(),
            ipc_flush_at: None,
            slot_gen_a: 0,
            slot_gen_b: 0,
            slot_target_a: None,
            slot_target_b: None,
            color_probe: true,
            fullscreen: false,
            splash_started: Instant::now(),
            splash_done: false,
            loading_fx: loading::LoadingAnimation::new(),
            status: "Открой кадр или перетащи 2 файла для сравнения".to_string(),
            picking: false,
            loading: 0,
            tx,
            rx,
            gate: Arc::new(DecodeGate {
                count: Mutex::new(0),
                cv: Condvar::new(),
            }),
        };
        if !initial_paths.is_empty() {
            app.ipc_pending_paths = initial_paths;
            app.ipc_flush_at = Some(Instant::now() + Duration::from_millis(280));
        }
        if app.ctx_menu_registered && !ctx_menu_points_to_current_exe() {
            let _ = ctx_menu_set_registered(true);
        }
        app
    }

    fn start_open(&mut self, prefer_second: bool) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let all_exts = raw_support::all_dialog_exts();
            let raw_exts: Vec<&str> = raw_support::RAW_EXTS.to_vec();
            let std_exts: Vec<&str> = raw_support::STANDARD_EXTS.to_vec();
            let paths = rfd::FileDialog::new()
                .add_filter("Все поддерживаемые", &all_exts)
                .add_filter("RAW камер", &raw_exts)
                .add_filter("Обычные изображения", &std_exts)
                .add_filter("Все файлы", &["*"])
                .pick_files()
                .unwrap_or_default();
            let _ = tx.send(WorkerMsg::Picked {
                paths,
                prefer_second,
            });
        });
    }

    fn spawn_decode(&mut self, path: PathBuf, slot_second: bool) {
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
        let tx = self.tx.clone();
        let gate = self.gate.clone();
        let spawn_res = thread::Builder::new()
            .name(format!("decode-{}", if slot_second { "B" } else { "A" }))
            .spawn(move || {
                let started = Instant::now();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    decode_shot(&path, &gate)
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
                        let _ = tx.send(WorkerMsg::Failed(format!(
                            "Не удалось открыть {}: {err}",
                            path.display()
                        )));
                    }
                    Err(payload) => {
                        let pmsg = logging::panic_message(&payload);
                        logging::log(&format!(
                            "decode PANIC caught req_id={req_id} path={}: {pmsg}",
                            path.display()
                        ));
                        let _ = tx.send(WorkerMsg::Failed(format!(
                            "Ошибка декодера при открытии {} (подробности в логе). Программа продолжает работу.",
                            path.display()
                        )));
                    }
                }
            });
        if let Err(err) = spawn_res {
            self.loading = self.loading.saturating_sub(1);
            logging::log(&format!("decode thread spawn failed: {err}"));
            self.status = format!("Не удалось запустить поток загрузки: {err}");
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
            self.status =
                "Перетащи JPG, PNG, WEBP, TIFF, BMP или RAW (CR2, CR3, NEF, ARW, DNG и др.)".to_string();
            return;
        }
        let count = paths.len();
        for (idx, path) in paths.into_iter().enumerate() {
            let slot_second = if count >= 2 { idx == 1 } else { prefer_second };
            self.spawn_decode(path, slot_second);
        }
        self.status = if count >= 2 {
            "Гружу два кадра параллельно в A и B…".to_string()
        } else if prefer_second {
            "Гружу кадр в слот B…".to_string()
        } else {
            "Гружу кадр…".to_string()
        };
    }

    fn clear_b(&mut self) {
        self.shot_b = None;
        self.compare_mode = false;
        self.diff_cache = None;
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
        self.spawn_decode(files[next].1.clone(), into_second);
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

    fn poll_workers(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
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
                    let texture =
                        ctx.load_texture(decoded.name.clone(), color_image, TextureOptions::LINEAR);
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
                    let shot = Shot {
                        name: decoded.name,
                        texture,
                        gray,
                        blurs,
                        clip_sh,
                        clip_hi,
                        rgba: decoded.preview,
                        original_size: decoded.original_size,
                        source_path: decoded.source_path,
                        feedback: decoded.feedback,
                    };
                    self.status = if decoded.partial_raw {
                        format!(
                            "Загружен {} ({}×{}) — RAW прочитан частично, часть данных повреждена",
                            shot.name, shot.original_size.0, shot.original_size.1
                        )
                    } else {
                        format!(
                            "Загружен {} ({}×{})",
                            shot.name, shot.original_size.0, shot.original_size.1
                        )
                    };
                    if slot_second {
                        self.shot_b = Some(shot);
                        self.compare_mode = true;
                    } else {
                        self.shot_a = Some(shot);
                    }
                    self.diff_cache = None;
                }
                WorkerMsg::Failed(text) => {
                    logging::log(&format!("WorkerMsg::Failed: {text}"));
                    self.loading = self.loading.saturating_sub(1);
                    self.status = text;
                }
            }
        }
        if self.loading > 0 || self.picking {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}

impl Drop for SecondLookApp {
    fn drop(&mut self) {
        logging::log("SecondLookApp::drop (штатное закрытие приложения)");
    }
}

impl eframe::App for SecondLookApp {
    fn ui(&mut self, root_ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root_ui.ctx().clone();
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
                branding::paint_splash(&ctx, elapsed);
                ctx.request_repaint();
                if elapsed < branding::SPLASH_HOLD_SECONDS {
                    return;
                }
            }
        }

        let dt = ctx.input(|input| input.stable_dt).min(0.05);
        self.loading_fx.update(self.loading > 0, dt, self.loading);
        let loading_amount = self.loading_fx.amount();

        if self.shot_a.is_some() && self.shot_b.is_some() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F)) {
                std::mem::swap(&mut self.shot_a, &mut self.shot_b);
                self.diff_cache = None;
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
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::J)) {
            let next = !(self.clip_hi_overlay || self.clip_sh_overlay);
            self.clip_hi_overlay = next;
            self.clip_sh_overlay = next;
        }
        let space_held = ctx.input_mut(|i| {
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
        if self.fullscreen && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        let shift_nav = ctx.input(|i| i.modifiers.shift);
        let nav_left = ctx.input(|i| {
            i.events.iter().any(|ev| matches!(ev, egui::Event::Key { key: egui::Key::ArrowLeft, pressed: true, repeat: false, .. }))
        });
        let nav_right = ctx.input(|i| {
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
        let copy_requested = self.color_probe
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::C));

        let (hold_hi, hold_sh) = ctx.input(|i| {
            (i.key_down(egui::Key::K), i.key_down(egui::Key::L))
        });
        if !dropped_paths.is_empty() {
            self.enqueue_paths(dropped_paths, shift_held);
        }

        egui::Panel::top("top").show(root_ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::hover());
                branding::paint_mark(ui.painter(), logo_rect.shrink(2.0).translate(Vec2::new(0.0, 2.0)), 1.0, 1.0);
                ui.heading("secondlook");
                ui.separator();

                if ui
                    .add_enabled(!self.picking, egui::Button::new("Открыть (Ctrl+O)"))
                    .on_hover_text("Открыть кадр или выбрать сразу 2: первый в A, второй в B. Можно перетаскивать файлы в окно.")
                    .clicked()
                {
                    self.start_open(false);
                }
                if ui
                    .add_enabled(!self.picking, egui::Button::new("Добавить для сравнения"))
                    .on_hover_text("Одиночный файл попадёт в B. Можно нажать, пока первый кадр ещё грузится")
                    .clicked()
                {
                    self.start_open(true);
                }

                if self.shot_b.is_some() {
                    ui.separator();
                    ui.checkbox(&mut self.compare_mode, "Сравнение");
                    if self.compare_mode {
                        ui.selectable_value(
                            &mut self.compare_view,
                            CompareView::SideBySide,
                            "Рядом",
                        )
                        .on_hover_text("Два кадра рядом друг с другом");
                        ui.selectable_value(&mut self.compare_view, CompareView::Wipe, "Шторка")
                            .on_hover_text("Наложить кадры друг на друга и раздвигать перетаскиваемой шторкой");
                        ui.selectable_value(
                            &mut self.compare_view,
                            CompareView::Difference,
                            "Разница",
                        )
                        .on_hover_text("Показать, где именно пиксели одного кадра отличаются от другого (подробности справа)");
                    }
                    if ui
                        .button("<-> A/B (F)")
                        .on_hover_text("Поменять кадры A и B местами (клавиша F)")
                        .clicked()
                    {
                        std::mem::swap(&mut self.shot_a, &mut self.shot_b);
                        self.diff_cache = None;
                    }
                    if ui
                        .button("×")
                        .on_hover_text("Убрать кадр B и закрыть сравнение")
                        .clicked()
                    {
                        self.clear_b();
                    }
                    if self.compare_mode && self.compare_view == CompareView::SideBySide {
                        ui.checkbox(&mut self.sync_zoom, "Синхронный зум")
                            .on_hover_text("Масштаб и сдвиг одинаковые сразу для обоих кадров");
                    }
                }

                ui.separator();
                if self.loading > 0 {
                    ui.spinner();
                }
                ui.add(
                    egui::Label::new(egui::RichText::new(&self.status).size(11.5).color(MUTED))
                        .truncate(),
                );
            });
        });

        egui::Panel::right("feedback")
            .resizable(true)
            .default_size(330.0)
            .show(root_ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.heading("Разбор");
                ui.separator();
                ui.label(
                    egui::RichText::new("Подсветка потерянных деталей на кадре")
                        .size(11.5)
                        .color(MUTED),
                );
                ui.checkbox(&mut self.clip_hi_overlay, "Пересветы")
                    .on_hover_text(
                        "Выжженные пересветы (все каналы ≥250 из 255) подсвечиваются красным поверх фото.\nЗажатие K показывает их, пока клавиша нажата (или скрывает, если галочка уже стоит).",
                    );
                ui.checkbox(&mut self.clip_sh_overlay, "Провалы теней")
                    .on_hover_text(
                        "Проваленные тени (все каналы ≤5 из 255) подсвечиваются синим поверх фото.\nЗажатие L показывает их, пока клавиша нажата (или скрывает, если галочка уже стоит).",
                    );
                ui.label(
                    egui::RichText::new("Зажатие: K — пересветы, L — тени · J — переключить обе")
                        .size(10.5)
                        .color(MUTED),
                );
                ui.checkbox(&mut self.color_probe, "Пипетка цвета под курсором")
                    .on_hover_text("Показывает цвет точки под курсором (RGB, HEX и яркость). Если открыт второй кадр — сравнивает ту же точку в A и B. Клавиша C копирует HEX в буфер.");
                ui.separator();

                let compare_both = self.compare_mode && self.shot_a.is_some() && self.shot_b.is_some();
                if compare_both {
                    let a = self.shot_a.as_ref().unwrap();
                    let b = self.shot_b.as_ref().unwrap();
                    ui.label(
                        egui::RichText::new("Подробный разбор каждого кадра и сравнение изменений — в панели снизу")
                            .size(11.5)
                            .color(MUTED),
                    );
                    ui.add_space(6.0);

                    egui::Grid::new("compare_metrics_grid")
                        .num_columns(4)
                        .spacing(Vec2::new(10.0, 5.0))
                        .striped(true)
                        .show(ui, |ui| {
                            for header in ["Метрика", "A", "B", "B−A"] {
                                ui.label(
                                    egui::RichText::new(header).size(11.5).color(ACCENT).strong(),
                                );
                            }
                            ui.end_row();

                            let rows: [(String, String, String, String); 6] = [
                                (
                                    "Экспозиция (EV)".to_string(),
                                    format!("{:+.2}", a.feedback.ev_offset()),
                                    format!("{:+.2}", b.feedback.ev_offset()),
                                    format!("{:+.2}", b.feedback.ev_offset() - a.feedback.ev_offset()),
                                ),
                                (
                                    "Баланс белого".to_string(),
                                    format!("{:.2}", a.feedback.warmth),
                                    format!("{:.2}", b.feedback.warmth),
                                    format!("{:+.2}", b.feedback.warmth - a.feedback.warmth),
                                ),
                                (
                                    "Контраст".to_string(),
                                    format!("{:.3}", a.feedback.contrast_std),
                                    format!("{:.3}", b.feedback.contrast_std),
                                    format!(
                                        "{:+.3}",
                                        b.feedback.contrast_std - a.feedback.contrast_std
                                    ),
                                ),
                                (
                                    "Насыщенность".to_string(),
                                    format!("{:.0}%", a.feedback.saturation_mean * 100.0),
                                    format!("{:.0}%", b.feedback.saturation_mean * 100.0),
                                    format!(
                                        "{:+.0}%",
                                        (b.feedback.saturation_mean - a.feedback.saturation_mean)
                                            * 100.0
                                    ),
                                ),
                                (
                                    "Провалы теней".to_string(),
                                    format!("{:.2}%", a.feedback.crushed_shadows * 100.0),
                                    format!("{:.2}%", b.feedback.crushed_shadows * 100.0),
                                    format!(
                                        "{:+.2}%",
                                        (b.feedback.crushed_shadows - a.feedback.crushed_shadows)
                                            * 100.0
                                    ),
                                ),
                                (
                                    "Пересветы".to_string(),
                                    format!("{:.2}%", a.feedback.clipped_highlights * 100.0),
                                    format!("{:.2}%", b.feedback.clipped_highlights * 100.0),
                                    format!(
                                        "{:+.2}%",
                                        (b.feedback.clipped_highlights - a.feedback.clipped_highlights)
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
                            egui::RichText::new("Столбец «B−A» — насколько кадр B изменился относительно A. Баланс белого здесь — отношение красного канала к синему на нейтральных участках (1.00 — нейтрально).")
                                .size(10.5)
                                .color(MUTED),
                        );

                    if self.compare_view == CompareView::Difference {
                        ui.separator();
                        ui.label(
                            egui::RichText::new("Как работает «Разница»")
                                .size(12.5)
                                .color(ACCENT)
                                .strong(),
                        );
                        ui.label(
                            egui::RichText::new("Для каждого пикселя из яркости кадра B вычитается кадр A и берётся модуль разницы. Где кадры одинаковые — чёрное. Чем сильнее цвет или тон изменился, тем ярче пятно. Оба кадра перед расчётом уменьшаются до ~1024 пикселей.")
                                .size(11.0)
                                .color(INK.gamma_multiply(0.9)),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new("Усиление яркости разницы")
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
                                .on_hover_text("Умножить яркость пятен разницы для просмотра — помогает увидеть мелкие правки цвета или тона");
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("Работает лучше всего между исходником и отредактированной версией одного кадра: сразу видно места ретуши. Для двух разных фото разница размазана по всей сцене — это ожидаемо.")
                                .size(11.0)
                                .color(MUTED),
                        );
                    }

                    ui.separator();
                    ui.small("F — поменять A и B местами.");
                    ui.small("Колесо мыши — зум, перетаскивание — сдвиг кадра.");
                    ui.small("Двойной клик — вернуть масштаб 100%.");
                    ui.small("Перетаскивание 2 файлов в окно — сразу в A и B.");
                    ui.small("1 файл с зажатым Shift — сразу в слот B.");
                    ui.small("← / → — листать кадры в папке (с Shift — в B).");
                    ui.small("F11 — полный экран, Esc — выйти из него.");
                } else if let Some(a_ref) = &self.shot_a {
                    let a = if space_held {
                        self.shot_b.as_ref().unwrap_or(a_ref)
                    } else {
                        a_ref
                    };
                    let (hrect, _) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 115.0), Sense::hover());
                    paint_histogram(ui.painter(), hrect, &a.feedback, 1.0);
                    ui.label(
                        egui::RichText::new("Гистограмма: слева тени, справа свет. Треугольники — потеря деталей в тенях или пересветах")
                            .size(10.5)
                            .color(MUTED),
                    );
                    ui.add_space(8.0);
                    for line in a.feedback.full_advice() {
                        ui.label(egui::RichText::new(line).size(12.5).color(INK));
                        ui.add_space(6.0);
                    }
                    ui.separator();
                    ui.label(format!(
                        "Медианная яркость: {:.2} · средняя яркость: {:.3}",
                        a.feedback.luma_median, a.feedback.luma_mean_linear
                    ));
                    ui.label(format!(
                        "Контраст: {:.3} · насыщенность цвета: {:.0}%",
                        a.feedback.contrast_std,
                        a.feedback.saturation_mean * 100.0
                    ));
                    if self.shot_b.is_some() {
                        ui.separator();
                        ui.label(
                            egui::RichText::new("Зажми Space, чтобы посмотреть кадр B вместо A.")
                                .size(12.0)
                                .color(ACCENT),
                        );
                        ui.small("F меняет A и B местами, «Сравнение» открывает оба кадра.");
                    }
                } else {
                    ui.label("Загрузи кадр или перетащи его прямо в окно.");
                }

                ui.separator();
                ui.label(
                    egui::RichText::new("Запуск из Проводника")
                        .size(11.5)
                        .color(MUTED),
                );
                let btn_text = if self.ctx_menu_registered {
                    "Убрать из контекстного меню"
                } else {
                    "Добавить в контекстное меню"
                };
                if ui
                    .button(btn_text)
                    .on_hover_text(
                        "Добавляет пункт «Открыть с помощью secondlook» для JPG, PNG, WEBP, TIFF, BMP и RAW-файлов (CR2, CR3, NEF, ARW, DNG и др.) с иконкой secondlook.\nТолько для твоего пользователя (HKCU), права администратора не нужны.\nЕсли выделить 2 кадра — откроются в A и B.\nНа Windows 11 пункт находится в «Показать дополнительные параметры» (или Shift+F10).\nЕсли перенесёшь secondlook.exe в другое место — нажми ещё раз, чтобы обновить путь.",
                    )
                    .clicked()
                {
                    let target = !self.ctx_menu_registered;
                    match ctx_menu_set_registered(target) {
                        Ok(()) => {
                            self.ctx_menu_registered = ctx_menu_is_registered();
                            self.ctx_menu_note = if self.ctx_menu_registered {
                                "Добавлено в контекстное меню картинок.".to_string()
                            } else {
                                "Убрано из контекстного меню.".to_string()
                            };
                        }
                        Err(err) => {
                            self.ctx_menu_note = format!("Не вышло: {err}");
                        }
                    }
                }
                if !self.ctx_menu_note.is_empty() {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&self.ctx_menu_note).size(10.5).color(MUTED),
                        )
                        .wrap(),
                    );
                }
                if ui
                    .small_button("Открыть папку логов")
                    .on_hover_text(format!(
                        "Логи хранятся в {}\nФайл secondlook.log пишется постоянно, при переполнении (~3 МБ) старый переименовывается в secondlook.prev.log. Если программа упадёт или закроется — пришли мне secondlook.log.",
                        logging::log_dir().display()
                    ))
                    .clicked()
                {
                    let dir = logging::log_dir();
                    logging::log("user opened logs folder via button");
                    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                }
                });
            });

        if self.compare_mode {
            if let (Some(a), Some(b)) = (&self.shot_a, &self.shot_b) {
                let mut is_expanded = !self.bottom_panel_collapsed;
                let mut tab_clicked = false;
                let collapsed_panel = egui::Panel::bottom("compare_bottom_collapsed")
                    .resizable(false)
                    .exact_size(32.0);
                let expanded_panel = egui::Panel::bottom("compare_bottom_expanded")
                    .resizable(false)
                    .default_size(258.0);

                egui::Panel::show_switched(
                    root_ui,
                    &mut is_expanded,
                    collapsed_panel,
                    expanded_panel,
                    |ui, show_cards| {
                        let inner = ui.available_rect_before_wrap();
                        if show_cards {
                            let gap = 8.0;
                            let mid_w = (inner.width() * 0.25).clamp(270.0, 330.0);
                            let card_w = ((inner.width() - mid_w - gap * 2.0) / 2.0).max(140.0);
                            let card_top = inner.top() + 26.0;
                            let card_bottom = inner.bottom() - 4.0;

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
                                    &a.feedback,
                                );
                                draw_delta_panel(ui, rect_mid, &a.feedback, &b.feedback);
                                draw_analysis_card(
                                    ui,
                                    rect_b,
                                    "B",
                                    SLOT_B_COLOR,
                                    &b.name,
                                    b.original_size,
                                    &b.feedback,
                                );
                            });
                        }

                        let tab_h = inner.height().min(26.0);
                        let tab_rect = Rect::from_center_size(
                            pos2(inner.center().x, inner.top() + tab_h * 0.5),
                            Vec2::new(172.0, 20.0),
                        );
                        let tab_resp = ui.interact(
                            tab_rect,
                            ui.scope_id().with("bottom_drawer_tab"),
                            Sense::click(),
                        );
                        if tab_resp.clicked() {
                            tab_clicked = true;
                        }
                        if tab_resp.hovered() {
                            ctx.set_cursor_icon(CursorIcon::PointingHand);
                        }

                        let painter = ui.painter();
                        painter.rect_filled(
                            tab_rect,
                            10.0,
                            if tab_resp.hovered() {
                                Color32::from_rgb(44, 46, 54)
                            } else {
                                Color32::from_rgb(33, 35, 41)
                            },
                        );
                        painter.rect_stroke(
                            tab_rect,
                            10.0,
                            Stroke::new(
                                1.0,
                                ACCENT.gamma_multiply(if tab_resp.hovered() { 0.85 } else { 0.4 }),
                            ),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            pos2(tab_rect.left() + 14.0, tab_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            "Разбор кадров",
                            FontId::proportional(11.5),
                            INK,
                        );
                        let ax = tab_rect.right() - 18.0;
                        let ay = tab_rect.center().y;
                        let arrow_down = !self.bottom_panel_collapsed;
                        let pts = if !arrow_down {
                            vec![pos2(ax, ay - 4.0), pos2(ax - 5.0, ay + 3.0), pos2(ax + 5.0, ay + 3.0)]
                        } else {
                            vec![pos2(ax, ay + 4.0), pos2(ax - 5.0, ay - 3.0), pos2(ax + 5.0, ay - 3.0)]
                        };
                        painter.add(egui::Shape::convex_polygon(pts, ACCENT, Stroke::NONE));
                    },
                );
                if tab_clicked {
                    is_expanded = !is_expanded;
                }
                self.bottom_panel_collapsed = !is_expanded;
            }
        }

        egui::CentralPanel::default().show(root_ui, |ui| {
            let mut view_a = self.view_a;
            let mut view_b = self.view_b;
            let clip_hi_on = self.clip_hi_overlay ^ hold_hi;
            let clip_sh_on = self.clip_sh_overlay ^ hold_sh;
            let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
            let mut hovered_hex: Option<String> = None;

            match (&self.shot_a, &self.shot_b, self.compare_mode) {
                (Some(a), Some(b), true) => match self.compare_view {
                    CompareView::SideBySide => {
                        let full = ui.available_rect_before_wrap();
                        ui.allocate_rect(full, Sense::hover());
                        let gap = 8.0;
                        let half_w = ((full.width() - gap) / 2.0).max(60.0);
                        let r_a = Rect::from_min_size(full.min, Vec2::new(half_w, full.height()));
                        let r_b = Rect::from_min_size(
                            pos2(r_a.right() + gap, full.top()),
                            Vec2::new((full.right() - r_a.right() - gap).max(60.0), full.height()),
                        );

                        let (_, base_a) = fit_rect(r_a, tex_size(&a.texture), 1.0);
                        let (_, base_b) = fit_rect(r_b, tex_size(&b.texture), 1.0);
                        let resp_a =
                            ui.interact(r_a, ui.scope_id().with("compare_pane_a"), Sense::click_and_drag());
                        let resp_b =
                            ui.interact(r_b, ui.scope_id().with("compare_pane_b"), Sense::click_and_drag());

                        if self.sync_zoom {
                            let mut shared = view_a;
                            shared.handle_input(ui, &resp_a, r_a, base_a);
                            shared.handle_input(ui, &resp_b, r_b, base_b);
                            view_a = shared;
                            view_b = shared;
                        } else {
                            view_a.handle_input(ui, &resp_a, r_a, base_a);
                            view_b.handle_input(ui, &resp_b, r_b, base_b);
                        }

                        let draw_a = view_draw_rect(r_a, base_a, &view_a);
                        let draw_b = view_draw_rect(r_b, base_b, &view_b);
                        paint_shot(ui, a, draw_a, full_uv(), r_a, loading_amount, clip_hi_on, clip_sh_on);
                        paint_shot(ui, b, draw_b, full_uv(), r_b, loading_amount, clip_hi_on, clip_sh_on);

                        paint_chip_at(
                            ui.painter(),
                            r_a.min + Vec2::new(10.0, 10.0),
                            &format!("A · {}", a.name),
                            Some(SLOT_A_COLOR),
                            1.0,
                        );
                        paint_chip_at(
                            ui.painter(),
                            r_b.min + Vec2::new(10.0, 10.0),
                            &format!("B · {}", b.name),
                            Some(SLOT_B_COLOR),
                            1.0,
                        );
                        if view_a.zoom > 1.02 {
                            paint_chip_at(
                                ui.painter(),
                                pos2(r_a.left() + 10.0, r_a.bottom() - 32.0),
                                &format!("{:.0}%", view_a.zoom * 100.0),
                                None,
                                1.0,
                            );
                        }
                        if self.color_probe && loading_amount < 0.01 {
                            let p = paint_color_probe(ui, r_a, draw_a, full_uv(), pointer_pos, a, "A", Some((b, "B")));
                            let q = paint_color_probe(ui, r_b, draw_b, full_uv(), pointer_pos, b, "B", Some((a, "A")));
                            hovered_hex = p.or(q);
                        }
                        if loading_amount < 0.01 {
                            paint_chip_bottom(
                                ui.painter(),
                                full.center().x,
                                full.bottom() - 4.0,
                                "F — A/B местами · колесо — зум · двойной клик — сброс",
                                1.0,
                            );
                        }
                    }
                    CompareView::Wipe => {
                        let full = ui.available_rect_before_wrap();
                        ui.allocate_rect(full, Sense::hover());
                        let pane = full.shrink(6.0);

                        let (_, base_a) = fit_rect(pane, tex_size(&a.texture), 1.0);
                        let (_, base_b) = fit_rect(pane, tex_size(&b.texture), 1.0);

                        let mut split_x = pane.left() + pane.width() * self.wipe_pos;
                        let div_rect = Rect::from_center_size(
                            pos2(split_x, pane.center().y),
                            Vec2::new(34.0, pane.height()),
                        );
                        let div_resp =
                            ui.interact(div_rect, ui.scope_id().with("wipe_divider"), Sense::drag());
                        let pane_resp =
                            ui.interact(pane, ui.scope_id().with("wipe_pane"), Sense::click_and_drag());

                        if div_resp.dragged() || div_resp.hovered() {
                            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
                        }
                        if div_resp.dragged() {
                            if let Some(ptr) = ctx.input(|i| i.pointer.interact_pos()) {
                                self.wipe_pos =
                                    ((ptr.x - pane.left()) / pane.width()).clamp(0.03, 0.97);
                                split_x = pane.left() + pane.width() * self.wipe_pos;
                            }
                        } else {
                            view_a.apply_wheel(ui, pane_resp.hovered(), pane_resp.hover_pos(), pane);
                            if pane_resp.double_clicked() {
                                view_a.reset();
                            }
                            if pane_resp.dragged() {
                                if view_a.zoom > 1.0005 {
                                    view_a.pan += pane_resp.drag_delta();
                                } else if let Some(ptr) = ctx.input(|i| i.pointer.interact_pos()) {
                                    self.wipe_pos =
                                        ((ptr.x - pane.left()) / pane.width()).clamp(0.03, 0.97);
                                    split_x = pane.left() + pane.width() * self.wipe_pos;
                                }
                            }
                        }
                        if view_a.zoom <= 1.0005 {
                            view_a.zoom = 1.0;
                            view_a.pan = Vec2::ZERO;
                        }

                        let draw_full_b = view_draw_rect(pane, base_b, &view_a);
                        let draw_full_a = view_draw_rect(pane, base_a, &view_a);
                        paint_shot(ui, b, draw_full_b, full_uv(), pane, loading_amount, clip_hi_on, clip_sh_on);

                        let u_max =
                            ((split_x - draw_full_a.left()) / draw_full_a.width()).clamp(0.0, 1.0);
                        if u_max > 0.0005 {
                            let right_x = draw_full_a.left() + u_max * draw_full_a.width();
                            let rect_a_vis = Rect::from_min_max(
                                draw_full_a.min,
                                pos2(right_x, draw_full_a.bottom()),
                            );
                            let uv_a = Rect::from_min_max(pos2(0.0, 0.0), pos2(u_max, 1.0));
                            paint_shot(ui, a, rect_a_vis, uv_a, pane, loading_amount, clip_hi_on, clip_sh_on);
                        }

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
                        ui.painter().rect_filled(
                            handle_rect,
                            17.0,
                            Color32::from_rgba_unmultiplied(20, 21, 24, 235),
                        );
                        ui.painter().rect_stroke(
                            handle_rect,
                            17.0,
                            Stroke::new(1.5, ACCENT),
                            egui::StrokeKind::Middle,
                        );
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
                        );
                        paint_chip_right(
                            ui.painter(),
                            pos2(pane.right() - 8.0, pane.top() + 8.0),
                            &format!("B · {}", b.name),
                            Some(SLOT_B_COLOR),
                        );
                        if self.color_probe && loading_amount < 0.01 {
                            let over_a = pointer_pos.map(|p| p.x < split_x).unwrap_or(true);
                            let (ms, ml, os, ol, dr) = if over_a {
                                (a, "A", b, "B", draw_full_a)
                            } else {
                                (b, "B", a, "A", draw_full_b)
                            };
                            hovered_hex = paint_color_probe(ui, pane, dr, full_uv(), pointer_pos, ms, ml, Some((os, ol)));
                        }
                        if loading_amount < 0.01 {
                            paint_chip_bottom(
                                ui.painter(),
                                pane.center().x,
                                pane.bottom() - 2.0,
                                "Тяни кадр или разделитель · колесо — зум · двойной клик — сброс",
                                1.0,
                            );
                        }
                    }
                    CompareView::Difference => {
                        let full = ui.available_rect_before_wrap();
                        ui.allocate_rect(full, Sense::hover());
                        let gain_key = (self.diff_gain * 10.0).round() as u32;
                        let need_update = match &self.diff_cache {
                            Some((ta, tb, gk, _)) => {
                                *ta != a.texture.id() || *tb != b.texture.id() || *gk != gain_key
                            }
                            None => true,
                        };
                        if need_update {
                            let tex = compute_diff_texture(&ctx, a, b, self.diff_gain);
                            self.diff_cache =
                                Some((a.texture.id(), b.texture.id(), gain_key, tex));
                        }
                        let diff_tex = self.diff_cache.as_ref().unwrap().3.clone();
                        let (draw_rect, _) = fit_rect(full, tex_size(&diff_tex), 1.0);
                        ui.painter().with_clip_rect(full).image(
                            diff_tex.id(),
                            draw_rect,
                            full_uv(),
                            Color32::WHITE,
                        );
                        paint_chip_at(
                            ui.painter(),
                            full.min + Vec2::new(10.0, 10.0),
                            &format!("Разница B − A · усиление {}×", self.diff_gain as u32),
                            Some(ACCENT),
                            1.0,
                        );
                        paint_chip_bottom(
                            ui.painter(),
                            full.center().x,
                            full.bottom() - 6.0,
                            "Светлые пятна = отличия пикселей · усиление настраивается в панели справа",
                            1.0,
                        );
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
                    let (_, base) = fit_rect(full, tex_size(&shown.texture), 1.0);
                    let resp = ui.interact(full, ui.scope_id().with("single_pane"), Sense::click_and_drag());
                    view_a.handle_input(ui, &resp, full, base);
                    let draw_rect = view_draw_rect(full, base, &view_a);
                    paint_shot(ui, shown, draw_rect, full_uv(), full, loading_amount, clip_hi_on, clip_sh_on);
                    let (badge_text, badge_color) = if peek_b {
                        (format!("B · {} (отпусти Space для A)", shown.name), SLOT_B_COLOR)
                    } else {
                        (format!("A · {}", shown.name), SLOT_A_COLOR)
                    };
                    paint_chip_at(
                        ui.painter(),
                        full.min + Vec2::new(10.0, 10.0),
                        &badge_text,
                        Some(badge_color),
                        1.0,
                    );
                    if view_a.zoom > 1.02 {
                        paint_chip_at(
                            ui.painter(),
                            pos2(full.left() + 10.0, full.bottom() - 32.0),
                            &format!("{:.0}%", view_a.zoom * 100.0),
                            None,
                            1.0,
                        );
                    }
                    if self.color_probe && loading_amount < 0.01 {
                        hovered_hex = paint_color_probe(ui, full, draw_rect, full_uv(), pointer_pos, shown, if peek_b { "B" } else { "A" }, None);
                    }
                }
                _ => {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new(
                                "Нажми «Открыть» или перетащи 1–2 файла прямо в окно\nJPG · PNG · WEBP · TIFF · BMP · RAW (CR2 · CR3 · NEF · ARW · DNG и др.)",
                            )
                            .size(16.0)
                            .color(MUTED),
                        )
                    });
                }
            }

            self.view_a = view_a;
            self.view_b = view_b;
            if copy_requested {
                if let Some(hex) = hovered_hex {
                    ctx.copy_text(hex.clone());
                    self.status = format!("Цвет {hex} скопирован в буфер обмена");
                }
            }
        });

        if hovered_files > 0 {
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::unique("secondlook_drop_overlay"))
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
                        Stroke::new(2.5, ACCENT),
                        egui::StrokeKind::Inside,
                    );
                    p.text(
                        screen.center(),
                        egui::Align2::CENTER_CENTER,
                        "Отпусти: 1 файл — в A (с Shift в B), 2 файла — сразу в A и B",
                        FontId::proportional(20.0),
                        INK,
                    );
                });
        }

        if self.loading_fx.is_visible() {
            self.loading_fx.paint(&ctx);
        }
        if self.loading > 0
            || self.loading_fx.is_visible()
            || (hold_hi || hold_sh)
        {
            ctx.request_repaint();
        }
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

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("secondlook")
            .with_inner_size([1440.0, 900.0])
            .with_icon(branding::app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "secondlook",
        options,
        Box::new(move |cc| Ok(Box::new(SecondLookApp::new(cc, initial_paths.clone(), listener)))),
    )
}
