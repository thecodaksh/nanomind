//! Owns the single `llama-server` child process.
//!
//! One process for the whole session: never spawn per request (ADR-001).

use std::io::Write;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::catalog::Catalog;
use crate::hw::Hardware;
use crate::library;
use crate::ollama;

/// Stable loopback port for the opt-in local API (ADR-015). 11434 belongs to
/// Ollama; using it would make the two fight for the port and confuse clients.
pub const SERVE_PORT: u16 = 11435;

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub base: String,
    pub key: String,
    /// Context window the engine was started with, for trimming prompts.
    pub ctx: u32,
}

#[derive(Serialize, Clone, Debug)]
pub struct Status {
    pub running: bool,
    pub ready: bool,
    pub model: String,
    pub tier: u8,
    /// What is actually serving: read from the sidecar's own device list, not
    /// inferred from the tier. A CPU-only build says `cpu` on a machine with a
    /// GPU, which is the truth the header must show.
    pub backend: String,
    /// What this tier's plan asks for. Equal to `backend` means offload is real.
    pub planned_backend: String,
    pub port: u16,
    /// The engine is on the stable port so other programs can use it.
    pub local_api: bool,
    /// OpenAI-compatible base URL for clients, when `local_api` is on.
    pub local_api_url: Option<String>,
    /// Preference set from the Models panel; `None` means "best installed".
    pub selected: Option<String>,
    /// Why the engine is not running, if it crashed or failed to start.
    pub error: Option<String>,
    /// `loaded` while a conversation keeps the model resident, `idle` after it
    /// was released for quiet, `cooling` after a heat band, `off` otherwise.
    pub hold: String,
}

pub struct Engine {
    catalog: Catalog,
    hw: Hardware,
    child: Option<Child>,
    port: u16,
    key: String,
    /// Opt-in: listen on `SERVE_PORT` without a key so other apps can connect.
    serve: bool,
    ready: bool,
    model: String,
    selected: Option<String>,
    /// Backend the sidecar reports it can use; probed once per session.
    backend: String,
    probed: bool,
    /// A downloaded acceleration pack chosen by the user (ADR-005). `None`
    /// or a missing file falls back to the bundled CPU sidecar.
    pack: Option<PathBuf>,
    ctx: u32,
    /// Last local reply or ready engine. Idle unload is measured from here.
    last_used: Option<std::time::Instant>,
    /// Why the model is or is not resident: `loaded`, `idle`, `cooling`, `off`.
    hold: Hold,
    /// Set by the governor when the CPU is warm. `None` means every core.
    thread_cap: Option<u32>,
    error: Option<String>,
}

/// Threads for a warm machine: half the physical cores, and never zero.
pub fn cooled_threads(cores: u32) -> u32 {
    (cores.max(1) / 2).max(1)
}

/// How the header should read the engine's residency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Loaded,
    Idle,
    Cooling,
    Off,
}

impl Hold {
    fn as_str(self) -> &'static str {
        match self {
            Self::Loaded => "loaded",
            Self::Idle => "idle",
            Self::Cooling => "cooling",
            Self::Off => "off",
        }
    }
}

/// True when a resident model has sat unused long enough to release.
pub fn unload_due(idle_for: Option<Duration>, busy: bool, after: Duration) -> bool {
    !busy && idle_for.is_some_and(|idle| idle >= after)
}

impl Engine {
    pub fn new(catalog: Catalog, hw: Hardware) -> Self {
        let backend = hw.backend.clone();
        Self {
            catalog,
            hw,
            child: None,
            port: 0,
            key: String::new(),
            serve: false,
            ready: false,
            model: String::new(),
            selected: None,
            backend,
            probed: false,
            pack: None,
            ctx: 0,
            thread_cap: None,
            last_used: None,
            hold: Hold::Off,
            error: None,
        }
    }

