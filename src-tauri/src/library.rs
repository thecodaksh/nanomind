//! GGUF files the user already has on disk.
//!
//! The catalog only lists models NanoMind has pinned. A GGUF downloaded by hand
//! (or by the Hugging Face browser) is registered here so it can be selected and
//! loaded like any other model. Nothing is copied or moved: the registry stores
//! the path, and the file stays where the user put it.
//!
//! The registry is a small JSON file in `%APPDATA%\NanoMind\local-models.json`.
//! Paths and checksums are not secrets, so this does not touch the keyring or
//! the encrypted history database.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::db::to_hex;
use crate::engine::data_dir;

/// Selection ids carry this prefix so a catalog id and a local file can never
/// collide.
pub const PREFIX: &str = "local:";

/// How deep a folder scan looks. Downloads folders are usually flat, but a
/// browser that keeps one folder per download is common too.
const SCAN_DEPTH: usize = 3;
const SCAN_LIMIT: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    /// What `select_model` accepts, e.g. `local:qwen3.5-4b-q4_k_m-7f3a9c21`.
    pub id: String,
    /// File stem, e.g. `Qwen3.5-4B-Q4_K_M`.
    pub name: String,
    /// Absolute path to the GGUF on this machine.
    pub path: String,
    pub size_bytes: u64,
    /// SHA-256 of the file; empty only for an entry written by an older build.
    #[serde(default)]
    pub sha256: String,
    /// Hugging Face repo it came from; empty for a hand-added file.
    #[serde(default)]
    pub repo: String,
    pub added_at: i64,
}

/// A GGUF found by scanning a folder, before it is added.
#[derive(Serialize, Clone, Debug)]
pub struct Candidate {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub registered: bool,
}

/// One writer at a time; the file is small and rewritten whole.
static LOCK: Mutex<()> = Mutex::new(());

fn registry_path() -> PathBuf {
    data_dir().join("local-models.json")
}

pub fn list() -> Vec<Entry> {
    let path = registry_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<Entry>>(&text) {
        Ok(entries) => entries,
        Err(error) => {
            // A damaged registry must not make every model disappear silently.
            eprintln!("local-models.json: {error}");
            Vec::new()
        }
    }
}

pub fn find(id: &str) -> Option<Entry> {
    list().into_iter().find(|entry| entry.id == id)
}

/// Register a GGUF. `known_sha` skips hashing when the caller has just verified
/// the file (the downloader does), which saves reading several gigabytes twice.
pub fn add(path: &str, repo: &str, known_sha: Option<&str>) -> Result<Entry, String> {
    let _guard = LOCK
        .lock()
        .map_err(|_| "the model list is busy".to_string())?;

    let cleaned = clean_path(path)?;
    let meta = std::fs::metadata(&cleaned)
        .map_err(|e| format!("cannot read {}: {e}", cleaned.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", cleaned.display()));
    }
    if !is_gguf(&cleaned) {
        return Err(format!(
            "{} is not a GGUF file. NanoMind loads GGUF models only.",
            cleaned.display()
        ));
    }

    let sha = match known_sha.map(str::trim).filter(|sha| sha.len() == 64) {
        Some(sha) => sha.to_ascii_lowercase(),
        None => sha256_of(&cleaned)?,
    };

    let name = cleaned
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .filter(|stem| !stem.trim().is_empty())
        .unwrap_or_else(|| "local model".to_string());

    let entry = Entry {
        id: id_for(&name, &sha),
        name,
        path: cleaned.display().to_string(),
        size_bytes: meta.len(),
        sha256: sha,
        repo: repo.trim().to_string(),
        added_at: now(),
    };

    let mut entries = list();
    // The same file can be added again (a re-download, a fixed checksum): keep
    // one row per path, Windows paths compared case-insensitively.
    entries.retain(|old| !same_path(&old.path, &entry.path) && old.id != entry.id);
    entries.push(entry.clone());
    write(&entries)?;
    Ok(entry)
}

pub fn remove(id: &str) -> Result<(), String> {
    let _guard = LOCK
        .lock()
        .map_err(|_| "the model list is busy".to_string())?;
    let mut entries = list();
    let before = entries.len();
    entries.retain(|entry| entry.id != id);
    if entries.len() == before {
        return Err(format!("{id} is not in the local list"));
    }
    write(&entries)
}

/// GGUF files in `dir` (default: the user's Downloads folder) that are not
/// registered yet. Never follows a link out of the folder.
pub fn scan(dir: Option<&str>) -> Result<Vec<Candidate>, String> {
    let root = match dir.map(str::trim).filter(|dir| !dir.is_empty()) {
        Some(dir) => clean_path(dir)?,
        None => downloads_dir()
            .ok_or_else(|| "no Downloads folder on this machine; type the file path".to_string())?,
    };
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }

    let registered = list();
    let mut found = Vec::new();
    walk(&root, SCAN_DEPTH, &mut found);

    let mut candidates: Vec<Candidate> = found
        .into_iter()
        .filter(|path| is_gguf(path))
        .filter_map(|path| {
            let meta = std::fs::metadata(&path).ok()?;
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_default();
            let shown = path.display().to_string();
            Some(Candidate {
                registered: registered
                    .iter()
                    .any(|entry| same_path(&entry.path, &shown)),
                path: shown,
                name,
                size_bytes: meta.len(),
            })
        })
        .collect();

    candidates.sort_by_key(|candidate| candidate.path.to_lowercase());
    candidates.truncate(SCAN_LIMIT);
    Ok(candidates)
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || out.len() >= SCAN_LIMIT {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // `file_type` does not follow links, so a shortcut to another drive is
        // not walked.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(&path, depth - 1, out);
        } else if kind.is_file() {
            out.push(path);
            if out.len() >= SCAN_LIMIT {
                return;
            }
        }
    }
}

