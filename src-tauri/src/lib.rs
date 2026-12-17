mod agent;
mod apikeys;
mod attach;
mod autostart;
mod catalog;
mod cloud;
mod db;
mod engine;
mod governor;
mod hf;
mod hw;
mod library;
mod llm;
mod models;
mod ollama;
mod packs;
mod tools;
mod tray;
mod update;

use serde::Serialize;
use std::sync::Mutex;
use tauri::ipc::Channel;
use tauri::{Manager, State};

pub struct AppState {
    pub hw: hw::Hardware,
    pub catalog: catalog::Catalog,
    pub engine: Mutex<engine::Engine>,
    pub governor: Mutex<governor::Governor>,
    pub store: Option<db::Store>,
    pub store_error: Option<String>,
    /// Writes waiting for the user's click in the chat.
    pub approvals: agent::Approvals,
}

impl AppState {
    fn store(&self) -> Result<&db::Store, String> {
        match &self.store {
            Some(store) => Ok(store),
            None => Err(self
                .store_error
                .clone()
                .unwrap_or_else(|| "the history database is unavailable".to_string())),
        }
    }
}

#[tauri::command]
fn get_hardware(state: State<'_, AppState>) -> hw::Hardware {
    state.hw.clone()
}

/// Startup preferences: which model to prefer, whether to load it for the user
/// without a click, and whether closing the window only hides it.
#[derive(Serialize, Clone, Debug)]
pub struct ModelSettings {
    pub default_model: Option<String>,
    pub auto_load: bool,
    pub run_in_background: bool,
    pub autostart: bool,
}

fn model_settings(state: &AppState) -> ModelSettings {
    let Some(store) = &state.store else {
        return ModelSettings {
            default_model: None,
            auto_load: false,
            run_in_background: false,
            autostart: false,
        };
    };
    ModelSettings {
        default_model: store.setting("default_model").ok().flatten(),
        auto_load: store.setting("auto_load").ok().flatten().as_deref() == Some("1"),
        run_in_background: keep_in_tray(state),
        autostart: store.setting("autostart").ok().flatten().as_deref() == Some("1"),
    }
}

/// Keep running in the tray. Read at each close so a switch flipped in Settings
/// applies at once, without a second copy of the value to keep in sync.
fn keep_in_tray(state: &AppState) -> bool {
    state
        .store
        .as_ref()
        .and_then(|store| store.setting("run_in_background").ok().flatten())
        .as_deref()
        == Some("1")
}

/// Keys the Local API accepts, read at each start because the sidecar fixes
/// them when it spawns. Off means no keys: the port is private to the app.
pub(crate) fn local_api_keys(state: &AppState) -> Result<Vec<String>, String> {
    let local = state
        .engine
        .lock()
        .map_err(|_| "engine state is poisoned".to_string())?
        .status()
        .local_api;
    if local {
        apikeys::secrets(state.store.as_ref())
    } else {
        Ok(Vec::new())
    }
}

#[tauri::command]
async fn start_engine(state: State<'_, AppState>) -> Result<engine::Status, String> {
    let keys = local_api_keys(&state)?;
    engine::start(&state.engine, keys).await
}

#[tauri::command]
fn stop_engine(state: State<'_, AppState>) -> Result<engine::Status, String> {
    let mut engine = state
        .engine
        .lock()
        .map_err(|_| "engine state is poisoned".to_string())?;
    engine.stop();
    engine.set_hold(engine::Hold::Off);
    Ok(engine.status())
}

#[tauri::command]
fn select_model(state: State<'_, AppState>, model_id: String) -> Result<engine::Status, String> {
    let mut engine = state
        .engine
        .lock()
        .map_err(|_| "engine state is poisoned".to_string())?;
    engine.select(&model_id)
}

