//! Acceleration packs (ADR-005): the installer ships the CPU sidecar only.
//! A pack is downloaded from a pinned llama.cpp release into app data, and
//! every archive's SHA-256 is checked before any file is put in place. A pack
//! stays off until the user turns it on, and the engine probe must see the
//! matching device before the pack is accepted.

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

/// Pinned llama.cpp release that carries the Windows packs.
pub const TAG: &str = "b13409";
/// Settings key holding the chosen engine: `cpu`, `vulkan` or `cuda`.
pub const SETTING: &str = "engine_pack";
pub const SERVER: &str = "llama-server.exe";

/// One zip of a pack: the engine archive, or the CUDA runtime DLLs.
#[derive(Debug)]
pub struct Archive {
    pub file: &'static str,
    pub sha256: &'static str,
}

#[derive(Debug)]
pub struct Pack {
    /// Value stored in [`SETTING`] when the pack is on.
    pub id: &'static str,
    /// Name shown in Settings and error messages.
    pub label: &'static str,
    /// Value `--list-devices` must report before the pack is accepted.
    pub backend: &'static str,
    pub archives: &'static [Archive],
}

pub const VULKAN: Pack = Pack {
    id: "vulkan",
    label: "Vulkan",
    backend: "vulkan",
    archives: &[Archive {
        file: "llama-b13409-bin-win-vulkan-x64.zip",
        sha256: "11a99e65b80cf62eb4b69574a8a4c3314207a63f327ffa1cf2864c1224dae624",
    }],
};

/// CUDA 12.4 covers the widest range of NVIDIA drivers. The engine zip does
/// not carry the CUDA runtime, so the pack is the engine plus the cudart zip.
pub const CUDA: Pack = Pack {
    id: "cuda",
    label: "CUDA",
    backend: "cuda",
    archives: &[
        Archive {
            file: "llama-b13409-bin-win-cuda-12.4-x64.zip",
            sha256: "bca96a6734b4a03e6229bc773047752a70a337951311450c339402c9fee24fba",
        },
        Archive {
            file: "cudart-llama-bin-win-cuda-12.4-x64.zip",
            sha256: "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6",
        },
    ],
};

pub const PACKS: [&Pack; 2] = [&VULKAN, &CUDA];

pub fn find(id: &str) -> Option<&'static Pack> {
    PACKS.iter().copied().find(|pack| pack.id == id)
}

pub fn url(file: &str) -> String {
    format!("https://github.com/ggml-org/llama.cpp/releases/download/{TAG}/{file}")
}

pub fn dir(pack: &Pack) -> PathBuf {
    data_dir().join("packs").join(pack.id)
}