fn downloads_dir() -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()?;
    let dir = PathBuf::from(home).join("Downloads");
    dir.is_dir().then_some(dir)
}

fn write(entries: &[Entry]) -> Result<(), String> {
    let path = registry_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(entries)
        .map_err(|e| format!("cannot write the local model list: {e}"))?;
    std::fs::write(&path, text).map_err(|e| format!("cannot save {}: {e}", path.display()))
}

/// A selection id that survives a rename and is stable for one file: the slug
/// of the model name plus the first eight hex digits of its checksum.
fn id_for(name: &str, sha: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
        if slug.len() >= 40 {
            break;
        }
    }
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "model" } else { slug };
    let tail = if sha.len() >= 8 { &sha[..8] } else { sha };
    format!("{PREFIX}{slug}-{tail}")
}

fn clean_path(path: &str) -> Result<PathBuf, String> {
    let path = path.trim().trim_matches('"').trim();
    if path.is_empty() {
        return Err("type the path to the GGUF file".to_string());
    }
    let path = PathBuf::from(path);
    // Not `canonicalize`: on Windows that prefixes `\\?\`, which the model path
    // would then show and the sidecar would have to open. A full path is enough.
    if !path.is_absolute() {
        return Err(format!(
            "{} is not a full path. Add the drive and folder, e.g. C:\\Users\\you\\Downloads\\model.gguf",
            path.display()
        ));
    }
    Ok(path)
}

fn same_path(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|age| age.as_secs() as i64)
        .unwrap_or(0)
}

/// GGUF begins with the ASCII magic `GGUF`. A file extension proves nothing.
pub fn is_gguf(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).is_ok() && &magic == b"GGUF"
}

/// Streaming SHA-256, so a 20 GB file does not have to fit in memory.
pub fn sha256_of(path: &Path) -> Result<String, String> {
    let mut file =
        std::fs::File::open(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(to_hex(&hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::{PREFIX, id_for};

    #[test]
    fn ids_are_prefixed_and_carry_a_checksum_tail() {
        let id = id_for("Qwen3.5-4B-Q4_K_M", "0123456789abcdef0123");
        assert_eq!(id, format!("{PREFIX}qwen3-5-4b-q4-k-m-01234567"));
    }

    /// Two different files with the same name must not collide.
    #[test]
    fn the_checksum_separates_same_named_files() {
        let a = id_for("model", "aaaaaaaaaaaaaaaa");
        let b = id_for("model", "bbbbbbbbbbbbbbbb");
        assert_ne!(a, b);
    }

    #[test]
    fn an_empty_name_still_produces_an_id() {
        assert_eq!(id_for("", "abcdef0123456789"), "local:model-abcdef01");
    }

    /// A `.gguf` name proves nothing: the magic bytes do, and the hash covers
    /// exactly the bytes on disk.
    #[test]
    fn the_magic_bytes_decide_and_the_hash_covers_the_file() {
        let dir = std::env::temp_dir().join(format!("nanomind-gguf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let real = dir.join("model.gguf");
        std::fs::write(&real, b"GGUF").unwrap();
        let fake = dir.join("nope.gguf");
        std::fs::write(&fake, b"NOPE").unwrap();

        assert!(super::is_gguf(&real));
        assert!(!super::is_gguf(&fake));
        assert_eq!(
            super::sha256_of(&real).unwrap(),
            "b83633aa785344791618f2fddf131b010ea04912a60430760b070bad293f65bd"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
