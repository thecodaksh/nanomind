//! Model downloads (ADR-005): resumable, SHA-256 checked, never trusted.
//!
//! Nothing here writes to the final file name until the digest matches, so a
//! dropped connection or a tampered mirror can never leave a half-model that
//! `llama-server` will happily try to load.
//!
//! `fetch` is the whole mechanism and takes any Hugging Face repo + file: the
//! pinned catalog uses it, and so does the Hugging Face browser (`hf.rs`).

use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::ipc::Channel;

use crate::catalog::Model;
use crate::db::to_hex;
use crate::engine::models_dir;

#[derive(Serialize, Clone, Debug)]
pub struct Progress {
    pub kind: String,
    pub done: u64,
    pub total: u64,
    pub text: String,
}

fn send(channel: &Channel<Progress>, kind: &str, done: u64, total: u64, text: impl Into<String>) {
    let _ = channel.send(Progress {
        kind: kind.to_string(),
        done,
        total,
        text: text.into(),
    });
}

pub fn local_path(file: &str) -> PathBuf {
    models_dir().join(file)
}

/// Size in bytes when the model is present and complete enough to load.
pub fn installed_size(model: &Model) -> Option<u64> {
    let path = local_path(&model.file);
    complete_size(&path)
}

/// Same check for a file outside the catalog (a local GGUF the user added).
pub fn complete_size(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() < 1024 {
        return None;
    }
    Some(meta.len())
}

/// Remove a downloaded model (and any partial download) from this machine.
/// The caller checks the engine first: Windows keeps a loaded GGUF locked.
pub fn delete(model: &Model) -> Result<(), String> {
    let dir = models_dir();
    let mut removed = false;

    for path in [
        dir.join(&model.file),
        dir.join(format!("{}.part", model.file)),
    ] {
        if !path.exists() {
            continue;
        }
        std::fs::remove_file(&path)
            .map_err(|e| format!("cannot delete {}: {e}", path.display()))?;
        removed = true;
    }

    if !removed {
        return Err(format!("{} is not on disk", model.id));
    }
    Ok(())
}

/// Download `repo/file` into `final_path`.
///
/// Resumes an existing `.part` beside it, hashes the bytes already on disk so
/// the digest covers the whole file, and renames into place only when the
/// SHA-256 matches `sha256`. A mismatch deletes the partial file.
pub async fn fetch(
    repo: &str,
    file: &str,
    sha256: &str,
    final_path: PathBuf,
    channel: &Channel<Progress>,
) -> Result<PathBuf, String> {
    let sha = sha256.trim().to_ascii_lowercase();
    if repo.trim().is_empty() || sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "{file} has no verified checksum. NanoMind will not download a model it cannot check."
        ));
    }

    let dir = final_path
        .parent()
        .ok_or_else(|| format!("{} has no folder", final_path.display()))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;

    let part_path = part_of(&final_path);

    if final_path.is_file() {
        match digest_of(&final_path) {
            Ok(existing) if existing == sha => {
                send(channel, "done", 1, 1, "already downloaded");
                return Ok(final_path);
            }
            _ => {
                // Present but wrong: treat it as absent.
                let _ = std::fs::remove_file(&final_path);
            }
        }
    }

    let mut offset = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
    let mut hasher = Sha256::new();
    if offset > 0 {
        let mut existing = std::fs::File::open(&part_path)
            .map_err(|e| format!("cannot resume {}: {e}", part_path.display()))?;
        std::io::copy(&mut existing, &mut hasher)
            .map_err(|e| format!("cannot read the partial file: {e}"))?;
    }

    let url = format!(
        "https://huggingface.co/{}/resolve/main/{}",
        repo.trim(),
        url_path(file)
    );

    let client = reqwest::Client::builder()
        .user_agent("NanoMind/0.1 (+local desktop app)")
        .connect_timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("cannot build the HTTP client: {e}"))?;

    let mut request = client.get(&url);
    if offset > 0 {
        request = request.header("range", format!("bytes={offset}-"));
    }
    let response = request
        .send()
        .await
        .map_err(|e| format!("download failed: {e}"))?;

    let status = response.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && offset > 0 {
        // The partial file is already the full size: hash it as it stands.
        let got = digest_of(&part_path)?;
        return finish(&part_path, &final_path, &got, &sha, channel);
    }
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 | 403 => format!("Hugging Face refused the download of {file} (gated or private)."),
            404 => format!("Hugging Face has no {file} at {repo}."),
            _ => format!("download failed: {status} from {url}"),
        });
    }

    let resumed = status == reqwest::StatusCode::PARTIAL_CONTENT;
    if !resumed && offset > 0 {
        // The server ignored the Range header: start over rather than append.
        offset = 0;
        hasher = Sha256::new();
    }

    let total = response.content_length().unwrap_or(0) + offset;
    let mut out = if resumed && offset > 0 {
        let mut out = std::fs::OpenOptions::new()
            .append(true)
            .open(&part_path)
            .map_err(|e| format!("cannot resume {}: {e}", part_path.display()))?;
        out.seek(SeekFrom::End(0))
            .map_err(|e| format!("cannot seek the partial file: {e}"))?;
        out
    } else {
        std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part_path)
            .map_err(|e| format!("cannot write {}: {e}", part_path.display()))?
    };

    send(
        channel,
        "start",
        offset,
        total,
        if offset > 0 { "resuming" } else { "starting" },
    );

    let mut done = offset;
    let mut tick = Instant::now();
    let mut stream = response.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("download interrupted: {e}"))?;
        out.write_all(&bytes)
            .map_err(|e| format!("cannot write the model: {e}"))?;
        hasher.update(&bytes);
        done += bytes.len() as u64;

        if tick.elapsed() >= Duration::from_millis(250) {
            send(channel, "progress", done, total, "");
            tick = Instant::now();
        }
    }

    out.flush()
        .map_err(|e| format!("cannot flush the model: {e}"))?;
    out.sync_all()
        .map_err(|e| format!("cannot flush the model: {e}"))?;
    drop(out);

    let got = to_hex(&hasher.finalize());
    finish(&part_path, &final_path, &got, &sha, channel)
}

