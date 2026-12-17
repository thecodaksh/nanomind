//! Acceleration packs (ADR-005): the installer ships the CPU sidecar only.
//! A Vulkan pack is downloaded from a pinned llama.cpp release into app data
//! and its SHA-256 is checked before any file is put in place. The pack stays
//! off until the user turns it on, and the engine probe must see a Vulkan
//! device before the pack is accepted.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::ipc::Channel;

use crate::db::to_hex;
use crate::engine::{data_dir, probe_backend};
use crate::models::Progress;

/// Pinned llama.cpp release that carries the win-vulkan-x64 pack.
pub const TAG: &str = "b13409";
pub const FILE: &str = "llama-b13409-bin-win-vulkan-x64.zip";
pub const SHA256: &str = "11a99e65b80cf62eb4b69574a8a4c3314207a63f327ffa1cf2864c1224dae624";
/// Settings key holding the chosen pack: `vulkan` or `cpu`.
pub const SETTING: &str = "engine_pack";
pub const SERVER: &str = "llama-server.exe";

pub fn url() -> String {
    format!("https://github.com/ggml-org/llama.cpp/releases/download/{TAG}/{FILE}")
}

pub fn dir() -> PathBuf {
    data_dir().join("packs").join("vulkan")
}

pub fn exe() -> PathBuf {
    dir().join(SERVER)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Status {
    /// The pack is in app data and its server binary is present.
    pub installed: bool,
    /// The user turned it on; the next engine start uses it.
    pub active: bool,
    /// Bytes on disk for the pack folder; 0 when not installed.
    pub bytes: u64,
    /// Pinned llama.cpp release tag.
    pub tag: String,
}

fn dir_bytes(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

pub fn status(active: bool) -> Status {
    let installed = exe().is_file();
    Status {
        installed,
        active: active && installed,
        bytes: if installed { dir_bytes(&dir()) } else { 0 },
        tag: TAG.to_string(),
    }
}

fn send(channel: &Channel<Progress>, kind: &str, done: u64, total: u64, text: impl Into<String>) {
    let _ = channel.send(Progress {
        kind: kind.to_string(),
        done,
        total,
        text: text.into(),
    });
}

/// Download the pinned Vulkan zip, verify its SHA-256, unpack only the server
/// and its root DLLs, and swap the result into app data. A failure at any step
/// leaves the previous pack (or none) and the CPU engine untouched.
pub async fn download(channel: Channel<Progress>) -> Result<(), String> {
    let packs = data_dir().join("packs");
    std::fs::create_dir_all(&packs)
        .map_err(|e| format!("cannot create {}: {e}", packs.display()))?;
    let zip_path = packs.join("vulkan.zip.part");
    let _ = std::fs::remove_file(&zip_path);

    let client = reqwest::Client::builder()
        .user_agent(concat!("NanoMind/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("cannot build the HTTP client: {e}"))?;
    let response = client
        .get(url())
        .send()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "download failed: HTTP {} from {}",
            response.status(),
            url()
        ));
    }
    let total = response.content_length().unwrap_or(0);
    send(&channel, "start", 0, total, "Downloading the Vulkan pack");

    let mut file =
        File::create(&zip_path).map_err(|e| format!("cannot write {}: {e}", zip_path.display()))?;
    let mut hasher = Sha256::new();
    let mut done: u64 = 0;
    let mut last = std::time::Instant::now();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(e) => {
                let _ = std::fs::remove_file(&zip_path);
                return Err(format!("download failed: {e}"));
            }
        };
        if let Err(e) = file.write_all(&chunk) {
            let _ = std::fs::remove_file(&zip_path);
            return Err(format!("cannot write the pack: {e}"));
        }
        hasher.update(&chunk);
        done += chunk.len() as u64;
        if last.elapsed() >= Duration::from_millis(200) {
            send(
                &channel,
                "progress",
                done,
                total,
                "Downloading the Vulkan pack",
            );
            last = std::time::Instant::now();
        }
    }
    drop(file);

    let got = to_hex(&hasher.finalize());
    if got != SHA256 {
        let _ = std::fs::remove_file(&zip_path);
        return Err(format!(
            "checksum mismatch for the Vulkan pack: expected {SHA256}, got {got}. Nothing was installed."
        ));
    }

    send(
        &channel,
        "progress",
        done,
        total.max(done),
        "Verifying and unpacking",
    );
    let staging = packs.join("vulkan.new");
    let _ = std::fs::remove_dir_all(&staging);
    if let Err(error) = extract(&zip_path, &staging) {
        let _ = std::fs::remove_dir_all(&staging);
        let _ = std::fs::remove_file(&zip_path);
        return Err(error);
    }

    if probe_backend(&staging.join(SERVER)) != "vulkan" {
        let _ = std::fs::remove_dir_all(&staging);
        let _ = std::fs::remove_file(&zip_path);
        return Err(
            "The downloaded engine did not report a Vulkan device on this machine. The CPU engine stays in use."
                .to_string(),
        );
    }

    let dest = dir();
    if dest.exists() {
        std::fs::remove_dir_all(&dest)
            .map_err(|e| format!("cannot replace {}: {e}", dest.display()))?;
    }
    std::fs::rename(&staging, &dest)
        .map_err(|e| format!("cannot move the pack into place: {e}"))?;
    let _ = std::fs::remove_file(&zip_path);
    send(
        &channel,
        "done",
        done.max(1),
        total.max(done.max(1)),
        "verified",
    );
    Ok(())
}