    /// Remember which model to load next: a catalog id, `ollama:<name>` or a
    /// `local:<file>` the user added themselves.
    /// Refuses while running, so a switch never leaves the UI describing one
    /// model and serving another.
    pub fn select(&mut self, id: &str) -> Result<Status, String> {
        if self.child.is_some() {
            return Err("stop the engine before switching models".to_string());
        }
        if let Some(name) = id.strip_prefix(ollama::PREFIX) {
            if ollama::find(name).is_none() {
                return Err(format!(
                    "Ollama has no model {name}. Rescan the list and try again."
                ));
            }
        } else if id.starts_with(library::PREFIX) {
            if library::find(id).is_none() {
                return Err(format!(
                    "{} is not in the local model list any more. Add the file again from Models.",
                    id.trim_start_matches(library::PREFIX)
                ));
            }
        } else if self.catalog.model(id).is_none() {
            return Err(format!("the catalog has no model {id}"));
        }
        self.selected = Some(id.to_string());
        Ok(self.status())
    }

    /// Turn the stable local OpenAI-compatible endpoint on or off. Refused
    /// while the engine runs, because the port and the key are fixed at spawn.
    pub fn set_serve(&mut self, on: bool) -> Result<Status, String> {
        if self.child.is_some() {
            return Err("stop the engine before changing the local API".to_string());
        }
        self.serve = on;
        Ok(self.status())
    }

    /// Choose the sidecar executable: a downloaded pack, or the bundled one.
    /// Refused while the engine runs, because the child is already spawned.
    pub fn set_pack(&mut self, pack: Option<PathBuf>) -> Result<Status, String> {
        if self.child.is_some() {
            return Err("stop the engine before changing the engine pack".to_string());
        }
        self.pack = pack;
        // The next spawn must probe the chosen binary, not reuse the old answer.
        self.probed = false;
        Ok(self.status())
    }

    /// Forget a model that was deleted from disk, so a stale selection cannot
    /// make the next start fail.
    pub fn forget(&mut self, id: &str) {
        if self.selected.as_deref() == Some(id) && self.child.is_none() {
            self.selected = None;
        }
    }

    pub fn status(&self) -> Status {
        Status {
            running: self.child.is_some(),
            ready: self.ready,
            model: self.model.clone(),
            tier: self.hw.tier,
            backend: self.backend.clone(),
            planned_backend: self.hw.backend.clone(),
            port: self.port,
            local_api: self.serve,
            local_api_url: self
                .serve
                .then(|| format!("http://127.0.0.1:{SERVE_PORT}/v1")),
            selected: self.selected.clone(),
            error: self.error.clone(),
            hold: self.hold.as_str().to_string(),
        }
    }

    /// A local reply, or the engine becoming ready. Restarts the idle clock
    /// and, while the process is up, reads as loaded.
    pub fn note_use(&mut self) {
        self.last_used = Some(std::time::Instant::now());
        if self.child.is_some() {
            self.hold = Hold::Loaded;
        }
    }

    pub fn endpoint(&self) -> Option<Endpoint> {
        if !self.ready {
            return None;
        }
        Some(Endpoint {
            base: format!("http://127.0.0.1:{}", self.port),
            key: self.key.clone(),
            ctx: self.ctx,
        })
    }

    /// Record a failure the user has to see (a crashed sidecar, a failed
    /// automatic start) instead of only printing it to a console nobody reads.
    pub fn note_error(&mut self, text: String) {
        self.error = Some(text);
    }

