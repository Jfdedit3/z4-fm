// Embed the app icon into the Windows executable (Explorer, taskbar, shortcuts).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon/icon.ico");
    theme_covers();
    theme_presets();
    lastfm_key();
    // Recognize song's Core Audio tap is macOS 14.2 on: weakly, so the app still starts on
    // older macOS, which it checks before tapping.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,CoreAudio");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if std::env::var("PROFILE").as_deref() == Ok("release") {
            println!("cargo:rustc-link-arg-bin=z4-fm=/SUBSYSTEM:WINDOWS");
            println!("cargo:rustc-link-arg-bin=z4-fm=/ENTRY:mainCRTStartup");
        }
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            // Export `RTSSHooksCompatibility` from the executable so RTSS can read it.
            println!("cargo:rustc-link-arg-bin=z4-fm=/EXPORT:RTSSHooksCompatibility,DATA");
        }
        println!("cargo:rerun-if-env-changed=Z4_FM_VERSION");
        println!("cargo:rerun-if-env-changed=YTM_VERSION");
        let app_version = std::env::var("Z4_FM_VERSION").ok().filter(|v| !v.is_empty()).or_else(|| std::env::var("YTM_VERSION").ok().filter(|v| !v.is_empty())).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
        winresource::WindowsResource::new()
            .set_icon("assets/icon/icon.ico")
            .set("FileDescription", "Z4 FM")
            .set("ProductName", "Z4 FM")
            .set("CompanyName", "Jfdedit3")
            .set("FileVersion", &app_version)
            .set("ProductVersion", &app_version)
            .set_manifest(MANIFEST)
            .compile()
            .expect("failed to embed Windows icon");
    }
}

// The segment heap returns freed memory to the OS far more readily than the default
// NT heap, which keeps the resident footprint down after bursts (images, JSON).
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
    </windowsSettings>
  </application>
</assembly>
"#;

// The Last.fm API key and secret, from YTM_LASTFM_API_KEY and YTM_LASTFM_API_SECRET
// (GitHub secrets in release builds). They're XORed with random bytes made for this
// build, so neither is a plain string in the binary; src/lastfm.rs unmasks them. A
// build without them gets `None`, and Last.fm is off.
fn lastfm_key() {
    use std::hash::{BuildHasher, RandomState};
    println!("cargo:rerun-if-env-changed=YTM_LASTFM_API_KEY");
    println!("cargo:rerun-if-env-changed=YTM_LASTFM_API_SECRET");
    let var = |name| std::env::var(name).map(|v| v.trim().to_owned()).unwrap_or_default();
    println!("cargo:rerun-if-env-changed=Z4_FM_LASTFM_API_KEY");
    println!("cargo:rerun-if-env-changed=Z4_FM_LASTFM_API_SECRET");
    let prefer = |new, old| { let value = var(new); if value.is_empty() { var(old) } else { value } };
    let (key, secret) = (prefer("Z4_FM_LASTFM_API_KEY", "YTM_LASTFM_API_KEY"), prefer("Z4_FM_LASTFM_API_SECRET", "YTM_LASTFM_API_SECRET"));
    let out = if key.is_empty() || secret.is_empty() {
        "None".to_owned()
    } else {
        // RandomState is seeded from the OS, so each build has its own pad.
        let seed = RandomState::new();
        let plain = format!("{key}\n{secret}").into_bytes();
        let pad: Vec<u8> = (0..plain.len()).map(|i| seed.hash_one(i) as u8).collect();
        let masked: Vec<u8> = plain.iter().zip(&pad).map(|(a, b)| a ^ b).collect();
        format!("Some((&{masked:?}, &{pad:?}))")
    };
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("lastfm_key.rs"), out).unwrap();
}

// Embed every theme (assets/themes/presets/<id>.json) as a table of id and text.
fn theme_presets() {
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/themes/presets");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
        .unwrap_or_default();
    entries.sort();
    let mut out = String::from("&[\n");
    for p in entries {
        println!("cargo:rerun-if-changed={}", p.display());
        let stem = p.file_stem().unwrap().to_string_lossy();
        let id = theme_id(stem.as_ref());
        out += &format!("    ({id:?}, include_str!({:?})),\n", p.display().to_string());
    }
    out += "]\n";
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("theme_presets.rs"), out).unwrap();
}

// Embed every theme preset's cover thumbnail (assets/themes/covers/<id>.jpg) as a
// table the settings page looks up by preset id.
fn theme_covers() {
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/themes/covers");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jpg")).collect())
        .unwrap_or_default();
    entries.sort();
    let mut out = String::from("&[\n");
    for p in entries {
        println!("cargo:rerun-if-changed={}", p.display());
        let stem = p.file_stem().unwrap().to_string_lossy();
        let id = theme_id(stem.as_ref());
        out += &format!("    ({id:?}, include_bytes!({:?}).as_slice()),\n", p.display().to_string());
    }
    out += "]\n";
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("theme_covers.rs"), out).unwrap();
}

// Renamed the preset files for the Z4 FM branding while retaining their stored IDs,
// so existing theme selections and thumbnails continue to resolve.
fn theme_id(file_stem: &str) -> &str {
    match file_stem {
        "z4-fm" => "ytm-rs",
        "spicy-for-z4-fm" => "spicy-for-ytm",
        "wolfthee-theme-by-z4-fm" => "wolfthee-theme-bytm",
        _ => file_stem,
    }
}