/// Opt-in: expose the engine on a stable loopback port so other programs on
/// this machine (Cursor, Continue, a script) can use it as an OpenAI-compatible
/// API. Off by default, and refused while the engine runs: the port is chosen
/// when the child spawns.
#[tauri::command]
fn set_local_api(state: State<'_, AppState>, on: bool) -> Result<engine::Status, String> {
    let status = {
        let mut engine = state
            .engine
            .lock()
            .map_err(|_| "engine state is poisoned".to_string())?;
        engine.set_serve(on)?
    };

    if let Some(store) = &state.store
        && let Err(error) = store.set_setting("local_api", if on { "1" } else { "0" })
    {
        // Do not leave the engine in a mode the next launch will not repeat.
        if let Ok(mut engine) = state.engine.lock() {
            let _ = engine.set_serve(!on);
        }
        return Err(error);
    }
    Ok(status)
}

/// The chosen pack id from settings, if it names a known pack. A missing pack
/// file still reads as off in `packs::status`, so the UI never claims a pack
/// that is not on disk.
fn pack_setting(state: &AppState) -> Option<String> {
    let value = state
        .store
        .as_ref()?
        .setting(packs::SETTING)
        .ok()
        .flatten()?;
    packs::find(&value).map(|pack| pack.id.to_string())
}

/// State of the optional acceleration packs: installed, turned on, bytes on
/// disk.
#[tauri::command]
fn pack_status(state: State<'_, AppState>) -> Vec<packs::Status> {
    packs::statuses(pack_setting(&state).as_deref())
}

/// Download and verify a pinned pack. Refused while the engine runs, so the
/// pack folder is never swapped under a live process.
#[tauri::command]
async fn install_pack(
    state: State<'_, AppState>,
    pack: String,
    on_event: Channel<models::Progress>,
) -> Result<Vec<packs::Status>, String> {
    let def = packs::find(&pack).ok_or_else(|| format!("unknown engine pack {pack}"))?;
    let running = state
        .engine
        .lock()
        .map_err(|_| "engine state is poisoned".to_string())?
        .status()
        .running;
    if running {
        return Err(format!(
            "stop the engine before installing the {} pack",
            def.label
        ));
    }
    packs::download(def, on_event).await?;
    Ok(packs::statuses(pack_setting(&state).as_deref()))
}

/// Choose the engine: `cpu` or one downloaded pack. Takes effect at the next
/// engine start; refused while the engine runs.
#[tauri::command]
fn set_engine_pack(state: State<'_, AppState>, pack: String) -> Result<Vec<packs::Status>, String> {
    let store = state.store()?;
    let chosen = if pack == "cpu" {
        None
    } else {
        Some(packs::find(&pack).ok_or_else(|| format!("unknown engine pack {pack}"))?)
    };
    let exe = chosen.map(packs::exe);
    if let (Some(path), Some(def)) = (&exe, chosen)
        && !path.is_file()
    {
        return Err(format!("download the {} pack first", def.label));
    }
    {
        let mut engine = state
            .engine
            .lock()
            .map_err(|_| "engine state is poisoned".to_string())?;
        engine.set_pack(exe)?;
    }
    let value = chosen.map_or("cpu", |def| def.id);
    if let Err(error) = store.set_setting(packs::SETTING, value) {
        // Do not leave the engine on a binary the next launch will not use.
        if let Ok(mut engine) = state.engine.lock() {
            let _ = engine.set_pack(None);
        }
        return Err(error);
    }
    Ok(packs::statuses(chosen.map(|def| def.id)))
}

#[tauri::command]
fn list_api_keys(state: State<'_, AppState>) -> Result<Vec<apikeys::ApiKey>, String> {
    apikeys::list(state.store.as_ref())
}

/// Keys are fixed when the sidecar spawns, so a running Local API keeps its
/// current list; adding one then would show a key that nothing accepts yet.
fn keys_locked(state: &AppState) -> Result<bool, String> {
    let status = state
        .engine
        .lock()
        .map_err(|_| "engine state is poisoned".to_string())?
        .status();
    Ok(status.running && status.local_api)
}

#[tauri::command]
fn create_api_key(
    state: State<'_, AppState>,
    name: String,
) -> Result<Vec<apikeys::ApiKey>, String> {
    if keys_locked(&state)? {
        return Err("stop the engine before adding an API key".to_string());
    }
    apikeys::create(state.store.as_ref(), &name)?;
    apikeys::list(state.store.as_ref())
}

