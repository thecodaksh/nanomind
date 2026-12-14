//! Cloud replies (ADR-013), for any OpenAI-compatible provider.
//!
//! One client serves every provider the user picks: a preset from [`PRESETS`]
//! or a custom base URL. What leaves the machine is still explicit and scoped
//! per request, and each provider's key lives in Windows Credential Manager
//! under `NanoMind` / `cloud-key:<id>`.
//!
//! Only OpenRouter publishes a price list this client can read, so the pre-send
//! estimate exists there and nowhere else; other providers report "no price
//! data" rather than an invented number.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::ipc::Channel;

use crate::db::Store;
use crate::llm::{self, ChatEvent, ChatRequest};

const SERVICE: &str = "NanoMind";
const KEY_PREFIX: &str = "cloud-key:";
/// Keyring account used by builds that only supported OpenRouter.
const LEGACY_ACCOUNT: &str = "openrouter-key";
/// Id of the free-form provider; it is not in `PRESETS`.
pub const CUSTOM: &str = "custom";

const SETTING_PROVIDER: &str = "cloud_provider";
const SETTING_BASE_URL: &str = "cloud_base_url";
/// Monthly cap in US dollars; absent means no cap.
const SETTING_BUDGET: &str = "cloud_budget";

/// A provider NanoMind ships a preset for. `model` is a suggestion only: model
/// ids differ per provider and change, so the field stays editable.
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub base_url: &'static str,
    pub model: &'static str,
    /// Publishes pricing this client can read (`GET <base>/models`).
    pub pricing: bool,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        id: "openrouter",
        label: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        model: "openai/gpt-4o-mini",
        pricing: true,
    },
    Preset {
        id: "coarena",
        label: "Coarena",
        base_url: "https://coarena.ai/api/v1",
        model: "",
        pricing: false,
    },
    Preset {
        id: "tokenharbor",
        label: "Token Harbor",
        base_url: "https://tokenharbor.ai/v1",
        model: "",
        pricing: false,
    },
    Preset {
        id: "opencode-zen",
        label: "OpenCode Zen",
        base_url: "https://opencode.ai/zen/v1",
        model: "",
        pricing: false,
    },
    Preset {
        id: "arena",
        label: "Arena",
        base_url: "https://api.arena.ai/v1",
        model: "",
        pricing: false,
    },
    Preset {
        id: "zai",
        label: "Z.ai",
        base_url: "https://api.z.ai/v1",
        model: "",
        pricing: false,
    },
];

