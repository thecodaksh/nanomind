# Security and privacy

**Status:** reflects the code on 3 December 2026. Supersedes the earlier version
of this file, which described SQLCipher, optional crash reporting, memory
zeroing, a bulk data wipe and an agent sandbox — none of which exist.

The short version: chat history is encrypted at the application layer with a key
held by Windows, cloud calls are explicit and scoped, and there is no telemetry.
Several things a security page usually promises are **not** provided here, and
they are listed as such rather than implied.

## Principles

1. **Local first.** Inference runs in a local `llama-server` child process. No
   account, no server, no sync.
2. **No telemetry, ever.** There is no crash reporter, analytics SDK, or startup
   request. Opening Settings reads the public GitHub release list once. That
   request sends no name, hardware, or chat, and the app does not download or
   run an installer. The other outbound surface is:
   `huggingface.co` (GGUF search, file lists and the downloads the user asks
   for), the cloud provider the user selected (OpenRouter by default, or another
   preset or custom https endpoint, and only while cloud is armed), and
   `127.0.0.1` (the engine). Opening the Models page fetches the popular GGUF
   list once; nothing is polled on a timer.
3. **Cloud is explicit.** A cloud reply needs a saved key, a Cloud toggle armed
   in the chat footer, and a visible scope choice. The toggle stays armed until
   it is unticked, the provider changes or the app closes, so it is never turned
   on by anything except the user. Nothing falls back to the cloud
   automatically — not on OOM, not on timeout.
4. **Secrets live in the OS store.** Both keys are in Windows Credential Manager
   under the service `NanoMind`. Neither is in SQLite, JSON, logs, the repo or
   the WebView.
5. **A model is loaded only if it can be checked.** Catalog downloads require a
   SHA-256 from `assets/catalog.json` and never take the final file name until
   the digest matches.

## What is protected, and how

| Asset | Protection | Where |
|---|---|---|
| Chat history at rest | ChaCha20-Poly1305 per message and per title, with the row id and role as additional authenticated data | `db.rs` |
| History key | 32 random bytes in Credential Manager, stretched with Argon2id (64 MiB, t=3) and expanded with HKDF-SHA256; never leaves Rust | `db.rs` |
| Cloud provider keys | Credential Manager, `NanoMind` / `cloud-key:<provider>`; read only for the armed request; never returned to the UI. The legacy `openrouter-key` slot is read as a fallback and deleted on the first save | `cloud.rs` |
| Local engine port | Loopback bind on a random free port with a per-session bearer token (or, when the opt-in local API is on, the fixed port `11435` with no token) | `engine.rs` |
| Orphaned engine process | One Win32 Job Object with `KILL_ON_JOB_CLOSE`, handle held for the app's lifetime, so a force-killed app cannot leave `llama-server` behind | `engine.rs` |
| Model integrity | Size + SHA-256 over the whole file (resumed downloads hash the existing bytes too); `.part` is deleted on mismatch; entries without a 64-hex digest are refused before any network call | `models.rs` |
| Cloud data scope | "This prompt only" by default; "recent turns" adds at most six messages; both are visible next to the estimate | `App.tsx`, `cloud.rs` |
| Cloud spend ledger | Token counts and dollars per UTC month in the plain `settings` table (`cloud_spent:<YYYY-MM>`, `cloud_tokens:<YYYY-MM>`) plus the cap; no prompt or reply text, no provider response body | `cloud.rs`, `db.rs` |
| File tools | `list_files`, `read_file` and `search_files` over folders the user added by hand. Paths are canonicalised against a root, so `..`, absolute paths and outward links are refused; UTF-8 only, 32 KiB a read, 200 entries a list, 60 search matches over files up to 256 KiB. `write_file` and `make_folder` are the only paths that change anything: every call waits for a click in the chat (denied after 180 s), the target must be inside a root, and a replaced file's previous contents are copied to `%APPDATA%\NanoMind\trash` before the new bytes are written; no delete, rename or execute path exists | `tools.rs`, `agent.rs` |
| Tool audit | `tool_calls` table (schema 3): time, tool, request detail clipped to 200 chars, ok/refused. The file's contents are never written there | `db.rs` |

The database file holds ciphertext only. Tests assert that a stored message
contains no plaintext and that a single flipped ciphertext byte is refused.

## What is not protected

These are real limits. Do not describe the app as providing them.

- **SQLCipher is not used.** Encryption is application-layer per column, not
  whole-file. The SQLite page structure, row ids, timestamps, message count and
  roles are visible to anyone with the file. There is also no `PRAGMA
  cipher_*` page encryption.
- **Deleted rows are not shredded everywhere.** Deleting a conversation runs a
  truncating WAL checkpoint, so its pages leave `nanomind.db-wal` immediately.
  The main database file can still hold the old ciphertext in free pages until
  SQLite reuses them; there is no `VACUUM` and no secure-overwrite.