#[tauri::command]
fn delete_api_key(state: State<'_, AppState>, id: String) -> Result<Vec<apikeys::ApiKey>, String> {
    if keys_locked(&state)? {
        return Err("stop the engine before removing an API key".to_string());
    }
    apikeys::remove(state.store.as_ref(), &id)?;
    apikeys::list(state.store.as_ref())
}

#[tauri::command]
fn engine_status(state: State<'_, AppState>) -> Result<engine::Status, String> {
    let mut engine = state
        .engine
        .lock()
        .map_err(|_| "engine state is poisoned".to_string())?;
    // Reap a crashed child before answering: a process that is gone must never
    // be reported as ready, however long ago it died.
    engine.exited();
    Ok(engine.status())
}

fn note_engine_use(state: &AppState) {
    if let Ok(mut engine) = state.engine.lock() {
        engine.note_use();
    }
}

/// Live machine reading for the header status menu and the This machine page.
/// The first thermal read spawns PowerShell, so it runs on a blocking thread
/// instead of stalling a tokio worker while the UI waits.
#[tauri::command]
async fn system_sample(state: State<'_, AppState>) -> Result<governor::Sample, String> {
    let rate = state
        .governor
        .lock()
        .ok()
        .and_then(|governor| governor.sample.tok_per_s);

    let mut sample = tokio::task::spawn_blocking(governor::live_sample)
        .await
        .map_err(|error| format!("cannot read the machine: {error}"))?;
    sample.tok_per_s = rate;
    Ok(sample)
}

#[tauri::command]
async fn chat(
    state: State<'_, AppState>,
    request: llm::ChatRequest,
    on_event: Channel<llm::ChatEvent>,
) -> Result<(), String> {
    // A Stop from the previous reply must not end this one. The watch also
    // keeps an idle unload from killing the process mid-sentence.
    let _watch = llm::watch_reply();
    note_engine_use(&state);
    let (endpoint, starting) = {
        let engine = state
            .engine
            .lock()
            .map_err(|_| "engine state is poisoned".to_string())?;
        (engine.endpoint(), engine.status().running)
    };
    let Some(endpoint) = endpoint else {
        // "Not running" and "still loading the model" need different advice.
        return Err(if starting {
            "the engine is still starting; try again in a moment".to_string()
        } else {
            "the engine is not running. Press Start to load a model.".to_string()
        });
    };
    let rate = agent::chat(
        endpoint,
        request,
        state.store.as_ref(),
        &state.approvals,
        on_event,
    )
    .await;
    note_engine_use(&state);
    let rate = rate?;

    // Feed the governor a measured rate; it never estimates one from model size.
    // A zero means the reply produced no tokens at all (an engine error), which
    // is not a speed measurement and must not trigger a downgrade.
    if rate > 0.0
        && let Ok(mut governor) = state.governor.lock()
    {
        governor::note_rate(&mut governor, rate);
    }
    Ok(())
}

#[tauri::command]
fn governor_status(state: State<'_, AppState>) -> Option<governor::Notice> {
    state
        .governor
        .lock()
        .ok()
        .and_then(|governor| governor.notice.clone())
}

#[tauri::command]
fn dismiss_governor(state: State<'_, AppState>) {
    if let Ok(mut governor) = state.governor.lock() {
        governor.notice = None;
    }
}

#[tauri::command]
fn cloud_status(state: State<'_, AppState>) -> cloud::Status {
    cloud::status(state.store.as_ref())
}

/// Switch provider (or set a custom endpoint). Model ids are remembered per
/// provider, so switching back and forth does not lose what was typed.
#[tauri::command]
fn cloud_set_provider(
    state: State<'_, AppState>,
    provider_id: String,
    base_url: Option<String>,
    model: Option<String>,
) -> Result<cloud::Status, String> {
    let result = cloud::set_provider(
        state.store.as_ref(),
        &provider_id,
        base_url.as_deref(),
        model.as_deref(),
    );
    if let Err(error) = &result {
        eprintln!("cloud_set_provider: {error}");
    }
    result
}

#[tauri::command]
fn cloud_set_key(state: State<'_, AppState>, api_key: String) -> Result<cloud::Status, String> {
    let result = cloud::set_key(state.store.as_ref(), &api_key);
    if let Err(error) = &result {
        eprintln!("cloud_set_key: {error}");
    }
    result
}