#[derive(Serialize, Clone, Debug)]
pub struct Status {
    /// A key is saved for the selected provider.
    pub configured: bool,
    pub provider: String,
    pub label: String,
    pub base_url: String,
    pub model: String,
    /// This provider publishes prices, so the footer can estimate a request.
    pub pricing: bool,
    pub custom: bool,
    pub presets: Vec<PresetOut>,
    /// Monthly cap in US dollars; `0` means no cap.
    pub budget: f64,
    /// Recorded spend for the current UTC month, on providers that publish prices.
    pub spent: f64,
    /// Tokens sent and received this month, on providers that report usage.
    pub tokens: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct PresetOut {
    pub id: String,
    pub label: String,
    pub base_url: String,
    pub model: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Price {
    pub model: String,
    /// US dollars per input token.
    pub prompt: f64,
    /// US dollars per output token.
    pub completion: f64,
}

/// Prices move, so they are read once per session instead of being baked in.
/// Keyed by model because switching models invalidates the reading.
static PRICE: Mutex<Option<(String, Price)>> = Mutex::new(None);

#[derive(Clone, Debug)]
pub struct Config {
    pub id: String,
    pub label: String,
    pub base_url: String,
    pub model: String,
    pub pricing: bool,
}

impl Config {
    pub fn load(store: Option<&Store>) -> Config {
        let setting = |key: &str| store.and_then(|store| store.setting(key).ok().flatten());
        let id = setting(SETTING_PROVIDER).unwrap_or_else(|| "openrouter".to_string());

        if id == CUSTOM {
            return Config {
                label: "Custom".to_string(),
                base_url: setting(SETTING_BASE_URL).unwrap_or_default(),
                model: setting("cloud_model:custom").unwrap_or_default(),
                pricing: false,
                id,
            };
        }

        match PRESETS.iter().find(|preset| preset.id == id) {
            Some(preset) => Config {
                id: preset.id.to_string(),
                label: preset.label.to_string(),
                base_url: preset.base_url.to_string(),
                model: setting(&format!("cloud_model:{}", preset.id))
                    .unwrap_or_else(|| preset.model.to_string()),
                pricing: preset.pricing,
            },
            // An id from a newer build than this one: fall back rather than fail.
            None => Config {
                id: "openrouter".to_string(),
                label: "OpenRouter".to_string(),
                base_url: PRESETS[0].base_url.to_string(),
                model: setting("cloud_model:openrouter")
                    .unwrap_or_else(|| PRESETS[0].model.to_string()),
                pricing: PRESETS[0].pricing,
            },
        }
    }
}

pub fn status(store: Option<&Store>) -> Status {
    let config = Config::load(store);
    let month = month_key(now_seconds());
    Status {
        configured: read_key(&config.id, &config.label).is_ok(),
        provider: config.id.clone(),
        label: config.label.clone(),
        base_url: config.base_url.clone(),
        model: config.model.clone(),
        pricing: config.pricing,
        custom: config.id == CUSTOM,
        presets: PRESETS
            .iter()
            .map(|preset| PresetOut {
                id: preset.id.to_string(),
                label: preset.label.to_string(),
                base_url: preset.base_url.to_string(),
                model: preset.model.to_string(),
            })
            .collect(),
        budget: budget(store),
        spent: spend(store, &month),
        tokens: tokens(store, &month),
    }
}

/// No cap unless the user set one. A negative or unreadable value reads as off,
/// never as a refund.
fn budget(store: Option<&Store>) -> f64 {
    store
        .and_then(|store| store.setting(SETTING_BUDGET).ok().flatten())
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(0.0)
}

fn spend(store: Option<&Store>, month: &str) -> f64 {
    store
        .and_then(|store| {
            store
                .setting(&format!("cloud_spent:{month}"))
                .ok()
                .flatten()
        })
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(0.0)
}

fn tokens(store: Option<&Store>, month: &str) -> u64 {
    store
        .and_then(|store| {
            store
                .setting(&format!("cloud_tokens:{month}"))
                .ok()
                .flatten()
        })
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
}

/// Checked before the request leaves the machine, so a reached budget costs
/// nothing: the next message is refused rather than sent and billed.
fn over_budget(cap: f64, spent: f64) -> bool {
    cap > 0.0 && spent >= cap
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Ledgers are keyed by UTC month, so a DST change or a trip cannot split or
/// double-count one month's spend.
fn month_key(seconds: u64) -> String {
    let (year, month) = civil_month((seconds / 86_400) as i64);
    format!("{year:04}-{month:02}")
}

/// Days since the epoch to (year, month) by Howard Hinnant's civil algorithm.
fn civil_month(days: i64) -> (i64, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month)
}

fn cost(price: &Price, usage: llm::Usage) -> f64 {
    usage.prompt as f64 * price.prompt + usage.completion as f64 * price.completion
}

/// Set or clear the monthly cap. Zero is the explicit "no cap" value.
pub fn set_budget(store: Option<&Store>, budget_usd: f64) -> Result<Status, String> {
    if !budget_usd.is_finite() || budget_usd < 0.0 {
        return Err("a budget must be zero (no cap) or a positive dollar amount".to_string());
    }
    let store = store.ok_or_else(|| "the settings database is unavailable".to_string())?;
    if budget_usd == 0.0 {
        store.clear_setting(SETTING_BUDGET)?;
    } else {
        store.set_setting(SETTING_BUDGET, &format!("{budget_usd:.2}"))?;
    }
    Ok(status(Some(store)))
}

/// Choose a provider and, for a custom one, its endpoint. A per-provider model
/// is remembered separately, so switching back and forth keeps the id typed.
pub fn set_provider(
    store: Option<&Store>,
    provider_id: &str,
    base_url: Option<&str>,
    model: Option<&str>,
) -> Result<Status, String> {
    let store = store.ok_or_else(|| "the settings database is unavailable".to_string())?;
    let id = provider_id.trim();

    let preset = PRESETS.iter().find(|preset| preset.id == id);
    if preset.is_none() && id != CUSTOM {
        return Err(format!("unknown cloud provider {id}"));
    }

    if id == CUSTOM {
        let url = clean_base_url(base_url.ok_or("a custom provider needs a base URL")?)?;
        store.set_setting(SETTING_BASE_URL, &url)?;
    }

    let suggested = preset.map(|preset| preset.model).unwrap_or_default();
    let chosen = model.map(str::trim).filter(|model| !model.is_empty());

    store.set_setting(SETTING_PROVIDER, id)?;
    match chosen {
        Some(model) => store.set_setting(&format!("cloud_model:{id}"), model)?,
        None if !suggested.is_empty() => {
            store.set_setting(&format!("cloud_model:{id}"), suggested)?;
        }
        // No model yet: leave it empty so the UI can ask for one.
        None => store.clear_setting(&format!("cloud_model:{id}"))?,
    }

    Ok(status(Some(store)))
}

pub fn set_key(store: Option<&Store>, raw: &str) -> Result<Status, String> {
    let config = Config::load(store);
    let key = normalize_key(raw)?;
    entry(&config.id)?
        .set_password(&key)
        .map_err(|error| format!("cannot save the {} key: {error}", config.label))?;

    // Move an OpenRouter key from the old single-provider slot on first save.
    if config.id == "openrouter"
        && let Ok(legacy) = legacy_entry()
    {
        let _ = legacy.delete_credential();
    }

    Ok(status(store))
}

pub fn clear_key(store: Option<&Store>) -> Result<Status, String> {
    let config = Config::load(store);
    match entry(&config.id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => {
            return Err(format!("cannot remove the {} key: {error}", config.label));
        }
    }
    if config.id == "openrouter"
        && let Ok(legacy) = legacy_entry()
    {
        let _ = legacy.delete_credential();
    }
    Ok(status(store))
}

fn entry(provider: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, &format!("{KEY_PREFIX}{provider}"))
        .map_err(|error| format!("cannot reach the Windows credential store: {error}"))
}

fn legacy_entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, LEGACY_ACCOUNT)
        .map_err(|error| format!("cannot reach the Windows credential store: {error}"))
}

