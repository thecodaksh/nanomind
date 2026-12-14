// nanomind-mcp - stdio MCP server for the NanoMind Local API.
//
// The MCP client (Claude Desktop, Cursor, ...) launches this binary. It speaks
// JSON-RPC on stdin/stdout and forwards questions to the Local API that the
// running NanoMind app exposes on 127.0.0.1:11435 (Settings > Local API).
//
// It exposes two tools and nothing else: `chat` and `list_models`. File tools
// are deliberately absent - the folder allowlist and the approval prompt live
// inside the app, where an MCP client cannot reach them.
//
// stdout carries the protocol; every human-readable line goes to stderr.

use std::time::Duration;

use anyhow::Context;
use reqwest::Client;
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock},
    schemars, tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::Deserialize;
use serde_json::{Value, json};

const DEFAULT_PORT: u16 = 11435;
const DEFAULT_MAX_TOKENS: u32 = 256;
const MAX_TOKENS_LIMIT: u32 = 2048;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(600);

/// The key is optional: with no key in Settings > Local API, the endpoint is
/// open and this stays `None`.
fn api_key() -> Option<String> {
    std::env::var("NANOMIND_API_KEY")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn base_url() -> String {
    let port = std::env::var("NANOMIND_PORT")
        .ok()
        .and_then(|value| value.trim().parse::<u16>().ok())
        .unwrap_or(DEFAULT_PORT);
    format!("http://127.0.0.1:{port}/v1")
}

fn success(text: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(text.into())])
}

fn failure(text: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(text.into())])
}

fn unreachable(base: &str, error: &reqwest::Error) -> String {
    format!(
        "No NanoMind Local API at {base}: {error}\n\
         Open NanoMind, go to Settings > Local API, switch it on, then start the \
         engine. The port is read when the engine starts."
    )
}

/// Pull the answer text out of an OpenAI-compatible chat completion.
fn answer_text(raw: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(raw)
        .map_err(|error| format!("Local API sent invalid JSON: {error}\n{raw}"))?;
    if let Some(message) = value.get("error") {
        return Err(format!("Local API returned an error: {message}"));
    }
    let choice = value
        .get("choices")
        .and_then(|choices| choices.get(0))
        .ok_or_else(|| format!("Local API returned no choices:\n{raw}"))?;
    let content = choice
        .pointer("/message/content")
        .or_else(|| choice.pointer("/delta/content"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if !content.is_empty() {
        return Ok(content.to_string());
    }
    let reasoning = choice
        .pointer("/message/reasoning_content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if reasoning.is_empty() {
        Err(format!("The model returned no text:\n{raw}"))
    } else {
        Ok(format!(
            "(the model wrote this as reasoning, not as an answer)\n{reasoning}"
        ))
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ChatParams {
    #[schemars(description = "The question or instruction for the local model.")]
    prompt: String,
    #[schemars(description = "Tokens to generate, 1 to 2048. Default 256.")]
    max_tokens: Option<u32>,
    #[schemars(description = "Optional system instruction for this one request.")]
    system: Option<String>,
}

#[derive(Clone)]
struct NanoMind {
    http: Client,
    base: String,
    key: Option<String>,
}

#[tool_router]
impl NanoMind {
    fn new() -> Self {
        let http = Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .expect("build HTTP client");
        Self {
            http,
            base: base_url(),
            key: api_key(),
        }
    }

    #[tool(
        description = "Ask the model loaded in NanoMind one question and return its answer. \
                       Uses the local model only; no cloud, no history, no tools."
    )]
    async fn chat(&self, Parameters(params): Parameters<ChatParams>) -> CallToolResult {
        let prompt = params.prompt.trim();
        if prompt.is_empty() {
            return failure("prompt is empty");
        }
        let max_tokens = params
            .max_tokens
            .unwrap_or(DEFAULT_MAX_TOKENS)
            .clamp(1, MAX_TOKENS_LIMIT);

        let mut messages = Vec::with_capacity(2);
        if let Some(system) = params.system.as_deref().map(str::trim)
            && !system.is_empty()
        {
            messages.push(json!({ "role": "system", "content": system }));
        }
        messages.push(json!({ "role": "user", "content": prompt }));

        let body = json!({
            "model": "nanomind-local",
            "messages": messages,
            "max_tokens": max_tokens,
            "temperature": 0,
            "stream": false,
            "chat_template_kwargs": { "enable_thinking": false }
        });

        let url = format!("{}/chat/completions", self.base);
        let mut request = self.http.post(&url).json(&body);
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => return failure(unreachable(&self.base, &error)),
        };

        let status = response.status();
        let raw = match response.text().await {
            Ok(raw) => raw,
            Err(error) => return failure(format!("Could not read the reply: {error}")),
        };
        if !status.is_success() {
            return failure(format!("Local API answered {status}:\n{raw}"));
        }

        match answer_text(&raw) {
            Ok(answer) => success(answer),
            Err(message) => failure(message),
        }
    }

    #[tool(
        description = "Show the Local API address and the model id it reports. Use this to check \
                       that NanoMind is running with Settings > Local API on."
    )]
    async fn list_models(&self) -> CallToolResult {
        let url = format!("{}/models", self.base);
        let mut request = self.http.get(&url).timeout(Duration::from_secs(10));
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => return failure(unreachable(&self.base, &error)),
        };

        let status = response.status();
        let raw = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return failure(format!("Local API answered {status}:\n{raw}"));
        }

        let ids: Vec<String> = serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|value| value.get("data").and_then(Value::as_array).cloned())
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry.get("id").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        let models = if ids.is_empty() {
            "(the server named no model)".to_string()
        } else {
            ids.join(", ")
        };
        success(format!(
            "Local API: {}\nStatus: answering\nModel id: {models}\n\
             The id is the server alias. The model file loaded in NanoMind is the one \
             that answers, and it cannot be changed from here.",
            self.base
        ))
    }
}

#[tool_handler(
    name = "nanomind",
    version = "0.1.0",
    instructions = "Local model access for NanoMind. Call chat with a prompt to get an answer \
                    from the model the NanoMind app already loaded. Nothing leaves this machine."
)]
impl ServerHandler for NanoMind {}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    eprintln!(
        "nanomind-mcp {}: Local API at {}",
        env!("CARGO_PKG_VERSION"),
        base_url()
    );
    let service = NanoMind::new()
        .serve(stdio())
        .await
        .context("start the MCP stdio server")?;
    service.waiting().await.context("MCP server loop")?;
    Ok(())
}
