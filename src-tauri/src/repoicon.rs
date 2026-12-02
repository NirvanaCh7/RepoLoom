//! Finds a repository's own icon and returns it as a data URL.
//!
//! Only well-known icon locations are considered, so random screenshots or
//! README images are never mistaken for the project icon. On macOS raster formats
//! are normalised to a small PNG with `sips`; other platforms fall back to the
//! original image bytes.

use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use std::process::Command;

#[cfg(target_os = "macos")]
use crate::tools;

const CANDIDATES: &[&str] = &[
    // Project root
    "icon.png",
    "icon.jpg",
    "icon.jpeg",
    "icon.webp",
    "icon.svg",
    "logo.png",
    "logo.jpg",
    "logo.jpeg",
    "logo.svg",
    "app-icon.png",
    "app-icon.svg",
    "favicon.ico",
    "favicon.png",
    "favicon.svg",
    // Web / PWA
    "public/favicon.ico",
    "public/favicon.png",
    "public/favicon.svg",
    "public/icon.png",
    "public/icon.svg",
    "public/logo.png",
    "public/logo.svg",
    "public/icon-192.png",
    "public/icon-512.png",
    "public/android-chrome-192x192.png",
    "static/favicon.ico",
    "static/favicon.png",
    "static/favicon.svg",
    "static/icon.png",
    "static/logo.png",
    "static/logo.svg",
    // Common asset folders
    "assets/icon.png",
    "assets/icon.svg",
    "assets/logo.png",
    "assets/logo.svg",
    "images/icon.png",
    "images/logo.png",
    "img/logo.png",
    "docs/icon.png",
    "docs/logo.png",
    "resources/icon.png",
    "resources/icon.ico",
    "build/icon.png",
    "build/icon.icns",
    // Next.js / app-router
    "app/icon.png",
    "app/icon.svg",
    "app/apple-icon.png",
    "src/app/icon.png",
    "src/app/icon.svg",
    // Tauri / Electron desktop bundles
    "src-tauri/icons/icon.png",
    "src-tauri/icons/icon.icns",
    "src-tauri/icons/app-icon.svg",
    "src-tauri/icons/app-icon-light.svg",
    "src-tauri/icons/128x128.png",
    "src-tauri/icons/128x128@2x.png",
    ".github/logo.png",
];

/// Xcode / Flutter app icon sets, where the useful image sits inside a folder.
const APPICON_SETS: &[&str] = &[
    "Assets.xcassets/AppIcon.appiconset",
    "ios/Runner/Assets.xcassets/AppIcon.appiconset",
    "macos/Runner/Assets.xcassets/AppIcon.appiconset",
    "Resources/Assets.xcassets/AppIcon.appiconset",
];

const MAX_SOURCE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SVG_BYTES: u64 = 256 * 1024;

fn largest_png(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if best.as_ref().map(|(s, _)| size > *s).unwrap_or(true) {
            best = Some((size, path));
        }
    }
    best.map(|(_, path)| path)
}

pub fn find(repo: &Path) -> Option<PathBuf> {
    if !repo.is_dir() {
        return None;
    }
    for rel in CANDIDATES {
        let path = repo.join(rel);
        if path.is_file() {
            if !cfg!(target_os = "macos") && rel.ends_with(".icns") {
                continue;
            }
            return Some(path);
        }
    }
    for rel in APPICON_SETS {
        if let Some(path) = largest_png(&repo.join(rel)) {
            return Some(path);
        }
    }
    None
}

fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn mime_for(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "svg" => Some("image/svg+xml"),
        "ico" => Some("image/x-icon"),
        _ => None,
    }
}

fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64(bytes))
}

/// Downscale / convert with sips. Returns a PNG data URL on success.
#[cfg(target_os = "macos")]
fn sips_png(path: &Path) -> Option<String> {
    let sips = tools::which("sips")?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let out_path =
        std::env::temp_dir().join(format!("repoloom-icon-{}-{stamp}.png", std::process::id()));
    let status = Command::new(sips)
        .arg("-Z")
        .arg("128")
        .arg("-s")
        .arg("format")
        .arg("png")
        .arg(path)
        .arg("--out")
        .arg(&out_path)
        .output()
        .ok()?;
    if !status.status.success() {
        let _ = fs::remove_file(&out_path);
        return None;
    }
    let bytes = fs::read(&out_path).ok();
    let _ = fs::remove_file(&out_path);
    bytes.map(|b| data_url("image/png", &b))
}

#[cfg(not(target_os = "macos"))]
fn sips_png(_path: &Path) -> Option<String> {
    None
}

pub fn data_url_for(repo: &Path) -> Option<String> {
    let icon = find(repo)?;
    let meta = fs::metadata(&icon).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_SOURCE_BYTES {
        return None;
    }
    let ext = icon
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "svg" {
        if meta.len() > MAX_SVG_BYTES {
            return None;
        }
        let bytes = fs::read(&icon).ok()?;
        return Some(data_url("image/svg+xml", &bytes));
    }

    // `.icns` has no browser decodable form outside macOS.
    if ext == "icns" && !cfg!(target_os = "macos") {
        return None;
    }

    // sips handles icns/ico and keeps the payload small for the webview.
    if let Some(data) = sips_png(&icon) {
        return Some(data);
    }

    let mime = mime_for(&ext)?;
    let bytes = fs::read(&icon).ok()?;
    Some(data_url(mime, &bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads_correctly() {
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
    }
}
