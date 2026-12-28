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
    pub brightness: f32,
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
}

impl Default for GlassParams {
    fn default() -> Self {
        Self {
            enabled: false,
            radius: 12.0,
            bevel: 12.0,
            rim_width: 0.85,
            refraction: 10.0,
            dispersion: 0.13,
            center_ca: 0.3,
            blur_radius: 3.4,
            blur_samples: 16,
            tint: [16, 18, 25],
            tint_alpha: 0.58,
            saturation: 1.08,
            brightness: 1.0,
            rim_alpha: 0.24,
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
            "radius" => fset!(radius, 0.0, 40.0),
            "bevel" => fset!(bevel, 1.0, 50.0),
            "rim_width" => fset!(rim_width, 0.2, 3.0),
            "refraction" => fset!(refraction, 0.0, 60.0),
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
            "brightness" => fset!(brightness, 0.2, 1.8),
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
            _ => {}
        }
    }

    fn append_toml(&self, s: &mut String) {
        let _ = writeln!(s, "glass_enabled = {}", self.enabled);
        let _ = writeln!(s, "glass_radius = {}", self.radius);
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
        let _ = writeln!(s, "glass_brightness = {}", self.brightness);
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
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppSettings {
    pub language: Language,
    pub beautiful_animations: bool,
    pub color_probe: bool,
    pub sync_zoom: bool,
    pub pixel_zoom: bool,
    pub accent_color: [u8; 3],
    pub glass: GlassParams,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::Ru,
            beautiful_animations: true,
            color_probe: true,
            sync_zoom: true,
            pixel_zoom: false,
            accent_color: [0xcd, 0xbd, 0xf0],
            glass: GlassParams::default(),
        }
    }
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
                "accent_color" => {
                    if let Some(rgb) = parse_hex_color(v) {
                        out.accent_color = rgb;
                    }
                }
                _ => {
                    if let Some(short) = k.strip_prefix("glass_") {
                        out.glass.set_kv(short, v);
                    }
                }
            }
        }
        out
    }

    pub fn save(&self) -> io::Result<()> {
        fs::create_dir_all(config_dir())?;
        let mut text = format!(
            "# secondlook settings\nlanguage = \"{}\"\nbeautiful_animations = {}\ncolor_probe = {}\nsync_zoom = {}\npixel_zoom = {}\naccent_color = \"#{:02x}{:02x}{:02x}\"\n",
            self.language.code(),
            self.beautiful_animations,
            self.color_probe,
            self.sync_zoom,
            self.pixel_zoom,
            self.accent_color[0],
            self.accent_color[1],
            self.accent_color[2]
        );
        self.glass.append_toml(&mut text);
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
