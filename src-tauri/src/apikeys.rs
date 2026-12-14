//! Named keys for the opt-in Local API (ADR-015).
//!
//! A key's name and creation date are plain settings; the key itself lives in
//! Windows Credential Manager under `NanoMind` / `local-key:<id>`, like a cloud
//! key. `llama-server` accepts a comma-separated list, so every key is valid at
//! the same time and removing one never invalidates the others.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::db::Store;

const SERVICE: &str = "NanoMind";
const KEY_PREFIX: &str = "local-key:";
const SETTING: &str = "api_keys";
/// More keys than this is a list nobody reads, and one command line gets long.
const MAX_KEYS: usize = 20;

/// One key as the Settings list shows it. `key` is empty when Credential
/// Manager no longer has it, which the UI reports as unreadable.
#[derive(Serialize, Clone, Debug)]
pub struct ApiKey {
    pub id: String,
    pub name: String,
    pub key: String,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Meta {
    id: String,
    name: String,
    created_at: i64,
}

/// Keys for the engine to accept. Read at each start, because the sidecar fixes
/// its key list when it spawns. A missing credential fails here instead of
/// silently starting a different policy than the list promises.
pub fn secrets(store: Option<&Store>) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for meta in load_meta(store) {
        let key = match entry(&meta.id)?.get_password() {
            Ok(key) => key,
            Err(keyring::Error::NoEntry) => {
                return Err(format!(
                    "the API key “{}” is missing from Credential Manager. Remove it, then make a new one.",
                    meta.name
                ));
            }
            Err(error) => return Err(format!("cannot read the key “{}”: {error}", meta.name)),
        };
        out.push(key);
    }
    Ok(out)
}

pub fn list(store: Option<&Store>) -> Result<Vec<ApiKey>, String> {
    let mut out = Vec::new();
    for meta in load_meta(store) {
        let key = match entry(&meta.id)?.get_password() {
            Ok(key) => key,
            Err(keyring::Error::NoEntry) => String::new(),
            Err(error) => return Err(format!("cannot read the key “{}”: {error}", meta.name)),
        };
        out.push(ApiKey {
            id: meta.id,
            name: meta.name,
            key,
            created_at: meta.created_at,
        });
    }
    Ok(out)
}

/// Make one key. The value is generated here, never typed, so two keys cannot
/// collide and a weak string never reaches the engine.
pub fn create(store: Option<&Store>, raw_name: &str) -> Result<(), String> {
    let store = store.ok_or_else(|| "the settings database is unavailable".to_string())?;
    let name = clean_name(raw_name)?;
    let mut meta = load_meta(Some(store));
    if meta.len() >= MAX_KEYS {
        return Err(format!(
            "{MAX_KEYS} keys is the limit. Remove one before adding another."
        ));
    }

    let id = random_hex(8)?;
    let key = format!("nm_{}", random_hex(24)?);
    entry(&id)?
        .set_password(&key)
        .map_err(|error| format!("cannot save the key: {error}"))?;

    meta.push(Meta {
        id: id.clone(),
        name,
        created_at: now(),
    });
    if let Err(error) = save_meta(store, &meta) {
        // Do not leave a credential that no list entry points at.
        let _ = entry(&id).and_then(|entry| {
            entry
                .delete_credential()
                .map_err(|e| format!("cannot remove the unused key: {e}"))
        });
        return Err(error);
    }
    Ok(())
}

/// Forget one key. The credential goes too, so it cannot authenticate anything
/// after the next engine start.
pub fn remove(store: Option<&Store>, id: &str) -> Result<(), String> {
    let store = store.ok_or_else(|| "the settings database is unavailable".to_string())?;
    let mut meta = load_meta(Some(store));
    let index = meta
        .iter()
        .position(|item| item.id == id)
        .ok_or_else(|| "that key no longer exists".to_string())?;
    meta.remove(index);
    save_meta(store, &meta)?;

    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => return Err(format!("cannot remove the key: {error}")),
    }
    Ok(())
}

fn entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, &format!("{KEY_PREFIX}{id}"))
        .map_err(|error| format!("cannot reach the Windows credential store: {error}"))
}

fn load_meta(store: Option<&Store>) -> Vec<Meta> {
    store
        .and_then(|store| store.setting(SETTING).ok().flatten())
        .and_then(|json| serde_json::from_str::<Vec<Meta>>(&json).ok())
        .unwrap_or_default()
}

fn save_meta(store: &Store, meta: &[Meta]) -> Result<(), String> {
    let json = serde_json::to_string(meta)
        .map_err(|error| format!("cannot write the key list: {error}"))?;
    store.set_setting(SETTING, &json)
}

/// A name is for the user's list only, so it is trimmed and bounded but never
/// interpreted.
fn clean_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("give the key a name, e.g. Cursor".to_string());
    }
    if name.chars().count() > 60 {
        return Err("key names are at most 60 characters".to_string());
    }
    Ok(name.to_string())
}

fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).map_err(|error| format!("no system randomness: {error}"))?;
    Ok(buffer.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{clean_name, random_hex};

    #[test]
    fn names_are_trimmed_and_bounded() {
        assert_eq!(clean_name("  Cursor  ").unwrap(), "Cursor");
        assert!(clean_name("").is_err());
        assert!(clean_name("   ").is_err());
        assert!(clean_name(&"a".repeat(61)).is_err());
    }

    /// A key is a bearer token on a command line, so it must contain no comma,
    /// space or quote that the sidecar's list syntax could split.
    #[test]
    fn generated_keys_are_safe_hex_tokens() {
        let key = format!("nm_{}", random_hex(24).unwrap());
        assert_eq!(key.len(), 51);
        assert!(key.starts_with("nm_"));
        assert!(key[3..].chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(random_hex(8).unwrap(), random_hex(8).unwrap());
    }
}