    /// Start the engine. Returns once the child exists; readiness is polled by
    /// [`start`]. Refuses to double-start. `keys` are the user's Local API keys;
    /// they are read at each start because the sidecar fixes them at spawn.
    pub fn spawn(&mut self, keys: Vec<String>) -> Result<(), String> {
        if self.child.is_some() {
            return Ok(());
        }

        let tier = self
            .catalog
            .tier(self.hw.tier)
            .ok_or_else(|| format!("catalog has no tier {}", self.hw.tier))?;
        let (model, model_path) = self.pick_model(tier)?;

        let exe = match &self.pack {
            Some(pack) if pack.is_file() => pack.clone(),
            _ => resolve_server()?,
        };
        let port = if self.serve {
            serve_port()?
        } else {
            free_port()?
        };
        // Off (the default) is the private random-port mode: one session key.
        // On, the user's named keys are accepted too, and the session key stays
        // as NanoMind's own credential, so the chat never depends on a key the
        // user may remove. No keys at all keeps the documented open endpoint.
        let session = session_key();
        let mut accepted = keys;
        let key = if self.serve && accepted.is_empty() {
            String::new()
        } else {
            accepted.push(session.clone());
            session
        };
        let threads = self.thread_cap.unwrap_or(self.hw.cores).max(1);

        // Ask the sidecar what it can offload to before claiming anything. A
        // tier that wants a GPU but a build that has none must not pass `-ngl`
        // and then report `vulkan` while the CPU does the work.
        if !self.probed {
            self.backend = probe_backend(&exe);
            self.probed = true;
        }
        let gpu = self.backend != "cpu";

        let mut cmd = Command::new(&exe);
        cmd.arg("-m")
            .arg(&model_path)
            .arg("--host")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(port.to_string())
            .arg("-a")
            .arg("nanomind-local")
            .arg("-c")
            .arg(tier.ctx.to_string())
            .arg("-t")
            .arg(threads.to_string())
            .arg("-np")
            .arg(tier.slots.to_string())
            .arg("--jinja")
            .arg("--no-webui");

        if !accepted.is_empty() {
            // llama-server takes several keys as one comma-separated list.
            cmd.arg("--api-key").arg(accepted.join(","));
        }

        if tier.gpu_layers > 0 && gpu {
            cmd.arg("-ngl").arg(tier.gpu_layers.to_string());
        }
        if self.backend == "cuda" {
            // MoE models on a large GPU still benefit from experts on the CPU.
            cmd.arg("-cmoe");
        }

        if let Ok(log) = open_log() {
            cmd.stdout(Stdio::null());
            cmd.stderr(Stdio::from(log));
        } else {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }

        let child = cmd
            .spawn()
            .map_err(|e| format!("failed to start {}: {e}", exe.display()))?;

        #[cfg(windows)]
        job::assign(&child);

        self.child = Some(child);
        self.port = port;
        self.key = key;
        self.model = model;
        self.ctx = tier.ctx;
        self.ready = false;
        self.error = None;
        Ok(())
    }

    /// Label and GGUF path of the chosen model if it is on disk, otherwise the
    /// best installed model for this tier. Never silently loads a model the
    /// user did not download. An Ollama selection loads from Ollama's store.
    /// A catalog model that belongs only to a larger tier is refused, not
    /// attempted under a plan that cannot hold it (see `model_fits_tier`).
    fn pick_model(&self, tier: &crate::catalog::Tier) -> Result<(String, PathBuf), String> {
        if let Some(id) = &self.selected {
            if id.starts_with(library::PREFIX) {
                let entry = library::find(id).ok_or_else(|| {
                    format!(
                        "{} is selected but is no longer in the local list. Add the file again from Models.",
                        id.trim_start_matches(library::PREFIX)
                    )
                })?;
                let path = PathBuf::from(&entry.path);
                if crate::models::complete_size(&path).is_none() {
                    return Err(format!(
                        "{} is selected but {} is gone. Add the file again from Models.",
                        entry.name, entry.path
                    ));
                }
                return Ok((id.clone(), path));
            }
            if id.starts_with(ollama::PREFIX) {
                let (_, path) = ollama::find(id).ok_or_else(|| {
                    format!(
                        "{} is selected but is no longer in Ollama. Pick another model.",
                        id.trim_start_matches(ollama::PREFIX)
                    )
                })?;
                return Ok((id.clone(), path));
            }
            if let Some(model) = self.catalog.model(id) {
                if crate::models::installed_size(model).is_some() {
                    // A default saved on a bigger machine must not be attempted
                    // here: the tier's plan is what would run it, and a model
                    // from a larger band is the one that runs out of memory.
                    let owner = self.catalog.best_tier_for(&model.id);
                    if !model_fits_tier(tier.id, owner) {
                        return Err(format!(
                            "{} is a T{} model, and this machine runs the T{} ({}) plan.\n\nPick a model for this tier in the chat footer or on Models, then start again.",
                            model.id,
                            owner.unwrap_or(tier.id),
                            tier.id,
                            tier.name
                        ));
                    }
                    return Ok((model.id.clone(), models_dir().join(&model.file)));
                }
                return Err(format!(
                    "{} is selected but not downloaded yet. Pick another model or download it from Models.",
                    model.id
                ));
            }
        }

        if let Some(model) = tier
            .models
            .iter()
            .find(|model| crate::models::installed_size(model).is_some())
        {
            return Ok((model.id.clone(), models_dir().join(&model.file)));
        }

        let names: Vec<String> = tier
            .models
            .iter()
            .map(|model| {
                format!(
                    "{} · {} {} · {:.2} GB",
                    model.id, model.params, model.quant, model.size_gb
                )
            })
            .collect();

        Err(format!(
            "No model for tier {} ({}) is downloaded yet.\n\nChoose one in the Models panel:\n  {}\n\nFiles go in {}.",
            tier.id,
            tier.name,
            names.join("\n  "),
            models_dir().display()
        ))
    }

