//! File tools, behind a user-chosen folder allowlist.
//!
//! The model never gets a path it can invent: every request is resolved against
//! a folder the user added by hand, canonicalised, and refused if it lands
//! outside. Reads are UTF-8 up to 32 KiB, folders list at most 200 entries, and
//! every call is written to the audit table. `write_file` is the only verb that
//! changes anything: it needs the user's click for every call, never deletes,
//! and copies the previous contents into NanoMind's trash folder first.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::db::Store;

const SETTING_ROOTS: &str = "tool_roots";
const MAX_BYTES: u64 = 32 * 1024;
const MAX_ENTRIES: usize = 200;
const MAX_WRITE_BYTES: usize = 64 * 1024;
/// Replacing a huge file would copy it into the trash first; refuse instead.
const MAX_REPLACE_BYTES: u64 = 1024 * 1024;
const WRITE: &str = "write_file";
const MKDIR: &str = "make_folder";
/// A search reads many files; these keep one call from turning into a scan of
/// the whole disk or a flood of matches into the model's context.
const SEARCH_MATCHES: usize = 60;
const SEARCH_FILES: usize = 500;
const SEARCH_BYTES: u64 = 256 * 1024;
const SEARCH_DEPTH: usize = 8;
const MATCH_CHARS: usize = 160;

#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
}

#[derive(Deserialize, Default)]
struct Args {
    #[serde(default)]
    path: String,
}

pub fn roots(store: Option<&Store>) -> Vec<String> {
    let stored = store.and_then(|store| store.setting(SETTING_ROOTS).ok().flatten());
    let mut list: Vec<String> = stored
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    // A folder that moved or was unplugged stops being a root; keeping it would
    // only produce confusing refusals.
    list.retain(|root| Path::new(root).is_dir());
    list
}

pub fn add_root(store: Option<&Store>, raw: &str) -> Result<Vec<String>, String> {
    let store = store.ok_or_else(|| "the settings database is unavailable".to_string())?;
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("paste the path of a folder".to_string());
    }
    let canonical =
        std::fs::canonicalize(raw).map_err(|error| format!("cannot open {raw}: {error}"))?;
    if !canonical.is_dir() {
        return Err(format!("{} is not a folder", canonical.display()));
    }

    let mut list = roots(Some(store));
    let text = canonical.display().to_string();
    if !list.iter().any(|root| root.eq_ignore_ascii_case(&text)) {
        list.push(text);
    }
    store.set_setting(
        SETTING_ROOTS,
        &serde_json::to_string(&list).map_err(|error| error.to_string())?,
    )?;
    Ok(list)
}

pub fn remove_root(store: Option<&Store>, raw: &str) -> Result<Vec<String>, String> {
    let store = store.ok_or_else(|| "the settings database is unavailable".to_string())?;
    let raw = raw.trim();
    let list: Vec<String> = roots(Some(store))
        .into_iter()
        .filter(|root| !root.eq_ignore_ascii_case(raw))
        .collect();
    if list.is_empty() {
        store.clear_setting(SETTING_ROOTS)?;
    } else {
        store.set_setting(
            SETTING_ROOTS,
            &serde_json::to_string(&list).map_err(|error| error.to_string())?,
        )?;
    }
    Ok(list)
}

/// Canonicalise both sides: that defeats `..`, an absolute path and a symlink
/// pointing out of the folder, which a string prefix check would let through.
fn resolve(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative = relative.trim();
    if relative.is_empty() {
        return Err("no path was given".to_string());
    }
    let canonical = std::fs::canonicalize(root.join(relative))
        .map_err(|error| format!("cannot open {relative}: {error}"))?;
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    if !canonical.starts_with(&root) {
        return Err(format!(
            "{relative} is outside the folders the user allowed"
        ));
    }
    Ok(canonical)
}

fn locate(roots: &[String], relative: &str) -> Result<PathBuf, String> {
    if roots.is_empty() {
        return Err("no folder is allowed yet; add one in Settings".to_string());
    }
    let mut last = String::new();
    for root in roots {
        match resolve(Path::new(root), relative) {
            Ok(path) => return Ok(path),
            Err(error) => last = error,
        }
    }
    Err(last)
}

