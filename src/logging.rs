use std::backtrace::Backtrace;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 3 * 1024 * 1024;

static LOG_FILE: OnceLock<Mutex<File>> = OnceLock::new();
static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

fn timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}.{:03} UTC",
        tod / 3_600,
        (tod % 3_600) / 60,
        tod % 60,
        now.subsec_millis()
    )
}

pub fn log_dir() -> PathBuf {
    LOG_DIR.get().cloned().unwrap_or_else(|| std::env::temp_dir())
}

pub fn init() {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("secondlook").join("logs"))
        .unwrap_or_else(|| std::env::temp_dir().join("secondlook-logs"));
    let _ = fs::create_dir_all(&dir);
    let _ = LOG_DIR.set(dir.clone());
    let path = dir.join(if cfg!(feature = "pro") {
        "secondlook-pro.log"
    } else {
        "secondlook.log"
    });

    if let Ok(meta) = fs::metadata(&path)
        && meta.len() > MAX_LOG_BYTES
    {
        let prev = dir.join(if cfg!(feature = "pro") {
            "secondlook-pro.prev.log"
        } else {
            "secondlook.prev.log"
        });
        let _ = fs::remove_file(&prev);
        let _ = fs::rename(&path, &prev);
    }

    if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = LOG_FILE.set(Mutex::new(file));
    }

    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let tname = thread.name().unwrap_or("<unnamed>").to_string();
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(|s| s.as_str()))
            .unwrap_or("unknown panic payload");
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        let bt = Backtrace::force_capture();
        log(&format!(
            "PANIC thread=\"{tname}\" at {loc}: {payload}\nbacktrace:\n{bt}"
        ));
        prev_hook(info);
    }));

    log(&format!(
        "=== secondlook start: version={} edition={} pid={} exe={:?} cwd={:?} ===",
        env!("CARGO_PKG_VERSION"),
        if cfg!(feature = "pro") { "pro" } else { "full" },
        std::process::id(),
        std::env::current_exe().ok(),
        std::env::current_dir().ok()
    ));
}

pub fn log(msg: &str) {
    if let Some(m) = LOG_FILE.get()
        && let Ok(mut file) = m.lock()
    {
        let _ = writeln!(file, "{} [{}] {}", timestamp(), std::process::id(), msg);
        let _ = file.flush();
    }
}

pub fn panic_message(err: &Box<dyn std::any::Any + Send>) -> String {
    err.downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| err.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "неизвестная паника".to_string())
}
