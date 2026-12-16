use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=ui/index.html");
    println!("cargo:rerun-if-changed=ui/style.css");
    println!("cargo:rerun-if-changed=ui/app.js");
    println!("cargo:rerun-if-changed=assets/NextSAM.ico");

    let out_dir = match env::var("OUT_DIR") {
        Ok(d) => PathBuf::from(d),
        Err(_) => return,
    };

    // 1. Embed Windows executable icon (.ico) using windres if available
    let ico_path = Path::new("assets/NextSAM.ico");
    if ico_path.exists() {
        let rc_path = out_dir.join("nextsam_icon.rc");
        let res_obj = out_dir.join("nextsam_icon.o");
        let abs_ico = fs::canonicalize(ico_path).unwrap_or_else(|_| ico_path.to_path_buf());
        let ico_escaped = abs_ico
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .replace('\\', "/");
        let rc_content = format!("1 ICON \"{ico_escaped}\"\n");
        if fs::write(&rc_path, rc_content).is_ok() {
            let status = Command::new("windres")
                .args([
                    "-i",
                    &rc_path.to_string_lossy(),
                    "-o",
                    &res_obj.to_string_lossy(),
                    "-O",
                    "coff",
                ])
                .status();
            if matches!(status, Ok(s) if s.success()) {
                println!("cargo:rustc-link-arg={}", res_obj.display());
            }
        }
    }

    // 2. Copy WebView2Loader.dll next to NextSAM.exe on windows-gnu targets
    if let Some(profile_dir) = out_dir.ancestors().nth(4) {
        if let Some(dll) = find_webview2_loader(&profile_dir.join("build")) {
            let _ = fs::copy(&dll, profile_dir.join("WebView2Loader.dll"));
        }
    }
    if let Some(profile_dir) = out_dir.ancestors().nth(3) {
        if let Some(dll) = find_webview2_loader(&profile_dir.join("build")) {
            let _ = fs::copy(&dll, profile_dir.join("WebView2Loader.dll"));
        }
    }
}

fn find_webview2_loader(build_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(build_dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if s == "webview2-com-sys" {
            // New Cargo layout: build/webview2-com-sys/<hash>/out/x64/WebView2Loader.dll
            if let Ok(sub) = fs::read_dir(entry.path()) {
                for hash_dir in sub.flatten() {
                    let cand = hash_dir.path().join("out").join("x64").join("WebView2Loader.dll");
                    if cand.exists() {
                        return Some(cand);
                    }
                }
            }
        } else if s.starts_with("webview2-com-sys-") {
            // Classic Cargo layout: build/webview2-com-sys-<hash>/out/x64/WebView2Loader.dll
            let cand = entry.path().join("out").join("x64").join("WebView2Loader.dll");
            if cand.exists() {
                return Some(cand);
            }
        }
    }
    None
}