pub fn read_file(roots: &[String], relative: &str) -> Result<String, String> {
    let path = locate(roots, relative)?;
    let meta =
        std::fs::metadata(&path).map_err(|error| format!("cannot read {relative}: {error}"))?;
    if meta.is_dir() {
        return Err(format!("{relative} is a folder; list it instead"));
    }
    if meta.len() > MAX_BYTES {
        return Err(format!(
            "{relative} is {} KiB; one read is capped at {} KiB",
            meta.len() / 1024,
            MAX_BYTES / 1024
        ));
    }
    let bytes = std::fs::read(&path).map_err(|error| format!("cannot read {relative}: {error}"))?;
    if bytes.iter().take(1024).any(|byte| *byte == 0) {
        return Err(format!("{relative} looks binary, not text"));
    }
    String::from_utf8(bytes).map_err(|_| format!("{relative} is not UTF-8 text"))
}

pub fn list_dir(roots: &[String], relative: &str) -> Result<Vec<Entry>, String> {
    if relative.trim().is_empty() {
        return Ok(roots
            .iter()
            .map(|root| Entry {
                name: root.clone(),
                dir: true,
            })
            .collect());
    }

    let path = locate(roots, relative)?;
    if !path.is_dir() {
        return Err(format!("{relative} is not a folder"));
    }
    let mut entries: Vec<Entry> = std::fs::read_dir(&path)
        .map_err(|error| format!("cannot list {relative}: {error}"))?
        .filter_map(Result::ok)
        .map(|entry| Entry {
            dir: entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false),
            name: entry.file_name().to_string_lossy().to_string(),
        })
        .collect();
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.cmp(&b.name)));
    entries.truncate(MAX_ENTRIES);
    Ok(entries)
}

/// A write the model asked for, resolved but not performed: the caller shows
/// this to the user and only writes after they allow it.
pub struct Preview {
    path: String,
    bytes: usize,
    replaces: bool,
    folder: bool,
}

impl Preview {
    /// The one line the approval card shows.
    pub fn summary(&self) -> String {
        if self.folder {
            format!("create folder {}", self.path)
        } else if self.replaces {
            format!(
                "replace {} · {} bytes · the current version goes to the trash",
                self.path, self.bytes
            )
        } else {
            format!("create {} · {} bytes", self.path, self.bytes)
        }
    }
}

/// The target of a write may not exist yet, so its parent is what gets
/// canonicalised. A `..`, a drive-letter path or a link pointing out of the
/// root is refused before anything is created.
fn resolve_new(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative = relative.trim();
    if relative.is_empty() {
        return Err("no path was given".to_string());
    }
    let given = Path::new(relative);
    if given.is_absolute()
        || given
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::Prefix(_)))
    {
        return Err(format!(
            "{relative} is outside the folders the user allowed"
        ));
    }

    let parent = given.parent().unwrap_or(Path::new(""));
    let canonical_parent = std::fs::canonicalize(root.join(parent))
        .map_err(|error| format!("cannot open {relative}: {error}"))?;
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    if !canonical_parent.starts_with(&root) {
        return Err(format!(
            "{relative} is outside the folders the user allowed"
        ));
    }
    let name = given
        .file_name()
        .ok_or_else(|| format!("{relative} has no file name"))?;
    Ok(canonical_parent.join(name))
}

fn locate_new(roots: &[String], relative: &str) -> Result<PathBuf, String> {
    if roots.is_empty() {
        return Err("no folder is allowed yet; add one in Settings".to_string());
    }
    let mut last = String::new();
    for root in roots {
        match resolve_new(Path::new(root), relative) {
            Ok(path) => return Ok(path),
            Err(error) => last = error,
        }
    }
    Err(last)
}

#[derive(Deserialize, Default)]
struct WriteArgs {
    #[serde(default)]
    path: String,
    #[serde(default)]
    content: String,
}

/// Writes only ever land in `%APPDATA%\NanoMind\trash`, never beside the file,
/// so removing an allowed folder leaves no NanoMind files behind.
pub fn trash_dir() -> PathBuf {
    crate::engine::data_dir().join("trash")
}

pub fn needs_approval(name: &str) -> bool {
    name == WRITE || name == MKDIR
}