- **No bulk wipe.** There is no "delete all data" command and no settings reset.
  Deletion is per conversation, from the sidebar.
- **Memory is not zeroed.** Only the Argon2 output buffer is cleared. Decrypted
  message text, the OpenRouter key while in use, and model prompts live in normal
  process memory and may reach the page file.
- **The engine token is not a user secret.** `session_key` draws 32 bytes from
  the OS generator (`getrandom`); two `DefaultHasher` rounds over pid and time
  are only a fallback for a machine with no entropy. It stops casual local pokes
  at the port; it is not a boundary against another process running as the same
  user.
- **The local API is unauthenticated while it is on and has no key.** With the
  opt-in local API enabled the engine listens on `127.0.0.1:11435`, so any
  program running as this user can send prompts and read replies. Creating a key
  in Settings → Local API makes every client send `Authorization: Bearer <key>`;
  the key is generated by the app and kept in Credential Manager, and the app's
  own chat keeps working. The switch is off by default and cannot be changed
  while the engine runs; turn it off when not in use.
- **A write is only as safe as the click that allowed it.** Read and write file
  tools exist (ADR-016) inside folders the user added, with an audit row per
  call. A write is held until the user presses **Allow** in the chat and denied
  after 180 s, and the previous contents go to `%APPDATA%\NanoMind\trash`
  first — but there is no undo button, no shell and no code execution, so the
  approval card is the only gate. A user who allows a write without reading it
  has allowed it.
- **Export is plaintext.** `export_conversation` returns Markdown, and the UI
  saves it as a normal file through the WebView download path. Nothing encrypts
  the export.
- **The installer and binary are unsigned by default.** No certificate ships
  with the project; `.github/workflows/release.yml` signs `nanomind.exe` and the
  setup executable only when `WINDOWS_CERT_PFX` and `WINDOWS_CERT_PASSWORD`
  exist, and the job summary records whether a build was signed. Settings can
  read the public GitHub release list and open that release's page. There is no
  Tauri updater, so nothing can download or run an update. Installing a newer
  build is still a manual reinstall.
- **File tools trust the model's choice of path, not its text.** The sandbox stops
  escapes, but a model that reads `notes.txt` sends that file's contents into the
  context window; anything in the allowlisted folders should be treated as
  readable by the model while a tool root exists.
- **Ollama models are not verified by NanoMind.** They are read in place from
  Ollama's store and labelled unverified; NanoMind neither copies nor hashes them.
- **Model downloads reveal the request.** Hugging Face sees which repo and file
  was fetched, and the usual network metadata. The catalog's pinned URLs and the
  repos the user opens or downloads from are used; no telemetry is added.
- **The UI is visible.** Another application or a screen share can read the chat
  as rendered. There is no screen-capture protection.

## Threat model

| Threat | Mitigation | Residual risk |
|---|---|---|
| Someone copies `nanomind.db` | Ciphertext per message/title; key is not in the file | Structure and counts visible; WAL bytes persist |
| Malware reads the keyring as the same user | Windows DPAPI protects it for the user profile | Same-user malware can call the API too; this is not an admin boundary |
| Stolen OpenRouter key | Stored only in Credential Manager, removable in one click | A key used in a request is in process memory |
| Tampered or truncated model download | SHA-256 over the complete file; `.part` deleted on mismatch | The digest is trusted as published in this repo |
| Prompt or history leaks to a third party | No automatic fallback; scope chosen per request; estimate shown first | Once armed, the chosen messages go to OpenRouter |
| Local process probes the engine port | Loopback + random port + bearer token | Token is not cryptographically strong |
| Leftover engine after a crash | Job Object kill-on-close | A non-Windows build has no equivalent |
| Dependency compromise | Lockfiles (`Cargo.lock`, `bun.lock`) pin the tree; `cargo tree -i openssl-sys` confirms no OpenSSL | No `cargo-audit` in CI yet |

## Data lifecycle

- History lives in `%APPDATA%\NanoMind\nanomind.db` (plus `-wal`/`-shm`).
- The local model registry is `%APPDATA%\NanoMind\local-models.json`: absolute
  paths, sizes and SHA-256 digests. No secrets, so it is not encrypted.
- The key lives in Windows Credential Manager. Losing it makes existing history
  unreadable; there is no recovery path, by design.
- Deleting a conversation removes its messages in the same transaction.
- Deleting an account is not applicable: there is no account and no server.
- Uninstalling the app does not remove `%APPDATA%\NanoMind`; delete that folder
  to remove models, history and the engine log.

## Reporting

This is a local desktop project without a hosted service. Report a vulnerability
in the repository's issue tracker; do not include a real API key or a decrypted
conversation in a report.