/// Only the server binary and root-level DLLs from the zip are kept. Anything
/// in a subfolder, or any other executable, is ignored.
fn allowed(name: &str) -> Option<&str> {
    if name.contains(['/', '\\']) || name.contains("..") {
        return None;
    }
    if name.eq_ignore_ascii_case(SERVER) {
        return Some(SERVER);
    }
    if name.to_ascii_lowercase().ends_with(".dll") {
        return Some(name);
    }
    None
}

fn extract(zip_path: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
    let file = File::open(zip_path).map_err(|e| format!("cannot open the pack: {e}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("the Vulkan pack is not a readable zip: {e}"))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("cannot read the pack: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let raw = entry.name().to_string();
        let Some(name) = allowed(&raw) else {
            continue;
        };
        let target = dest.join(name);
        let mut out =
            File::create(&target).map_err(|e| format!("cannot write {}: {e}", target.display()))?;
        std::io::copy(&mut entry, &mut out)
            .map_err(|e| format!("cannot unpack {}: {e}", target.display()))?;
    }
    if !dest.join(SERVER).is_file() {
        return Err(format!("the Vulkan pack did not contain {SERVER}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    #[test]
    fn the_pin_has_a_checksum_and_a_release_url() {
        assert_eq!(SHA256.len(), 64);
        assert!(SHA256.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(url().ends_with(FILE));
        assert!(url().contains(TAG));
    }

    #[test]
    fn only_the_server_and_root_dlls_are_kept() {
        assert_eq!(allowed("llama-server.exe"), Some("llama-server.exe"));
        assert_eq!(allowed("LLAMA-SERVER.EXE"), Some("llama-server.exe"));
        assert_eq!(allowed("ggml-vulkan.dll"), Some("ggml-vulkan.dll"));
        assert_eq!(allowed("llama-cli.exe"), None);
        assert_eq!(allowed("sub/ggml-vulkan.dll"), None);
        assert_eq!(allowed("..\\ggml-vulkan.dll"), None);
        assert_eq!(allowed("notes.txt"), None);
    }

    #[test]
    fn extract_keeps_the_engine_and_skips_everything_else() {
        let base = std::env::temp_dir().join(format!("nm-pack-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let zip_path = base.join("pack.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = SimpleFileOptions::default();
            for (name, body) in [
                ("llama-server.exe", b"server".as_slice()),
                ("ggml-vulkan.dll", b"dll".as_slice()),
                ("llama-cli.exe", b"tool".as_slice()),
                ("nested/ggml-vulkan.dll", b"nested".as_slice()),
            ] {
                writer.start_file(name, options).unwrap();
                writer.write_all(body).unwrap();
            }
            writer.finish().unwrap();
        }
        let dest = base.join("out");
        extract(&zip_path, &dest).unwrap();
        assert!(dest.join("llama-server.exe").is_file());
        assert!(dest.join("ggml-vulkan.dll").is_file());
        assert!(!dest.join("llama-cli.exe").exists());
        assert!(!dest.join("nested").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