#[tauri::command]
fn cloud_clear_key(state: State<'_, AppState>) -> Result<cloud::Status, String> {
    let result = cloud::clear_key(state.store.as_ref());
    if let Err(error) = &result {
        eprintln!("cloud_clear_key: {error}");
    }
    result
}

/// Monthly cloud cap; `0` turns the cap off. Spend is recorded where the
/// provider publishes prices, and a reached cap refuses the next request before
/// it leaves the machine.
#[tauri::command]
fn cloud_set_budget(state: State<'_, AppState>, budget: f64) -> Result<cloud::Status, String> {
    let result = cloud::set_budget(state.store.as_ref(), budget);
    if let Err(error) = &result {
        eprintln!("cloud_set_budget: {error}");
    }
    result
}

/// Public pricing, for the providers that publish one. `null` means the
/// provider has no price list NanoMind can read — not a failure. Fetched only
/// when the user arms cloud, never at startup.
#[tauri::command]
async fn cloud_price(state: State<'_, AppState>) -> Result<Option<cloud::Price>, String> {
    cloud::price(state.store.as_ref()).await
}

/// Folders the model may read, chosen by the user in Settings. Empty means the
/// model gets no tools at all, and the chat runs as a plain reply.
/// The attachment cap for this machine. The window this tier serves decides how
/// much text one message can carry, and the RAM the probe read sets the top.
fn attachment_cap(state: &AppState) -> u64 {
    let ctx = state
        .catalog
        .tier(state.hw.tier)
        .map(|tier| tier.ctx)
        .unwrap_or(0);
    attach::limit(ctx, state.hw.ram_gb)
}

/// Bytes one attachment may have right now, for the composer's hint.
#[tauri::command]
fn attachment_limit(state: State<'_, AppState>) -> u64 {
    attachment_cap(&state)
}

/// One file the user dropped onto the window. The text comes back to the UI,
/// which sends it with the next message; nothing is stored by this command.
#[tauri::command]
fn read_attachment(state: State<'_, AppState>, path: String) -> Result<attach::Attachment, String> {
    attach::read(&path, attachment_cap(&state))
}

/// Pick one text file with the native dialog and read it for the composer. The
/// same rules as a dropped file: one file, UTF-8 text, and the cap `limit`
/// returns for this machine. `None` means the user cancelled, which is not an
/// error.
#[tauri::command]
async fn pick_attachment(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<attach::Attachment>, String> {
    use tauri_plugin_dialog::DialogExt;

    let cap = attachment_cap(&state);
    // A native dialog is blocking; keep it off a tokio worker.
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title(format!("Attach a text file (up to {} KiB)", cap / 1024))
            // Two choices, both text. No "All files" entry: the model only
            // reads the characters, so a picture is not an option here.
            // A drop still reaches `attach::read`, which refuses binary.
            .add_filter(
                "Text",
                &[
                    "txt", "md", "log", "csv", "tsv", "json", "toml", "yaml", "yml", "ini",
                ],
            )
            .add_filter(
                "Code",
                &[
                    "html", "css", "js", "jsx", "ts", "tsx", "rs", "py", "sh", "sql", "xml", "ps1",
                ],
            )
            .blocking_pick_file()
    })
    .await
    .map_err(|error| format!("the file dialog failed: {error}"))?;

    let Some(file) = picked else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|error| error.to_string())?;
    attach::read(&path.to_string_lossy(), cap).map(Some)
}

#[tauri::command]
fn tool_roots(state: State<'_, AppState>) -> Vec<String> {
    tools::roots(state.store.as_ref())
}

#[tauri::command]
fn tool_add_root(state: State<'_, AppState>, path: String) -> Result<Vec<String>, String> {
    let result = tools::add_root(state.store.as_ref(), &path);
    if let Err(error) = &result {
        eprintln!("tool_add_root: {error}");
    }
    result
}

#[tauri::command]
fn tool_remove_root(state: State<'_, AppState>, path: String) -> Result<Vec<String>, String> {
    tools::remove_root(state.store.as_ref(), &path)
}