/// Resolve and size a write without doing it. An invalid request is answered
/// with an error for the model instead of a prompt, so the user is never asked
/// to approve something that cannot happen.
pub fn preview(roots: &[String], name: &str, arguments: &str) -> Result<Preview, String> {
    if name == MKDIR {
        let args: Args = serde_json::from_str(arguments)
            .map_err(|_| "the folder arguments are not valid JSON".to_string())?;
        if args.path.trim().is_empty() {
            return Err("no path was given".to_string());
        }
        let target = locate_new(roots, &args.path)?;
        if target.exists() {
            return Err(if target.is_dir() {
                format!("{} is already a folder", args.path.trim())
            } else {
                format!("{} is a file", args.path.trim())
            });
        }
        return Ok(Preview {
            path: args.path.trim().to_string(),
            bytes: 0,
            replaces: false,
            folder: true,
        });
    }
    if !needs_approval(name) {
        return Err(format!("{name} does not need approval"));
    }
    let args: WriteArgs = serde_json::from_str(arguments)
        .map_err(|_| "the write arguments are not valid JSON".to_string())?;
    if args.path.trim().is_empty() {
        return Err("no path was given".to_string());
    }
    if args.content.len() > MAX_WRITE_BYTES {
        return Err(format!(
            "{} is {} KiB; one write is capped at 64 KiB",
            args.path.trim(),
            args.content.len() / 1024
        ));
    }
    let target = locate_new(roots, &args.path)?;
    if target.is_dir() {
        return Err(format!("{} is a folder", args.path.trim()));
    }
    let replaces = target.exists();
    if replaces {
        let size = std::fs::metadata(&target)
            .map_err(|error| format!("cannot read {}: {error}", args.path.trim()))?
            .len();
        if size > MAX_REPLACE_BYTES {
            return Err(format!(
                "{} is {} KiB; this tool only rewrites files up to 1 MiB",
                args.path.trim(),
                size / 1024
            ));
        }
    }
    Ok(Preview {
        path: args.path.trim().to_string(),
        bytes: args.content.len(),
        replaces,
        folder: false,
    })
}

pub fn make_folder(roots: &[String], relative: &str) -> Result<(), String> {
    let target = locate_new(roots, relative)?;
    if target.exists() {
        return Err(if target.is_dir() {
            format!("{relative} is already a folder")
        } else {
            format!("{relative} is a file")
        });
    }
    std::fs::create_dir(&target).map_err(|error| format!("cannot create {relative}: {error}"))
}

/// Write, keeping the previous contents. `trash` is a parameter so a test can
/// point it at a temp folder instead of the real app data.
fn write_at(
    roots: &[String],
    relative: &str,
    content: &str,
    trash: &Path,
) -> Result<(usize, Option<PathBuf>), String> {
    if content.len() > MAX_WRITE_BYTES {
        return Err(format!(
            "{relative} is {} KiB; one write is capped at 64 KiB",
            content.len() / 1024
        ));
    }
    let target = locate_new(roots, relative)?;
    if target.is_dir() {
        return Err(format!("{relative} is a folder"));
    }

    let mut backup = None;
    if target.exists() {
        let size = std::fs::metadata(&target)
            .map_err(|error| format!("cannot read {relative}: {error}"))?
            .len();
        if size > MAX_REPLACE_BYTES {
            return Err(format!(
                "{relative} is {} KiB; this tool only rewrites files up to 1 MiB",
                size / 1024
            ));
        }
        std::fs::create_dir_all(trash)
            .map_err(|error| format!("cannot create {}: {error}", trash.display()))?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0);
        let name = target
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".to_string());
        let slot = trash.join(format!("{stamp}-{name}"));
        std::fs::copy(&target, &slot)
            .map_err(|error| format!("cannot keep the previous {name}: {error}"))?;
        backup = Some(slot);
    }

    std::fs::write(&target, content)
        .map_err(|error| format!("cannot write {relative}: {error}"))?;
    Ok((content.len(), backup))
}

/// What the audit row records: the request, never the file's contents.
/// `write_file`'s arguments carry the new text, so only the path is kept.
pub fn detail(name: &str, arguments: &str) -> String {
    if name == WRITE
        && let Ok(args) = serde_json::from_str::<WriteArgs>(arguments)
    {
        return format!("write {}", args.path.trim());
    }
    if name == MKDIR
        && let Ok(args) = serde_json::from_str::<Args>(arguments)
    {
        return format!("mkdir {}", args.path.trim());
    }
    arguments.to_string()
}

#[derive(Deserialize, Default)]
struct SearchArgs {
    #[serde(default)]
    path: String,
    #[serde(default)]
    query: String,
}

