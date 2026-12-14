//! Hugging Face browsing: search GGUF repos, list their files, download one.
//!
//! Only the public API is read — no account, no token. The file's SHA-256 is the
//! LFS object id the API reports, so a download still ends with the same check
//! the pinned catalog gets (ADR-005): a file that does not match is deleted.
//!
//! Requests go out only when the user asks: opening the Models page never
//! contacts Hugging Face on its own.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use crate::engine::models_dir;
use crate::library;
use crate::models::{self, Progress};

const API: &str = "https://huggingface.co/api";

#[derive(Serialize, Clone, Debug)]
pub struct Repo {
    pub id: String,
    pub downloads: u64,
    pub likes: u64,
    /// Last change, ISO-8601, as Hugging Face reports it.
    pub updated: String,
}

/// One `.gguf` inside a repo.
#[derive(Serialize, Clone, Debug)]
pub struct File {
    pub repo: String,
    /// Path inside the repo; may contain a folder.
    pub path: String,
    /// File name only, for display and selection.
    pub name: String,
    pub size_bytes: u64,
    /// SHA-256 of exactly this file (`lfs.oid`); empty when not verifiable.
    pub sha256: String,
    /// Quantisation parsed from the file name, e.g. `Q4_K_M`; empty if unknown.
    pub quant: String,
}

#[derive(Deserialize)]
struct RawRepo {
    #[serde(default)]
    id: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    likes: u64,
    #[serde(default, rename = "lastModified")]
    last_modified: String,
}

#[derive(Deserialize)]
struct RawFile {
    #[serde(default)]
    path: String,
    #[serde(default)]
    size: u64,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    lfs: Option<RawLfs>,
}

#[derive(Deserialize)]
struct RawLfs {
    #[serde(default)]
    oid: String,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("NanoMind/0.1 (+local desktop app)")
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(40))
        .build()
        .map_err(|e| format!("cannot build the HTTP client: {e}"))
}

/// Most-downloaded GGUF repos, or the ones matching `query`.
pub async fn search(query: &str, limit: usize) -> Result<Vec<Repo>, String> {
    let query = query.trim();
    let limit = limit.clamp(1, 50);

    let mut url = format!("{API}/models?filter=gguf&sort=downloads&direction=-1&limit={limit}");
    if !query.is_empty() {
        url.push_str("&search=");
        url.push_str(&encode(query));
    }

    let response = client()?
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("cannot reach Hugging Face: {e}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            429 => "Hugging Face is rate-limiting this machine. Wait a moment and search again."
                .to_string(),
            503 => "Hugging Face is unavailable right now. Try again shortly.".to_string(),
            code => format!("Hugging Face answered {code} for this search."),
        });
    }

    let raw: Vec<RawRepo> = response
        .json()
        .await
        .map_err(|e| format!("Hugging Face sent something unreadable: {e}"))?;

    Ok(raw
        .into_iter()
        .filter(|repo| !repo.id.trim().is_empty() && repo.id.contains('/'))
        .map(|repo| Repo {
            id: repo.id,
            downloads: repo.downloads,
            likes: repo.likes,
            updated: repo.last_modified,
        })
        .collect())
}

/// Every `.gguf` in a repo, smallest first: the one that fits the machine is
/// usually near the top.
pub async fn files(repo: &str) -> Result<Vec<File>, String> {
    let repo = clean_repo(repo)?;
    let url = format!("{API}/models/{repo}/tree/main?recursive=true&limit=1000");

    let response = client()?
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("cannot reach Hugging Face: {e}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 | 403 => format!("{repo} is gated or private; NanoMind cannot read its files."),
            404 => format!("{repo} has no main branch NanoMind can read."),
            code => format!("Hugging Face answered {code} for {repo}."),
        });
    }

    let raw: Vec<RawFile> = response
        .json()
        .await
        .map_err(|e| format!("Hugging Face sent something unreadable: {e}"))?;

    let mut files: Vec<File> = raw
        .into_iter()
        .filter(|file| file.kind == "file" || file.kind.is_empty())
        .filter(|file| file.path.to_ascii_lowercase().ends_with(".gguf"))
        .filter_map(|file| {
            let sha256 = file.lfs?.oid.trim().to_ascii_lowercase();
            // An unpinned file cannot be verified, and a download that cannot be
            // verified is one NanoMind refuses.
            if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            let name = file
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&file.path)
                .to_string();
            Some(File {
                repo: repo.clone(),
                quant: quant_of(&name),
                path: file.path,
                name,
                size_bytes: file.size,
                sha256,
            })
        })
        .collect();

    files.sort_by_key(|file| file.size_bytes);
    Ok(files)
}