/// Answer a pending `write_file` request. The waiting round is released either
/// way; a deny is reported to the model as a refusal, not as a failure.
#[tauri::command]
fn tool_approve(state: State<'_, AppState>, id: u64, allow: bool) -> Result<(), String> {
    state.approvals.answer(id, allow);
    Ok(())
}

/// What tools ran, newest first. Requests only: never a file's contents.
#[tauri::command]
fn tool_audit(
    state: State<'_, AppState>,
    limit: Option<u32>,
) -> Result<Vec<db::ToolCallRecord>, String> {
    state.store()?.tool_audit(limit.unwrap_or(20).clamp(1, 200))
}

#[tauri::command]
async fn cloud_chat(
    state: State<'_, AppState>,
    request: llm::ChatRequest,
    on_event: Channel<llm::ChatEvent>,
) -> Result<f32, String> {
    llm::begin_reply();
    cloud::chat(state.store.as_ref(), request, on_event).await
}

/// End the reply that is streaming now. The partial answer stays and is saved;
/// the engine keeps running, so the next send starts without a reload.
#[tauri::command]
fn stop_chat() {
    llm::stop_reply();
}

#[tauri::command]
fn store_status(state: State<'_, AppState>) -> Result<db::StoreStatus, String> {
    state.store()?.status()
}

#[tauri::command]
fn list_conversations(state: State<'_, AppState>) -> Result<Vec<db::Conversation>, String> {
    state.store()?.list()
}

#[tauri::command]
fn search_history(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<db::HistoryHit>, String> {
    state.store()?.search(&query, limit.unwrap_or(20))
}

#[tauri::command]
fn create_conversation(
    state: State<'_, AppState>,
    title: String,
) -> Result<db::Conversation, String> {
    state.store()?.create(&title)
}

#[tauri::command]
fn rename_conversation(state: State<'_, AppState>, id: i64, title: String) -> Result<(), String> {
    state.store()?.rename(id, &title)
}

#[tauri::command]
fn delete_conversation(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.store()?.delete(id)
}

#[tauri::command]
fn conversation_messages(
    state: State<'_, AppState>,
    id: i64,
) -> Result<Vec<db::StoredMessage>, String> {
    state.store()?.messages(id)
}

#[tauri::command]
fn append_message(
    state: State<'_, AppState>,
    conversation_id: i64,
    role: String,
    content: String,
) -> Result<db::StoredMessage, String> {
    state.store()?.append(conversation_id, &role, &content)
}

#[tauri::command]
fn truncate_messages(
    state: State<'_, AppState>,
    conversation_id: i64,
    keep: i64,
) -> Result<(), String> {
    state.store()?.truncate(conversation_id, keep)
}

#[tauri::command]
fn replace_message(state: State<'_, AppState>, id: i64, content: String) -> Result<(), String> {
    state.store()?.replace(id, &content)
}

#[tauri::command]
fn export_conversation(state: State<'_, AppState>, id: i64) -> Result<String, String> {
    state.store()?.export(id)
}

#[tauri::command]
fn model_catalog(state: State<'_, AppState>) -> Vec<catalog::Entry> {
    state.catalog.entries()
}

#[tauri::command]
fn model_settings_cmd(state: State<'_, AppState>) -> ModelSettings {
    model_settings(&state)
}

/// Set (or clear) the model NanoMind prefers at startup. The selection must
/// exist, so a stale preference can never point at nothing.
#[tauri::command]
fn set_default_model(
    state: State<'_, AppState>,
    model_id: Option<String>,
) -> Result<ModelSettings, String> {
    let store = state.store()?;
    let previous = store.setting("default_model").ok().flatten();

    match model_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(id) => {
            let known = state.catalog.model(id).is_some()
                || id.starts_with(library::PREFIX) && library::find(id).is_some()
                || id
                    .strip_prefix(ollama::PREFIX)
                    .is_some_and(|name| ollama::find(name).is_some());
            if !known {
                return Err(format!("{id} is not a model NanoMind can load"));
            }
            store.set_setting("default_model", id)?;

            // The engine's selection is what the chat footer renders and what
            // the next start loads, so a new default must reach it now, not only
            // after a restart. A running engine ignores this and keeps serving;
            // the preference still applies at the next start.
            if let Ok(mut engine) = state.engine.lock() {
                let _ = engine.select(id);
            }
        }
        None => {
            store.clear_setting("default_model")?;
            // Clearing the default also drops a selection that existed only
            // because of it, so the chat footer is not left pointing at it.
            if let Some(old) = previous
                && let Ok(mut engine) = state.engine.lock()
            {
                engine.forget(&old);
            }
        }
    }
    Ok(model_settings(&state))
}