    /// Drop one tier when the governor reports the machine cannot keep up.
    /// Refuses at T0 and when the smaller tier has no downloaded model, so a
    /// downgrade never leaves the app with nothing to load (Slice 3).
    pub fn lower_tier(&mut self) -> Result<String, String> {
        if self.hw.tier == 0 {
            return Err("already at T0, the smallest tier".to_string());
        }

        let next = self.hw.tier - 1;
        let (tier_name, model_id) = {
            let tier = self
                .catalog
                .tier(next)
                .ok_or_else(|| format!("catalog has no tier {next}"))?;
            let model = tier
                .models
                .iter()
                .find(|model| crate::models::installed_size(model).is_some())
                .ok_or_else(|| format!("T{next} ({}) has no downloaded model", tier.name))?;
            (tier.name.clone(), model.id.clone())
        };

        self.stop();
        self.hold = Hold::Idle;
        self.hw.tier = next;
        self.hw.tier_name = tier_name.clone();
        // The old selection may not fit the smaller tier; the best installed
        // model for the new tier wins.
        self.selected = None;
        self.model.clear();

        Ok(format!("{model_id} · {tier_name}"))
    }

    /// Half the physical cores for the next start, and stop a running engine
    /// so the hotter thread count does not keep going. Already at that cap is
    /// an error: the governor says so once instead of stopping again.
    pub fn ease_threads(&mut self) -> Result<String, String> {
        let full = self.hw.cores.max(1);
        let cap = cooled_threads(full);
        if self.thread_cap.is_some_and(|current| current <= cap) || cap == full {
            return Err(format!("already at {cap}"));
        }
        self.thread_cap = Some(cap);
        let running = self.child.is_some();
        self.stop();
        self.hold = Hold::Cooling;
        if running {
            Ok(format!(
                "{cap} threads, down from {full}. Start the engine to load it"
            ))
        } else {
            Ok(format!("{cap} threads, down from {full}"))
        }
    }

    /// The machine cooled off. The running process keeps its current `-t`
    /// until the next start, which uses every core again.
    pub fn clear_thread_cap(&mut self) {
        self.thread_cap = None;
    }

    /// `Some(code)` when the child has already exited. The exit is recorded as
    /// an error, so a dead engine can never keep reading as `ready`.
    pub fn exited(&mut self) -> Option<Option<i32>> {
        let child = self.child.as_mut()?;
        match child.try_wait() {
            Ok(Some(status)) => {
                self.child = None;
                self.ready = false;
                let code = status.code();
                self.error = Some(format!(
                    "the engine stopped unexpectedly ({}); the log is in {}",
                    match code {
                        Some(code) => format!("exit code {code}"),
                        None => "no exit code".to_string(),
                    },
                    data_dir().display()
                ));
                Some(code)
            }
            Ok(None) => None,
            Err(_) => None,
        }
    }

    pub fn mark_ready(&mut self) {
        self.ready = true;
        self.error = None;
        self.note_use();
    }