fn read_key(provider: &str, label: &str) -> Result<String, String> {
    let stored = match entry(provider)?.get_password() {
        Ok(key) => Some(key),
        Err(keyring::Error::NoEntry) => None,
        Err(error) => return Err(format!("cannot read the {label} key: {error}")),
    };

    // Builds before multi-provider stored the OpenRouter key under its own name.
    let stored = stored.or_else(|| {
        if provider != "openrouter" {
            return None;
        }
        legacy_entry().ok()?.get_password().ok()
    });

    match stored {
        Some(key) if !key.trim().is_empty() => Ok(key),
        _ => Err(format!(
            "no {label} key is saved. Add one in the chat footer."
        )),
    }
}

/// A base URL must be HTTPS, except for a gateway on this machine (LM Studio,
/// Ollama, a local router), where TLS is not part of the picture.
fn clean_base_url(raw: &str) -> Result<String, String> {
    let url = raw.trim().trim_end_matches('/');
    if url.is_empty() {
        return Err("a custom provider needs a base URL, e.g. https://host/v1".to_string());
    }

    let lower = url.to_ascii_lowercase();
    let local = lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://[::1]");

    if !(lower.starts_with("https://") || local) {
        return Err("the base URL must use https (http is allowed only for localhost)".to_string());
    }
    Ok(url.to_string())
}

/// Keys are pasted, so trim the clipboard whitespace; anything with inner
/// whitespace or far too short is a paste mistake, caught before the network.
fn normalize_key(raw: &str) -> Result<String, String> {
    let key = raw.trim();
    if key.len() < 20 || key.chars().any(char::is_whitespace) {
        return Err(
            "that does not look like an API key; paste the whole key from the provider's dashboard"
                .to_string(),
        );
    }
    Ok(key.to_string())
}

