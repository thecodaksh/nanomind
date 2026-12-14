> **Superseded — kept for history.** v1 is Windows-only (ADR-002), so the macOS
> and Linux targets and the PyInstaller bundle here do not apply. Packaging is a
> Tauri NSIS build with the `llama-server` sidecar; that bundle now builds (see
> `docs/README.md`). Code signing is wired into `.github/workflows/release.yml`
> and activates when the certificate secrets exist; there is still no auto-updater.
> See `DECISIONS.md` and `AGENTS.md`.

# docs/05-PHASE-5-DEPLOYMENT.md
# Phase 5: Deployment & SaaS Packaging

## Objective
Package the app for distribution. Support Windows, macOS, Linux. Create a lightweight SaaS wrapper if needed.

## Build & Packaging
### Tauri Build
```bash
# Windows
cargo tauri build --target aarch64-pc-windows-msvc
cargo tauri build --target x86_64-pc-windows-msvc

# macOS
cargo tauri build --target aarch64-apple-darwin
cargo tauri build --target x86_64-apple-darwin

# Linux
cargo tauri build --target x86_64-unknown-linux-gnu

# Python Backend Bundling
Use PyInstaller to bundle Python + llama-cpp-python + openvino into a single executable, OR
Require Python 3.11+ installed (simpler, smaller installer)

# Installer
Use WiX Toolset (Windows) or Tauri's built-in bundler
Include:
App executable
Python runtime (if bundled)
Default models (1B_
SQLite database folder


# SaaS Considerations (If You Want to Host)
If you later want to offer this as a hosted SaaS:

Backend: Rust/Actix-web or Python/FastAPI
Inference: Run on cloud GPUs (AWS/Azure) with user isolation
Frontend: Web app (React)
Database: PostgreSQL
Auth: OAuth2 (GitHub/Google_
But for now, keep it local-first — no server needed_

# Distribution
GitHub Releases (raw .exe downloads)
Homebrew (macOS): brew install --cask nanomind
AUR (Arch Linux)
Scoop (Windows)

# Update Mechanism
Tauri has built-in auto-updater
Check GitHub Releases API for new version
Download and replace executable
Preserve user data (SQLite in AppData/Roaming)

# As built (3 Dec 2026)

## Code signing (wired, dormant)

`release.yml` signs `nanomind.exe` and the NSIS `setup.exe` with `signtool.exe`,
using SHA-256 and an RFC 3161 timestamp (DigiCert), then verifies each signature
returns `Valid`. It runs only when both repository secrets exist:

| Secret | What it holds |
|---|---|
| `WINDOWS_CERT_PFX` | base64 of the whole `.pfx` file |
| `WINDOWS_CERT_PASSWORD` | the `.pfx` export password |

Create the secret value locally with
`[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))` and paste the
result into the secret. Without these secrets the pipeline succeeds and
publishes an unsigned installer, and the job summary says so.

Signing the setup executable is what stops SmartScreen from treating every
first run as unknown software; signing only the inner `.exe` is not enough.
EV certificates, or a few weeks of download reputation, remove the remaining
prompt after the certificate is in place.

## Upgrading an existing install

The NSIS bundle detects a previous install through
`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\NanoMind` and
inserts a reinstall page (`pages/reinstall.nsh`, declared in the generated
`installer.nsi`). That page skips its dialog only when `$PassiveMode = 1`, which
is the `/P` flag; under `/S` it falls through to `nsDialogs::Show` inside a
silent installer, which blocks with no window (measured: the setup process sat
idle at ~17 MB for over three minutes). Interactive upgrades and `/P` both work
— `/P` over `0.1.0` exited 0 in 5 s and replaced the binaries in place, including
when NanoMind was running, because the uninstaller step closes it. A future
updater must not rely on `/S` for an in-place upgrade until the upstream guard
also checks `${Silent}`.

## Auto-update (not built)

An updater needs three things this project does not have yet: a signed release
feed, a stable download base URL, and a Tauri updater keypair whose **private**
key is a CI secret (the public half is committed in `tauri.conf.json`). Until
all three exist, NanoMind does not check for updates at all — no silent
background downloads, no phone-home. When they do, `tauri-plugin-updater` with
`bundle.createUpdaterArtifacts` plus a `latest.json` per release is the intended
shape, and the endpoint must be the repository's own release feed.