pub fn exe(pack: &Pack) -> PathBuf {
    dir(pack).join(SERVER)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Status {
    /// `vulkan` or `cuda`.
    pub id: String,
    /// Display name: `Vulkan` or `CUDA`.
    pub label: String,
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

/// State of one pack. `chosen` is the id saved in settings; it counts as
/// active only for that pack and only when the files are still present.
pub fn status(pack: &Pack, chosen: Option<&str>) -> Status {
    let installed = exe(pack).is_file();
    Status {
        id: pack.id.to_string(),
        label: pack.label.to_string(),
        installed,
        active: chosen == Some(pack.id) && installed,
        bytes: if installed { dir_bytes(&dir(pack)) } else { 0 },
        tag: TAG.to_string(),
    }
}

pub fn statuses(chosen: Option<&str>) -> Vec<Status> {
    PACKS.iter().map(|pack| status(pack, chosen)).collect()
}

fn send(channel: &Channel<Progress>, kind: &str, done: u64, total: u64, text: impl Into<String>) {
    let _ = channel.send(Progress {
        kind: kind.to_string(),
        done,
        total,
        text: text.into(),
    });
}

/// Download every archive of a pack, verify each SHA-256, unpack only the
/// server and root DLLs, and swap the result into app data. A failure at any
/// step leaves the previous pack (or none) and the CPU engine untouched.
pub async fn download(pack: &Pack, channel: Channel<Progress>) -> Result<(), String> {
    let packs = data_dir().join("packs");
    std::fs::create_dir_all(&packs)
        .map_err(|e| format!("cannot create {}: {e}", packs.display()))?;
    let staging = packs.join(format!("{}.new", pack.id));
    let _ = std::fs::remove_dir_all(&staging);

    let client = reqwest::Client::builder()
        .user_agent(concat!("NanoMind/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("cannot build the HTTP client: {e}"))?;

    let count = pack.archives.len();
    for (index, archive) in pack.archives.iter().enumerate() {
        let label = if count > 1 {
            format!(
                "Downloading the {} pack ({}/{count})",
                pack.label,
                index + 1
            )
        } else {
            format!("Downloading the {} pack", pack.label)
        };
        let zip_path = packs.join(format!("{}.{index}.part", pack.id));
        let _ = std::fs::remove_file(&zip_path);

        let address = url(archive.file);
        let response = client
            .get(&address)
            .send()
            .await
            .map_err(|e| format!("download failed: {e}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "download failed: HTTP {} from {address}",
                response.status()
            ));
        }
        let total = response.content_length().unwrap_or(0);
        send(&channel, "start", 0, total, label.clone());

        let mut file = File::create(&zip_path)
            .map_err(|e| format!("cannot write {}: {e}", zip_path.display()))?;
        let mut hasher = Sha256::new();
        let mut done: u64 = 0;
        let mut last = std::time::Instant::now();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(e) => {
                    let _ = std::fs::remove_file(&zip_path);
                    let _ = std::fs::remove_dir_all(&staging);
                    return Err(format!("download failed: {e}"));
                }
            };
            if let Err(e) = file.write_all(&chunk) {
                let _ = std::fs::remove_file(&zip_path);
                let _ = std::fs::remove_dir_all(&staging);
                return Err(format!("cannot write the pack: {e}"));
            }
            hasher.update(&chunk);
            done += chunk.len() as u64;
            if last.elapsed() >= Duration::from_millis(200) {
                send(&channel, "progress", done, total, label.clone());
                last = std::time::Instant::now();
            }
        }
        drop(file);

        let got = to_hex(&hasher.finalize());
        if got != archive.sha256 {
            let _ = std::fs::remove_file(&zip_path);
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!(
                "checksum mismatch for the {} pack: expected {}, got {got}. Nothing was installed.",
                pack.label, archive.sha256
            ));
        }

        send(
            &channel,
            "progress",
            done,
            total.max(done),
            "Verifying and unpacking",
        );
        if let Err(error) = extract(&zip_path, &staging) {
            let _ = std::fs::remove_dir_all(&staging);
            let _ = std::fs::remove_file(&zip_path);
            return Err(error);
        }
        let _ = std::fs::remove_file(&zip_path);
    }

    if probe_backend(&staging.join(SERVER)) != pack.backend {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!(
            "The downloaded engine did not report a {} device on this machine. The CPU engine stays in use.",
            pack.label
        ));
    }

    let dest = dir(pack);
    if dest.exists() {
        std::fs::remove_dir_all(&dest)
            .map_err(|e| format!("cannot replace {}: {e}", dest.display()))?;
    }
    std::fs::rename(&staging, &dest)
        .map_err(|e| format!("cannot move the pack into place: {e}"))?;
    send(&channel, "done", 1, 1, "verified");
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
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("the pack is not a readable zip: {e}"))?;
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
        return Err(format!("the pack did not contain {SERVER}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    #[test]
    fn every_pack_has_a_checksum_and_a_release_url() {
        assert_eq!(find("vulkan").map(|pack| pack.id), Some("vulkan"));
        assert_eq!(find("cuda").map(|pack| pack.id), Some("cuda"));
        assert_eq!(find("cpu").map(|pack| pack.id), None);
        assert_ne!(VULKAN.id, CUDA.id);
        for pack in PACKS {
            assert!(!pack.archives.is_empty());
            for archive in pack.archives {
                assert_eq!(archive.sha256.len(), 64);
                assert!(archive.sha256.chars().all(|c| c.is_ascii_hexdigit()));
                assert!(url(archive.file).ends_with(archive.file));
                assert!(url(archive.file).contains(TAG));
            }
        }
    }

    #[test]
    fn cuda_is_the_engine_zip_plus_the_runtime_zip() {
        assert_eq!(CUDA.backend, "cuda");
        assert_eq!(CUDA.archives.len(), 2);
        assert!(CUDA.archives[0].file.contains("win-cuda-12.4-x64"));
        assert!(CUDA.archives[1].file.starts_with("cudart-"));
        assert_ne!(CUDA.archives[0].sha256, CUDA.archives[1].sha256);
    }

    #[test]
    fn a_pack_is_active_only_when_it_is_the_chosen_one() {
        let none = statuses(None);
        assert_eq!(none.len(), 2);
        assert!(none.iter().all(|pack| !pack.active && !pack.installed));
        let chosen: Vec<_> = statuses(Some("cuda"))
            .into_iter()
            .filter(|p| p.active)
            .collect();
        assert!(chosen.is_empty());
    }

    #[test]
    fn only_the_server_and_root_dlls_are_kept() {
        assert_eq!(allowed("llama-server.exe"), Some("llama-server.exe"));
        assert_eq!(allowed("LLAMA-SERVER.EXE"), Some("llama-server.exe"));
        assert_eq!(allowed("ggml-vulkan.dll"), Some("ggml-vulkan.dll"));
        assert_eq!(allowed("cublas64_12.dll"), Some("cublas64_12.dll"));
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
        write_zip(
            &zip_path,
            &[
                ("llama-server.exe", b"server".as_slice()),
                ("ggml-vulkan.dll", b"dll".as_slice()),
                ("llama-cli.exe", b"tool".as_slice()),
                ("nested/ggml-vulkan.dll", b"nested".as_slice()),
            ],
        );
        let dest = base.join("out");
        extract(&zip_path, &dest).unwrap();
        assert!(dest.join("llama-server.exe").is_file());
        assert!(dest.join("ggml-vulkan.dll").is_file());
        assert!(!dest.join("llama-cli.exe").exists());
        assert!(!dest.join("nested").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The CUDA pack is two zips unpacked into one folder: the engine from the
    /// first, the CUDA runtime DLLs from the second.
    #[test]
    fn extract_merges_the_engine_and_runtime_archives() {
        let base = std::env::temp_dir().join(format!("nm-cuda-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let engine = base.join("engine.zip");
        let runtime = base.join("cudart.zip");
        write_zip(
            &engine,
            &[
                ("llama-server.exe", b"server".as_slice()),
                ("ggml-cuda.dll", b"ggml".as_slice()),
            ],
        );
        write_zip(
            &runtime,
            &[
                ("cudart64_12.dll", b"runtime".as_slice()),
                ("cublas64_12.dll", b"blas".as_slice()),
                ("cublasLt64_12.dll", b"blaslt".as_slice()),
                ("README.txt", b"notes".as_slice()),
            ],
        );
        let dest = base.join("out");
        extract(&engine, &dest).unwrap();
        extract(&runtime, &dest).unwrap();
        assert!(dest.join("llama-server.exe").is_file());
        assert!(dest.join("ggml-cuda.dll").is_file());
        assert!(dest.join("cudart64_12.dll").is_file());
        assert!(dest.join("cublas64_12.dll").is_file());
        assert!(dest.join("cublasLt64_12.dll").is_file());
        assert!(!dest.join("README.txt").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        for (name, body) in files {
            writer.start_file(*name, options).unwrap();
            writer.write_all(body).unwrap();
        }
        writer.finish().unwrap();
    }
}