/// `Ok(None)` when the provider does not publish a price list this client can
/// read. That is a fact about the provider, not an error.
pub async fn price(store: Option<&Store>) -> Result<Option<Price>, String> {
    let config = Config::load(store);
    if !config.pricing {
        return Ok(None);
    }
    if config.model.trim().is_empty() {
        return Ok(None);
    }

    if let Ok(cache) = PRICE.lock()
        && let Some((model, price)) = cache.as_ref()
        && model == &config.model
    {
        return Ok(Some(price.clone()));
    }

    let url = format!("{}/models", config.base_url.trim_end_matches('/'));
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|error| format!("cannot build the HTTP client: {error}"))?
        .get(&url)
        .send()
        .await
        .map_err(|error| format!("cannot reach {}: {error}", config.label))?;

    if !response.status().is_success() {
        return Err(format!("{} returned {}", config.label, response.status()));
    }

    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|error| format!("cannot read {} pricing: {error}", config.label))?;

    let model = body["data"]
        .as_array()
        .and_then(|models| {
            models
                .iter()
                .find(|model| model["id"].as_str() == Some(config.model.as_str()))
        })
        .ok_or_else(|| format!("{} does not list {}", config.label, config.model))?;

    let price = Price {
        model: config.model.clone(),
        prompt: dollars(model, "prompt", &config.label)?,
        completion: dollars(model, "completion", &config.label)?,
    };

    if let Ok(mut cache) = PRICE.lock() {
        *cache = Some((config.model.clone(), price.clone()));
    }
    Ok(Some(price))
}

fn dollars(model: &serde_json::Value, field: &str, label: &str) -> Result<f64, String> {
    model["pricing"][field]
        .as_str()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| *value > 0.0)
        .ok_or_else(|| format!("{label} sent no usable {field} price for this model"))
}

pub async fn chat(
    store: Option<&Store>,
    request: ChatRequest,
    channel: Channel<ChatEvent>,
) -> Result<f32, String> {
    let config = Config::load(store);
    if config.model.trim().is_empty() {
        return Err(format!(
            "no model is set for {}. Open the cloud settings and enter one.",
            config.label
        ));
    }

    // Refuse before the network call: a reached cap must cost nothing, and the
    // message stays in the composer for the user to send locally.
    let cap = budget(store);
    let spent = spend(store, &month_key(now_seconds()));
    if over_budget(cap, spent) {
        return Err(format!(
            "The monthly cloud budget is reached: ${spent:.2} of ${cap:.2}. Raise it in \
             Settings, or send this message on a local model."
        ));
    }

    let key = read_key(&config.id, &config.label)?;
    let started = Instant::now();

    let mut body = serde_json::json!({
        "model": config.model,
        "messages": request.messages,
        "stream": true,
        "max_tokens": request.max_tokens.unwrap_or(512),
        "temperature": request.temperature.unwrap_or(0.7),
    });
    if config.pricing {
        // Ask for the token counts that make the monthly total real. Providers
        // without a readable price list are not asked: some reject the field.
        body["stream_options"] = serde_json::json!({ "include_usage": true });
    }

    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let mut builder = reqwest::Client::builder()
        .build()
        .map_err(|error| format!("cannot build the HTTP client: {error}"))?
        .post(&url)
        .bearer_auth(key);

    // OpenRouter attributes usage by title; other providers ignore it.
    if config.id == "openrouter" {
        builder = builder.header("X-Title", "NanoMind");
    }

    let response = builder
        .json(&body)
        .send()
        .await
        .map_err(|error| format!("{} request failed: {error}", config.label))?;

    let reply = llm::stream_openai(response, &channel, started, &config.label).await?;
    record(store, &config, reply.usage).await;
    Ok(reply.tps)
}