/// Case-insensitive substring search over the text files in a folder. Returns
/// `path:line: text` lines and how many files were read, both bounded.
pub fn search(
    roots: &[String],
    relative: &str,
    query: &str,
) -> Result<(Vec<String>, usize), String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("no search text was given".to_string());
    }
    let needle = query.to_lowercase();

    let mut starts: Vec<PathBuf> = Vec::new();
    if relative.trim().is_empty() {
        if roots.is_empty() {
            return Err("no folder is allowed yet; add one in Settings".to_string());
        }
        starts.extend(roots.iter().map(PathBuf::from));
    } else {
        starts.push(locate(roots, relative)?);
    }

    let mut hits = Vec::new();
    let mut visited = 0usize;
    for start in starts {
        collect_matches(
            &start,
            &start,
            &needle,
            SEARCH_DEPTH,
            &mut hits,
            &mut visited,
        );
        if hits.len() >= SEARCH_MATCHES {
            break;
        }
    }
    Ok((hits, visited))
}

fn collect_matches(
    root: &Path,
    dir: &Path,
    needle: &str,
    depth: usize,
    out: &mut Vec<String>,
    visited: &mut usize,
) {
    if depth == 0 || out.len() >= SEARCH_MATCHES || *visited >= SEARCH_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= SEARCH_MATCHES || *visited >= SEARCH_FILES {
            return;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        // Hidden folders hold .git, node_modules and other noise; a link could
        // point outside the root, which the canonicalising read path would
        // refuse anyway.
        if kind.is_symlink() || name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            collect_matches(root, &path, needle, depth - 1, out, visited);
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > SEARCH_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.iter().take(1024).any(|byte| *byte == 0) {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        *visited += 1;
        let shown = path.strip_prefix(root).unwrap_or(&path);
        for (number, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(needle) {
                let line: String = line.trim().chars().take(MATCH_CHARS).collect();
                out.push(format!("{}:{}: {line}", shown.display(), number + 1));
                if out.len() >= SEARCH_MATCHES {
                    return;
                }
            }
        }
    }
}

/// The tool list handed to the engine: two read verbs and one write that needs
/// the user's click.
pub fn schema() -> serde_json::Value {
    serde_json::json!([
        {
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "List a folder inside the folders the user allowed. Pass an empty path to see the allowed folders.",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a UTF-8 text file (at most 32 KiB) from the folders the user allowed.",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Create or replace one UTF-8 text file (at most 64 KiB) inside the folders the user allowed. Every write waits for the user to allow it, and the previous contents are copied to NanoMind's trash folder first. Use only when the user asked for the file to be written or changed.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "content": { "type": "string" }
                    },
                    "required": ["path", "content"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "make_folder",
                "description": "Create one folder inside an existing folder the user allowed. Every new folder waits for the user to allow it. Use only when the user asked for one.",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_files",
                "description": "Search the text files in the folders the user allowed for a case-insensitive substring. Returns up to 60 lines as path:line: text. Pass an empty path to search every allowed folder.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "query": { "type": "string" }
                    },
                    "required": ["query"]
                }
            }
        }
    ])
}

