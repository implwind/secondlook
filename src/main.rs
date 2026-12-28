#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod branding;
mod glass;
mod glass_widgets;
mod i18n;
mod ios_widgets;
mod loading;
mod logging;
mod raw_support;
mod seg;
mod settings;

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
    ALERT, Feedback, INK, MUTED, accent, accent_ink_for, draw_analysis_card, draw_delta_panel,
    paint_histogram, set_accent,
};
use i18n::{tr, trf};
use settings::{AppSettings, Language};

const MAX_PREVIEW_SIDE: u32 = 2048;
const GRAY_MAX_SIDE: u32 = 1280;
const BLUR_PYRAMID_MAX_SIDE: u32 = 420;
const GLASS_BLUR_MAX_SIDE: u32 = 768;
const DIFF_MAX_SIDE: u32 = 1024;
const MAX_PARALLEL_DECODES: usize = 3;

const SLOT_A_COLOR: Color32 = Color32::from_rgb(0x7b, 0xa7, 0xf0);
const SLOT_B_COLOR: Color32 = Color32::from_rgb(0xa2, 0x84, 0xdb);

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
}

struct DecodedShot {
    name: String,
    original_size: (u32, u32),
    preview: RgbaImage,
    glass_blur: RgbaImage,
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

    let glass_blur = {
        let (gw, gh) = analysis::fit_within(
            preview.width(),
            preview.height(),
            GLASS_BLUR_MAX_SIDE,
            GLASS_BLUR_MAX_SIDE,
        );
        let small =
            image::imageops::resize(&preview, gw.max(1), gh.max(1), image::imageops::FilterType::Triangle);
        image::imageops::blur(&small, 1.8)
    };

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

fn ctx_menu_label_matches(lang: Language) -> bool {
    let key = ctx_menu_key(".jpg");
    match reg_command(&["query", &key, "/ve"]).output() {
        Ok(out) if out.status.success() => {
            String::from_utf8_lossy(&out.stdout).contains(tr(lang, "st_ctx_menu_label"))
        }
        _ => false,
    }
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
            return Err(format!("RegCreateKeyExW({prefix}) failed: код {rc}"));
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
        return Err(format!("RegCreateKeyExW({subkey}) failed: код {rc}"));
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
        return Err(format!("RegSetValueExW({subkey}) failed: код {rc2}"));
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
                "SystemFileAssociations\\{ext}\\shell\\secondlook"
            ));
            win_reg_set_string(&sub, "", menu_label)?;
            win_reg_set_string(&sub, "Icon", &icon_val)?;
            win_reg_set_string(&sub, "MultiSelectModel", "Player")?;
            win_reg_set_string(&format!("{sub}\\command"), "", &cmd_val)?;
        }
    } else {
        for ext in exts {
            let sub = hkcu_subkey(&format!(
                "SystemFileAssociations\\{ext}\\shell\\secondlook"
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
    glass_scroll: f32,
    glass_scroll_target: f32,
    glass_scroll_vel: f32,
    glass_content_h: f32,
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
            glass_scroll: 0.0,
            glass_scroll_target: 0.0,
            glass_scroll_vel: 0.0,
            glass_content_h: 950.0,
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
        u32,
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
    dock_btn_hover: [f32; 4],
    dock_btn_hover_vel: [f32; 4],
    dock_btn_rects: [Rect; 4],
    dock_ui_rects: Vec<Rect>,
    center_pane_rect: Option<Rect>,
    loupe_frames: Vec<(usize, Rect, Rect, Rect)>,
    loupe_on: bool,
    loupe_t: f32,
    loupe_vel: f32,
    loupe_mag_target: f32,
    loupe_mag_cur: f32,
    loupe_mag_vel: f32,
    loupe_panel_t: f32,
    loupe_panel_vel: f32,
    loupe_last_rgb: [u8; 3],
    blink_active: bool,
    blink_interval: f32,
    blink_timer: f32,
    blink_show_b: bool,
    blink_pop_t: f32,
    blink_pop_vel: f32,
    blink_pop_dismissed: bool,
    auto_wipe: bool,
    auto_wipe_phase: f32,
    ev_panel_open: bool,
    ev_panel_t: f32,
    ev_panel_vel: f32,
    ev_b_value: f32,
    ev_preview_tex: Option<(egui::TextureId, i32, TextureHandle)>,
    ev_in_flight: bool,
    ev_tx: Sender<(egui::TextureId, i32, RgbaImage)>,
    ev_rx: Receiver<(egui::TextureId, i32, RgbaImage)>,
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
    tex_override: Option<&TextureHandle>,
) {
    let nearest_on = nearest_on && loading_amount <= 0.001 && tex_override.is_none();
    let tex_id = if nearest_on {
        shot.texture_nearest.id()
    } else if let Some(t) = tex_override {
        t.id()
    } else {
        shot.texture.id()
    };
    let painter = ui.painter().with_clip_rect(clip_rect);
    painter.image(tex_id, draw_rect, uv, Color32::WHITE);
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
            Color32::from_rgba_unmultiplied(13, 14, 17, (210.0 * alpha) as u8),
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
    glass_scene: Option<&glass::GlassScene>,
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

    if glass::is_enabled() {
        glass::paint(
            &painter,
            card,
            glass_scene,
            egui::Id::unique("color_probe_card").with(main_label),
            1.0,
        );
    } else {
        painter.rect_filled(card, 8.0, Color32::from_rgba_unmultiplied(18, 19, 23, 244));
        painter.rect_stroke(
            card,
            8.0,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
            egui::StrokeKind::Inside,
        );
    }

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

fn apply_ev_rgba(src: &RgbaImage, ev: f32) -> RgbaImage {
    let mut lut = [0u8; 256];
    let gain = 2.0f32.powf(ev);
    for i in 0..256usize {
        let s = i as f32 / 255.0;
        let lin = if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) };
        let v = (lin * gain).clamp(0.0, 1.0);
        let out_s = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        lut[i] = (out_s * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    let mut out = src.clone();
    for px in out.pixels_mut() {
        px.0[0] = lut[px.0[0] as usize];
        px.0[1] = lut[px.0[1] as usize];
        px.0[2] = lut[px.0[2] as usize];
    }
    out
}

fn compute_diff_texture(
    ctx: &egui::Context,
    a: &Shot,
    b: &Shot,
    gain: f32,
) -> (TextureHandle, TextureHandle, Option<Arc<glass::GlassTexture>>) {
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
    let glass_tex = {
        let (gw, gh) = analysis::fit_within(w, h, GLASS_BLUR_MAX_SIDE, GLASS_BLUR_MAX_SIDE);
        let small =
            image::imageops::resize(&out, gw.max(1), gh.max(1), image::imageops::FilterType::Triangle);
        let blurred = image::imageops::blur(&small, 1.8);
        glass::GlassTexture::from_rgba(&blurred)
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
        });
        let (tx, rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let settings = AppSettings::load();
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
            dock_btn_hover: [0.0; 4],
            dock_btn_hover_vel: [0.0; 4],
            dock_btn_rects: [Rect::NOTHING; 4],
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
            loupe_last_rgb: [128, 128, 128],
            blink_active: false,
            blink_interval: 0.65,
            blink_timer: 0.0,
            blink_show_b: false,
            blink_pop_t: 0.0,
            blink_pop_vel: 0.0,
            blink_pop_dismissed: false,
            auto_wipe: false,
            auto_wipe_phase: 0.0,
            ev_panel_open: false,
            ev_panel_t: 0.0,
            ev_panel_vel: 0.0,
            ev_b_value: 0.0,
            ev_preview_tex: None,
            ev_in_flight: false,
            ev_tx,
            ev_rx,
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
        tip_resp.on_hover_text(tr(lang, "empty_tip_next"));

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
        self.in_flight_paths.push(path.clone());
        self.loading_fx.wake();
        let tx = self.tx.clone();
        let gate = self.gate.clone();
        let path_on_err = path.clone();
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
            self.spawn_decode(path, slot_second);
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
        if dt > 0.0 {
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
                    resp.on_hover_text(tip)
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


    fn morph_lerp(a: Rect, b: Rect, t: f32) -> Rect {
        Rect::from_min_max(
            pos2(a.min.x + (b.min.x - a.min.x) * t, a.min.y + (b.min.y - a.min.y) * t),
            pos2(a.max.x + (b.max.x - a.max.x) * t, a.max.y + (b.max.y - a.max.y) * t),
        )
    }

    fn toggle_blink_tool(&mut self) {
        if self.shot_a.is_none() || self.shot_b.is_none() {
            return;
        }
        self.blink_active = !self.blink_active;
        self.blink_timer = 0.0;
        if self.blink_active {
            self.blink_show_b = false;
            self.blink_pop_dismissed = false;
            self.loupe_on = false;
        }
    }

    fn toggle_loupe_tool(&mut self) {
        if self.shot_a.is_none() {
            return;
        }
        self.loupe_on = !self.loupe_on;
        if self.loupe_on {
            self.blink_active = false;
        }
    }

    fn toggle_autowipe_tool(&mut self) {
        if self.shot_a.is_none() || self.shot_b.is_none() {
            return;
        }
        if self.auto_wipe {
            self.auto_wipe = false;
            return;
        }
        self.compare_mode = true;
        self.compare_view = CompareView::Wipe;
        self.auto_wipe = true;
        let norm = ((self.wipe_pos - 0.5) / 0.40).clamp(-1.0, 1.0);
        self.auto_wipe_phase = norm.asin();
        self.blink_active = false;
    }

    fn poll_ev_results(&mut self, ctx: &egui::Context) {
        while let Ok((tex_id, key, rgba)) = self.ev_rx.try_recv() {
            self.ev_in_flight = false;
            let img = ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            );
            let handle = ctx.load_texture("secondlook_ev_preview", img, TextureOptions::LINEAR);
            self.ev_preview_tex = Some((tex_id, key, handle));
        }
    }

    fn ensure_ev_preview(&mut self, ctx: &egui::Context) {
        if self.ev_b_value.abs() <= 0.0005 {
            return;
        }
        let Some(b) = self.shot_b.as_ref() else {
            return;
        };
        let tex_id = b.texture.id();
        let key = (self.ev_b_value * 100.0).round() as i32;
        let have_current = self
            .ev_preview_tex
            .as_ref()
            .map(|(t, k, _)| *t == tex_id && *k == key)
            .unwrap_or(false);
        if have_current || self.ev_in_flight {
            return;
        }
        self.ev_in_flight = true;
        let rgba = b.rgba.clone();
        let ev = (key as f32) / 100.0;
        let tx = self.ev_tx.clone();
        thread::spawn(move || {
            let out = apply_ev_rgba(&rgba, ev);
            let _ = tx.send((tex_id, key, out));
        });
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn ev_texture_for(&self, shot: &Shot) -> Option<TextureHandle> {
        if self.ev_b_value.abs() <= 0.0005 {
            return None;
        }
        if let Some((tid, _, h)) = &self.ev_preview_tex {
            if *tid == shot.texture.id() {
                return Some(h.clone());
            }
        }
        None
    }

    fn paint_loupe(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        scene: Option<&glass::GlassScene>,
    ) {
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let pane_rect = self.center_pane_rect.unwrap_or_else(|| ctx.content_rect());
        let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
        let over_dock = pointer_pos
            .map(|p| self.dock_ui_rects.iter().any(|r| r.contains(p)))
            .unwrap_or(false);
        let want_visible = self.loupe_on
            && !self.settings_open
            && self.settings_dd.menu_anim < 0.05
            && pointer_pos
                .map(|p| pane_rect.contains(p) && !over_dock)
                .unwrap_or(false);

        step_dd_spring(
            &mut self.loupe_t,
            &mut self.loupe_vel,
            if want_visible { 1.0 } else { 0.0 },
            360.0,
            26.0,
            dt,
        );
        step_dd_spring(
            &mut self.loupe_mag_cur,
            &mut self.loupe_mag_vel,
            self.loupe_mag_target,
            280.0,
            25.0,
            dt,
        );

        if self.loupe_t < 0.012 {
            if !want_visible {
                self.loupe_t = 0.0;
                self.loupe_vel = 0.0;
            }
            if (self.loupe_t - if want_visible { 1.0 } else { 0.0 }).abs() > 0.005 {
                ctx.request_repaint();
            }
            return;
        }

        let Some(pos) = pointer_pos else { return; };
        let found = self
            .loupe_frames
            .iter()
            .find(|(_, dr, _, pr)| pr.contains(pos) && dr.contains(pos))
            .copied();
        let Some((slot, draw_rect, uv, pane_clip)) = found else {
            if (self.loupe_t - if want_visible { 1.0 } else { 0.0 }).abs() > 0.005 {
                ctx.request_repaint();
            }
            return;
        };
        let shot = if slot == 0 { self.shot_a.as_ref() } else { self.shot_b.as_ref() };
        let Some(shot) = shot else { return; };

        let fx = ((pos.x - draw_rect.min.x) / draw_rect.width()).clamp(0.0, 1.0);
        let fy = ((pos.y - draw_rect.min.y) / draw_rect.height()).clamp(0.0, 1.0);
        let u0 = uv.min.x + fx * uv.width();
        let v0 = uv.min.y + fy * uv.height();
        let rgb = sample_shot_rgb(shot, u0, v0);
        self.loupe_last_rgb = rgb;

        let t_raw = self.loupe_t.clamp(0.0, 1.0);
        let ease = t_raw * t_raw * (3.0 - 2.0 * t_raw);
        let r_img = 92.0 * (0.45 + 0.55 * ease);
        let r_ring = r_img + 13.0 * ease.max(0.3);
        let lc = pos;
        let screen = ctx.content_rect();
        let clip_all = pane_clip.intersect(pane_rect).intersect(screen);
        let layer_id = egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique("loupe_overlay_layer"),
        );

        let mag = self.loupe_mag_cur.clamp(1.0, 20.0);
        root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(clip_all),
            |ui| {
                ui.set_clip_rect(clip_all);
                let painter = ui.painter();

                let ring_rect = Rect::from_center_size(lc, Vec2::new(r_ring * 2.0, r_ring * 2.0));
                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(r_ring),
                        brightness: Some(1.12),
                        ..glass::ShapeOverrides::default()
                    };
                    painter.add(glass::make_shape_over(
                        ring_rect,
                        scene,
                        egui::Id::unique("loupe_glass_ring"),
                        ease,
                        over,
                    ));
                } else {
                    painter.circle_filled(
                        lc,
                        r_ring,
                        Color32::from_rgba_unmultiplied(20, 21, 26, (235.0 * ease) as u8),
                    );
                    painter.circle_stroke(
                        lc,
                        r_ring,
                        Stroke::new(1.4, accent().gamma_multiply(0.6 * ease)),
                    );
                }

                let mut mesh = egui::Mesh::with_texture(shot.texture.id());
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
                    let u = u0 + (dx / mag) / draw_rect.width().max(1.0) * uv.width();
                    let v = v0 + (dy / mag) / draw_rect.height().max(1.0) * uv.height();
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
                    Stroke::new(1.3, Color32::from_rgba_unmultiplied(255, 255, 255, (110.0 * ease) as u8)),
                );

                for (ox, oy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    let p_a = pos2(lc.x + ox * 5.5, lc.y + oy * 5.5);
                    let p_b = pos2(lc.x + ox * 11.5, lc.y + oy * 11.5);
                    painter.line_segment(
                        [p_a, p_b],
                        Stroke::new(2.6, Color32::from_rgba_unmultiplied(0, 0, 0, (170.0 * ease) as u8)),
                    );
                    painter.line_segment(
                        [p_a, p_b],
                        Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, (230.0 * ease) as u8)),
                    );
                }
            },
        );

        if (self.loupe_t - if want_visible { 1.0 } else { 0.0 }).abs() > 0.004
            || self.loupe_vel.abs() > 0.01
            || (self.loupe_mag_cur - self.loupe_mag_target).abs() > 0.005
            || self.loupe_mag_vel.abs() > 0.01
        {
            ctx.request_repaint();
        }
    }

    fn paint_tool_dock(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        lang: Language,
        scene: Option<&glass::GlassScene>,
    ) {
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let pane_rect = self.center_pane_rect.unwrap_or_else(|| ctx.content_rect());
        let has_shot = self.shot_a.is_some();
        let target_show = if has_shot { 1.0 } else { 0.0 };
        step_dd_spring(&mut self.dock_show, &mut self.dock_show_vel, target_show, 220.0, 24.0, dt);
        let show_t = self.dock_show.clamp(0.0, 1.0);

        let allow_interact = !self.settings_open && self.settings_dd.menu_anim < 0.05 && show_t > 0.6;

        if !has_shot && show_t < 0.01 {
            self.dock_ui_rects.clear();
            self.dock_show = 0.0;
            return;
        }

        let items = [
            tr(lang, "dock_blink"),
            tr(lang, "dock_autowipe"),
            tr(lang, "dock_loupe"),
            tr(lang, "dock_ev_b"),
        ];
        let tips = [
            tr(lang, "dock_blink_tip"),
            tr(lang, "dock_autowipe_tip"),
            tr(lang, "dock_loupe_tip"),
            tr(lang, "dock_ev_b_tip"),
        ];
        let font = FontId::proportional(12.0);
        let btn_h = 30.0f32;
        let dock_h = 40.0f32;
        let pad = 5.0f32;
        let gap = 5.0f32;
        let mut bw = [0.0f32; 4];
        for i in 0..4 {
            let tw = root_ui
                .painter()
                .layout_no_wrap(items[i].to_string(), font.clone(), INK)
                .size()
                .x;
            bw[i] = (tw + 24.0).ceil().max(54.0);
        }
        let total_w = pad * 2.0 + bw.iter().sum::<f32>() + gap * 3.0;
        let cx = pane_rect.center().x;
        let top_y = pane_rect.top() + 10.0 - (1.0 - show_t) * 48.0;
        let dock_rect = Rect::from_center_size(
            pos2(cx, top_y + dock_h * 0.5),
            Vec2::new(total_w, dock_h),
        );

        let mut btn_rects = [Rect::NOTHING; 4];
        let mut bx = dock_rect.left() + pad;
        for i in 0..4 {
            btn_rects[i] = Rect::from_min_size(
                pos2(bx, dock_rect.top() + pad),
                Vec2::new(bw[i], btn_h),
            );
            bx += bw[i] + gap;
        }
        self.dock_btn_rects = btn_rects;

        let ev_active_flag = self.ev_b_value.abs() > 0.0005 || self.ev_panel_open;
        let actives = [self.blink_active, self.auto_wipe, self.loupe_on, ev_active_flag];
        let enableds = [
            self.shot_a.is_some() && self.shot_b.is_some(),
            self.shot_a.is_some() && self.shot_b.is_some(),
            has_shot,
            self.shot_b.is_some(),
        ];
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
                    painter.add(glass::make_shape_over(
                        dock_rect,
                        scene,
                        egui::Id::unique("tool_dock_glass"),
                        alpha,
                        over,
                    ));
                } else {
                    painter.rect_filled(
                        dock_rect,
                        rad,
                        color_alpha_mul(Color32::from_rgb(24, 25, 31), alpha),
                    );
                    painter.rect_stroke(
                        dock_rect,
                        rad,
                        Stroke::new(1.0, color_alpha_mul(Color32::WHITE, 0.10 * alpha)),
                        egui::StrokeKind::Inside,
                    );
                }

                let mut clicked_idx: Option<usize> = None;
                for i in 0..4 {
                    let r = btn_rects[i];
                    let enabled = enableds[i];
                    let sense = if allow_interact && enabled { Sense::click() } else { Sense::hover() };
                    let id = egui::Id::unique("tool_dock_btn").with(i);
                    let resp = ui.interact(r, id, sense);
                    let hov = resp.hovered() && enabled && allow_interact;
                    let t_hov = if hov { 1.0 } else { 0.0 };
                    step_dd_spring(
                        &mut self.dock_btn_hover[i],
                        &mut self.dock_btn_hover_vel[i],
                        t_hov,
                        380.0,
                        28.0,
                        dt,
                    );
                    if (self.dock_btn_hover[i] - t_hov).abs() > 0.01 || self.dock_btn_hover_vel[i].abs() > 0.02 {
                        dock_busy = true;
                    }
                    let hov_c = self.dock_btn_hover[i].clamp(0.0, 1.0);

                    let btn_rad = r.height() * 0.5;
                    if actives[i] {
                        painter.rect_filled(r, btn_rad, accent().gamma_multiply(0.24 * alpha));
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

                    let resp = if hov { resp.on_hover_text(tips[i]) } else { resp };
                    if resp.clicked() {
                        clicked_idx = Some(i);
                    }
                }
                clicked_idx
            },
        );

        match out.inner {
            Some(0) => self.toggle_blink_tool(),
            Some(1) => self.toggle_autowipe_tool(),
            Some(2) => self.toggle_loupe_tool(),
            Some(3) => {
                self.ev_panel_open = !self.ev_panel_open;
            }
            _ => {}
        }

        let mut blockers = Vec::new();
        if has_shot && show_t > 0.15 {
            blockers.push(dock_rect);
        }
        if let Some(r) = self.paint_blink_popup(root_ui, ctx, lang, scene, layer_id, allow_interact) {
            blockers.push(r);
        }
        if let Some(r) = self.paint_loupe_popup(root_ui, ctx, lang, scene, layer_id, allow_interact) {
            blockers.push(r);
        }
        if let Some(r) = self.paint_ev_popup(root_ui, ctx, lang, scene, layer_id, allow_interact) {
            blockers.push(r);
        }
        self.dock_ui_rects = blockers;

        if dock_busy || (self.dock_show - target_show).abs() > 0.001 || self.dock_show_vel.abs() > 0.01 {
            ctx.request_repaint();
        }
    }

    fn paint_blink_popup(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        lang: Language,
        scene: Option<&glass::GlassScene>,
        layer_id: egui::LayerId,
        allow_interact: bool,
    ) -> Option<Rect> {
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let target = if self.blink_active
            && !self.blink_pop_dismissed
            && self.shot_a.is_some()
            && self.shot_b.is_some()
        {
            1.0
        } else {
            0.0
        };
        step_dd_spring(&mut self.blink_pop_t, &mut self.blink_pop_vel, target, 330.0, 28.0, dt);

        let t_cl = self.blink_pop_t.clamp(0.0, 1.05);
        if t_cl < 0.01 && target < 0.5 {
            self.blink_pop_t = 0.0;
            self.blink_pop_vel = 0.0;
            return None;
        }

        let screen = ctx.content_rect();
        let anchor = self.dock_btn_rects[0];
        let pw = 310.0f32;
        let ph = 96.0f32;
        let px0 = (anchor.center().x - pw * 0.5)
            .clamp(screen.left() + 12.0, (screen.right() - pw - 12.0).max(screen.left() + 12.0));
        let py0 = (anchor.bottom() + 12.0).min((screen.bottom() - ph - 12.0).max(screen.top() + 12.0));
        let full_target = Rect::from_min_size(pos2(px0, py0), Vec2::new(pw, ph));

        let tm = self.blink_pop_t.clamp(-0.04, 1.08);
        let cur = Self::morph_lerp(anchor, full_target, tm);
        let t_norm = t_cl.clamp(0.0, 1.0);
        let rad = anchor.height() * 0.5 * (1.0 - t_norm) + 15.0 * t_norm;
        let alpha = (t_cl * 1.5).clamp(0.0, 1.0);

        let mut close_clicked = false;
        root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(screen),
            |ui| {
                ui.set_clip_rect(screen);
                ui.spacing_mut().item_spacing.y = 0.0;
                let _blk = ui.interact(
                    cur,
                    egui::Id::unique("blink_pop_blocker"),
                    Sense::click_and_drag(),
                );
                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(rad),
                        brightness: Some(0.60),
                        ..glass::ShapeOverrides::default()
                    };
                    ui.painter().add(glass::make_shape_over(
                        cur,
                        scene,
                        egui::Id::unique("blink_pop_glass"),
                        alpha,
                        over,
                    ));
                } else {
                    ui.painter().rect_filled(
                        cur,
                        rad.min(cur.height() * 0.5),
                        color_alpha_mul(Color32::from_rgb(22, 23, 29), alpha),
                    );
                }

                if t_cl > 0.42 {
                    let content_a = ((t_cl - 0.42) / 0.58).clamp(0.0, 1.0);
                    let inner_w = full_target.width() - 24.0;
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(Rect::from_min_size(
                                full_target.min + Vec2::new(12.0, 10.0),
                                Vec2::new(inner_w, ph - 20.0),
                            ))
                            .layout(egui::Layout::top_down(egui::Align::Center)),
                        |ui| {
                            ui.set_clip_rect(cur.intersect(screen));
                            ui.spacing_mut().item_spacing.y = 0.0;

                            let hr = snap_center_rect(ui, inner_w, 18.0);
                            ui.painter().text(
                                pos2(full_target.center().x, hr.center().y),
                                egui::Align2::CENTER_CENTER,
                                tr(lang, "blink_title"),
                                FontId::proportional(12.0),
                                color_alpha_mul(Color32::WHITE, content_a),
                            );
                            if content_a > 0.15 {
                                let close_r = Rect::from_center_size(
                                    pos2(full_target.right() - 18.0, full_target.top() + 19.0),
                                    Vec2::splat(22.0),
                                );
                                let cr = ui.interact(
                                    close_r,
                                    egui::Id::unique("blink_pop_close"),
                                    if allow_interact { Sense::click() } else { Sense::hover() },
                                );
                                let xc = close_r.center();
                                let col = if cr.hovered() { INK } else { MUTED };
                                let st = Stroke::new(1.4, color_alpha_mul(col, content_a));
                                ui.painter().line_segment([pos2(xc.x - 4.0, xc.y - 4.0), pos2(xc.x + 4.0, xc.y + 4.0)], st);
                                ui.painter().line_segment([pos2(xc.x - 4.0, xc.y + 4.0), pos2(xc.x + 4.0, xc.y - 4.0)], st);
                                if cr.clicked() {
                                    close_clicked = true;
                                }
                            }

                            ui.add_space(8.0);
                            let sr = snap_center_rect(ui, inner_w, 26.0);
                            if content_a > 0.2 {
                                ios_widgets::ios_slider_at(
                                    ui,
                                    sr,
                                    egui::Id::unique("blink_tempo_slider"),
                                    &mut self.blink_interval,
                                    0.2,
                                    1.6,
                                    2,
                                );
                            }

                            ui.add_space(4.0);
                            let h2 = snap_center_rect(ui, inner_w, 16.0);
                            ui.painter().text(
                                pos2(full_target.center().x, h2.center().y),
                                egui::Align2::CENTER_CENTER,
                                tr(lang, "blink_hint"),
                                FontId::proportional(10.5),
                                color_alpha_mul(MUTED, content_a),
                            );
                        },
                    );
                }
            },
        );

        if close_clicked {
            self.blink_pop_dismissed = true;
        }
        if (self.blink_pop_t - target).abs() > 0.001 || self.blink_pop_vel.abs() > 0.01 {
            ctx.request_repaint();
        }

        Some(cur)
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
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let target = if self.loupe_on { 1.0 } else { 0.0 };
        step_dd_spring(&mut self.loupe_panel_t, &mut self.loupe_panel_vel, target, 330.0, 28.0, dt);

        let t_cl = self.loupe_panel_t.clamp(0.0, 1.05);
        if t_cl < 0.01 && target < 0.5 {
            self.loupe_panel_t = 0.0;
            self.loupe_panel_vel = 0.0;
            return None;
        }

        let screen = ctx.content_rect();
        let anchor = self.dock_btn_rects[2];
        let pw = 316.0f32;
        let ph = 104.0f32;
        let px0 = (anchor.center().x - pw * 0.5)
            .clamp(screen.left() + 12.0, (screen.right() - pw - 12.0).max(screen.left() + 12.0));
        let py0 = (anchor.bottom() + 12.0).min((screen.bottom() - ph - 12.0).max(screen.top() + 12.0));
        let full_target = Rect::from_min_size(pos2(px0, py0), Vec2::new(pw, ph));

        let tm = self.loupe_panel_t.clamp(-0.04, 1.08);
        let cur = Self::morph_lerp(anchor, full_target, tm);
        let t_norm = t_cl.clamp(0.0, 1.0);
        let rad = anchor.height() * 0.5 * (1.0 - t_norm) + 15.0 * t_norm;
        let alpha = (t_cl * 1.5).clamp(0.0, 1.0);
        let rgb = self.loupe_last_rgb;

        let mut close_clicked = false;
        root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(screen),
            |ui| {
                ui.set_clip_rect(screen);
                ui.spacing_mut().item_spacing.y = 0.0;
                let _blk = ui.interact(
                    cur,
                    egui::Id::unique("loupe_pop_blocker"),
                    Sense::click_and_drag(),
                );
                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(rad),
                        brightness: Some(0.60),
                        ..glass::ShapeOverrides::default()
                    };
                    ui.painter().add(glass::make_shape_over(
                        cur,
                        scene,
                        egui::Id::unique("loupe_pop_glass"),
                        alpha,
                        over,
                    ));
                } else {
                    ui.painter().rect_filled(
                        cur,
                        rad.min(cur.height() * 0.5),
                        color_alpha_mul(Color32::from_rgb(22, 23, 29), alpha),
                    );
                }

                if t_cl > 0.42 {
                    let content_a = ((t_cl - 0.42) / 0.58).clamp(0.0, 1.0);
                    let inner_w = full_target.width() - 24.0;
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(Rect::from_min_size(
                                full_target.min + Vec2::new(12.0, 10.0),
                                Vec2::new(inner_w, ph - 20.0),
                            ))
                            .layout(egui::Layout::top_down(egui::Align::Center)),
                        |ui| {
                            ui.set_clip_rect(cur.intersect(screen));
                            ui.spacing_mut().item_spacing.y = 0.0;

                            let hr = snap_center_rect(ui, inner_w, 18.0);
                            ui.painter().text(
                                pos2(full_target.center().x, hr.center().y),
                                egui::Align2::CENTER_CENTER,
                                tr(lang, "dock_loupe"),
                                FontId::proportional(12.0),
                                color_alpha_mul(Color32::WHITE, content_a),
                            );
                            if content_a > 0.15 {
                                let close_r = Rect::from_center_size(
                                    pos2(full_target.right() - 18.0, full_target.top() + 19.0),
                                    Vec2::splat(22.0),
                                );
                                let cr = ui.interact(
                                    close_r,
                                    egui::Id::unique("loupe_pop_close"),
                                    if allow_interact { Sense::click() } else { Sense::hover() },
                                );
                                let xc = close_r.center();
                                let col = if cr.hovered() { INK } else { MUTED };
                                let st = Stroke::new(1.4, color_alpha_mul(col, content_a));
                                ui.painter().line_segment([pos2(xc.x - 4.0, xc.y - 4.0), pos2(xc.x + 4.0, xc.y + 4.0)], st);
                                ui.painter().line_segment([pos2(xc.x - 4.0, xc.y + 4.0), pos2(xc.x + 4.0, xc.y - 4.0)], st);
                                if cr.clicked() {
                                    close_clicked = true;
                                }
                            }

                            ui.add_space(8.0);
                            let sr = snap_center_rect(ui, inner_w, 26.0);
                            if content_a > 0.2 {
                                ios_widgets::ios_slider_at(
                                    ui,
                                    sr,
                                    egui::Id::unique("loupe_mag_slider"),
                                    &mut self.loupe_mag_target,
                                    2.0,
                                    12.0,
                                    1,
                                );
                            }

                            ui.add_space(8.0);
                            let rr = snap_center_rect(ui, inner_w, 24.0);
                            let sw = Rect::from_center_size(
                                pos2(rr.left() + 12.0, rr.center().y),
                                Vec2::splat(20.0),
                            );
                            ui.painter().rect_filled(
                                sw,
                                5.0,
                                Color32::from_rgba_unmultiplied(
                                    rgb[0],
                                    rgb[1],
                                    rgb[2],
                                    (255.0 * content_a) as u8,
                                ),
                            );
                            ui.painter().rect_stroke(
                                sw,
                                5.0,
                                Stroke::new(1.0, color_alpha_mul(Color32::WHITE, 0.35 * content_a)),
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
                                color_alpha_mul(INK, content_a),
                            );
                        },
                    );
                }
            },
        );

        if close_clicked {
            self.loupe_on = false;
        }
        if (self.loupe_panel_t - target).abs() > 0.001 || self.loupe_panel_vel.abs() > 0.01 {
            ctx.request_repaint();
        }

        Some(cur)
    }

    fn paint_ev_popup(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        lang: Language,
        scene: Option<&glass::GlassScene>,
        layer_id: egui::LayerId,
        allow_interact: bool,
    ) -> Option<Rect> {
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let target = if self.ev_panel_open && self.shot_b.is_some() { 1.0 } else { 0.0 };
        step_dd_spring(&mut self.ev_panel_t, &mut self.ev_panel_vel, target, 330.0, 28.0, dt);

        let t_cl = self.ev_panel_t.clamp(0.0, 1.05);
        if t_cl < 0.01 && target < 0.5 {
            self.ev_panel_t = 0.0;
            self.ev_panel_vel = 0.0;
            return None;
        }

        let screen = ctx.content_rect();
        let anchor = self.dock_btn_rects[3];
        let pw = 396.0f32;
        let ph = 114.0f32;
        let px0 = (anchor.center().x - pw * 0.5)
            .clamp(screen.left() + 12.0, (screen.right() - pw - 12.0).max(screen.left() + 12.0));
        let py0 = (anchor.bottom() + 12.0).min((screen.bottom() - ph - 12.0).max(screen.top() + 12.0));
        let full_target = Rect::from_min_size(pos2(px0, py0), Vec2::new(pw, ph));

        let tm = self.ev_panel_t.clamp(-0.04, 1.08);
        let cur = Self::morph_lerp(anchor, full_target, tm);
        let t_norm = t_cl.clamp(0.0, 1.0);
        let rad = anchor.height() * 0.5 * (1.0 - t_norm) + 16.0 * t_norm;
        let alpha = (t_cl * 1.5).clamp(0.0, 1.0);

        let mut close_clicked = false;
        root_ui.scope_builder(
            egui::UiBuilder::new().layer_id(layer_id).max_rect(screen),
            |ui| {
                ui.set_clip_rect(screen);
                ui.spacing_mut().item_spacing.y = 0.0;
                let _blk = ui.interact(
                    cur,
                    egui::Id::unique("ev_pop_blocker"),
                    Sense::click_and_drag(),
                );
                if glass::is_enabled() {
                    let over = glass::ShapeOverrides {
                        radius: Some(rad),
                        brightness: Some(0.60),
                        ..glass::ShapeOverrides::default()
                    };
                    ui.painter().add(glass::make_shape_over(
                        cur,
                        scene,
                        egui::Id::unique("ev_pop_glass"),
                        alpha,
                        over,
                    ));
                } else {
                    ui.painter().rect_filled(
                        cur,
                        rad.min(cur.height() * 0.5),
                        color_alpha_mul(Color32::from_rgb(22, 23, 29), alpha),
                    );
                }

                if t_cl > 0.42 {
                    let content_a = ((t_cl - 0.42) / 0.58).clamp(0.0, 1.0);
                    let inner_w = full_target.width() - 24.0;
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(Rect::from_min_size(
                                full_target.min + Vec2::new(12.0, 10.0),
                                Vec2::new(inner_w, ph - 20.0),
                            ))
                            .layout(egui::Layout::top_down(egui::Align::Center)),
                        |ui| {
                            ui.set_clip_rect(cur.intersect(screen));
                            ui.spacing_mut().item_spacing.y = 0.0;

                            let hr = snap_center_rect(ui, inner_w, 18.0);
                            ui.painter().text(
                                pos2(full_target.center().x, hr.center().y),
                                egui::Align2::CENTER_CENTER,
                                tr(lang, "ev_title"),
                                FontId::proportional(12.0),
                                color_alpha_mul(Color32::WHITE, content_a),
                            );
                            if content_a > 0.15 {
                                let close_r = Rect::from_center_size(
                                    pos2(full_target.right() - 18.0, full_target.top() + 19.0),
                                    Vec2::splat(22.0),
                                );
                                let cr = ui.interact(
                                    close_r,
                                    egui::Id::unique("ev_pop_close"),
                                    if allow_interact { Sense::click() } else { Sense::hover() },
                                );
                                let xc = close_r.center();
                                let col = if cr.hovered() { INK } else { MUTED };
                                let st = Stroke::new(1.4, color_alpha_mul(col, content_a));
                                ui.painter().line_segment([pos2(xc.x - 4.0, xc.y - 4.0), pos2(xc.x + 4.0, xc.y + 4.0)], st);
                                ui.painter().line_segment([pos2(xc.x - 4.0, xc.y + 4.0), pos2(xc.x + 4.0, xc.y - 4.0)], st);
                                if cr.clicked() {
                                    close_clicked = true;
                                }
                            }

                            ui.add_space(8.0);
                            let sr = snap_center_rect(ui, inner_w, 26.0);
                            if content_a > 0.2 {
                                ios_widgets::ios_slider_at(
                                    ui,
                                    sr,
                                    egui::Id::unique("ev_b_slider"),
                                    &mut self.ev_b_value,
                                    -2.0,
                                    2.0,
                                    2,
                                );
                            }

                            ui.add_space(10.0);
                            let row_r = Rect::from_min_size(
                                ui.available_rect_before_wrap().min,
                                Vec2::new(inner_w, 32.0),
                            );
                            ui.allocate_rect(row_r, Sense::hover());
                            let r1 = Rect::from_min_max(row_r.min, pos2(row_r.center().x - 5.0, row_r.bottom()));
                            let r2 = Rect::from_min_max(pos2(row_r.center().x + 5.0, row_r.top()), row_r.max);

                            let o1 = ui.scope_builder(egui::UiBuilder::new().max_rect(r1), |ui| {
                                glass_widgets::glass_button(
                                    ui,
                                    r1.width(),
                                    32.0,
                                    egui::Id::unique("ev_match_a_btn"),
                                    tr(lang, "ev_match_a"),
                                    scene,
                                    true,
                                    false,
                                )
                            });
                            let o2 = ui.scope_builder(egui::UiBuilder::new().max_rect(r2), |ui| {
                                glass_widgets::glass_button(
                                    ui,
                                    r2.width(),
                                    32.0,
                                    egui::Id::unique("ev_reset_btn"),
                                    tr(lang, "ev_reset"),
                                    scene,
                                    false,
                                    false,
                                )
                            });

                            if o1.inner.clicked() {
                                if let (Some(a), Some(b)) = (&self.shot_a, &self.shot_b) {
                                    self.ev_b_value = (a.feedback.ev_offset() - b.feedback.ev_offset())
                                        .clamp(-2.0, 2.0);
                                }
                            }
                            if o2.inner.clicked() {
                                self.ev_b_value = 0.0;
                            }
                        },
                    );
                }
            },
        );

        if close_clicked {
            self.ev_panel_open = false;
        }
        if (self.ev_panel_t - target).abs() > 0.001 || self.ev_panel_vel.abs() > 0.01 {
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
        if !self.compare_mode || self.shot_a.is_none() || self.shot_b.is_none() {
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

        let steps = ((dt * 240.0).ceil() as usize).clamp(1, 16);
        let hstep = dt / steps as f32;
        for _ in 0..steps {
            let a = -170.0 * (self.bottom_tab_t - target) - 22.0 * self.bottom_tab_vel;
            self.bottom_tab_vel += a * hstep;
            self.bottom_tab_t += self.bottom_tab_vel * hstep;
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
                        ..glass::ShapeOverrides::default()
                    };
                    painter.add(glass::make_shape_over(
                        pill_rect,
                        scene,
                        egui::Id::unique("bottom_tab_glass"),
                        1.0,
                        over,
                    ));
                    painter.rect_stroke(
                        pill_rect.shrink(0.5),
                        rad,
                        Stroke::new(1.0, accent().gamma_multiply(if hovered { 0.6 } else { 0.28 })),
                        egui::StrokeKind::Inside,
                    );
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
                let resp = if hovered { resp.on_hover_text(tip) } else { resp };
                (resp.clicked(), hovered)
            },
        );

        step_dd_spring(
            &mut self.bottom_tab_hover,
            &mut self.bottom_tab_hover_vel,
            if out.inner.1 { 1.0 } else { 0.0 },
            380.0,
            28.0,
            dt,
        );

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
        scene: Option<&glass::GlassScene>,
        lang: Language,
    ) {
        let dt = root_ui.input(|i| i.stable_dt).min(0.05);
        let target = if self.settings_open { 1.0 } else { 0.0 };
        step_dd_spring(&mut self.settings_dd.btn_anim, &mut self.settings_dd.btn_vel, target, 265.0, 23.5, dt);

        let screen = root_ui.ctx().content_rect();
        let home = self.settings_dd.btn_rect.unwrap_or_else(|| {
            Rect::from_center_size(pos2(screen.right() - 60.0, screen.top() + 18.0), Vec2::new(100.0, 26.0))
        });

        let label_set = tr(lang, "settings");
        let label_back = tr(lang, "back_btn");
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

        let layer_id = egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("settings_dropdown_overlay_layer"),
        );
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
                        ..glass::ShapeOverrides::default()
                    };
                    painter.add(glass::make_shape_over(
                        rect,
                        scene,
                        egui::Id::unique("settings_morph_btn_glass"),
                        1.0,
                        over,
                    ));
                    let rim_a = (0.22 * sc + if hovered { 0.22 } else { 0.0 }).min(0.55);
                    if rim_a > 0.01 {
                        painter.rect_stroke(
                            rect.shrink(0.6),
                            radius,
                            Stroke::new(1.1, accent().gamma_multiply(rim_a)),
                            egui::StrokeKind::Inside,
                        );
                    }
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
                let resp = if hovered { resp.on_hover_text(tip) } else { resp };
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

    fn paint_settings_backdrop(&mut self, root_ui: &mut egui::Ui, scene: Option<&glass::GlassScene>) {
        let dt = root_ui.input(|i| i.stable_dt).min(0.05);

        if self.settings_open && !self.settings_dd.prev_open {
            self.settings_dd.cat_open = [true; 5];
            self.settings_dd.menu_time = 0.0;
            self.settings_dd.glass_scroll_target = 0.0;
            self.settings_dd.glass_scroll = 0.0;
        }
        self.settings_dd.prev_open = self.settings_open;
        if self.settings_open {
            self.settings_dd.menu_time += dt;
        }

        let target_menu = if self.settings_open { 1.0 } else { 0.0 };
        step_dd_spring(&mut self.settings_dd.menu_anim, &mut self.settings_dd.menu_vel, target_menu, 250.0, 28.0, dt);

        let amt = self.settings_dd.menu_anim.clamp(0.0, 1.0);
        if amt > 0.002 {
            let screen = root_ui.ctx().content_rect();
            let layer_id = egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("settings_backdrop_fx_layer"),
            );
            root_ui.scope_builder(
                egui::UiBuilder::new().layer_id(layer_id).max_rect(screen),
                |ui| {
                    ui.set_clip_rect(screen);
                    glass::paint_backdrop_fx(
                        ui.painter(),
                        screen,
                        scene,
                        egui::Id::unique("settings_backdrop_fx_shape"),
                        amt,
                        26.0,
                    );
                },
            );
            root_ui.ctx().request_repaint();
        } else if !self.settings_open && self.settings_dd.menu_anim != 0.0 {
            self.settings_dd.menu_anim = 0.0;
            self.settings_dd.menu_vel = 0.0;
        }
    }

    fn paint_settings(&mut self, root_ui: &mut egui::Ui, ctx: &egui::Context, scene: Option<&glass::GlassScene>) {
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let vis = self.settings_dd.menu_anim.clamp(0.0, 1.0);
        let target_menu = if self.settings_open { 1.0 } else { 0.0 };

        for i in 0..5 {
            let cascade_ready = !self.settings_open || self.settings_dd.menu_time >= i as f32 * 0.03;
            let want_open = self.settings_open && self.settings_dd.cat_open[i] && cascade_ready;
            let target_o = if want_open { 1.0 } else { 0.0 };
            step_dd_spring(
                &mut self.settings_dd.open_anim[i],
                &mut self.settings_dd.open_vel[i],
                target_o,
                330.0,
                27.0,
                dt,
            );
        }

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
        let area = Rect::from_min_max(
            pos2(screen.left() + 32.0, screen.top() + 64.0),
            pos2(
                (screen.right() - 32.0).max(screen.left() + 240.0),
                (screen.bottom() - 28.0).max(screen.top() + 280.0),
            ),
        );

        let lang_now = self.settings.language;
        let labels = [
            tr(lang_now, "dd_language"),
            tr(lang_now, "dd_mode"),
            tr(lang_now, "dd_glass"),
            tr(lang_now, "dd_explorer"),
            tr(lang_now, "dd_tools"),
        ];

        const HEADER_H: f32 = 36.0;
        const COLLAPSED_H: f32 = 38.0;

        let col_w = (((area.width() - 48.0) / 3.0).min(480.0)).max(180.0);
        let inner_w = (col_w - 24.0).max(100.0);

        let desc_h_mode = desc_wrapped_height(root_ui, lang_now, inner_w - 16.0, 11.5);
        let mut body_h = [0.0f32; 5];
        body_h[0] = 36.0;
        body_h[1] = 38.0 + 8.0 + desc_h_mode;

        let ctx_note = self.note.as_ref().filter(|n| {
            matches!(n, SettingsNote::CtxAdded | SettingsNote::CtxRemoved | SettingsNote::CtxError(_))
        });
        let ctx_note_h = note_slot_height(root_ui, lang_now, inner_w, false, ctx_note, 11.5);
        body_h[3] = 18.0 + 8.0 + 32.0 + 6.0 + ctx_note_h;

        let confirming = self.confirm_delete_until.is_some();
        let tools_note = self.note.as_ref().filter(|n| {
            !matches!(n, SettingsNote::CtxAdded | SettingsNote::CtxRemoved | SettingsNote::CtxError(_))
        });
        let tools_note_h = note_slot_height(root_ui, lang_now, inner_w, confirming, tools_note, 11.5);
        body_h[4] = 144.0 + tools_note_h;

        let mut full_hs = [0.0f32; 5];
        full_hs[0] = 54.0 + body_h[0];
        full_hs[1] = 54.0 + body_h[1];
        if self.settings.glass.enabled {
            full_hs[2] = area.height().max(300.0);
        } else {
            let hint_h = desc_wrapped_height_font(root_ui, lang_now, inner_w - 16.0, "glass_off_hint", 11.5);
            full_hs[2] = 176.0 + hint_h;
        }
        full_hs[3] = 54.0 + body_h[3];
        full_hs[4] = 54.0 + body_h[4];

        let mut cur_hs = [0.0f32; 5];
        let mut panel_busy = false;
        for i in 0..5 {
            let base_h = COLLAPSED_H + (full_hs[i] - COLLAPSED_H) * self.settings_dd.open_anim[i].max(0.0);
            let target_ph = base_h * vis;
            step_dd_spring(
                &mut self.settings_dd.panel_h[i],
                &mut self.settings_dd.panel_h_vel[i],
                target_ph,
                340.0,
                31.0,
                dt,
            );
            cur_hs[i] = self.settings_dd.panel_h[i];
            if (self.settings_dd.panel_h[i] - target_ph).abs() > 0.4 || self.settings_dd.panel_h_vel[i].abs() > 2.0 {
                panel_busy = true;
            }
        }

        let menu_busy = (self.settings_dd.menu_anim - target_menu).abs() > 0.001
            || self.settings_dd.menu_vel.abs() > 0.01
            || (0..5).any(|i| {
                self.settings_dd.open_vel[i].abs() > 0.01
                    || (self.settings_dd.open_anim[i] - if self.settings_open && self.settings_dd.cat_open[i] { 1.0 } else { 0.0 }).abs() > 0.001
            });
        let any_anim = menu_busy || panel_busy;

        let layer_id = egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("settings_dropdown_overlay_layer"),
        );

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

                let col_x = [
                    area.left(),
                    area.center().x - col_w * 0.5,
                    area.right() - col_w,
                ];

                let mut positions = [pos2(0.0, 0.0); 5];
                positions[0] = pos2(col_x[0], area.top());
                positions[3] = pos2(col_x[2], area.top());
                positions[2] = pos2(col_x[1], area.top());

                let y1_des = area.bottom() - cur_hs[1];
                let y1_min = positions[0].y + cur_hs[0] + 14.0;
                positions[1] = pos2(col_x[0], y1_des.max(y1_min));

                let y4_des = area.bottom() - cur_hs[4];
                let y4_min = positions[3].y + cur_hs[3] + 14.0;
                positions[4] = pos2(col_x[2], y4_des.max(y4_min));

                for &i in &[0usize, 3, 1, 4, 2] {
                    let h_vis = cur_hs[i];
                    if h_vis < 1.5 || vis < 0.01 {
                        continue;
                    }
                    let oa = self.settings_dd.open_anim[i].clamp(0.0, 1.0);
                    let alpha = vis.clamp(0.0, 1.0);
                    let is_bottom_anchored = i == 1 || i == 4;
                    let enter_dy = (1.0 - vis) * if is_bottom_anchored { 22.0 } else { -22.0 };
                    let enter_dx = (1.0 - vis) * if i == 0 || i == 1 { -16.0 } else if i == 3 || i == 4 { 16.0 } else { 0.0 };
                    let px = positions[i].x + enter_dx;
                    let py = positions[i].y + enter_dy;
                    let max_h_avail = (screen.bottom() - py - 4.0).max(8.0);
                    let cur_h = h_vis.min(max_h_avail);
                    if cur_h < 1.0 {
                        continue;
                    }

                    let panel_w = col_w.min((screen.right() - px - 4.0).max(40.0));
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
                                ui.painter().add(glass::make_shape_over(
                                    panel_rect,
                                    scene,
                                    glass_id,
                                    alpha,
                                    over,
                                ));
                            } else {
                                let rad = 12.0f32.min(cur_h * 0.5);
                                ui.painter().rect_filled(
                                    panel_rect,
                                    rad,
                                    Color32::from_rgba_unmultiplied(23, 24, 29, (248.0 * alpha) as u8),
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
                                        pos2(panel_rect.left() + 14.0, div_y),
                                        pos2(panel_rect.right() - 14.0, div_y),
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
                                let full_rect = Rect::from_min_size(
                                    pos2(panel_rect.left() + 12.0, content_top),
                                    Vec2::new(inner_w, (body_h[i] + 40.0).max(content_clip.height())),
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
                                            let picked = glass_widgets::glass_seg_2(
                                                ui,
                                                inner_w - 20.0,
                                                36.0,
                                                egui::Id::unique("settings_seg_lang"),
                                                ["Русский", "English"],
                                                cur_idx,
                                                scene,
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
                                            let prev_anim = self.settings.beautiful_animations;
                                            let cur_idx = if self.settings.beautiful_animations { 0 } else { 1 };
                                            if let Some(p) = glass_widgets::glass_seg_2(
                                                ui,
                                                inner_w - 12.0,
                                                38.0,
                                                egui::Id::unique("settings_seg_mode"),
                                                [tr(lang, "mode_beautiful"), tr(lang, "mode_perf")],
                                                cur_idx,
                                                scene,
                                            ) {
                                                self.settings.beautiful_animations = p == 0;
                                            }
                                            if prev_anim != self.settings.beautiful_animations {
                                                self.save_settings();
                                                if !self.settings.beautiful_animations {
                                                    self.splash_done = true;
                                                }
                                                logging::log(&format!("beautiful_animations set to {}", self.settings.beautiful_animations));
                                            }
                                            ui.add_space(8.0);
                                            let mode_desc = if self.settings.beautiful_animations {
                                                "mode_beautiful_desc"
                                            } else {
                                                "mode_perf_desc"
                                            };
                                            let dr = snap_center_rect(ui, inner_w - 16.0, desc_h_mode);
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
                                        2 => {
                                            let lang = self.settings.language;
                                            if accent_section_widgets(ui, lang, inner_w, &mut self.settings.accent_color) {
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
                                            ui.add_space(12.0);
                                            let r = snap_center_rect(ui, inner_w, 20.0);
                                            ui.put(
                                                r,
                                                egui::Label::new(
                                                    egui::RichText::new(tr(lang, "glass_section"))
                                                        .size(12.0)
                                                        .color(Color32::WHITE)
                                                        .strong(),
                                                )
                                                .truncate()
                                                .halign(egui::Align::Center),
                                            );
                                            ui.add_space(4.0);
                                            let mut glass_dirty = false;
                                            if ios_widgets::ios_toggle_centered(
                                                ui,
                                                egui::Id::unique("settings_dd_glass_toggle"),
                                                tr(lang, "glass_enable_cb"),
                                                tr(lang, "glass_cb_tip"),
                                                inner_w,
                                                &mut self.settings.glass.enabled,
                                            ) {
                                                glass_dirty = true;
                                            }
                                            if self.settings.glass.enabled {
                                                ui.add_space(8.0);
                                                if glass_widgets::glass_button(
                                                    ui,
                                                    inner_w - 40.0,
                                                    32.0,
                                                    egui::Id::unique("settings_glass_reset_btn"),
                                                    tr(lang, "glass_reset_btn"),
                                                    scene,
                                                    false,
                                                    false,
                                                )
                                                .on_hover_text(tr(lang, "glass_reset_tip"))
                                                .clicked()
                                                {
                                                    let en = self.settings.glass.enabled;
                                                    self.settings.glass = settings::GlassParams::default();
                                                    self.settings.glass.enabled = en;
                                                    glass_dirty = true;
                                                }
                                                ui.add_space(8.0);
                                                let scroll_h = (full_hs[2] - 220.0).max(120.0);
                                                let avail_sv = ui.available_rect_before_wrap();
                                                let sv_rect = Rect::from_min_size(
                                                    pos2(avail_sv.left(), avail_sv.top()),
                                                    Vec2::new(avail_sv.width(), scroll_h),
                                                );
                                                ui.allocate_rect(sv_rect, Sense::hover());
                                                let sv_vis = sv_rect.intersect(panel_rect).intersect(screen).intersect(content_clip);

                                                let max_scroll = (self.settings_dd.glass_content_h - sv_vis.height()).max(0.0);
                                                self.settings_dd.glass_scroll_target = self.settings_dd.glass_scroll_target.clamp(0.0, max_scroll);
                                                self.settings_dd.glass_scroll = self.settings_dd.glass_scroll.clamp(0.0, max_scroll.max(0.0));

                                                let wheel_dy = ui.input(|i| {
                                                    let hp = i.pointer.hover_pos();
                                                    if let Some(p) = hp {
                                                        if sv_vis.contains(p) {
                                                            return i.smooth_scroll_delta().y;
                                                        }
                                                    }
                                                    0.0
                                                });
                                                if wheel_dy.abs() > 0.01 {
                                                    self.settings_dd.glass_scroll_target = (self.settings_dd.glass_scroll_target - wheel_dy).clamp(0.0, max_scroll);
                                                }

                                                step_dd_spring(
                                                    &mut self.settings_dd.glass_scroll,
                                                    &mut self.settings_dd.glass_scroll_vel,
                                                    self.settings_dd.glass_scroll_target,
                                                    230.0,
                                                    28.0,
                                                    dt,
                                                );
                                                if (self.settings_dd.glass_scroll - self.settings_dd.glass_scroll_target).abs() > 0.05
                                                    || self.settings_dd.glass_scroll_vel.abs() > 0.5
                                                {
                                                    ctx.request_repaint();
                                                }

                                                if sv_vis.height() > 4.0 {
                                                    let gw = (inner_w - 16.0).max(100.0);
                                                    let content_top = sv_rect.top() - self.settings_dd.glass_scroll;
                                                    let content_rect = Rect::from_min_size(
                                                        pos2(sv_rect.left() + 2.0, content_top),
                                                        Vec2::new(gw, self.settings_dd.glass_content_h.max(500.0)),
                                                    );
                                                    let sresp = ui.scope_builder(
                                                        egui::UiBuilder::new()
                                                            .max_rect(content_rect)
                                                            .layout(egui::Layout::top_down(egui::Align::Min)),
                                                        |ui| {
                                                            ui.set_clip_rect(sv_vis);
                                                            ui.spacing_mut().item_spacing.y = 0.0;
                                                            if glass_params_widgets(ui, lang, gw, &mut self.settings.glass) {
                                                                glass_dirty = true;
                                                            }
                                                        },
                                                    );
                                                    let measured_h = sresp.response.rect.height();
                                                    if measured_h > 200.0 {
                                                        self.settings_dd.glass_content_h = measured_h;
                                                    }

                                                    if max_scroll > 1.0 {
                                                        let sb_h = sv_vis.height();
                                                        let thumb_h = (sb_h / self.settings_dd.glass_content_h.max(1.0) * sb_h).max(26.0).min(sb_h);
                                                        let frac = (self.settings_dd.glass_scroll / max_scroll).clamp(0.0, 1.0);
                                                        let ty0 = sv_vis.top() + frac * (sb_h - thumb_h);
                                                        let bar_rect = Rect::from_min_max(
                                                            pos2(sv_rect.right() - 4.0, ty0),
                                                            pos2(sv_rect.right() - 1.0, ty0 + thumb_h),
                                                        );
                                                        let ac = accent();
                                                        ui.painter().with_clip_rect(sv_vis).rect_filled(
                                                            bar_rect,
                                                            1.5,
                                                            Color32::from_rgba_unmultiplied(ac.r(), ac.g(), ac.b(), 135),
                                                        );
                                                    }
                                                }
                                            } else {
                                                ui.add_space(6.0);
                                                let hint_h = desc_wrapped_height_font(ui, lang, inner_w - 16.0, "glass_off_hint", 11.5);
                                                let hr = snap_center_rect(ui, inner_w - 16.0, hint_h);
                                                ui.put(
                                                    hr,
                                                    egui::Label::new(
                                                        egui::RichText::new(tr(lang, "glass_off_hint"))
                                                            .size(11.5)
                                                            .color(MUTED),
                                                    )
                                                    .wrap()
                                                    .halign(egui::Align::Center),
                                                );
                                            }
                                            if glass_dirty {
                                                glass::sync_params(&self.settings.glass);
                                                self.save_settings();
                                                ctx.request_repaint();
                                            }
                                        }
                                        3 => {
                                            let lang = self.settings.language;
                                            let r = snap_center_rect(ui, inner_w, 18.0);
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
                                            if glass_widgets::glass_button(
                                                ui,
                                                inner_w - 40.0,
                                                32.0,
                                                egui::Id::unique("settings_ctx_menu_btn"),
                                                ctx_btn_text,
                                                scene,
                                                !self.ctx_menu_registered,
                                                false,
                                            )
                                            .on_hover_text(tr(lang, "ctx_tip"))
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
                                            let note_h = note_slot_height(ui, lang, inner_w, false, ctx_note, 11.5);
                                            let nr = snap_center_rect(ui, inner_w, note_h);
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
                                            if glass_widgets::glass_button(
                                                ui,
                                                inner_w - 40.0,
                                                32.0,
                                                egui::Id::unique("settings_open_logs_btn"),
                                                tr(lang, "open_logs_btn"),
                                                scene,
                                                false,
                                                false,
                                            )
                                            .on_hover_text(trf(lang, "open_logs_tip", &[("path", &logs_path)]))
                                            .clicked()
                                            {
                                                logging::log("user opened logs folder from settings");
                                                let _ = std::process::Command::new("explorer").arg(logging::log_dir()).spawn();
                                            }
                                            ui.add_space(8.0);
                                            if glass_widgets::glass_button(
                                                ui,
                                                inner_w - 40.0,
                                                32.0,
                                                egui::Id::unique("settings_reset_all_btn"),
                                                tr(lang, "reset_btn"),
                                                scene,
                                                false,
                                                false,
                                            )
                                            .on_hover_text(tr(lang, "reset_tip"))
                                            .clicked()
                                            {
                                                self.settings = AppSettings::default();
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
                                            if glass_widgets::glass_button(
                                                ui,
                                                inner_w - 40.0,
                                                32.0,
                                                egui::Id::unique("settings_delete_cfg_btn"),
                                                tr(lang, "del_cfg_btn"),
                                                scene,
                                                confirming,
                                                true,
                                            )
                                            .on_hover_text(trf(lang, "del_cfg_tip", &[("path", &cfg_dir_str)]))
                                            .clicked()
                                            {
                                                if confirming {
                                                    self.confirm_delete_until = None;
                                                    match AppSettings::delete_all_files() {
                                                        Ok(n) => {
                                                            self.settings = AppSettings::default();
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
                                            let note_h = note_slot_height(ui, lang, inner_w, confirming, tools_note, 11.5);
                                            let nr = snap_center_rect(ui, inner_w, note_h);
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
                                            let cr = snap_center_rect(ui, inner_w, 18.0);
                                            let cfg_resp = ui.put(
                                                cr,
                                                egui::Label::new(egui::RichText::new(cfg_text).size(10.5).color(MUTED)).truncate(),
                                            );
                                            cfg_resp.on_hover_text(settings::config_file().display().to_string());
                                        }
                                    }
                                    },
                                );
                            }
                        },
                    );
                }

                catcher.clicked()
            },
        );

        if backdrop_clicked.inner {
            self.settings_open = false;
            self.confirm_delete_until = None;
        }

        if any_anim {
            ctx.request_repaint();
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
                    let glass_blur = glass::GlassTexture::from_rgba(&decoded.glass_blur);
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
                    };
                    self.status = AppStatus::Loaded {
                        name: shot.name.clone(),
                        w: shot.original_size.0,
                        h: shot.original_size.1,
                        partial: decoded.partial_raw,
                    };
                    if slot_second {
                        self.shot_b = Some(shot);
                        self.compare_mode = true;
                    } else {
                        self.shot_a = Some(shot);
                    }
                    self.diff_cache = None;
                    self.view_diff.reset();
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
            }
        }
        if self.loading > 0 || self.picking {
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
) -> bool {
    let mut changed = false;
    let r = snap_center_rect(ui, content_w, 20.0);
    ui.put(
        r,
        egui::Label::new(
            egui::RichText::new(tr(lang, "accent_section"))
                .size(12.0)
                .color(Color32::WHITE)
                .strong(),
        )
        .truncate()
        .halign(egui::Align::Center),
    );
    ui.add_space(6.0);

    let row = snap_center_rect(ui, content_w, 28.0);
    let block_w = 240.0f32;
    let x0 = row.center().x - block_w * 0.5;
    let cy = row.center().y;

    for (i, pcol) in ACCENT_PRESETS.iter().enumerate() {
        let c = pos2(x0 + 12.0 + i as f32 * 25.0, cy);
        let hit = Rect::from_center_size(c, Vec2::splat(24.0));
        let resp = ui.interact(hit, ui.scope_id().with(("accent_preset", i)), Sense::click());
        let selected = *accent_rgb == *pcol;
        let rad = if resp.hovered() { 10.5 } else { 9.0 };
        ui.painter().circle_filled(c, rad, Color32::from_rgb(pcol[0], pcol[1], pcol[2]));
        if selected {
            ui.painter().circle_stroke(c, 12.0, Stroke::new(1.6, Color32::WHITE));
        } else {
            ui.painter().circle_stroke(c, rad, Stroke::new(1.0, Color32::from_white_alpha(40)));
        }
        if resp.clicked() {
            *accent_rgb = *pcol;
            changed = true;
        }
        resp.on_hover_text(tr(lang, "accent_presets_tip"));
    }

    let pr = Rect::from_min_size(pos2(x0 + 208.0, row.top() + 1.0), Vec2::new(28.0, 26.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(pr), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut col = Color32::from_rgb(accent_rgb[0], accent_rgb[1], accent_rgb[2]);
        if ui
            .color_edit_button_srgba(&mut col)
            .on_hover_text(tr(lang, "accent_pick_tip"))
            .changed()
        {
            *accent_rgb = [col.r(), col.g(), col.b()];
            changed = true;
        }
    });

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

fn desc_wrapped_height_font(ui: &egui::Ui, lang: Language, w: f32, key: &str, size: f32) -> f32 {
    let f = FontId::proportional(size);
    let mut max_h = 18.0f32;
    for l in [lang, if lang == Language::Ru { Language::En } else { Language::Ru }] {
        let g = ui.painter().layout(tr(l, key).to_string(), f.clone(), MUTED, w);
        max_h = max_h.max(g.size().y);
    }
    (max_h + 8.0).ceil()
}

fn desc_wrapped_height(ui: &egui::Ui, lang: Language, w: f32, size: f32) -> f32 {
    let f = FontId::proportional(size);
    let mut max_h = 18.0f32;
    for key in ["mode_beautiful_desc", "mode_perf_desc"] {
        let text = match lang {
            Language::Ru => tr(Language::Ru, key),
            Language::En => tr(Language::En, key),
        };
        let g = ui.painter().layout(text.to_string(), f.clone(), MUTED, w);
        max_h = max_h.max(g.size().y);
    }
    // also cover the other language so language toggle does not jump the window
    let other = match lang {
        Language::Ru => Language::En,
        Language::En => Language::Ru,
    };
    for key in ["mode_beautiful_desc", "mode_perf_desc"] {
        let g = ui.painter().layout(tr(other, key).to_string(), f.clone(), MUTED, w);
        max_h = max_h.max(g.size().y);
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
    let avail = ui.available_rect_before_wrap();
    let w = w.round();
    let h = h.round();
    let x = (avail.left() + (avail.width() - w) * 0.5).round();
    let y = avail.top().round();
    let r = Rect::from_min_size(pos2(x, y), Vec2::new(w, h));
    ui.allocate_rect(r, Sense::hover());
    r
}

fn glass_row(ui: &mut egui::Ui, w: f32, h: f32) -> Rect {
    let avail = ui.available_rect_before_wrap();
    let rw = w.min(avail.width());
    let x = (avail.center().x - rw * 0.5).round();
    let r = Rect::from_min_size(pos2(x, avail.top()), Vec2::new(rw, h));
    ui.allocate_rect(r, Sense::hover());
    r
}

fn glass_group_header(ui: &mut egui::Ui, text: &str, w: f32) {
    ui.add_space(6.0);
    let r = glass_row(ui, w, 18.0);
    ui.painter().text(
        pos2(r.left(), r.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(11.0),
        accent(),
    );
}

fn glass_slider_row(ui: &mut egui::Ui, w: f32, label: &str, tip: &str, id_salt: &str) -> (Rect, bool) {
    let r = glass_row(ui, w, 26.0);
    let label_w = (w * 0.46).clamp(140.0, 225.0);
    let label_rect = Rect::from_min_max(r.min, pos2(r.left() + label_w, r.bottom()));
    ui.painter().with_clip_rect(label_rect).text(
        pos2(label_rect.left(), label_rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.5),
        INK,
    );
    let slider_rect = Rect::from_min_max(
        pos2(label_rect.right() + 10.0, r.top()),
        pos2(r.right(), r.bottom()),
    );
    ui.interact(r, ui.scope_id().with(id_salt).with("glass_slider_tip"), Sense::hover())
        .on_hover_text(tip);
    (slider_rect, true)
}

fn glass_slider_f32(
    ui: &mut egui::Ui,
    w: f32,
    lang: Language,
    key: &str,
    tip_key: &str,
    val: &mut f32,
    min: f32,
    max: f32,
    decimals: usize,
) -> bool {
    let (slider_rect, _) = glass_slider_row(ui, w, tr(lang, key), tr(lang, tip_key), key);
    ios_widgets::ios_slider_at(ui, slider_rect, ui.scope_id().with(key), val, min, max, decimals)
}

fn glass_slider_u32(
    ui: &mut egui::Ui,
    w: f32,
    lang: Language,
    key: &str,
    tip_key: &str,
    val: &mut u32,
    min: u32,
    max: u32,
) -> bool {
    let (slider_rect, _) = glass_slider_row(ui, w, tr(lang, key), tr(lang, tip_key), key);
    let mut f = *val as f32;
    if ios_widgets::ios_slider_at(ui, slider_rect, ui.scope_id().with(key), &mut f, min as f32, max as f32, 0) {
        *val = f.round().clamp(min as f32, max as f32) as u32;
        true
    } else {
        false
    }
}

fn glass_params_widgets(ui: &mut egui::Ui, lang: Language, w: f32, p: &mut settings::GlassParams) -> bool {
    let mut changed = false;

    glass_group_header(ui, tr(lang, "glass_grp_shape"), w);
    changed |= glass_slider_f32(ui, w, lang, "g_radius", "g_radius_tip", &mut p.radius, 0.0, 40.0, 1);
    changed |= glass_slider_f32(ui, w, lang, "g_bevel", "g_bevel_tip", &mut p.bevel, 1.0, 50.0, 1);
    changed |= glass_slider_f32(ui, w, lang, "g_rim_width", "g_rim_width_tip", &mut p.rim_width, 0.2, 3.0, 2);

    glass_group_header(ui, tr(lang, "glass_grp_optics"), w);
    changed |= glass_slider_f32(ui, w, lang, "g_refraction", "g_refraction_tip", &mut p.refraction, 0.0, 60.0, 1);
    changed |= glass_slider_f32(ui, w, lang, "g_dispersion", "g_dispersion_tip", &mut p.dispersion, 0.0, 0.5, 3);
    changed |= glass_slider_f32(ui, w, lang, "g_center_ca", "g_center_ca_tip", &mut p.center_ca, 0.0, 5.0, 2);

    glass_group_header(ui, tr(lang, "glass_grp_blur"), w);
    changed |= glass_slider_f32(ui, w, lang, "g_blur_radius", "g_blur_radius_tip", &mut p.blur_radius, 0.0, 20.0, 2);
    changed |= glass_slider_u32(ui, w, lang, "g_blur_samples", "g_blur_samples_tip", &mut p.blur_samples, 1, 32);

    glass_group_header(ui, tr(lang, "glass_grp_tint"), w);
    {
        let r = glass_row(ui, w, 28.0);
        let label_w = (w * 0.46).clamp(140.0, 225.0);
        let label_rect = Rect::from_min_max(r.min, pos2(r.left() + label_w, r.bottom()));
        ui.painter().with_clip_rect(label_rect).text(
            pos2(label_rect.left(), label_rect.center().y),
            egui::Align2::LEFT_CENTER,
            tr(lang, "glass_tint_color"),
            FontId::proportional(11.5),
            INK,
        );
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(Rect::from_min_size(
                pos2(label_rect.right() + 10.0, r.top()),
                Vec2::new(60.0, r.height()),
            )),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut c = Color32::from_rgb(p.tint[0], p.tint[1], p.tint[2]);
                if ui.color_edit_button_srgba(&mut c).changed() {
                    p.tint = [c.r(), c.g(), c.b()];
                    changed = true;
                }
            },
        );
        ui.interact(r, ui.scope_id().with("glass_tint_tip_row"), Sense::hover())
            .on_hover_text(tr(lang, "glass_tint_tip"));
    }
    changed |= glass_slider_f32(ui, w, lang, "g_tint_alpha", "g_tint_alpha_tip", &mut p.tint_alpha, 0.0, 1.0, 2);
    changed |= glass_slider_f32(ui, w, lang, "g_saturation", "g_saturation_tip", &mut p.saturation, 0.0, 2.0, 2);
    changed |= glass_slider_f32(ui, w, lang, "g_brightness", "g_brightness_tip", &mut p.brightness, 0.2, 1.8, 2);

    glass_group_header(ui, tr(lang, "glass_grp_light"), w);
    changed |= glass_slider_f32(ui, w, lang, "g_rim_alpha", "g_rim_alpha_tip", &mut p.rim_alpha, 0.0, 1.0, 2);
    changed |= glass_slider_f32(ui, w, lang, "g_highlight", "g_highlight_tip", &mut p.highlight, 0.0, 1.5, 2);
    changed |= glass_slider_f32(ui, w, lang, "g_highlight_offset", "g_highlight_offset_tip", &mut p.highlight_offset, 0.0, 15.0, 1);
    changed |= glass_slider_f32(ui, w, lang, "g_highlight_width", "g_highlight_width_tip", &mut p.highlight_width, 0.3, 15.0, 1);
    changed |= glass_slider_f32(ui, w, lang, "g_inner_shade", "g_inner_shade_tip", &mut p.inner_shade, 0.0, 0.5, 2);
    changed |= glass_slider_f32(ui, w, lang, "g_sheen", "g_sheen_tip", &mut p.sheen, 0.0, 0.15, 3);
    changed |= glass_slider_f32(ui, w, lang, "g_light_angle", "g_light_angle_tip", &mut p.light_angle, -180.0, 180.0, 1);

    glass_group_header(ui, tr(lang, "glass_grp_shadow"), w);
    changed |= glass_slider_f32(ui, w, lang, "g_shadow", "g_shadow_tip", &mut p.shadow, 0.0, 1.0, 2);
    changed |= glass_slider_f32(ui, w, lang, "g_shadow_blur", "g_shadow_blur_tip", &mut p.shadow_blur, 1.0, 30.0, 1);
    changed |= glass_slider_f32(ui, w, lang, "g_shadow_offset", "g_shadow_offset_tip", &mut p.shadow_offset, 0.0, 20.0, 1);

    glass_group_header(ui, tr(lang, "glass_grp_seg"), w);
    changed |= glass_slider_f32(ui, w, lang, "g_seg_spring", "g_seg_spring_tip", &mut p.seg_spring, 120.0, 1000.0, 0);
    changed |= glass_slider_f32(ui, w, lang, "g_seg_damping", "g_seg_damping_tip", &mut p.seg_damping, 8.0, 80.0, 1);
    changed |= glass_slider_f32(ui, w, lang, "g_seg_stretch", "g_seg_stretch_tip", &mut p.seg_stretch, 0.0, 3.0, 2);

    changed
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
        self.ensure_ev_preview(&ctx);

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
        if self.blink_active && self.shot_b.is_some() && !self.settings_open {
            self.blink_timer += dt;
            if self.blink_timer >= self.blink_interval.max(0.1) {
                self.blink_timer = 0.0;
                self.blink_show_b = !self.blink_show_b;
            }
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.blink_active && self.shot_b.is_none() {
            self.blink_active = false;
        }

        if self.auto_wipe {
            if self.compare_mode
                && self.compare_view == CompareView::Wipe
                && self.shot_b.is_some()
                && !self.settings_open
            {
                self.auto_wipe_phase += dt * 1.6;
                self.wipe_pos = (0.5 + 0.40 * self.auto_wipe_phase.sin()).clamp(0.03, 0.97);
                ctx.request_repaint_after(Duration::from_millis(16));
            } else if self.settings_open
                || !self.compare_mode
                || self.compare_view != CompareView::Wipe
                || self.shot_b.is_none()
            {
                self.auto_wipe = false;
            }
        }

        let ptr_now_for_dock = ctx.input(|i| i.pointer.hover_pos());
        let ptr_over_dock_ui = ptr_now_for_dock
            .map(|p| self.dock_ui_rects.iter().any(|r| r.contains(p)))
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
        if !self.settings_open && self.shot_a.is_some() && self.shot_b.is_some() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::B)) {
                self.toggle_blink_tool();
            }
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
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if escape_pressed {
            if self.settings_open {
                self.settings_open = false;
                self.confirm_delete_until = None;
            } else if self.blink_active {
                self.blink_active = false;
            } else if self.loupe_on {
                self.loupe_on = false;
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
                        .on_hover_text(tr(lang, "open_tip"))
                        .clicked()
                    {
                        self.start_open(false);
                    }
                    if ui
                        .add_enabled(!self.picking, egui::Button::new(tr(lang, "add_b_btn")))
                        .on_hover_text(tr(lang, "add_b_tip"))
                        .clicked()
                    {
                        self.start_open(true);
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
                            .on_hover_text(tr(lang, "swap_tip"))
                            .clicked()
                        {
                            std::mem::swap(&mut self.shot_a, &mut self.shot_b);
                            self.diff_cache = None;
                        }
                        if ui
                            .button("×")
                            .on_hover_text(tr(lang, "close_b_tip"))
                            .clicked()
                        {
                            self.clear_b();
                        }
                        if self.compare_mode && self.compare_view == CompareView::SideBySide {
                            if ui
                                .checkbox(&mut self.settings.sync_zoom, tr(lang, "sync_zoom"))
                                .on_hover_text(tr(lang, "sync_zoom_tip"))
                                .changed()
                            {
                                self.save_settings();
                            }
                        }
                    }

                    ui.separator();
                    if self.loading > 0 {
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
                ui.separator();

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
                                    format!("{:+.2}", a.feedback.ev_offset()),
                                    format!("{:+.2}", b.feedback.ev_offset()),
                                    format!("{:+.2}", b.feedback.ev_offset() - a.feedback.ev_offset()),
                                ),
                                (
                                    tr(lang, "m_wb").to_string(),
                                    format!("{:.2}", a.feedback.warmth),
                                    format!("{:.2}", b.feedback.warmth),
                                    format!("{:+.2}", b.feedback.warmth - a.feedback.warmth),
                                ),
                                (
                                    tr(lang, "m_contrast").to_string(),
                                    format!("{:.3}", a.feedback.contrast_std),
                                    format!("{:.3}", b.feedback.contrast_std),
                                    format!(
                                        "{:+.3}",
                                        b.feedback.contrast_std - a.feedback.contrast_std
                                    ),
                                ),
                                (
                                    tr(lang, "m_sat").to_string(),
                                    format!("{:.0}%", a.feedback.saturation_mean * 100.0),
                                    format!("{:.0}%", b.feedback.saturation_mean * 100.0),
                                    format!(
                                        "{:+.0}%",
                                        (b.feedback.saturation_mean - a.feedback.saturation_mean)
                                            * 100.0
                                    ),
                                ),
                                (
                                    tr(lang, "m_shadows").to_string(),
                                    format!("{:.2}%", a.feedback.crushed_shadows * 100.0),
                                    format!("{:.2}%", b.feedback.crushed_shadows * 100.0),
                                    format!(
                                        "{:+.2}%",
                                        (b.feedback.crushed_shadows - a.feedback.crushed_shadows)
                                            * 100.0
                                    ),
                                ),
                                (
                                    tr(lang, "m_highlights").to_string(),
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
                                .on_hover_text(tr(lang, "diff_gain_tip"));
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
                    paint_histogram(ui.painter(), hrect, &a.feedback, 1.0);
                    ui.label(
                        egui::RichText::new(tr(lang, "hist_caption"))
                            .size(10.5)
                            .color(MUTED),
                    );
                    ui.add_space(8.0);
                    for line in a.feedback.full_advice(lang) {
                        ui.label(egui::RichText::new(line).size(12.5).color(INK));
                        ui.add_space(6.0);
                    }
                    ui.separator();
                    ui.label(trf(
                        lang,
                        "stat_median_line",
                        &[
                            ("med", &format!("{:.2}", a.feedback.luma_median)),
                            ("mean", &format!("{:.3}", a.feedback.luma_mean_linear)),
                        ],
                    ));
                    ui.label(trf(
                        lang,
                        "stat_contrast_line",
                        &[
                            ("contrast", &format!("{:.3}", a.feedback.contrast_std)),
                            ("sat", &format!("{:.0}", a.feedback.saturation_mean * 100.0)),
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
                                    &a.feedback,
                                    lang,
                                    self.prev_center_scene.as_ref(),
                                );
                                draw_delta_panel(ui, rect_mid, &a.feedback, &b.feedback, lang, self.prev_center_scene.as_ref());
                                draw_analysis_card(
                                    ui,
                                    rect_b,
                                    "B",
                                    SLOT_B_COLOR,
                                    &b.name,
                                    b.original_size,
                                    &b.feedback,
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

        let mut center_scene: Option<glass::GlassScene> = None;
        egui::CentralPanel::default().show(root_ui, |ui| {
            let panel_bg = ui.visuals().panel_fill;
            let mut view_a = self.view_a;
            let mut view_b = self.view_b;
            let mut view_diff = self.view_diff;
            let clip_hi_on = self.clip_hi_overlay ^ hold_hi;
            let clip_sh_on = self.clip_sh_overlay ^ hold_sh;
            let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
            let mut hovered_hex: Option<String> = None;
            self.center_pane_rect = Some(ui.available_rect_before_wrap());
            self.loupe_frames.clear();
            let ev_tex_b = self.shot_b.as_ref().and_then(|b| self.ev_texture_for(b));
            let pane_sense = if input_blocked_central { Sense::hover() } else { Sense::click_and_drag() };

            if self.blink_active && self.shot_a.is_some() && self.shot_b.is_some() {
                let (a_ref, b_ref) = (self.shot_a.as_ref().unwrap(), self.shot_b.as_ref().unwrap());
                let peek_b = self.blink_show_b;
                let shown = if peek_b { b_ref } else { a_ref };
                let full = ui.available_rect_before_wrap();
                ui.allocate_rect(full, Sense::hover());
                let (_, base) = fit_rect(full, tex_size(&shown.texture), 1.0);
                let resp = ui.interact(full, ui.scope_id().with("blink_pane"), pane_sense);
                view_a.handle_input(ui, &resp, full, base, input_blocked_central);
                let draw_rect = view_draw_rect(full, base, &view_a);
                let shown_ev = if peek_b { ev_tex_b.as_ref() } else { None };
                paint_shot(ui, shown, draw_rect, full_uv(), full, loading_amount, clip_hi_on, clip_sh_on, self.settings.pixel_zoom && view_a.zoom > 1.02, shown_ev);
                self.loupe_frames.push((if peek_b { 1 } else { 0 }, draw_rect, full_uv(), full));

                let scene = glass::GlassScene {
                    base_bg: panel_bg,
                    layer0: shown.glass_blur.clone().map(|tex| glass::GlassLayer {
                        tex,
                        draw_rect,
                        uv: full_uv(),
                        visible: draw_rect.intersect(full),
                    }),
                    layer1: None,
                    divider_x: None,
                    chips: [None, None],
                };
                let scene_opt = if scene.layer0.is_some() { Some(&scene) } else { None };
                let slot_col = if peek_b { SLOT_B_COLOR } else { SLOT_A_COLOR };
                let slot_name = if peek_b { "B" } else { "A" };
                let badge_text = format!("{} · {}", tr(lang, "blink_badge"), slot_name);
                let ind_rect = paint_chip_at(
                    ui.painter(),
                    full.min + Vec2::new(10.0, 10.0),
                    &badge_text,
                    Some(slot_col),
                    1.0,
                    scene_opt,
                    "chip_blink_badge",
                );
                let ind_resp = ui.interact(ind_rect, egui::Id::unique("blink_badge_click"), Sense::click());
                if ind_resp.clicked() {
                    self.blink_pop_dismissed = !self.blink_pop_dismissed;
                }
                if loading_amount < 0.01 {
                    let bot_inset = if self.bottom_panel_collapsed { 30.0 } else { 0.0 };
                    paint_chip_bottom(
                        ui.painter(),
                        full.center().x,
                        full.bottom() - 4.0 - bot_inset,
                        tr(lang, "chip_blink_hint"),
                        1.0,
                        scene_opt,
                        "chip_hint_blink",
                    );
                }
                center_scene = Some(scene);
            } else {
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
                        paint_shot(ui, a, draw_a, full_uv(), r_a, loading_amount, clip_hi_on, clip_sh_on, self.settings.pixel_zoom && view_a.zoom > 1.02, None);
                        paint_shot(ui, b, draw_b, full_uv(), r_b, loading_amount, clip_hi_on, clip_sh_on, self.settings.pixel_zoom && view_b.zoom > 1.02, ev_tex_b.as_ref());
                        self.loupe_frames.push((0, draw_a, full_uv(), r_a));
                        self.loupe_frames.push((1, draw_b, full_uv(), r_b));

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
                            divider_x: None,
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
                        paint_chip_at(
                            ui.painter(),
                            r_b.min + Vec2::new(10.0, 10.0),
                            &format!("B · {}", b.name),
                            Some(SLOT_B_COLOR),
                            1.0,
                            scene_opt,
                            "chip_b_side",
                        );
                        if ev_tex_b.is_some() {
                            paint_chip_at(
                                ui.painter(),
                                pos2(r_b.left() + 10.0, r_b.top() + 40.0),
                                &trf(
                                    lang,
                                    "ev_badge_fmt",
                                    &[("ev", &format!("{:+.2}", self.ev_b_value))],
                                ),
                                Some(accent()),
                                1.0,
                                scene_opt,
                                "chip_ev_side",
                            );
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
                        if self.settings.color_probe && !self.loupe_on && loading_amount < 0.01 {
                            let p = paint_color_probe(ui, r_a, draw_a, full_uv(), pointer_pos, a, "A", Some((b, "B")), scene_opt);
                            let q = paint_color_probe(ui, r_b, draw_b, full_uv(), pointer_pos, b, "B", Some((a, "A")), scene_opt);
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

                        let (_, base_a) = fit_rect(pane, tex_size(&a.texture), 1.0);
                        let (_, base_b) = fit_rect(pane, tex_size(&b.texture), 1.0);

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
                            self.auto_wipe = false;
                            if let Some(ptr) = ctx.input(|i| i.pointer.interact_pos()) {
                                self.wipe_pos =
                                    ((ptr.x - pane.left()) / pane.width()).clamp(0.03, 0.97);
                                split_x = pane.left() + pane.width() * self.wipe_pos;
                            }
                        } else if pane_resp.dragged() {
                            self.auto_wipe = false;
                            if let Some(ptr) = ctx.input(|i| i.pointer.interact_pos()) {
                                self.wipe_pos =
                                    ((ptr.x - pane.left()) / pane.width()).clamp(0.03, 0.97);
                                split_x = pane.left() + pane.width() * self.wipe_pos;
                            }
                        }

                        let fit_view = ViewTransform::default();
                        let draw_full_b = view_draw_rect(pane, base_b, &fit_view);
                        let draw_full_a = view_draw_rect(pane, base_a, &fit_view);
                        paint_shot(ui, b, draw_full_b, full_uv(), pane, loading_amount, clip_hi_on, clip_sh_on, false, ev_tex_b.as_ref());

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
                            paint_shot(ui, a, rect_a_vis, uv_a, pane, loading_amount, clip_hi_on, clip_sh_on, false, None);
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
                            divider_x: Some(split_x),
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
                                Color32::from_rgba_unmultiplied(20, 21, 24, 235),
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
                        if ev_tex_b.is_some() {
                            paint_chip_right(
                                ui.painter(),
                                pos2(pane.right() - 8.0, pane.top() + 40.0),
                                &trf(
                                    lang,
                                    "ev_badge_fmt",
                                    &[("ev", &format!("{:+.2}", self.ev_b_value))],
                                ),
                                Some(accent()),
                                scene_opt,
                                "chip_ev_wipe",
                            );
                        }
                        if self.settings.color_probe && !self.loupe_on && loading_amount < 0.01 {
                            let over_a = pointer_pos.map(|p| p.x < split_x).unwrap_or(true);
                            let (ms, ml, os, ol, dr) = if over_a {
                                (a, "A", b, "B", draw_full_a)
                            } else {
                                (b, "B", a, "A", draw_full_b)
                            };
                            hovered_hex = paint_color_probe(ui, pane, dr, full_uv(), pointer_pos, ms, ml, Some((os, ol)), scene_opt);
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
                            self.loupe_frames.push((0, draw_full_a, full_uv(), pane_a_vis));
                            let pane_b_vis = Rect::from_min_max(pos2(split_px.min(pane.right()), pane.top()), pane.max);
                            self.loupe_frames.push((1, draw_full_b, full_uv(), pane_b_vis));
                        } else {
                            self.loupe_frames.push((1, draw_full_b, full_uv(), pane));
                        }
                        center_scene = Some(scene);
                    }
                    CompareView::Difference => {
                        let full = ui.available_rect_before_wrap();
                        ui.allocate_rect(full, Sense::hover());
                        let gain_key = (self.diff_gain * 10.0).round() as u32;
                        let need_update = match &self.diff_cache {
                            Some((ta, tb, gk, _, _, _)) => {
                                *ta != a.texture.id() || *tb != b.texture.id() || *gk != gain_key
                            }
                            None => true,
                        };
                        if need_update {
                            let (tex, tex_near, gtex) = compute_diff_texture(&ctx, a, b, self.diff_gain);
                            self.diff_cache =
                                Some((a.texture.id(), b.texture.id(), gain_key, tex, gtex, tex_near));
                        }
                        let diff_tex = if self.settings.pixel_zoom && view_diff.zoom > 1.02 {
                            self.diff_cache.as_ref().unwrap().5.clone()
                        } else {
                            self.diff_cache.as_ref().unwrap().3.clone()
                        };
                        let diff_glass = self.diff_cache.as_ref().unwrap().4.clone();
                        let (_, base) = fit_rect(full, tex_size(&diff_tex), 1.0);
                        let resp =
                            ui.interact(full, ui.scope_id().with("diff_pane"), pane_sense);
                        view_diff.handle_input(ui, &resp, full, base, input_blocked_central);
                        let draw_rect = view_draw_rect(full, base, &view_diff);
                        ui.painter().with_clip_rect(full).image(
                            diff_tex.id(),
                            draw_rect,
                            full_uv(),
                            Color32::WHITE,
                        );
                        let scene = glass::GlassScene {
                            base_bg: panel_bg,
                            layer0: diff_glass.map(|tex| glass::GlassLayer {
                                tex,
                                draw_rect,
                                uv: full_uv(),
                                visible: draw_rect.intersect(full),
                            }),
                            layer1: None,
                            divider_x: None,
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
                    let (_, base) = fit_rect(full, tex_size(&shown.texture), 1.0);
                    let resp = ui.interact(full, ui.scope_id().with("single_pane"), pane_sense);
                    view_a.handle_input(ui, &resp, full, base, input_blocked_central);
                    let draw_rect = view_draw_rect(full, base, &view_a);
                    paint_shot(ui, shown, draw_rect, full_uv(), full, loading_amount, clip_hi_on, clip_sh_on, self.settings.pixel_zoom && view_a.zoom > 1.02, if peek_b { ev_tex_b.as_ref() } else { None });
                    self.loupe_frames.push((if peek_b { 1 } else { 0 }, draw_rect, full_uv(), full));
                    let (badge_text, badge_color) = if peek_b {
                        (
                            trf(lang, "peek_b_fmt", &[("name", &shown.name)]),
                            SLOT_B_COLOR,
                        )
                    } else {
                        (format!("A · {}", shown.name), SLOT_A_COLOR)
                    };
                    let scene = glass::GlassScene {
                        base_bg: panel_bg,
                        layer0: shown.glass_blur.clone().map(|tex| glass::GlassLayer {
                            tex,
                            draw_rect,
                            uv: full_uv(),
                            visible: draw_rect.intersect(full),
                        }),
                        layer1: None,
                        divider_x: None,
                        chips: [None, None],
                    };
                    let scene_opt = if scene.layer0.is_some() { Some(&scene) } else { None };
                    paint_chip_at(
                        ui.painter(),
                        full.min + Vec2::new(10.0, 10.0),
                        &badge_text,
                        Some(badge_color),
                        1.0,
                        scene_opt,
                        "chip_single_badge",
                    );
                    if peek_b && ev_tex_b.is_some() {
                        paint_chip_at(
                            ui.painter(),
                            pos2(full.left() + 10.0, full.top() + 40.0),
                            &trf(
                                lang,
                                "ev_badge_fmt",
                                &[("ev", &format!("{:+.2}", self.ev_b_value))],
                            ),
                            Some(accent()),
                            1.0,
                            scene_opt,
                            "chip_ev_single",
                        );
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
                    if self.settings.color_probe && !self.loupe_on && loading_amount < 0.01 {
                        hovered_hex = paint_color_probe(ui, full, draw_rect, full_uv(), pointer_pos, shown, if peek_b { "B" } else { "A" }, None, scene_opt);
                    }
                    center_scene = Some(scene);
                }
                _ => {
                    self.paint_empty_screen(ui);
                }
            }
            }

            self.view_a = view_a;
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
        if self.ev_in_flight {
            ctx.request_repaint_after(Duration::from_millis(16));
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