#[tauri::command]
fn set_run_in_background(state: State<'_, AppState>, on: bool) -> Result<ModelSettings, String> {
    let store = state.store()?;
    store.set_setting("run_in_background", if on { "1" } else { "0" })?;
    Ok(model_settings(&state))
}

#[tauri::command]
fn set_autostart(state: State<'_, AppState>, on: bool) -> Result<ModelSettings, String> {
    let store = state.store()?;
    autostart::apply(on)?;
    if let Err(error) = store.set_setting("autostart", if on { "1" } else { "0" }) {
        // Never leave Windows launching an app whose own switch says otherwise.
        let _ = autostart::apply(!on);
        return Err(error);
    }
    Ok(model_settings(&state))
}

#[tauri::command]
fn set_auto_load(state: State<'_, AppState>, on: bool) -> Result<ModelSettings, String> {
    let store = state.store()?;
    if on {
        store.set_setting("auto_load", "1")?;
    } else {
        store.set_setting("auto_load", "0")?;
    }
    Ok(model_settings(&state))
}

/// Whether the first-run screen has been completed. A database that never
/// recorded it is a fresh install, so the screen shows exactly once.
#[tauri::command]
fn onboarding_done(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.store()?.setting("onboarded")?.as_deref() == Some("1"))
}

#[tauri::command]
fn complete_onboarding(state: State<'_, AppState>) -> Result<(), String> {
    state.store()?.set_setting("onboarded", "1")
}

/// Opens the publisher's site. The address is fixed so the window cannot be
/// pointed at an arbitrary URL.
#[tauri::command]
fn open_homepage() -> Result<(), String> {
    open_in_browser("https://codaksh.com/")
}

/// Opens one NanoMind release page. The address has to be that project's
/// releases path; the app does not download or run the installer.
#[tauri::command]
fn open_release(url: String) -> Result<(), String> {
    if !update::release_url_ok(&url) {
        return Err("that address is not a NanoMind release".to_string());
    }
    open_in_browser(&url)
}

/// One look at the public GitHub release list. `null` means this build is
/// current, or the list could not be read. Nothing about the machine is sent.
#[tauri::command]
async fn check_update() -> Option<update::Notice> {
    update::available().await
}

fn open_in_browser(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("cannot open {url}: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("opening a browser page is implemented on Windows".to_string())
    }
}

/// Delete a downloaded catalog model. Refuses while it is the loaded model:
/// Windows holds the GGUF open, and a half-deleted model must never happen.
#[tauri::command]
fn delete_model(state: State<'_, AppState>, model_id: String) -> Result<(), String> {
    let model = state
        .catalog
        .model(&model_id)
        .ok_or_else(|| format!("the catalog has no model {model_id}"))?;

    {
        let engine = state
            .engine
            .lock()
            .map_err(|_| "engine state is poisoned".to_string())?;
        let status = engine.status();
        if status.running && status.model == model_id {
            return Err(format!(
                "{model_id} is loaded. Stop the engine, then delete it."
            ));
        }
    }

    models::delete(model)?;

    if let Ok(mut engine) = state.engine.lock() {
        engine.forget(&model_id);
    }
    if let Some(store) = &state.store
        && store.setting("default_model").ok().flatten().as_deref() == Some(model_id.as_str())
    {
        let _ = store.clear_setting("default_model");
    }
    Ok(())
}

/// Models already downloaded by Ollama on this machine, read-only.
#[tauri::command]
fn ollama_models() -> Vec<ollama::Entry> {
    ollama::list()
}

/// Most-downloaded GGUF repos on Hugging Face, or the ones matching a query.
/// Contacted only when the user searches; nothing is fetched at startup.
#[tauri::command]
async fn hf_search(query: String) -> Result<Vec<hf::Repo>, String> {
    hf::search(&query, 30).await
}