/// Run one model tool call. The result is what the model sees next; the summary
/// is the one line the chat shows. The trash folder is a parameter so a test
/// can keep a backup in a temp folder instead of the user's app data.
pub fn call_with(
    roots: &[String],
    name: &str,
    arguments: &str,
    trash: &Path,
) -> (String, String, bool) {
    let args: Args = serde_json::from_str(arguments).unwrap_or_default();
    let shown = if args.path.trim().is_empty() {
        "allowed folders".to_string()
    } else {
        args.path.clone()
    };

    match name {
        "read_file" => match read_file(roots, &args.path) {
            Ok(text) => {
                let summary = format!("read {shown} · {} bytes", text.len());
                (text, summary, true)
            }
            Err(error) => (
                format!("error: {error}"),
                format!("read {shown} refused"),
                false,
            ),
        },
        "write_file" => {
            let write: WriteArgs = serde_json::from_str(arguments).unwrap_or_default();
            match write_at(roots, &write.path, &write.content, trash) {
                Ok((bytes, backup)) => {
                    let summary = match backup {
                        Some(slot) => format!(
                            "wrote {shown} · {bytes} bytes · previous version at {}",
                            slot.display()
                        ),
                        None => format!("created {shown} · {bytes} bytes"),
                    };
                    (format!("wrote {shown} ({bytes} bytes)"), summary, true)
                }
                Err(error) => (
                    format!("error: {error}"),
                    format!("write to {shown} refused"),
                    false,
                ),
            }
        }
        "make_folder" => match make_folder(roots, &args.path) {
            Ok(()) => (
                format!("created {shown}"),
                format!("created folder {shown}"),
                true,
            ),
            Err(error) => (
                format!("error: {error}"),
                format!("create folder {shown} refused"),
                false,
            ),
        },
        "search_files" => {
            let wanted: SearchArgs = serde_json::from_str(arguments).unwrap_or_default();
            match search(roots, &wanted.path, &wanted.query) {
                Ok((hits, visited)) => {
                    let summary = format!(
                        "searched {shown} · {} matches in {visited} files",
                        hits.len()
                    );
                    let text = if hits.is_empty() {
                        format!("no line contains \"{}\"", wanted.query.trim())
                    } else {
                        hits.join("\n")
                    };
                    (text, summary, true)
                }
                Err(error) => (
                    format!("error: {error}"),
                    format!("search in {shown} refused"),
                    false,
                ),
            }
        }
        "list_files" => match list_dir(roots, &args.path) {
            Ok(entries) => {
                let text = entries
                    .iter()
                    .map(|entry| {
                        if entry.dir {
                            format!("{}/", entry.name)
                        } else {
                            entry.name.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let summary = format!("listed {shown} · {} entries", entries.len());
                (text, summary, true)
            }
            Err(error) => (
                format!("error: {error}"),
                format!("list {shown} refused"),
                false,
            ),
        },
        other => (
            format!("error: {other} is not a tool this app offers"),
            format!("{other} refused"),
            false,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nanomind-tools-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("note.txt"), "hello").unwrap();
        std::fs::write(dir.join("sub/inner.md"), "# inner").unwrap();
        std::fs::write(dir.join("blob.bin"), [0u8, 159, 146, 150]).unwrap();
        dir
    }

    #[test]
    fn reads_a_text_file_inside_an_allowed_folder() {
        let dir = fixture("read");
        let roots = vec![dir.display().to_string()];
        assert_eq!(read_file(&roots, "note.txt").unwrap(), "hello");
        assert_eq!(read_file(&roots, "sub/inner.md").unwrap(), "# inner");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_to_escape_the_allowed_folder() {
        let dir = fixture("escape");
        let roots = vec![dir.join("sub").display().to_string()];
        assert!(read_file(&roots, "../note.txt").is_err());
        assert!(read_file(&roots, "\\\\server\\share\\x").is_err());
        assert!(read_file(&roots, "C:/Windows/win.ini").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_binary_and_missing_files() {
        let dir = fixture("binary");
        let roots = vec![dir.display().to_string()];
        assert!(read_file(&roots, "blob.bin").is_err());
        assert!(read_file(&roots, "absent.txt").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_is_listed_directories_first() {
        let dir = fixture("list");
        let roots = vec![dir.display().to_string()];
        let entries = list_dir(&roots, "").unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].dir);

        let entries = list_dir(&roots, ".").unwrap();
        assert_eq!(entries[0].name, "sub");
        assert!(entries[0].dir);
        assert!(
            entries
                .iter()
                .any(|entry| entry.name == "note.txt" && !entry.dir)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_call_returns_text_for_the_model_instead_of_panicking() {
        let dir = fixture("call");
        let roots = vec![dir.display().to_string()];
        let trash = dir.join("trash");
        let (text, summary, ok) =
            call_with(&roots, "read_file", r#"{"path":"../secret.txt"}"#, &trash);
        assert!(!ok);
        assert!(text.starts_with("error:"), "{text}");
        assert!(summary.contains("refused"), "{summary}");

        let (text, _, ok) = call_with(&roots, "read_file", r#"{"path":"note.txt"}"#, &trash);
        assert!(ok);
        assert_eq!(text, "hello");

        let (text, _, ok) = call_with(&roots, "delete_file", r#"{"path":"note.txt"}"#, &trash);
        assert!(!ok);
        assert!(text.contains("not a tool"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_a_file_and_creates_a_missing_one() {
        let dir = fixture("write");
        let trash = dir.join("trash");
        let roots = vec![dir.display().to_string()];

        let (bytes, backup) = write_at(&roots, "note.txt", "changed", &trash).unwrap();
        assert_eq!(bytes, 7);
        assert!(backup.is_some());
        assert_eq!(
            std::fs::read_to_string(dir.join("note.txt")).unwrap(),
            "changed"
        );
        let slot = backup.unwrap();
        assert_eq!(std::fs::read_to_string(&slot).unwrap(), "hello");

        let (_, backup) = write_at(&roots, "sub/new.md", "# new", &trash).unwrap();
        assert!(backup.is_none());
        assert_eq!(
            std::fs::read_to_string(dir.join("sub/new.md")).unwrap(),
            "# new"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_write_cannot_climb_out_of_an_allowed_folder() {
        let dir = fixture("write-escape");
        let trash = dir.join("trash");
        let roots = vec![dir.join("sub").display().to_string()];
        assert!(write_at(&roots, "../escape.txt", "x", &trash).is_err());
        assert!(write_at(&roots, "C:/Windows/escape.txt", "x", &trash).is_err());
        assert!(!dir.join("escape.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_write_over_the_cap_is_refused_before_anything_changes() {
        let dir = fixture("write-cap");
        let trash = dir.join("trash");
        let roots = vec![dir.display().to_string()];
        let big = "x".repeat(MAX_WRITE_BYTES + 1);
        assert!(write_at(&roots, "note.txt", &big, &trash).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("note.txt")).unwrap(),
            "hello"
        );
        assert!(!trash.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_write_is_announced_without_being_done() {
        let dir = fixture("preview");
        let roots = vec![dir.display().to_string()];
        let shown = preview(&roots, "write_file", r#"{"path":"note.txt","content":"x"}"#)
            .unwrap()
            .summary();
        assert!(shown.contains("replace note.txt"), "{shown}");
        assert_eq!(
            std::fs::read_to_string(dir.join("note.txt")).unwrap(),
            "hello"
        );
        assert!(preview(&roots, "read_file", r#"{"path":"note.txt"}"#).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_audit_detail_keeps_the_request_not_the_new_text() {
        let row = detail(
            "write_file",
            r#"{"path":"note.txt","content":"secret body"}"#,
        );
        assert_eq!(row, "write note.txt");
        assert!(!row.contains("secret"));

        // Reads have no payload, so their arguments are recorded as they are.
        assert_eq!(
            detail("read_file", r#"{"path":"note.txt"}"#),
            r#"{"path":"note.txt"}"#
        );
    }

    #[test]
    fn a_folder_is_created_only_inside_an_allowed_folder() {
        let dir = fixture("mkdir");
        let roots = vec![dir.display().to_string()];
        make_folder(&roots, "notes").unwrap();
        assert!(dir.join("notes").is_dir());
        // An existing folder is not silently accepted, and a file is not a folder.
        assert!(make_folder(&roots, "notes").is_err());
        assert!(make_folder(&roots, "note.txt").is_err());
        assert!(make_folder(&roots, "../out").is_err());
        assert!(make_folder(&roots, "C:/out").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_search_reports_the_path_line_and_text() {
        let dir = fixture("search");
        std::fs::write(dir.join("sub/notes.md"), "alpha\nBeta line\n").unwrap();
        let roots = vec![dir.display().to_string()];

        let (hits, visited) = search(&roots, "", "beta").unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!(hits[0].ends_with(":2: Beta line"), "{}", hits[0]);
        assert!(visited >= 3, "three text files should have been read");

        let (hits, _) = search(&roots, "sub", "alpha").unwrap();
        assert_eq!(hits.len(), 1);

        // Escapes and an empty needle are refused like every other path.
        assert!(search(&roots, "../..", "x").is_err());
        assert!(search(&roots, "", "  ").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_creation_is_announced_and_needs_approval() {
        let dir = fixture("mkdir-preview");
        let roots = vec![dir.display().to_string()];
        assert!(needs_approval("make_folder"));
        let shown = preview(&roots, "make_folder", r#"{"path":"notes"}"#)
            .unwrap()
            .summary();
        assert_eq!(shown, "create folder notes");
        assert!(!dir.join("notes").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_roots_means_no_reads() {
        let (text, _, ok) = call_with(&[], "read_file", r#"{"path":"note.txt"}"#, Path::new("."));
        assert!(!ok);
        assert!(text.contains("no folder is allowed"), "{text}");
    }
}
