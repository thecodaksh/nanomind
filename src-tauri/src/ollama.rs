//! Ollama re-use: list and load the GGUF blobs Ollama already downloaded.
//!
//! Ollama keeps each model as an extension-less blob under
//! `%USERPROFILE%\.ollama\models\blobs`, described by a JSON manifest. Reading
//! the manifests means NanoMind does not need Ollama running, and
//! `llama-server` can load a blob directly because it is a plain GGUF file.
//! Nothing here writes to, copies or deletes anything in Ollama's store.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;

/// Selection ids carry this prefix so a catalog id and an Ollama name can
/// never collide.
pub const PREFIX: &str = "ollama:";

const MODEL_LAYER: &str = "application/vnd.ollama.image.model";

#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    /// What `select_model` accepts, e.g. `ollama:llama3.2:1b`.
    pub id: String,
    /// What Ollama calls it, e.g. `llama3.2:1b`.
    pub name: String,
    pub size_gb: f32,
    /// Unix seconds; newest first is the order people expect from `ollama list`.
    pub modified: u64,
}

#[derive(serde::Deserialize)]
struct Manifest {
    layers: Vec<Layer>,
}

#[derive(serde::Deserialize)]
struct Layer {
    #[serde(rename = "mediaType")]
    media_type: String,
    digest: String,
}

pub fn list() -> Vec<Entry> {
    let Some(root) = root() else {
        return Vec::new();
    };

    let mut entries: Vec<Entry> = Vec::new();

    // Current Ollama writes `manifests-v2`; older pulls left `manifests` behind.
    // Both can describe the same model, so each name is listed once.
    for folder in ["manifests-v2", "manifests"] {
        let dir = root.join(folder);
        if !dir.is_dir() {
            continue;
        }

        let mut files = Vec::new();
        manifest_files(&dir, 6, &mut files);

        for manifest in files {
            let Some(name) = name_of(&dir, &manifest) else {
                continue;
            };
            if entries.iter().any(|entry| entry.name == name) {
                continue;
            }
            let Some(blob) = model_blob(&root, &manifest) else {
                continue;
            };
            let Ok(meta) = std::fs::metadata(&blob) else {
                continue;
            };
            if meta.len() < 1024 * 1024 || !is_gguf(&blob) {
                continue;
            }

            entries.push(Entry {
                id: format!("{PREFIX}{name}"),
                name,
                size_gb: meta.len() as f32 / 1_073_741_824.0,
                modified: meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|age| age.as_secs())
                    .unwrap_or(0),
            });
        }
    }

    entries.sort_by_key(|entry| std::cmp::Reverse(entry.modified));
    entries
}

/// Blob path for a name such as `llama3.2:1b`; accepts the prefixed id too.
pub fn find(name: &str) -> Option<(String, PathBuf)> {
    let name = name.strip_prefix(PREFIX).unwrap_or(name);
    let root = root()?;

    for folder in ["manifests-v2", "manifests"] {
        let dir = root.join(folder);
        if !dir.is_dir() {
            continue;
        }

        let mut files = Vec::new();
        manifest_files(&dir, 6, &mut files);

        for manifest in files {
            if name_of(&dir, &manifest).as_deref() != Some(name) {
                continue;
            }
            let Some(blob) = model_blob(&root, &manifest) else {
                continue;
            };
            if !is_gguf(&blob) {
                continue;
            }
            return Some((name.to_string(), blob));
        }
    }

    None
}

fn root() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("OLLAMA_MODELS") {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return Some(path);
        }
    }

    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()?;
    let path = PathBuf::from(home).join(".ollama").join("models");
    path.is_dir().then_some(path)
}

fn manifest_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            manifest_files(&path, depth - 1, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

/// `.../library/llama3.2/1b` → `llama3.2:1b`.
fn name_of(base: &Path, manifest: &Path) -> Option<String> {
    let relative = manifest.strip_prefix(base).ok()?;
    let parts: Vec<String> = relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_string())
        .collect();

    match parts.len() {
        0 | 1 => None,
        2 => Some(format!("{}:latest", parts[0])),
        _ => Some(format!(
            "{}:{}",
            parts[parts.len() - 2],
            parts[parts.len() - 1]
        )),
    }
}

fn model_blob(root: &Path, manifest: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(manifest).ok()?;
    let parsed: Manifest = serde_json::from_str(&text).ok()?;
    let digest = parsed
        .layers
        .iter()
        .find(|layer| layer.media_type == MODEL_LAYER)?
        .digest
        .strip_prefix("sha256:")?;

    if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }

    let blob = root.join("blobs").join(format!("sha256-{digest}"));
    blob.is_file().then_some(blob)
}

/// Ollama blobs are stored verbatim, so the magic bytes prove it is a GGUF.
fn is_gguf(path: &Path) -> bool {
    use std::io::Read;

    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).is_ok() && &magic == b"GGUF"
}