/// The `.gguf` files in one repo, each with the SHA-256 the downloader checks.
#[tauri::command]
async fn hf_files(repo: String) -> Result<Vec<hf::File>, String> {
    hf::files(&repo).await
}

/// Download one Hugging Face file and register it as a local model.
#[tauri::command]
async fn hf_download(
    repo: String,
    path: String,
    sha256: String,
    on_event: Channel<models::Progress>,
) -> Result<library::Entry, String> {
    let result = hf::download(&repo, &path, &sha256, &on_event).await;
    if let Err(error) = &result {
        eprintln!("hf_download: {error}");
    }
    result
}

/// GGUFs the user added by hand or downloaded from Hugging Face.
#[tauri::command]
fn local_models() -> Vec<library::Entry> {
    library::list()
}

/// Add one GGUF from this machine. The file is hashed first, so the list always
/// says what is in the file that will be loaded.
#[tauri::command]
async fn add_local_model(path: String) -> Result<library::Entry, String> {
    tokio::task::spawn_blocking(move || library::add(&path, "", None))
        .await
        .map_err(|error| format!("cannot read the model: {error}"))?
}

/// GGUF files in a folder (default: Downloads), for the "I downloaded it" case.
#[tauri::command]
fn scan_local_models(dir: Option<String>) -> Result<Vec<library::Candidate>, String> {
    library::scan(dir.as_deref())
}

/// Forget a local model. The file stays where the user put it.
#[tauri::command]
fn remove_local_model(state: State<'_, AppState>, id: String) -> Result<(), String> {
    library::remove(&id)?;

    if let Ok(mut engine) = state.engine.lock() {
        engine.forget(&id);
    }
    if let Some(store) = &state.store
        && store.setting("default_model").ok().flatten().as_deref() == Some(id.as_str())
    {
        let _ = store.clear_setting("default_model");
    }
    Ok(())
}

#[tauri::command]
async fn download_model(
    state: State<'_, AppState>,
    model_id: String,
    on_event: Channel<models::Progress>,
) -> Result<String, String> {
    // Clone before the first await: no lock or borrow is held while downloading.
    let model = state
        .catalog
        .model(&model_id)
        .cloned()
        .ok_or_else(|| format!("the catalog has no model {model_id}"))?;
    models::download(model, on_event).await
}

