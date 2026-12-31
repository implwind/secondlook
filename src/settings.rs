use std::fmt::Write as FmtWrite;
use std::fs;
use std::io;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Ru,
    En,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }

    pub fn from_code(s: &str) -> Self {
        if s.trim().trim_matches('"').eq_ignore_ascii_case("en") {
            Self::En
        } else {
            Self::Ru
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassParams {
    pub enabled: bool,
    pub radius: f32,
    pub bevel: f32,
    pub rim_width: f32,
    pub refraction: f32,
    pub dispersion: f32,
    pub center_ca: f32,
    pub blur_radius: f32,
    pub blur_samples: u32,
    pub tint: [u8; 3],
    pub tint_alpha: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub adaptive_brightness: bool,
    pub adaptive_strength: f32,
    pub adaptive_target_luma: f32,
    pub rim_alpha: f32,
    pub highlight: f32,
    pub highlight_offset: f32,
    pub highlight_width: f32,
    pub inner_shade: f32,
    pub sheen: f32,
    pub shadow: f32,
    pub shadow_blur: f32,
    pub shadow_offset: f32,
    pub light_angle: f32,
    pub seg_spring: f32,
    pub seg_damping: f32,
    pub seg_stretch: f32,
    pub sw_thumb_w: f32,
    pub sw_lens_scale: f32,
    pub sl_knob_w: f32,
    pub sl_knob_h: f32,
    pub sl_knob_scale: f32,
    pub slider_track_h: f32,
    pub picker_glass: bool,
    pub picker_alpha: f32,
    pub picker_lens: f32,
    pub buttons_draggable: bool,
    pub pop_overshoot: bool,
    pub pop_text_scale_spring: bool,
    pub seg_pop: f32,
    pub phys_resist: f32,
    pub phys_stretch: f32,
    pub phys_spring_k: f32,
    pub phys_damping: f32,
    pub phys_follow_k: f32,
}

impl Default for GlassParams {
    fn default() -> Self {
        Self {
            enabled: true,
            radius: 12.0,
            bevel: 12.0,
            rim_width: 0.85,
            refraction: 10.0,
            dispersion: 0.13,
            center_ca: 0.3,
            blur_radius: 3.4,
            blur_samples: 16,
            tint: [0, 0, 0],
            tint_alpha: 0.49,
            saturation: 1.58,
            vibrance: 2.0,
            brightness: 1.31,
            contrast: 1.44,
            adaptive_brightness: true,
            adaptive_strength: 0.85,
            adaptive_target_luma: 0.36,
            rim_alpha: 0.14,
            highlight: 0.13,
            highlight_offset: 3.2,
            highlight_width: 3.6,
            inner_shade: 0.06,
            sheen: 0.012,
            shadow: 0.35,
            shadow_blur: 8.0,
            shadow_offset: 5.0,
            light_angle: -120.0,
            seg_spring: 360.0,
            seg_damping: 24.0,
            seg_stretch: 1.0,
            sw_thumb_w: 1.42,
            sw_lens_scale: 1.0,
            sl_knob_w: 25.0,
            sl_knob_h: 14.0,
            sl_knob_scale: 1.55,
            slider_track_h: 4.0,
            picker_glass: true,
            picker_alpha: 0.85,
            picker_lens: 1.0,
            buttons_draggable: true,
            pop_overshoot: true,
            pop_text_scale_spring: true,
            seg_pop: 1.45,
            phys_resist: 7.62,
            phys_stretch: 0.79,
            phys_spring_k: 219.0,
            phys_damping: 0.82,
            phys_follow_k: 356.0,
        }
    }
}

fn parse_f32_clamped(v: &str, min: f32, max: f32) -> Option<f32> {
    let f: f32 = v.trim().trim_matches('"').parse().ok()?;
    if f.is_finite() {
        Some(f.clamp(min, max))
    } else {
        None
    }
}

fn parse_u8(v: &str) -> Option<u8> {
    v.trim().trim_matches('"').parse::<u32>().ok().map(|n| n.min(255) as u8)
}

impl GlassParams {
    pub fn sanitize(&mut self) {
        self.radius = self.radius.clamp(0.0, 40.0).round();
        self.refraction = self.refraction.clamp(0.0, 20.0);
        self.adaptive_strength = self.adaptive_strength.clamp(0.0, 1.0);
        self.adaptive_target_luma = self.adaptive_target_luma.clamp(0.15, 0.8);
    }

    fn set_kv(&mut self, key: &str, v: &str) {
        macro_rules! fset {
            ($field:ident, $min:expr, $max:expr) => {
                if let Some(x) = parse_f32_clamped(v, $min, $max) {
                    self.$field = x;
                }
            };
        }
        match key {
            "enabled" => {
                if let Some(b) = parse_bool(v) {
                    self.enabled = b;
                }
            }
            "radius" => {
                fset!(radius, 0.0, 40.0);
                self.radius = self.radius.round();
            }
            "bevel" => fset!(bevel, 1.0, 50.0),
            "rim_width" => fset!(rim_width, 0.2, 3.0),
            "refraction" => fset!(refraction, 0.0, 20.0),
            "dispersion" => fset!(dispersion, 0.0, 0.5),
            "center_ca" => fset!(center_ca, 0.0, 5.0),
            "blur_radius" => fset!(blur_radius, 0.0, 20.0),
            "blur_samples" => {
                if let Ok(n) = v.trim().trim_matches('"').parse::<u32>() {
                    self.blur_samples = n.clamp(1, 32);
                }
            }
            "tint_r" => {
                if let Some(x) = parse_u8(v) {
                    self.tint[0] = x;
                }
            }
            "tint_g" => {
                if let Some(x) = parse_u8(v) {
                    self.tint[1] = x;
                }
            }
            "tint_b" => {
                if let Some(x) = parse_u8(v) {
                    self.tint[2] = x;
                }
            }
            "tint_alpha" => fset!(tint_alpha, 0.0, 1.0),
            "saturation" => fset!(saturation, 0.0, 2.0),
            "vibrance" => fset!(vibrance, 0.0, 2.0),
            "brightness" => fset!(brightness, 0.2, 1.8),
            "contrast" => fset!(contrast, 0.2, 2.0),
            "adaptive_brightness" => {
                if let Some(b) = parse_bool(v) {
                    self.adaptive_brightness = b;
                }
            }
            "adaptive_strength" => fset!(adaptive_strength, 0.0, 1.0),
            "adaptive_target_luma" => fset!(adaptive_target_luma, 0.15, 0.8),
            "rim_alpha" => fset!(rim_alpha, 0.0, 1.0),
            "highlight" => fset!(highlight, 0.0, 1.5),
            "highlight_offset" => fset!(highlight_offset, 0.0, 15.0),
            "highlight_width" => fset!(highlight_width, 0.3, 15.0),
            "inner_shade" => fset!(inner_shade, 0.0, 0.5),
            "sheen" => fset!(sheen, 0.0, 0.15),
            "shadow" => fset!(shadow, 0.0, 1.0),
            "shadow_blur" => fset!(shadow_blur, 1.0, 30.0),
            "shadow_offset" => fset!(shadow_offset, 0.0, 20.0),
            "light_angle" => fset!(light_angle, -180.0, 180.0),
            "seg_spring" => fset!(seg_spring, 120.0, 1000.0),
            "seg_damping" => fset!(seg_damping, 8.0, 80.0),
            "seg_stretch" => fset!(seg_stretch, 0.0, 3.0),
            "sw_thumb_w" => fset!(sw_thumb_w, 1.0, 1.9),
            "sw_lens_scale" => fset!(sw_lens_scale, 0.8, 1.9),
            "sl_knob_w" => fset!(sl_knob_w, 16.0, 36.0),
            "sl_knob_h" => fset!(sl_knob_h, 9.0, 22.0),
            "sl_knob_scale" => fset!(sl_knob_scale, 1.0, 2.2),
            "slider_track_h" => fset!(slider_track_h, 3.0, 7.0),
            "picker_glass" => {
                if let Some(b) = parse_bool(v) {
                    self.picker_glass = b;
                }
            }
            "picker_alpha" => fset!(picker_alpha, 0.2, 1.4),
            "picker_lens" => fset!(picker_lens, 0.6, 1.8),
            "buttons_draggable" => {
                if let Some(b) = parse_bool(v) {
                    self.buttons_draggable = b;
                }
            }
            "pop_overshoot" => {
                if let Some(b) = parse_bool(v) {
                    self.pop_overshoot = b;
                }
            }
            "pop_text_scale_spring" => {
                if let Some(b) = parse_bool(v) {
                    self.pop_text_scale_spring = b;
                }
            }
            "seg_pop" => fset!(seg_pop, 1.0, 1.9),
            "phys_resist" => fset!(phys_resist, 0.0, 10.0),
            "phys_stretch" => fset!(phys_stretch, 0.0, 2.5),
            "phys_spring_k" => fset!(phys_spring_k, 100.0, 900.0),
            "phys_damping" => fset!(phys_damping, 0.45, 1.4),
            "phys_follow_k" => fset!(phys_follow_k, 120.0, 1200.0),
            _ => {}
        }
        self.sanitize();
    }

    fn append_toml(&self, s: &mut String) {
        let _ = writeln!(s, "glass_enabled = {}", self.enabled);
        let _ = writeln!(s, "glass_radius = {}", self.radius.round());
        let _ = writeln!(s, "glass_bevel = {}", self.bevel);
        let _ = writeln!(s, "glass_rim_width = {}", self.rim_width);
        let _ = writeln!(s, "glass_refraction = {}", self.refraction);
        let _ = writeln!(s, "glass_dispersion = {}", self.dispersion);
        let _ = writeln!(s, "glass_center_ca = {}", self.center_ca);
        let _ = writeln!(s, "glass_blur_radius = {}", self.blur_radius);
        let _ = writeln!(s, "glass_blur_samples = {}", self.blur_samples);
        let _ = writeln!(s, "glass_tint_r = {}", self.tint[0]);
        let _ = writeln!(s, "glass_tint_g = {}", self.tint[1]);
        let _ = writeln!(s, "glass_tint_b = {}", self.tint[2]);
        let _ = writeln!(s, "glass_tint_alpha = {}", self.tint_alpha);
        let _ = writeln!(s, "glass_saturation = {}", self.saturation);
        let _ = writeln!(s, "glass_vibrance = {}", self.vibrance);
        let _ = writeln!(s, "glass_brightness = {}", self.brightness);
        let _ = writeln!(s, "glass_contrast = {}", self.contrast);
        let _ = writeln!(s, "glass_adaptive_brightness = {}", self.adaptive_brightness);
        let _ = writeln!(s, "glass_adaptive_strength = {}", self.adaptive_strength);
        let _ = writeln!(s, "glass_adaptive_target_luma = {}", self.adaptive_target_luma);
        let _ = writeln!(s, "glass_rim_alpha = {}", self.rim_alpha);
        let _ = writeln!(s, "glass_highlight = {}", self.highlight);
        let _ = writeln!(s, "glass_highlight_offset = {}", self.highlight_offset);
        let _ = writeln!(s, "glass_highlight_width = {}", self.highlight_width);
        let _ = writeln!(s, "glass_inner_shade = {}", self.inner_shade);
        let _ = writeln!(s, "glass_sheen = {}", self.sheen);
        let _ = writeln!(s, "glass_shadow = {}", self.shadow);
        let _ = writeln!(s, "glass_shadow_blur = {}", self.shadow_blur);
        let _ = writeln!(s, "glass_shadow_offset = {}", self.shadow_offset);
        let _ = writeln!(s, "glass_light_angle = {}", self.light_angle);
        let _ = writeln!(s, "glass_seg_spring = {}", self.seg_spring);
        let _ = writeln!(s, "glass_seg_damping = {}", self.seg_damping);
        let _ = writeln!(s, "glass_seg_stretch = {}", self.seg_stretch);
        let _ = writeln!(s, "glass_sw_thumb_w = {}", self.sw_thumb_w);
        let _ = writeln!(s, "glass_sw_lens_scale = {}", self.sw_lens_scale);
        let _ = writeln!(s, "glass_sl_knob_w = {}", self.sl_knob_w);
        let _ = writeln!(s, "glass_sl_knob_h = {}", self.sl_knob_h);
        let _ = writeln!(s, "glass_sl_knob_scale = {}", self.sl_knob_scale);
        let _ = writeln!(s, "glass_slider_track_h = {}", self.slider_track_h);
        let _ = writeln!(s, "glass_picker_glass = {}", self.picker_glass);
        let _ = writeln!(s, "glass_picker_alpha = {}", self.picker_alpha);
        let _ = writeln!(s, "glass_picker_lens = {}", self.picker_lens);
        let _ = writeln!(s, "glass_buttons_draggable = {}", self.buttons_draggable);
        let _ = writeln!(s, "glass_pop_overshoot = {}", self.pop_overshoot);
        let _ = writeln!(s, "glass_pop_text_scale_spring = {}", self.pop_text_scale_spring);
        let _ = writeln!(s, "glass_seg_pop = {}", self.seg_pop);
        let _ = writeln!(s, "glass_phys_resist = {}", self.phys_resist);
        let _ = writeln!(s, "glass_phys_stretch = {}", self.phys_stretch);
        let _ = writeln!(s, "glass_phys_spring_k = {}", self.phys_spring_k);
        let _ = writeln!(s, "glass_phys_damping = {}", self.phys_damping);
        let _ = writeln!(s, "glass_phys_follow_k = {}", self.phys_follow_k);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProControlStyle {
    pub sw_new_view: bool,
    pub sl_new_view: bool,
    pub sw_track_w: f32,
    pub sw_track_h: f32,
    pub sw_knob_ratio: f32,
    pub sw_pad: f32,
    pub sl_track_h: f32,
    pub sl_knob_w: f32,
    pub sl_knob_h: f32,
    pub sl_knob_rad: f32,
}

impl Default for ProControlStyle {
    fn default() -> Self {
        Self {
            sw_new_view: false,
            sl_new_view: false,
            sw_track_w: 38.0,
            sw_track_h: 20.0,
            sw_knob_ratio: 1.45,
            sw_pad: 2.0,
            sl_track_h: 5.0,
            sl_knob_w: 18.0,
            sl_knob_h: 16.0,
            sl_knob_rad: 8.0,
        }
    }
}

impl ProControlStyle {
    pub fn sanitize(&mut self) {
        self.sw_track_w = self.sw_track_w.clamp(28.0, 68.0);
        self.sw_track_h = self.sw_track_h.clamp(16.0, 24.0);
        self.sw_knob_ratio = self.sw_knob_ratio.clamp(1.0, 2.4);
        self.sw_pad = self.sw_pad.clamp(1.0, 4.0);
        self.sl_track_h = self.sl_track_h.clamp(3.0, 12.0);
        self.sl_knob_w = self.sl_knob_w.clamp(12.0, 40.0);
        self.sl_knob_h = self.sl_knob_h.clamp(10.0, 24.0);
        self.sl_knob_rad = self.sl_knob_rad.clamp(0.0, 12.0);
    }

    pub fn append_toml(&self, s: &mut String) {
        let _ = writeln!(s, "pro_sw_new_view = {}", self.sw_new_view);
        let _ = writeln!(s, "pro_sl_new_view = {}", self.sl_new_view);
        let _ = writeln!(s, "pro_sw_track_w = {}", self.sw_track_w.round());
        let _ = writeln!(s, "pro_sw_track_h = {}", self.sw_track_h.round());
        let _ = writeln!(s, "pro_sw_knob_ratio = {}", self.sw_knob_ratio);
        let _ = writeln!(s, "pro_sw_pad = {}", self.sw_pad.round());
        let _ = writeln!(s, "pro_sl_track_h = {}", self.sl_track_h.round());
        let _ = writeln!(s, "pro_sl_knob_w = {}", self.sl_knob_w.round());
        let _ = writeln!(s, "pro_sl_knob_h = {}", self.sl_knob_h.round());
        let _ = writeln!(s, "pro_sl_knob_rad = {}", self.sl_knob_rad.round());
    }

    fn set_kv(&mut self, key: &str, v: &str) {
        match key {
            "pro_sw_new_view" => {
                if let Some(b) = parse_bool(v) {
                    self.sw_new_view = b;
                }
            }
            "pro_sl_new_view" => {
                if let Some(b) = parse_bool(v) {
                    self.sl_new_view = b;
                }
            }
            "pro_sw_track_w" => {
                if let Some(x) = parse_f32_clamped(v, 28.0, 68.0) {
                    self.sw_track_w = x;
                }
            }
            "pro_sw_track_h" => {
                if let Some(x) = parse_f32_clamped(v, 16.0, 24.0) {
                    self.sw_track_h = x;
                }
            }
            "pro_sw_knob_ratio" => {
                if let Some(x) = parse_f32_clamped(v, 1.0, 2.4) {
                    self.sw_knob_ratio = x;
                }
            }
            "pro_sw_pad" => {
                if let Some(x) = parse_f32_clamped(v, 1.0, 4.0) {
                    self.sw_pad = x;
                }
            }
            "pro_sl_track_h" => {
                if let Some(x) = parse_f32_clamped(v, 3.0, 12.0) {
                    self.sl_track_h = x;
                }
            }
            "pro_sl_knob_w" => {
                if let Some(x) = parse_f32_clamped(v, 12.0, 40.0) {
                    self.sl_knob_w = x;
                }
            }
            "pro_sl_knob_h" => {
                if let Some(x) = parse_f32_clamped(v, 10.0, 24.0) {
                    self.sl_knob_h = x;
                }
            }
            "pro_sl_knob_rad" => {
                if let Some(x) = parse_f32_clamped(v, 0.0, 12.0) {
                    self.sl_knob_rad = x;
                }
            }
            _ => {}
        }
        self.sanitize();
    }
}

static PRO_STYLE: std::sync::OnceLock<std::sync::RwLock<ProControlStyle>> =
    std::sync::OnceLock::new();

fn pro_style_lock() -> &'static std::sync::RwLock<ProControlStyle> {
    PRO_STYLE.get_or_init(|| std::sync::RwLock::new(ProControlStyle::default()))
}

pub fn set_pro_style(mut style: ProControlStyle) {
    style.sanitize();
    let mut g = pro_style_lock().write().unwrap_or_else(|e| e.into_inner());
    *g = style;
}

pub fn pro_style() -> ProControlStyle {
    *pro_style_lock().read().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppSettings {
    pub language: Language,
    pub beautiful_animations: bool,
    pub color_probe: bool,
    pub sync_zoom: bool,
    pub pixel_zoom: bool,
    pub loupe_pixel: bool,
    pub preview_as_pair: bool,
    pub no_ui_transparency: bool,
    pub pro_style: ProControlStyle,
    pub accent_color: [u8; 3],
    pub glass: GlassParams,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::En,
            beautiful_animations: true,
            color_probe: true,
            sync_zoom: true,
            pixel_zoom: true,
            loupe_pixel: false,
            preview_as_pair: true,
            no_ui_transparency: cfg!(feature = "pro"),
            pro_style: ProControlStyle::default(),
            accent_color: [0xcd, 0xbd, 0xf0],
            glass: GlassParams::default(),
        }
    }
}

static NO_UI_TRANSPARENCY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(cfg!(feature = "pro"));

pub fn set_no_ui_transparency(on: bool) {
    NO_UI_TRANSPARENCY.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn no_ui_transparency() -> bool {
    cfg!(feature = "pro") && NO_UI_TRANSPARENCY.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn ui_bg_alpha(a: u8) -> u8 {
    if no_ui_transparency() { 255 } else { a }
}

pub fn ui_bg_op(op: f32) -> f32 {
    if no_ui_transparency() { 1.0 } else { op }
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("secondlook"))
        .unwrap_or_else(|| std::env::temp_dir().join("secondlook-config"))
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

fn parse_hex_color(v: &str) -> Option<[u8; 3]> {
    let s = v.trim().trim_matches('"').trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().trim_matches('"') {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let mut out = Self::default();
        let Ok(text) = fs::read_to_string(config_file()) else {
            return out;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            match k {
                "language" => out.language = Language::from_code(v),
                "beautiful_animations" => {
                    if let Some(b) = parse_bool(v) {
                        out.beautiful_animations = b;
                    }
                }
                "color_probe" => {
                    if let Some(b) = parse_bool(v) {
                        out.color_probe = b;
                    }
                }
                "sync_zoom" => {
                    if let Some(b) = parse_bool(v) {
                        out.sync_zoom = b;
                    }
                }
                "pixel_zoom" => {
                    if let Some(b) = parse_bool(v) {
                        out.pixel_zoom = b;
                    }
                }
                "loupe_pixel" => {
                    if let Some(b) = parse_bool(v) {
                        out.loupe_pixel = b;
                    }
                }
                "preview_as_pair" => {
                    if let Some(b) = parse_bool(v) {
                        out.preview_as_pair = b;
                    }
                }
                "no_ui_transparency" => {
                    if cfg!(feature = "pro")
                        && let Some(b) = parse_bool(v)
                    {
                        out.no_ui_transparency = b;
                    }
                }
                "accent_color" => {
                    if let Some(rgb) = parse_hex_color(v) {
                        out.accent_color = rgb;
                    }
                }
                _ => {
                    if let Some(short) = k.strip_prefix("glass_") {
                        out.glass.set_kv(short, v);
                    } else if k.starts_with("pro_") && cfg!(feature = "pro") {
                        out.pro_style.set_kv(k, v);
                    }
                }
            }
        }
        if cfg!(feature = "pro") {
            out.beautiful_animations = false;
        }
        out.glass.sanitize();
        out.pro_style.sanitize();
        out
    }

    pub fn save(&self) -> io::Result<()> {
        fs::create_dir_all(config_dir())?;
        let beautiful_for_disk = if cfg!(feature = "pro") {
            fs::read_to_string(config_file())
                .ok()
                .and_then(|text| {
                    text.lines().find_map(|line| {
                        let (k, v) = line.trim().split_once('=')?;
                        if k.trim() == "beautiful_animations" {
                            parse_bool(v.trim())
                        } else {
                            None
                        }
                    })
                })
                .unwrap_or(true)
        } else {
            self.beautiful_animations
        };
        let no_trans_for_disk = if cfg!(feature = "pro") {
            self.no_ui_transparency
        } else {
            fs::read_to_string(config_file())
                .ok()
                .and_then(|text| {
                    text.lines().find_map(|line| {
                        let (k, v) = line.trim().split_once('=')?;
                        if k.trim() == "no_ui_transparency" {
                            parse_bool(v.trim())
                        } else {
                            None
                        }
                    })
                })
                .unwrap_or(true)
        };
        let mut text = format!(
            "# secondlook settings\nlanguage = \"{}\"\nbeautiful_animations = {}\ncolor_probe = {}\nsync_zoom = {}\npixel_zoom = {}\nloupe_pixel = {}\npreview_as_pair = {}\nno_ui_transparency = {}\naccent_color = \"#{:02x}{:02x}{:02x}\"\n",
            self.language.code(),
            beautiful_for_disk,
            self.color_probe,
            self.sync_zoom,
            self.pixel_zoom,
            self.loupe_pixel,
            self.preview_as_pair,
            no_trans_for_disk,
            self.accent_color[0],
            self.accent_color[1],
            self.accent_color[2]
        );
        let mut glass_for_disk = self.glass;
        if cfg!(feature = "pro")
            && let Ok(on_disk) = fs::read_to_string(config_file())
        {
            for line in on_disk.lines() {
                if let Some((k, v)) = line.trim().split_once('=')
                    && k.trim() == "glass_enabled"
                    && let Some(b) = parse_bool(v.trim())
                {
                    glass_for_disk.enabled = b;
                }
            }
        }
        glass_for_disk.append_toml(&mut text);
        if cfg!(feature = "pro") {
            self.pro_style.append_toml(&mut text);
        } else if let Ok(on_disk) = fs::read_to_string(config_file()) {
            for line in on_disk.lines() {
                let t = line.trim();
                if t.starts_with("pro_") {
                    let _ = writeln!(text, "{}", t);
                }
            }
        }
        fs::write(config_file(), text)
    }

    pub fn delete_all_files() -> io::Result<usize> {
        let dir = config_dir();
        let mut removed = 0usize;
        if !dir.exists() {
            return Ok(0);
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file() {
                fs::remove_file(&path)?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}