    pub fn set_hold(&mut self, hold: Hold) {
        self.hold = hold;
    }

    pub fn hold_is_cooling(&self) -> bool {
        self.hold == Hold::Cooling
    }

    pub fn running(&self) -> bool {
        self.child.is_some()
    }

    /// Release a model nobody has talked to. A reply in flight is never cut.
    pub fn release_if_idle(&mut self, after: Duration, busy: bool) -> bool {
        let idle_for = self.last_used.map(|at| at.elapsed());
        if !unload_due(idle_for, busy, after) || self.child.is_none() {
            return false;
        }
        self.stop();
        self.hold = Hold::Idle;
        true
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.ready = false;
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Spawn, then poll `/health` until the engine answers. Never hold the lock
/// across an `await`.
pub async fn start(slot: &Mutex<Engine>, keys: Vec<String>) -> Result<Status, String> {
    let base = {
        let mut engine = slot.lock().map_err(poisoned)?;
        engine.spawn(keys)?;
        if engine.ready {
            return Ok(engine.status());
        }
        format!("http://127.0.0.1:{}", engine.port)
    };

    let client = reqwest::Client::new();
    let health = format!("{base}/health");

    for _ in 0..120 {
        if let Some(code) = slot.lock().map_err(poisoned)?.exited() {
            return Err(format!(
                "engine exited during startup (code {code:?}); see the log in {}",
                data_dir().display()
            ));
        }

        if let Ok(resp) = client.get(&health).send().await
            && resp.status().is_success()
        {
            let mut engine = slot.lock().map_err(poisoned)?;
            engine.mark_ready();
            return Ok(engine.status());
        }

        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    let mut engine = slot.lock().map_err(poisoned)?;
    engine.stop();
    engine.set_hold(Hold::Off);
    Err("engine did not become ready within 60 seconds".to_string())
}

fn poisoned<T>(_: T) -> String {
    "engine state is poisoned; restart NanoMind".to_string()
}

pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("NANOMIND_DATA") {
        return PathBuf::from(dir);
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("NanoMind");
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn models_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("NANOMIND_MODELS") {
        return PathBuf::from(dir);
    }
    data_dir().join("models")
}

fn open_log() -> std::io::Result<std::fs::File> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("engine.log");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    let _ = writeln!(file, "\n--- NanoMind engine start ---");
    Ok(file)
}

/// `NANOMIND_SERVER` → next to our own executable (bundled sidecar) → the dev
/// binaries folder. The bundler strips the target triple from the file name.
fn resolve_server() -> Result<PathBuf, String> {
    if let Ok(path) = std::env::var("NANOMIND_SERVER") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Ok(path);
        }
    }

    let name = if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    };

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
        // Tauri keeps sidecars beside the main binary on Windows.
        let nested = dir.join("binaries").join(name);
        if nested.is_file() {
            return Ok(nested);
        }
    }

    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries");
    if let Ok(entries) = std::fs::read_dir(&dev) {
        for entry in entries.flatten() {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.starts_with("llama-server")
                && (file_name.ends_with(".exe") || !cfg!(windows))
            {
                return Ok(entry.path());
            }
        }
    }

    Err(format!(
        "llama-server was not found.\n\nPut the binary in {} or set NANOMIND_SERVER.",
        dev.display()
    ))
}

/// Ask `llama-server --list-devices` what it can use. The build answers
/// `Available devices:` followed by one indented line per device, or `(none)`
/// for a CPU-only build. Anything unrecognised counts as CPU: the app must
/// never claim an accelerator it has not seen.
pub(crate) fn probe_backend(exe: &std::path::Path) -> String {
    let mut cmd = Command::new(exe);
    cmd.arg("--list-devices")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let Ok(out) = cmd.output() else {
        return "cpu".to_string();
    };
    parse_devices(&format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    ))
}