pub fn run() {
    let hardware = hw::probe();
    let catalog = catalog::Catalog::load();
    let engine = engine::Engine::new(catalog.clone(), hardware.clone());

    let (store, store_error) = match db::Store::open() {
        Ok(store) => (Some(store), None),
        Err(error) => {
            eprintln!("history disabled: {error}");
            (None, Some(error))
        }
    };

    // Restore the saved default before the first Start, so a restart keeps the
    // same model. A preference whose file is gone is simply ignored.
    let mut engine = engine;
    if let Some(store) = &store
        && let Ok(Some(id)) = store.setting("default_model")
    {
        let _ = engine.select(&id);
    }
    // The local API is a preference like the default model: it survives a
    // restart and takes effect the next time the engine starts.
    if let Some(store) = &store
        && store.setting("local_api").ok().flatten().as_deref() == Some("1")
    {
        let _ = engine.set_serve(true);
    }
    // An acceleration pack is the same kind of preference: remembered across
    // launches, and ignored when its files are gone.
    if let Some(def) = store
        .as_ref()
        .and_then(|store| store.setting(packs::SETTING).ok().flatten())
        .as_deref()
        .and_then(packs::find)
    {
        let exe = packs::exe(def);
        if exe.is_file() {
            let _ = engine.set_pack(Some(exe));
        }
    }

    // The Run key follows the preference, never the other way round. An update
    // moves the exe, so a value left by the previous version would launch a path
    // that no longer exists.
    let autostart_wanted = store
        .as_ref()
        .and_then(|store| store.setting("autostart").ok().flatten())
        .as_deref()
        == Some("1");
    if let Err(error) = autostart::apply(autostart_wanted) {
        eprintln!("autostart: {error}");
    }

    // Autostart passes `--hidden`: the app lives in the tray and the window
    // opens only from its menu.
    let hidden = std::env::args().any(|arg| arg == autostart::HIDDEN_ARG);

    tauri::Builder::default()
        // One app process means one engine process (ADR-001): a second launch
        // focuses the window that already exists instead of loading a second
        // copy of the model into RAM.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                // A second launch is a request for the window: show it even when
                // the first instance was started hidden by autostart.
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .manage(AppState {
            hw: hardware,
            catalog,
            engine: Mutex::new(engine),
            governor: Mutex::new(governor::Governor::default()),
            store,
            store_error,
            approvals: agent::Approvals::default(),
        })
        .setup(move |app| {
            governor::start(app.handle().clone());

            // Closing the window hides it while "keep running in the tray" is
            // on; the engine and the Local API stay up with it (ADR-018).
            if let Some(window) = app.get_webview_window("main") {
                let handle = app.handle().clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let state = handle.state::<AppState>();
                        if keep_in_tray(&state) {
                            api.prevent_close();
                            if let Some(window) = handle.get_webview_window("main") {
                                let _ = window.hide();
                            }
                        }
                    }
                });
            }

            // The window is created hidden (`visible: false`), so a start never
            // flashes on screen. Autostart keeps it hidden; every other start
            // shows it once the webview exists.
            if let Some(window) = app.get_webview_window("main") {
                if hidden {
                    let _ = window.hide();
                } else {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }

            // The tray comes last: a failure here must not abort `setup` and
            // leave a hidden window with no tray, which would be an app with no
            // surface at all. A hidden launch shows the window instead.
            if let Err(error) = tray::setup(app.handle()) {
                eprintln!("tray: {error}");
                if hidden && let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }

            // Auto-load runs in the background: the window opens immediately and
            // the header picks the state up from its status poll.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                let auto = state
                    .store
                    .as_ref()
                    .and_then(|store| store.setting("auto_load").ok().flatten())
                    .as_deref()
                    == Some("1");
                if !auto {
                    return;
                }
                // An unreadable key must stop the start: beginning without it
                // would quietly serve a different access policy than the list.
                let keys = match local_api_keys(&state) {
                    Ok(keys) => keys,
                    Err(error) => {
                        eprintln!("auto-load: {error}");
                        if let Ok(mut engine) = state.engine.lock() {
                            engine.note_error(format!("Automatic start failed: {error}"));
                        }
                        return;
                    }
                };
                if let Err(error) = engine::start(&state.engine, keys).await {
                    eprintln!("auto-load: {error}");
                    // A silent failed restore looks like an idle app; say why.
                    if let Ok(mut engine) = state.engine.lock() {
                        engine.note_error(format!("Automatic start failed: {error}"));
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_hardware,
            start_engine,
            stop_engine,
            engine_status,
            system_sample,
            select_model,
            set_local_api,
            list_api_keys,
            create_api_key,
            delete_api_key,
            pack_status,
            install_pack,
            set_engine_pack,
            chat,
            stop_chat,
            governor_status,
            dismiss_governor,
            read_attachment,
            pick_attachment,
            attachment_limit,
            tool_roots,
            tool_add_root,
            tool_remove_root,
            tool_approve,
            tool_audit,
            cloud_status,
            cloud_set_provider,
            cloud_set_key,
            cloud_clear_key,
            cloud_set_budget,
            cloud_price,
            cloud_chat,
            store_status,
            list_conversations,
            search_history,
            create_conversation,
            rename_conversation,
            delete_conversation,
            conversation_messages,
            append_message,
            truncate_messages,
            replace_message,
            export_conversation,
            model_catalog,
            ollama_models,
            hf_search,
            hf_files,
            hf_download,
            local_models,
            add_local_model,
            scan_local_models,
            remove_local_model,
            download_model,
            delete_model,
            model_settings_cmd,
            set_default_model,
            set_auto_load,
            set_run_in_background,
            set_autostart,
            onboarding_done,
            complete_onboarding,
            open_homepage,
            open_release,
            check_update
        ])
        .run(tauri::generate_context!())
        .expect("failed to start NanoMind");
}