/// Download one pinned catalog model.
pub async fn download(model: Model, channel: Channel<Progress>) -> Result<String, String> {
    let sha = model.sha256.trim().to_ascii_lowercase();
    if model.repo.trim().is_empty()
        || sha.len() != 64
        || !sha.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err(format!(
            "{} has no verified checksum in the catalog. NanoMind will not download a model it cannot check.",
            model.id
        ));
    }

    let path = local_path(&model.file);
    let path = fetch(&model.repo, &model.file, &sha, path, &channel).await?;
    Ok(path.display().to_string())
}

fn part_of(final_path: &Path) -> PathBuf {
    let mut name = OsString::from(final_path.file_name().unwrap_or_default());
    name.push(".part");
    final_path.with_file_name(name)
}

fn finish(
    part_path: &Path,
    final_path: &Path,
    got: &str,
    expected: &str,
    channel: &Channel<Progress>,
) -> Result<PathBuf, String> {
    if got != expected {
        let _ = std::fs::remove_file(part_path);
        return Err(format!(
            "checksum mismatch: expected {expected}, got {got}. The partial file was deleted."
        ));
    }

    if final_path.exists() {
        let _ = std::fs::remove_file(final_path);
    }
    std::fs::rename(part_path, final_path)
        .map_err(|e| format!("cannot move the model into place: {e}"))?;

    let size = std::fs::metadata(final_path).map(|m| m.len()).unwrap_or(0);
    send(channel, "done", size, size, "verified");
    Ok(final_path.to_path_buf())
}

fn digest_of(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("cannot read the model: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| format!("cannot read the model: {e}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(to_hex(&hasher.finalize()))
}

/// Percent-encode each path segment; repo file names may contain spaces.
fn url_path(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            let mut out = String::with_capacity(segment.len());
            for byte in segment.bytes() {
                if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                    out.push(byte as char);
                } else {
                    out.push_str(&format!("%{byte:02X}"));
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::{part_of, url_path};
    use std::path::Path;

    #[test]
    fn partial_files_sit_beside_the_target() {
        let part = part_of(Path::new("/models/Qwen3.5-4B-Q4_K_M.gguf"));
        assert_eq!(part, Path::new("/models/Qwen3.5-4B-Q4_K_M.gguf.part"));
    }

    #[test]
    fn file_paths_are_encoded_per_segment() {
        assert_eq!(url_path("a/Qwen 3.5.gguf"), "a/Qwen%203.5.gguf");
        assert_eq!(url_path("Qwen3.5-4B-Q4_K_M.gguf"), "Qwen3.5-4B-Q4_K_M.gguf");
    }
}
