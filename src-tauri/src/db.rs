//! Encrypted chat history (ADR-009, superseding ADR-006).
//!
//! Every message body and conversation title is sealed with ChaCha20-Poly1305
//! before it reaches SQLite, so the file on disk holds ciphertext only. The key
//! is 32 random bytes in the Windows Credential Manager stretched with Argon2id
//! and expanded with HKDF-SHA256 — it never lives beside the database and never
//! reaches the frontend.
//!
//! This replaces SQLCipher: SQLCipher needs OpenSSL, and a Windows build of
//! OpenSSL needs a full Perl that a normal machine (and this one) does not have.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, KeyInit, Nonce};
use hkdf::Hkdf;
use rusqlite::{Connection, params};
use serde::Serialize;
use sha2::Sha256;

use crate::engine::data_dir;

const SERVICE: &str = "NanoMind";
const ACCOUNT: &str = "database-key";

const SALT_LEN: usize = 32;
const SECRET_LEN: usize = 32;
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

const SCHEMA_VERSION: i64 = 3;
const SCHEME: &str = "ChaCha20-Poly1305 (application layer)";

const SCHEMA_V1: &str = "
CREATE TABLE conversations (
    id         INTEGER PRIMARY KEY,
    title      BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE messages (
    id              INTEGER PRIMARY KEY,
    conversation_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    role            TEXT NOT NULL,
    content         BLOB NOT NULL,
    created_at      INTEGER NOT NULL
);
CREATE INDEX messages_by_conversation ON messages(conversation_id, id);
";

/// Plain settings: the chosen default model and whether to load it at start.
/// Neither is a secret, so neither needs the history cipher.
const SCHEMA_V2: &str = "
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// What an agent tool call did, on what, and whether it was allowed. The file's
/// contents are never recorded here.
const SCHEMA_V3: &str = "
CREATE TABLE tool_calls (
    id     INTEGER PRIMARY KEY,
    at     INTEGER NOT NULL,
    tool   TEXT NOT NULL,
    detail TEXT NOT NULL,
    ok     INTEGER NOT NULL
);
";

#[derive(Serialize, Clone, Debug)]
pub struct Conversation {
    pub id: i64,
    pub title: String,
    pub updated_at: i64,
    pub messages: i64,
}

#[derive(Serialize, Clone, Debug)]
pub struct StoredMessage {
    pub id: i64,
    pub conversation_id: i64,
    pub role: String,
    pub content: String,
    pub created_at: i64,
}

#[derive(Serialize, Clone, Debug)]
pub struct ToolCallRecord {
    pub at: i64,
    pub tool: String,
    pub detail: String,
    pub ok: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct StoreStatus {
    pub path: String,
    pub scheme: String,
    pub conversations: i64,
    pub messages: i64,
}

/// One conversation that matched a history search. `snippet` is the first
/// matching message, `None` when only the title matched.
#[derive(Serialize, Clone, Debug)]
pub struct HistoryHit {
    pub conversation_id: i64,
    pub title: String,
    pub updated_at: i64,
    pub role: Option<String>,
    pub snippet: Option<String>,
}

pub struct Store {
    path: PathBuf,
    key: [u8; KEY_LEN],
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open() -> Result<Self, String> {
        let path = db_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }

        let key = derive(&load_or_create_secret()?)?;
        let conn =
            Connection::open(&path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )
        .map_err(db_err)?;

        let store = Self {
            path,
            key,
            conn: Mutex::new(conn),
        };
        store.migrate()?;
        Ok(store)
    }

    /// An in-memory store at the current schema, for tests that need settings,
    /// the audit table and message encryption without the keyring or app data.
    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute_batch(SCHEMA_V2).unwrap();
        conn.execute_batch(SCHEMA_V3).unwrap();
        Self {
            path: PathBuf::from(":memory:"),
            key: [7u8; KEY_LEN],
            conn: Mutex::new(conn),
        }
    }

    fn conn(&self) -> Result<MutexGuard<'_, Connection>, String> {
        self.conn
            .lock()
            .map_err(|_| "the database lock is poisoned; restart NanoMind".to_string())
    }

    fn migrate(&self) -> Result<(), String> {
        let conn = self.conn()?;
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(db_err)?;

        if version > SCHEMA_VERSION {
            return Err(format!(
                "the history file uses schema {version}, but this build only knows {SCHEMA_VERSION}"
            ));
        }
        if version < 1 {
            conn.execute_batch(SCHEMA_V1).map_err(db_err)?;
            conn.pragma_update(None, "user_version", 1)
                .map_err(db_err)?;
        }
        if version < 2 {
            conn.execute_batch(SCHEMA_V2).map_err(db_err)?;
            conn.pragma_update(None, "user_version", 2)
                .map_err(db_err)?;
        }
        if version < 3 {
            conn.execute_batch(SCHEMA_V3).map_err(db_err)?;
            conn.pragma_update(None, "user_version", 3)
                .map_err(db_err)?;
        }
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn()?;
        let mut statement = conn
            .prepare("SELECT value FROM settings WHERE key = ?1")
            .map_err(db_err)?;
        match statement.query_row(params![key], |row| row.get::<_, String>(0)) {
            Ok(value) => Ok(Some(value)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(db_err(error)),
        }
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn clear_setting(&self, key: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM settings WHERE key = ?1", params![key])
            .map_err(db_err)?;
        Ok(())
    }

    /// Record one agent tool call. `detail` is the request (a path or JSON
    /// arguments, clipped), never the file's contents.
    pub fn audit_tool(&self, tool: &str, detail: &str, ok: bool) -> Result<(), String> {
        let conn = self.conn()?;
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);
        let detail: String = detail.chars().take(200).collect();
        conn.execute(
            "INSERT INTO tool_calls (at, tool, detail, ok) VALUES (?1, ?2, ?3, ?4)",
            params![at, tool, detail, ok as i64],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Newest first, for the Settings list and for support questions.
    pub fn tool_audit(&self, limit: u32) -> Result<Vec<ToolCallRecord>, String> {
        let conn = self.conn()?;
        let mut statement = conn
            .prepare("SELECT at, tool, detail, ok FROM tool_calls ORDER BY id DESC LIMIT ?1")
            .map_err(db_err)?;
        let rows = statement
            .query_map(params![limit], |row| {
                Ok(ToolCallRecord {
                    at: row.get(0)?,
                    tool: row.get(1)?,
                    detail: row.get(2)?,
                    ok: row.get::<_, i64>(3)? == 1,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn status(&self) -> Result<StoreStatus, String> {
        let conn = self.conn()?;
        let conversations = conn
            .query_row("SELECT count(*) FROM conversations", [], |row| row.get(0))
            .map_err(db_err)?;
        let messages = conn
            .query_row("SELECT count(*) FROM messages", [], |row| row.get(0))
            .map_err(db_err)?;

        Ok(StoreStatus {
            path: self.path.display().to_string(),
            scheme: SCHEME.to_string(),
            conversations,
            messages,
        })
    }

    pub fn list(&self) -> Result<Vec<Conversation>, String> {
        let conn = self.conn()?;
        let mut statement = conn
            .prepare(
                "SELECT c.id, c.title, c.updated_at,
                        (SELECT count(*) FROM messages m WHERE m.conversation_id = c.id)
                 FROM conversations c
                 ORDER BY c.updated_at DESC, c.id DESC",
            )
            .map_err(db_err)?;

        let rows = statement
            .query_map([], |row| {
                let id: i64 = row.get(0)?;
                let title: Vec<u8> = row.get(1)?;
                Ok((id, title, row.get::<_, i64>(2)?, row.get::<_, i64>(3)?))
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;

        let mut out = Vec::with_capacity(rows.len());
        for (id, title, updated_at, messages) in rows {
            out.push(Conversation {
                id,
                title: self.open_text(&title, &title_aad())?,
                updated_at,
                messages,
            });
        }
        Ok(out)
    }

    /// Case-insensitive substring search over titles and message bodies. The
    /// ciphertext cannot be searched in SQL, so this reads each conversation
    /// newest first and decrypts until it finds a match; the first match per
    /// conversation is enough for the sidebar.
    pub fn search(&self, needle: &str, limit: usize) -> Result<Vec<HistoryHit>, String> {
        let needle = needle.trim().to_lowercase();
        if needle.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 50);

        let conn = self.conn()?;
        let mut conversations = conn
            .prepare(
                "SELECT id, title, updated_at FROM conversations
                 ORDER BY updated_at DESC, id DESC",
            )
            .map_err(db_err)?;
        let rows = conversations
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        drop(conversations);

        let mut messages = conn
            .prepare(
                "SELECT role, content FROM messages
                 WHERE conversation_id = ?1 ORDER BY id DESC",
            )
            .map_err(db_err)?;

        let mut out = Vec::new();
        for (id, sealed_title, updated_at) in rows {
            if out.len() >= limit {
                break;
            }
            let title = self.open_text(&sealed_title, &title_aad())?;
            let mut hit: Option<(String, String)> = None;

            let bodies = messages
                .query_map(params![id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
                })
                .map_err(db_err)?;
            for row in bodies {
                let (role, sealed) = row.map_err(db_err)?;
                let text = self.open_text(&sealed, &message_aad(id, &role))?;
                if let Some(snippet) = match_snippet(&text, &needle) {
                    hit = Some((role, snippet));
                    break;
                }
            }

            if hit.is_some() || title.to_lowercase().contains(&needle) {
                out.push(HistoryHit {
                    conversation_id: id,
                    title,
                    updated_at,
                    role: hit.as_ref().map(|(role, _)| role.clone()),
                    snippet: hit.map(|(_, snippet)| snippet),
                });
            }
        }
        Ok(out)
    }

    pub fn create(&self, title: &str) -> Result<Conversation, String> {
        let now = now();
        let title = clean_title(title);
        // The row id is not known before the insert, so titles use row-independent
        // additional data.
        let sealed = self.seal(title.as_bytes(), &title_aad())?;

        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO conversations (title, created_at, updated_at) VALUES (?1, ?2, ?3)",
            params![sealed, now, now],
        )
        .map_err(db_err)?;

        Ok(Conversation {
            id: conn.last_insert_rowid(),
            title,
            updated_at: now,
            messages: 0,
        })
    }

    pub fn rename(&self, id: i64, title: &str) -> Result<(), String> {
        let sealed = self.seal(clean_title(title).as_bytes(), &title_aad())?;
        let conn = self.conn()?;
        let changed = conn
            .execute(
                "UPDATE conversations SET title = ?1, updated_at = ?2 WHERE id = ?3",
                params![sealed, now(), id],
            )
            .map_err(db_err)?;
        if changed == 0 {
            return Err(format!("conversation {id} does not exist"));
        }
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<(), String> {
        let conn = self.conn()?;
        // Messages go with it: `foreign_keys = ON` plus ON DELETE CASCADE.
        conn.execute("DELETE FROM conversations WHERE id = ?1", params![id])
            .map_err(db_err)?;
        // Without this the deleted rows stay in the WAL as ciphertext pages
        // until some later checkpoint. Truncating now is cheap at delete time
        // and matches what "deleted" is expected to mean. `query_row` because
        // the pragma answers with one row; `execute_batch` would refuse it.
        let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        Ok(())
    }

    pub fn messages(&self, conversation_id: i64) -> Result<Vec<StoredMessage>, String> {
        let conn = self.conn()?;
        let mut statement = conn
            .prepare(
                "SELECT id, role, content, created_at
                 FROM messages WHERE conversation_id = ?1 ORDER BY id",
            )
            .map_err(db_err)?;

        let rows = statement
            .query_map(params![conversation_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;

        let mut out = Vec::with_capacity(rows.len());
        for (id, role, content, created_at) in rows {
            out.push(StoredMessage {
                id,
                conversation_id,
                content: self.open_text(&content, &message_aad(conversation_id, &role))?,
                role,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn append(
        &self,
        conversation_id: i64,
        role: &str,
        content: &str,
    ) -> Result<StoredMessage, String> {
        let now = now();
        let sealed = self.seal(content.as_bytes(), &message_aad(conversation_id, role))?;

        let conn = self.conn()?;
        let current_title: Option<Vec<u8>> = conn
            .query_row(
                "SELECT title FROM conversations WHERE id = ?1",
                params![conversation_id],
                |row| row.get(0),
            )
            .ok();
        let Some(current_title) = current_title else {
            return Err(format!("conversation {conversation_id} does not exist"));
        };

        conn.execute(
            "INSERT INTO messages (conversation_id, role, content, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![conversation_id, role, sealed, now],
        )
        .map_err(db_err)?;
        let message_id = conn.last_insert_rowid();

        // The first user line names an untitled chat, so the list stays readable
        // after a restart.
        let untitled = self
            .open_text(&current_title, &title_aad())
            .map(|title| title == "New chat")
            .unwrap_or(false);

        if role == "user" && untitled {
            let title = self.seal(excerpt(content).as_bytes(), &title_aad())?;
            conn.execute(
                "UPDATE conversations SET updated_at = ?1, title = ?2 WHERE id = ?3",
                params![now, title, conversation_id],
            )
            .map_err(db_err)?;
        } else {
            conn.execute(
                "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
                params![now, conversation_id],
            )
            .map_err(db_err)?;
        }

        Ok(StoredMessage {
            id: message_id,
            conversation_id,
            role: role.to_string(),
            content: content.to_string(),
            created_at: now,
        })
    }

    /// Replace one message body and seal it again. Used when a file card is
    /// removed from a turn that stays in the conversation.
    pub fn replace(&self, id: i64, content: &str) -> Result<(), String> {
        let conn = self.conn()?;
        let (conversation_id, role): (i64, String) = conn
            .query_row(
                "SELECT conversation_id, role FROM messages WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| format!("message {id} is not stored"))?;
        let sealed = self.seal(content.as_bytes(), &message_aad(conversation_id, &role))?;
        conn.execute(
            "UPDATE messages SET content = ?1 WHERE id = ?2",
            params![sealed, id],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Keep the oldest `keep` messages and delete the rest. Regenerating a
    /// reply or editing a prompt rewrites the tail of a conversation, so the
    /// stored history must match what the screen shows.
    pub fn truncate(&self, conversation_id: i64, keep: i64) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute(
            "DELETE FROM messages
             WHERE conversation_id = ?1
               AND id NOT IN (
                 SELECT id FROM messages WHERE conversation_id = ?1 ORDER BY id LIMIT ?2
               )",
            params![conversation_id, keep.max(0)],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Markdown, because it is the one format every editor accepts. The
    /// frontend writes it to a `.md` file the user picks.
    pub fn export(&self, conversation_id: i64) -> Result<String, String> {
        let title = {
            let conn = self.conn()?;
            let sealed: Vec<u8> = conn
                .query_row(
                    "SELECT title FROM conversations WHERE id = ?1",
                    params![conversation_id],
                    |row| row.get(0),
                )
                .map_err(|_| format!("conversation {conversation_id} does not exist"))?;
            self.open_text(&sealed, &title_aad())?
        };

        let mut out = format!("# {title}\n\n");
        for message in self.messages(conversation_id)? {
            out.push_str(&format!("**{}**\n\n{}\n\n", message.role, message.content));
        }
        Ok(out)
    }

    fn seal(&self, plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>, String> {
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|e| format!("no system randomness: {e}"))?;

        let cipher = ChaCha20Poly1305::new(Key::from_slice(&self.key));
        let sealed = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .map_err(|_| "cannot encrypt the history entry".to_string())?;

        let mut blob = Vec::with_capacity(NONCE_LEN + sealed.len());
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&sealed);
        Ok(blob)
    }

    fn open_text(&self, blob: &[u8], aad: &[u8]) -> Result<String, String> {
        if blob.len() <= NONCE_LEN {
            return Err("the history entry is truncated".to_string());
        }
        let (nonce, sealed) = blob.split_at(NONCE_LEN);

        let cipher = ChaCha20Poly1305::new(Key::from_slice(&self.key));
        let plaintext = cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: sealed,
                    aad,
                },
            )
            .map_err(|_| {
                "a history entry failed authentication: the database key is wrong or the file was edited"
                    .to_string()
            })?;

        String::from_utf8(plaintext).map_err(|_| "a history entry is not valid UTF-8".to_string())
    }
}

pub fn db_path() -> PathBuf {
    data_dir().join("nanomind.db")
}

/// Titles are sealed before their row id exists, so they carry no row binding.
/// Message bodies do (`message_aad`), which stops a ciphertext being moved
/// between conversations.
fn title_aad() -> Vec<u8> {
    b"conversation/title".to_vec()
}

fn message_aad(conversation_id: i64, role: &str) -> Vec<u8> {
    format!("message/{conversation_id}/{role}").into_bytes()
}

/// Argon2id over a 32-byte salt and a 32-byte secret, then HKDF-SHA256 for the
/// 32-byte AEAD key.
fn derive(raw: &[u8]) -> Result<[u8; KEY_LEN], String> {
    if raw.len() != SALT_LEN + SECRET_LEN {
        return Err("the stored database key has the wrong length".to_string());
    }
    let (salt, secret) = raw.split_at(SALT_LEN);

    let params = Params::new(64 * 1024, 3, 1, Some(KEY_LEN))
        .map_err(|e| format!("bad Argon2 parameters: {e}"))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);

    let mut stretched = [0u8; KEY_LEN];
    argon
        .hash_password_into(secret, salt, &mut stretched)
        .map_err(|e| format!("cannot derive the database key: {e}"))?;

    let hkdf = Hkdf::<Sha256>::new(Some(salt), &stretched);
    let mut key = [0u8; KEY_LEN];
    hkdf.expand(b"nanomind/history/v1", &mut key)
        .map_err(|_| "cannot expand the database key".to_string())?;

    stretched.fill(0);
    Ok(key)
}

fn load_or_create_secret() -> Result<Vec<u8>, String> {
    let entry = keyring::Entry::new(SERVICE, ACCOUNT)
        .map_err(|e| format!("cannot reach the Windows credential store: {e}"))?;

    match entry.get_password() {
        Ok(stored) => {
            let bytes = from_hex(&stored)
                .ok_or_else(|| "the stored database key is not valid hex".to_string())?;
            if bytes.len() != SALT_LEN + SECRET_LEN {
                return Err("the stored database key has the wrong length".to_string());
            }
            Ok(bytes)
        }
        Err(keyring::Error::NoEntry) => {
            let mut bytes = vec![0u8; SALT_LEN + SECRET_LEN];
            getrandom::fill(&mut bytes).map_err(|e| format!("no system randomness: {e}"))?;
            entry
                .set_password(&to_hex(&bytes))
                .map_err(|e| format!("cannot save the database key: {e}"))?;
            Ok(bytes)
        }
        Err(e) => Err(format!("cannot read the database key: {e}")),
    }
}

fn db_err(error: rusqlite::Error) -> String {
    format!("history database: {error}")
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn clean_title(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() {
        "New chat".to_string()
    } else {
        title.chars().take(80).collect()
    }
}

/// The matching text with a little context on each side, on one line. The
/// needle is already lowercase; the original casing of the text is kept.
fn match_snippet(text: &str, needle: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let byte = lower.find(needle)?;
    let at = lower[..byte].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let start = at.saturating_sub(30);
    let end = (at + needle.chars().count() + 40).min(chars.len());

    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    Some(out.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// A file-only message starts with `<<<file {"name":"..."}>>>`. The chat list
/// should show the file name, not the marker.
fn file_card_name(content: &str) -> Option<String> {
    let rest = content.trim_start().strip_prefix("<<<file ")?;
    let json = rest.split(">>>").next()?;
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    value.get("name")?.as_str().map(str::to_string)
}

fn excerpt(content: &str) -> String {
    let line = file_card_name(content)
        .unwrap_or_else(|| content.lines().next().unwrap_or("").trim().to_string());
    let mut title: String = line.chars().take(48).collect();
    if line.chars().count() > 48 {
        title.push('…');
    }
    if title.is_empty() {
        "New chat".to_string()
    } else {
        title
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit((byte >> 4) as u32, 16).unwrap_or('0'));
        out.push(char::from_digit((byte & 0x0f) as u32, 16).unwrap_or('0'));
    }
    out
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    for pair in bytes.chunks(2) {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute_batch(SCHEMA_V2).unwrap();
        Store {
            path: PathBuf::from(":memory:"),
            key: [7u8; KEY_LEN],
            conn: Mutex::new(conn),
        }
    }

    #[test]
    fn round_trips_and_leaves_no_plaintext() {
        let store = store();
        let chat = store.create("New chat").unwrap();
        assert_eq!(chat.title, "New chat");

        let secret = "नमस्कार — the plan is hidden";
        store.append(chat.id, "user", secret).unwrap();

        let messages = store.messages(chat.id).unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content, secret);

        // The first user line names an untitled chat.
        assert!(store.list().unwrap()[0].title.starts_with("नमस्कार"));

        // Nothing readable may reach the row: neither the body nor the title.
        let conn = store.conn().unwrap();
        let body: Vec<u8> = conn
            .query_row("SELECT content FROM messages LIMIT 1", [], |row| row.get(0))
            .unwrap();
        assert!(!body.windows(6).any(|w| w == "hidden".as_bytes()));
        let title: Vec<u8> = conn
            .query_row("SELECT title FROM conversations LIMIT 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(!title.windows(4).any(|w| w == "plan".as_bytes()));
    }

    #[test]
    fn refuses_tampered_ciphertext() {
        let store = store();
        let chat = store.create("tamper").unwrap();
        store.append(chat.id, "user", "original text").unwrap();

        {
            let conn = store.conn().unwrap();
            let mut body: Vec<u8> = conn
                .query_row("SELECT content FROM messages LIMIT 1", [], |row| row.get(0))
                .unwrap();
            let last = body.len() - 1;
            body[last] ^= 0x01;
            conn.execute("UPDATE messages SET content = ?1", params![body])
                .unwrap();
        }

        assert!(store.messages(chat.id).is_err());
    }

    /// The delete path must release the WAL, not just the row count. A file
    /// store is needed because an in-memory database has no WAL.
    #[test]
    fn delete_truncates_the_wal() {
        let dir = std::env::temp_dir().join(format!("nanomind-wal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.db");

        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA journal_mode = WAL;").unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute_batch(SCHEMA_V2).unwrap();
        let store = Store {
            path: path.clone(),
            key: [7u8; KEY_LEN],
            conn: Mutex::new(conn),
        };

        let chat = store.create("wal").unwrap();
        store.append(chat.id, "user", "hello").unwrap();
        store.delete(chat.id).unwrap();

        let wal = dir.join("test.db-wal");
        let size = std::fs::metadata(&wal).map(|meta| meta.len()).unwrap_or(0);
        assert_eq!(size, 0, "the WAL should be truncated after a delete");

        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn truncate_keeps_the_asked_prefix() {
        let store = store();
        let chat = store.create("truncate").unwrap();
        for (role, text) in [("user", "one"), ("assistant", "two"), ("user", "three")] {
            store.append(chat.id, role, text).unwrap();
        }

        store.truncate(chat.id, 2).unwrap();
        let kept = store.messages(chat.id).unwrap();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[1].content, "two");

        store.truncate(chat.id, 0).unwrap();
        assert!(store.messages(chat.id).unwrap().is_empty());
    }

    #[test]
    fn replace_rewrites_one_message_and_leaves_the_rest() {
        let store = store();
        let chat = store.create("file").unwrap();
        let saved = store
            .append(
                chat.id,
                "user",
                "check this\n\n<<<file {\"name\":\"a.json\",\"bytes\":12}>>>\n{}\n<<<end file>>>",
            )
            .unwrap();
        store.append(chat.id, "assistant", "looks fine").unwrap();

        store.replace(saved.id, "check this").unwrap();
        let messages = store.messages(chat.id).unwrap();
        assert_eq!(messages[0].content, "check this");
        assert_eq!(messages[1].content, "looks fine");
        assert!(store.replace(saved.id + 99, "nope").is_err());
    }

    #[test]
    fn search_finds_titles_and_bodies() {
        let store = store();
        let a = store.create("quantum notes").unwrap();
        let b = store.create("New chat").unwrap();
        store
            .append(b.id, "user", "how do I cache the KV pages?")
            .unwrap();

        let hits = store.search("CACHE", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].conversation_id, b.id);
        assert_eq!(hits[0].role.as_deref(), Some("user"));
        assert!(hits[0].snippet.as_deref().unwrap().contains("cache"));

        let hits = store.search("quantum", 10).unwrap();
        assert_eq!(hits[0].conversation_id, a.id);
        assert!(hits[0].snippet.is_none());

        // One character is not a search; it would match nearly everything.
        assert!(store.search("q", 10).unwrap().is_empty());
    }

    #[test]
    fn delete_takes_its_messages() {
        let store = store();
        let chat = store.create("temp").unwrap();
        store.append(chat.id, "user", "hello").unwrap();
        store.delete(chat.id).unwrap();

        let conn = store.conn().unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM messages", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }
}
