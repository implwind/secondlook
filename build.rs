use std::path::PathBuf;
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("RC") {
        let p = PathBuf::from(custom);
        if p.exists() {
            return Some(p);
        }
    }
    let base = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&base)
        .ok()?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with("10.")).unwrap_or(false))
        .collect();
    versions.sort();
    for ver in versions.into_iter().rev() {
        let rc = ver.join("x64").join("rc.exe");
        if rc.exists() {
            return Some(rc);
        }
    }
    None
}

fn main() {
    let pro = std::env::var_os("CARGO_FEATURE_PRO").is_some();
    let ico_name = if pro {
        "secondlook_pro.ico"
    } else {
        "secondlook.ico"
    };
    println!("cargo:rerun-if-changed=assets/secondlook.ico");
    println!("cargo:rerun-if-changed=assets/secondlook_pro.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_PRO");

    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let ico_path = PathBuf::from(&manifest_dir)
        .join("assets")
        .join(ico_name)
        .to_string_lossy()
        .replace('\\', "/");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("secondlook.rc");
    let res_path = out_dir.join("secondlook.res");

    std::fs::write(&rc_path, format!("1 ICON \"{ico_path}\"\n")).unwrap();

    if let Some(rc_exe) = find_rc_exe() {
        let status = Command::new(rc_exe)
            .arg("/nologo")
            .arg(format!("/fo{}", res_path.display()))
            .arg(&rc_path)
            .status();
        if matches!(status, Ok(s) if s.success()) {
            println!("cargo:rustc-link-arg={}", res_path.display());
        }
    }
}