/// Add this reply to the month's ledger. Cost is recorded only where the
/// provider publishes prices: an invented rate would be worse than a gap, so
/// unpriced providers report tokens and no dollars.
async fn record(store: Option<&Store>, config: &Config, usage: Option<llm::Usage>) {
    let (Some(store), Some(usage)) = (store, usage) else {
        return;
    };
    if usage.prompt == 0 && usage.completion == 0 {
        return;
    }

    let month = month_key(now_seconds());
    let tokens_key = format!("cloud_tokens:{month}");
    let billed = usage.prompt as u64 + usage.completion as u64;
    let total = tokens(Some(store), &month).saturating_add(billed);
    let _ = store.set_setting(&tokens_key, &total.to_string());

    if !config.pricing {
        return;
    }
    let price = match cached_price(&config.model) {
        Some(price) => Some(price),
        None => price(Some(store)).await.ok().flatten(),
    };
    let Some(price) = price else {
        return;
    };

    let spent = spend(Some(store), &month) + cost(&price, usage);
    let _ = store.set_setting(&format!("cloud_spent:{month}"), &format!("{spent:.6}"));
}

fn cached_price(model: &str) -> Option<Price> {
    let cache = PRICE.lock().ok()?;
    match cache.as_ref() {
        Some((cached, price)) if cached == model => Some(price.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_has_an_https_endpoint() {
        for preset in PRESETS {
            assert!(
                preset.base_url.starts_with("https://"),
                "{} is not https",
                preset.id
            );
            assert!(!preset.label.is_empty());
            assert!(!preset.id.is_empty());
        }
    }

    #[test]
    fn custom_urls_must_be_tls_unless_local() {
        assert_eq!(
            clean_base_url("https://example.com/v1/").unwrap(),
            "https://example.com/v1"
        );
        assert!(clean_base_url("http://127.0.0.1:1234/v1").is_ok());
        assert!(clean_base_url("http://localhost:11434/v1").is_ok());
        assert!(clean_base_url("http://example.com/v1").is_err());
        assert!(clean_base_url("").is_err());
        assert!(clean_base_url("example.com/v1").is_err());
    }

    /// The real Credential Manager path the key form uses, not a mock. It is
    /// skipped when a key is already saved so a developer's own key is safe.
    #[test]
    fn a_provider_key_round_trips_through_credential_manager() {
        if read_key("openrouter", "OpenRouter").is_ok() {
            return;
        }

        let key = format!("sk-or-v1-{}", "a".repeat(64));
        let saved = set_key(None, &key).expect("saving a key failed");
        assert!(saved.configured, "status still reports no key after saving");
        assert_eq!(read_key("openrouter", "OpenRouter").unwrap(), key);

        clear_key(None).expect("clearing a key failed");
        assert!(
            !status(None).configured,
            "status still reports a key after clearing"
        );
    }

    #[test]
    fn months_follow_utc_calendar_boundaries() {
        assert_eq!(month_key(0), "1970-01");
        assert_eq!(month_key(1_735_689_599), "2024-12");
        assert_eq!(month_key(1_735_689_600), "2025-01");
        assert_eq!(month_key(1_767_225_600), "2026-01");
    }

    #[test]
    fn a_budget_refuses_at_or_above_the_cap() {
        assert!(!over_budget(0.0, 5.0));
        assert!(!over_budget(10.0, 9.99));
        assert!(over_budget(10.0, 10.0));
        assert!(over_budget(10.0, 12.5));
    }

    #[test]
    fn cost_adds_the_two_priced_sides() {
        let price = Price {
            model: "m".to_string(),
            prompt: 0.000_001,
            completion: 0.000_002,
        };
        let usage = llm::Usage {
            prompt: 1_000,
            completion: 500,
        };
        assert!((cost(&price, usage) - 0.002).abs() < 1e-9);
    }

    #[test]
    fn a_bad_budget_is_rejected_before_it_is_stored() {
        assert!(set_budget(None, -1.0).is_err());
        assert!(set_budget(None, f64::NAN).is_err());
    }

    #[test]
    fn only_openrouter_claims_pricing() {
        let priced: Vec<&str> = PRESETS
            .iter()
            .filter(|preset| preset.pricing)
            .map(|preset| preset.id)
            .collect();
        assert_eq!(priced, vec!["openrouter"]);
    }
}