/// Read the device list `llama-server --list-devices` prints. Only the header's
/// indented lines count, so unrelated output cannot be mistaken for a device.
fn parse_devices(text: &str) -> String {
    let mut listed = false;
    let mut devices: Vec<String> = Vec::new();
    for line in text.lines() {
        if !listed {
            if line.trim_start().starts_with("Available devices:") {
                listed = true;
            }
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !line.starts_with([' ', '\t']) || trimmed.eq_ignore_ascii_case("(none)") {
            break;
        }
        devices.push(trimmed.to_lowercase());
    }

    if devices.iter().any(|device| device.contains("cuda")) {
        "cuda".to_string()
    } else if devices.iter().any(|device| device.contains("vulkan")) {
        "vulkan".to_string()
    } else {
        "cpu".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{cooled_threads, parse_devices, session_key, unload_due};
    use std::time::Duration;

    #[test]
    fn an_idle_model_unloads_and_a_busy_one_does_not() {
        let five = Duration::from_secs(5 * 60);
        assert!(!unload_due(None, false, five));
        assert!(!unload_due(Some(Duration::from_secs(60)), false, five));
        assert!(!unload_due(Some(five), true, five));
        assert!(unload_due(Some(five), false, five));
    }

    #[test]
    fn heat_cuts_the_thread_count_in_half() {
        assert_eq!(cooled_threads(16), 8);
        assert_eq!(cooled_threads(3), 1);
        assert_eq!(cooled_threads(1), 1);
        assert_eq!(cooled_threads(0), 1);
    }

    /// The definition of done asks for a random `--api-key`; this proves the
    /// OS generator path is taken and produces a full-length token.
    #[test]
    fn session_keys_are_random_hex_tokens() {
        let first = session_key();
        let second = session_key();
        assert_eq!(first.len(), 64);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    /// The local API must not collide with Ollama, which many users also run.
    #[test]
    fn the_local_api_port_is_stable_and_clear_of_ollama() {
        assert_eq!(super::SERVE_PORT, 11435);
        assert_ne!(super::SERVE_PORT, 11434);
    }

    /// Exact output of the shipped CPU-only sidecar on this machine.
    #[test]
    fn a_cpu_only_build_reports_cpu() {
        assert_eq!(parse_devices("Available devices:\r\n  (none)\r\n"), "cpu");
    }

    #[test]
    fn a_vulkan_build_reports_vulkan() {
        let text = "Available devices:\n  Vulkan0: Intel(R) Graphics (16166 MiB, 16166 MiB free)\n";
        assert_eq!(parse_devices(text), "vulkan");
    }

    #[test]
    fn cuda_is_reported_when_present() {
        let text =
            "Available devices:\n  Vulkan0: Intel(R) Graphics\n  CUDA0: NVIDIA GeForce RTX 4070\n";
        assert_eq!(parse_devices(text), "cuda");
    }

    /// A model listed by a larger tier only is refused; smaller and unknown
    /// (Ollama, local file) are allowed, so an explicit pick is never blocked
    /// for a model the catalog simply does not classify.
    #[test]
    fn a_tier_accepts_its_own_smaller_and_unclassified_models() {
        assert!(super::model_fits_tier(2, Some(2)));
        assert!(super::model_fits_tier(2, Some(0)));
        assert!(!super::model_fits_tier(2, Some(4)));
        assert!(super::model_fits_tier(0, None));
    }

    /// `qwen3.5-9b` is listed by T2 and T3; the smallest tier wins, so a T2
    /// machine can still load it after a saved default was set on a T3.
    #[test]
    fn a_shared_model_takes_its_smallest_tier() {
        let catalog = crate::catalog::Catalog::load();
        assert_eq!(catalog.best_tier_for("qwen3.5-9b"), Some(2));
        assert_eq!(catalog.best_tier_for("qwen3.5-35b-a3b"), Some(4));
        assert_eq!(catalog.best_tier_for("not-in-the-catalog"), None);
    }

    /// A binary too old to know the flag must never be mistaken for a GPU.
    #[test]
    fn unreadable_output_is_cpu() {
        assert_eq!(parse_devices(""), "cpu");
        assert_eq!(
            parse_devices("error: invalid argument --list-devices"),
            "cpu"
        );
    }
}

/// Whether a catalog model may load under this tier's plan. `owner` is the
/// smallest tier that lists the model; `None` means the id is not a catalog
/// model (an Ollama blob or a local GGUF), which carries no tier claim and is
/// always allowed. A model listed only in a larger tier fails this check, which
/// is the difference between "the user picked something bigger" and "the app
/// loads it on a machine that cannot hold it".
fn model_fits_tier(machine_tier: u8, owner: Option<u8>) -> bool {
    match owner {
        Some(owner) => owner <= machine_tier,
        None => true,
    }
}

/// The stable local-API port, checked once so a busy port fails with a reason
/// instead of a sidecar that exits after a long model load.
fn serve_port() -> Result<u16, String> {
    match TcpListener::bind(("127.0.0.1", SERVE_PORT)) {
        Ok(listener) => {
            drop(listener);
            Ok(SERVE_PORT)
        }
        Err(_) => Err(format!(
            "port {SERVE_PORT} is already in use. Close whatever is using it, or turn the local API off."
        )),
    }
}

fn free_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    drop(listener);
    Ok(port)
}

/// Per-session bearer token for the loopback engine. Not a cryptographic
/// secret: it only has to stop other local processes from poking the port. It
/// is drawn from the OS generator so it matches the "random `--api-key`" in the
/// definition of done; the time/pid fallback only covers a machine with no
/// working system entropy, where a weaker token beats refusing to start.
fn session_key() -> String {
    let mut bytes = [0u8; 32];
    if getrandom::fill(&mut bytes).is_ok() {
        return bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    }

    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let mut first = DefaultHasher::new();
    std::process::id().hash(&mut first);
    nanos.hash(&mut first);
    let a = first.finish();

    let mut second = DefaultHasher::new();
    a.hash(&mut second);
    nanos.rotate_left(17).hash(&mut second);

    format!("{a:016x}{:016x}", second.finish())
}

/// One job object for every engine NanoMind spawns (Windows).
///
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` kills the job's processes when the last
/// handle to it closes. The handle is kept open for the life of the app and is
/// never closed by us: when the app exits — even when it is force-killed —
/// Windows closes the handle, so `llama-server` cannot be left orphaned. A
/// normal close still stops the child through `Engine::drop` first.
#[cfg(windows)]
mod job {
    use std::ffi::c_void;
    use std::process::Child;
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    static JOB: OnceLock<isize> = OnceLock::new();

    pub fn assign(child: &Child) {
        let Some(job) = handle() else {
            return;
        };
        // SAFETY: `job` and the child handle are live; the child is ours.
        unsafe {
            AssignProcessToJobObject(job, raw(child));
        }
    }

    fn handle() -> Option<HANDLE> {
        let stored = *JOB.get_or_init(|| create().map_or(0, |job| job as isize));
        (stored != 0).then_some(stored as HANDLE)
    }

    /// A job that terminates its processes when its last handle closes.
    fn create() -> Option<HANDLE> {
        // SAFETY: null attributes and name are allowed; the returned handle is
        // checked before use and the struct is plain data.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }

            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                CloseHandle(job);
                return None;
            }
            Some(job)
        }
    }

    fn raw(child: &Child) -> HANDLE {
        use std::os::windows::io::AsRawHandle;
        child.as_raw_handle() as HANDLE
    }

    #[cfg(test)]
    mod tests {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        use std::time::Duration;

        use super::*;

        /// Proves the path the app takes on this kernel: a child assigned to the
        /// shared job dies when the job's last handle closes, which is what
        /// Windows does to the handle when NanoMind exits or is force-killed.
        #[test]
        fn closing_the_job_kills_its_child() {
            let mut child = Command::new("cmd.exe")
                .args(["/C", "ping -n 30 127.0.0.1"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .spawn()
                .expect("cannot spawn a test child");

            assign(&child);
            // SAFETY: the handle came from `handle()` and is closed once here.
            unsafe {
                if let Some(job) = handle() {
                    CloseHandle(job);
                }
            }

            for _ in 0..100 {
                if child.try_wait().ok().flatten().is_some() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            panic!("the child outlived its job handle");
        }
    }
}