/// Download one file and register it, so it can be selected straight away.
pub async fn download(
    repo: &str,
    path: &str,
    sha256: &str,
    channel: &Channel<Progress>,
) -> Result<library::Entry, String> {
    let repo = clean_repo(repo)?;
    let sha = sha256.trim().to_ascii_lowercase();
    if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "{path} has no SHA-256 from Hugging Face. NanoMind will not download a model it cannot check."
        ));
    }

    let destination = destination(&repo, path)?;
    models::fetch(&repo, path, &sha, destination.clone(), channel).await?;

    let destination = destination.display().to_string();
    tokio::task::spawn_blocking(move || library::add(&destination, &repo, Some(&sha)))
        .await
        .map_err(|e| format!("cannot register the download: {e}"))?
}

/// `models/hf/<owner>__<repo>/<file>`: one folder per repo, one name per file,
/// so two repos cannot overwrite each other's quants.
fn destination(repo: &str, path: &str) -> Result<PathBuf, String> {
    let (owner, name) = repo
        .split_once('/')
        .ok_or_else(|| format!("{repo} is not a Hugging Face repo id"))?;
    let file = path.rsplit('/').next().unwrap_or(path);
    let file = sanitize(file);
    if file.is_empty() {
        return Err(format!("{path} is not a file name NanoMind can save"));
    }
    Ok(models_dir()
        .join("hf")
        .join(format!("{owner}__{name}"))
        .join(file))
}

fn clean_repo(repo: &str) -> Result<String, String> {
    let repo = repo.trim();
    let (owner, name) = repo
        .split_once('/')
        .ok_or_else(|| format!("{repo} is not a Hugging Face repo id"))?;
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return Err(format!("{repo} is not a Hugging Face repo id"));
    }
    if !owner.chars().all(safe_component_char) || !name.chars().all(safe_component_char) {
        return Err(format!(
            "{repo} has characters NanoMind does not use in a path"
        ));
    }
    Ok(format!("{owner}/{name}"))
}

fn safe_component_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .take(120)
        .collect()
}

/// Quantisation token in a GGUF file name. Longest match wins, so `Q4_K_M` is
/// not reported as `Q4_0`.
pub fn quant_of(name: &str) -> String {
    const QUANTS: &[&str] = &[
        "IQ1_S", "IQ1_M", "IQ2_XXS", "IQ2_XS", "IQ2_S", "IQ2_M", "IQ3_XXS", "IQ3_XS", "IQ3_S",
        "IQ3_M", "IQ4_XS", "IQ4_NL", "Q2_K_S", "Q2_K", "Q3_K_S", "Q3_K_M", "Q3_K_L", "Q4_0",
        "Q4_1", "Q4_K_S", "Q4_K_M", "Q5_0", "Q5_1", "Q5_K_S", "Q5_K_M", "Q6_K", "Q8_0", "BF16",
        "F16", "F32",
    ];

    let upper = name.to_ascii_uppercase();
    let mut best = "";
    for quant in QUANTS {
        if quant.len() > best.len() && upper.contains(quant) {
            best = quant;
        }
    }
    best.to_string()
}

/// Percent-encode a query value; keeps the request valid for names with spaces.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{clean_repo, destination, encode, quant_of};

    #[test]
    fn quants_come_from_the_file_name() {
        assert_eq!(quant_of("Qwen3.5-4B-Q4_K_M.gguf"), "Q4_K_M");
        assert_eq!(quant_of("gemma-4-26B-A4B-it-UD-Q4_K_M.gguf"), "Q4_K_M");
        assert_eq!(quant_of("model-IQ4_XS.gguf"), "IQ4_XS");
        assert_eq!(quant_of("model-Q8_0.gguf"), "Q8_0");
        assert_eq!(quant_of("model.gguf"), "");
    }

    #[test]
    fn repo_ids_are_narrowed_to_owner_and_name() {
        assert_eq!(
            clean_repo("unsloth/Qwen3.5-4B-GGUF").unwrap(),
            "unsloth/Qwen3.5-4B-GGUF"
        );
        assert!(clean_repo("unsloth").is_err());
        assert!(clean_repo("../../etc/passwd").is_err());
        assert!(clean_repo("owner/name/extra").is_err());
    }

    #[test]
    fn a_repo_keeps_its_own_folder() {
        let path = destination("unsloth/Qwen3.5-4B-GGUF", "Qwen3.5-4B-Q4_K_M.gguf").unwrap();
        assert!(path.ends_with("hf/unsloth__Qwen3.5-4B-GGUF/Qwen3.5-4B-Q4_K_M.gguf"));
        // A nested file name is flattened, never used as a traversal.
        let nested = destination("a/b", "sub/../../x.gguf").unwrap();
        assert!(nested.ends_with("x.gguf"));
    }

    #[test]
    fn queries_are_encoded() {
        assert_eq!(encode("qwen 3.5"), "qwen%203.5");
        assert_eq!(encode("Qwen3.5-4B-GGUF"), "Qwen3.5-4B-GGUF");
    }
}
