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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub language: Language,
    pub beautiful_animations: bool,
    pub color_probe: bool,
    pub sync_zoom: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::Ru,
            beautiful_animations: true,
            color_probe: true,
            sync_zoom: true,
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
                _ => {}
            }
        }
        out
    }

    pub fn save(&self) -> io::Result<()> {
        fs::create_dir_all(config_dir())?;
        let text = format!(
            "# secondlook settings\nlanguage = \"{}\"\nbeautiful_animations = {}\ncolor_probe = {}\nsync_zoom = {}\n",
            self.language.code(),
            self.beautiful_animations,
            self.color_probe,
            self.sync_zoom
        );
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
