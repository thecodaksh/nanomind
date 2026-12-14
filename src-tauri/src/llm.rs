//! OpenAI-compatible streaming client for the local engine.

use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use crate::engine::Endpoint;

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    /// Present on an assistant turn that asked for tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// Present on the `tool` turn that answers one call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default = "function_kind")]
    pub kind: String,
    pub function: FunctionCall,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String,
}

fn function_kind() -> String {
    "function".to_string()
}

impl ToolCall {
    fn empty() -> Self {
        Self {
            id: String::new(),
            kind: function_kind(),
            function: FunctionCall {
                name: String::new(),
                arguments: String::new(),
            },
        }
    }
}

#[derive(Deserialize)]
pub struct ChatRequest {
    pub messages: Vec<ChatMessage>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
}

#[derive(Serialize, Clone)]
pub struct ChatEvent {
    pub kind: String,
    pub text: String,
    /// Set only on an `approval` event: the id the UI answers with `tool_approve`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
}

/// Token counts as the provider reports them. `None` when a server streams text
/// but no `usage` object, which is most non-OpenRouter endpoints.
#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    pub prompt: u32,
    pub completion: u32,
}

pub struct Reply {
    /// Decode speed measured over the stream, the number the UI shows.
    pub tps: f32,
    pub usage: Option<Usage>,
    /// Tools the model asked for instead of answering; empty for a normal reply.
    pub tool_calls: Vec<ToolCall>,
}

pub fn event(kind: &str, text: impl Into<String>) -> ChatEvent {
    ChatEvent {
        kind: kind.to_string(),
        text: text.into(),
        id: None,
    }
}

/// An approval request carries the id the UI must answer, so the agent loop can
/// wait for the user instead of writing on its own.
pub fn ask(kind: &str, text: impl Into<String>, id: u64) -> ChatEvent {
    ChatEvent {
        kind: kind.to_string(),
        text: text.into(),
        id: Some(id),
    }
}

/// Tokens kept free for the chat template (BOS, role markers, generation
/// prompt). Small, but a full window fails before the first token without it.
const TEMPLATE_HEADROOM: u32 = 64;

/// Rough token count for one message, deliberately generous: overshooting the
/// context window is a hard server error, undershooting only drops a turn.
/// ASCII averages ~3.5 characters per token; Devanagari and CJK can be one
/// token per character or worse, so they are counted at 1.2.
fn estimate(text: &str) -> u32 {
    let mut ascii = 0u32;
    let mut wide = 0u32;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            wide += 1;
        }
    }
    (ascii as f32 / 3.5).ceil() as u32 + (wide as f32 / 1.2).ceil() as u32 + 4
}

/// A message that fills the window on its own cannot be trimmed away: `fit`
/// keeps the newest turn, so the engine would answer with its own 400. Say it
/// in the user's terms instead — an attached file is the usual cause.
fn window_overflow(messages: &[ChatMessage], ctx: u32, max_tokens: u32) -> Option<String> {
    if ctx == 0 {
        return None;
    }
    let available = ctx
        .saturating_sub(max_tokens)
        .saturating_sub(TEMPLATE_HEADROOM);
    let systems: u32 = messages
        .iter()
        .take_while(|m| m.role == "system")
        .map(|m| estimate(&m.content))
        .sum();
    let needed = systems + estimate(&messages.last()?.content);
    if needed <= available {
        return None;
    }
    Some(format!(
        "This message is about {needed} tokens; the {ctx}-token window leaves {available} for the prompt after {max_tokens} for the reply. Shorten it, or attach a smaller file."
    ))
}

/// Trim the oldest turns until the prompt fits `ctx` alongside the reply.
/// Leading system messages stay. Returns the kept messages and how many were
/// left out, so the UI can say what happened instead of overflowing silently.
pub fn fit(messages: Vec<ChatMessage>, ctx: u32, max_tokens: u32) -> (Vec<ChatMessage>, usize) {
    if ctx == 0 {
        return (messages, 0);
    }

    let available = ctx
        .saturating_sub(max_tokens)
        .saturating_sub(TEMPLATE_HEADROOM) as usize;

    let systems = messages.iter().take_while(|m| m.role == "system").count();
    let system_cost: usize = messages[..systems]
        .iter()
        .map(|m| estimate(&m.content) as usize)
        .sum();
    let budget = available.saturating_sub(system_cost);
    let rest = &messages[systems..];

    let mut used = 0;
    let mut keep = 0;
    for message in rest.iter().rev() {
        let cost = estimate(&message.content) as usize;
        // Always keep the newest turn, even when it alone is over budget: the
        // server's own error is clearer than sending nothing.
        if keep > 0 && used + cost > budget {
            break;
        }
        used += cost;
        keep += 1;
    }

    // When a chat first overflows, take the oldest turns out in one step rather
    // than one per message. A full window drops a turn on every new message,
    // which moves the start of the prompt and makes the engine re-read all the
    // kept history (measured at ~17 s for 6,000 tokens on this CPU). Leaving a
    // margin keeps the prefix unchanged for the next several messages, so they
    // only prefill their own tokens.
    if keep < rest.len() {
        let spare = (budget / 4).min(1_200);
        let target = budget.saturating_sub(spare);
        while keep > 1 && used > target {
            used -= estimate(&rest[rest.len() - keep].content) as usize;
            keep -= 1;
        }
    }

    let dropped = rest.len() - keep;
    let mut kept: Vec<ChatMessage> = messages[..systems].to_vec();
    kept.extend_from_slice(&rest[rest.len() - keep..]);
    (kept, dropped)
}

/// Streams the reply and returns the measured decode rate (tokens per second of
/// answer text, reasoning excluded) so the governor has a real number to judge.
pub async fn stream_chat(
    endpoint: Endpoint,
    request: ChatRequest,
    channel: Channel<ChatEvent>,
) -> Result<f32, String> {
    let max_tokens = request.max_tokens.unwrap_or(1024);
    if let Some(problem) = window_overflow(&request.messages, endpoint.ctx, max_tokens) {
        return Err(problem);
    }
    let (messages, dropped) = fit(request.messages, endpoint.ctx, max_tokens);
    if dropped > 0 {
        let _ = channel.send(event(
            "trimmed",
            format!(
                "{dropped} earlier message{} left out to fit the {}-token context",
                if dropped == 1 { "" } else { "s" },
                endpoint.ctx
            ),
        ));
    }

    let reply = round(
        &endpoint,
        messages,
        max_tokens,
        request.temperature.unwrap_or(0.7),
        None,
        &channel,
    )
    .await?;
    Ok(reply.tps)
}

/// One streaming round against the engine. `tools` is the OpenAI tool list, or
/// `None` for a plain answer; the agent loop calls this once per round.
pub async fn round(
    endpoint: &Endpoint,
    messages: Vec<ChatMessage>,
    max_tokens: u32,
    temperature: f32,
    tools: Option<serde_json::Value>,
    channel: &Channel<ChatEvent>,
) -> Result<Reply, String> {
    let started = std::time::Instant::now();
    let client = reqwest::Client::builder()
        .build()
        .map_err(|e| e.to_string())?;

    let mut body = serde_json::json!({
        "model": "nanomind-local",
        "messages": messages,
        "stream": true,
        "max_tokens": max_tokens,
        "temperature": temperature,
        // Thinking models spend the token budget on `reasoning_content` and can
        // finish with `content: ""`. Verified on Qwen3.5-0.8B: 1024 tokens of
        // reasoning, `finish_reason: length`, no answer at all. Templates that
        // have no thinking switch simply ignore this kwarg.
        "chat_template_kwargs": { "enable_thinking": false },
    });
    if let Some(tools) = tools {
        body["tools"] = tools;
        body["tool_choice"] = serde_json::json!("auto");
    }

    let mut request = client
        .post(format!("{}/v1/chat/completions", endpoint.base))
        .json(&body);
    // The local API mode starts the engine without a key; the private mode
    // always has one. Never send an empty bearer token.
    if !endpoint.key.is_empty() {
        request = request.bearer_auth(&endpoint.key);
    }
    let response = request
        .send()
        .await
        .map_err(|e| format!("engine request failed: {e}"))?;

    stream_openai(response, channel, started, "engine").await
}

/// Set by `stop_chat` and read by the SSE loop. One reply runs at a time — the
/// window disables the composer while streaming — so a process-wide flag is
/// enough, and it keeps the streaming signatures unchanged.
static STOP: AtomicBool = AtomicBool::new(false);

/// Reset before every request, so a stop applies only to the reply in flight.
pub fn begin_reply() {
    STOP.store(false, Ordering::SeqCst);
}

/// Set around one local reply. Idle unload will not kill the process while
/// this is alive, and it clears the one-reply stop flag.
pub struct ReplyWatch;

impl Drop for ReplyWatch {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

static BUSY: AtomicBool = AtomicBool::new(false);

pub fn watch_reply() -> ReplyWatch {
    begin_reply();
    BUSY.store(true, Ordering::SeqCst);
    ReplyWatch
}

pub fn reply_busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

/// Ask the streaming loop to end the current reply. The engine keeps running.
pub fn stop_reply() {
    STOP.store(true, Ordering::SeqCst);
}

pub fn stop_requested() -> bool {
    STOP.load(Ordering::SeqCst)
}

/// Read an OpenAI-compatible SSE stream and forward content and reasoning
/// deltas. Shared by the local engine and OpenRouter so both use the same
/// byte-safe parser: a chunk boundary can split a multi-byte character
/// (Devanagari, emoji), and newlines cannot appear inside a UTF-8 sequence, so
/// splitting on `b'\n'` is always valid.
pub async fn stream_openai(
    response: reqwest::Response,
    channel: &Channel<ChatEvent>,
    started: std::time::Instant,
    source: &str,
) -> Result<Reply, String> {
    if !response.status().is_success() {
        let status = response.status();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let detail = response.text().await.unwrap_or_default();
        let _ = channel.send(event(
            "error",
            explain(status, retry_after.as_deref(), &detail, source),
        ));
        return Ok(Reply {
            tps: 0.0,
            usage: None,
            tool_calls: Vec::new(),
        });
    }

    let mut tokens: u32 = 0;
    let mut usage: Option<Usage> = None;
    // Tool calls arrive as fragments across deltas: the index says which call,
    // and the name and arguments are appended in order.
    let mut tool_calls: Vec<ToolCall> = Vec::new();
    let mut stream = response.bytes_stream();
    let mut buffer: Vec<u8> = Vec::new();

    while let Some(chunk) = stream.next().await {
        // A stopped reply ends at the next chunk boundary: what arrived is kept
        // as the answer, and the caller resolves as if the stream finished.
        if stop_requested() {
            break;
        }
        let bytes = chunk.map_err(|e| format!("stream interrupted: {e}"))?;
        buffer.extend_from_slice(&bytes);

        while let Some(index) = buffer.iter().position(|b| *b == b'\n') {
            let line = String::from_utf8_lossy(&buffer[..index]).trim().to_string();
            buffer.drain(..=index);

            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();

            if data == "[DONE]" {
                let _ = channel.send(event("done", ""));
                return Ok(Reply {
                    tps: rate(tokens, started),
                    usage,
                    tool_calls,
                });
            }

            if let Ok(value) = serde_json::from_str::<serde_json::Value>(data) {
                if let Some(reported) = read_usage(&value) {
                    usage = Some(reported);
                }
                apply_tool_delta(&mut tool_calls, &value["choices"][0]["delta"]);
                let delta = &value["choices"][0]["delta"];
                if let Some(text) = delta["content"].as_str()
                    && !text.is_empty()
                {
                    tokens += 1;
                    let _ = channel.send(event("token", text));
                } else if let Some(text) = delta["reasoning_content"].as_str()
                    && !text.is_empty()
                {
                    // Thinking models (Qwen3.5, gpt-oss, cloud reasoning models)
                    // stream their reasoning here and send `content` only after
                    // it finishes. Without this the UI looks frozen.
                    let _ = channel.send(event("reasoning", text));
                }
            }
        }
    }

    let _ = channel.send(event("done", ""));
    Ok(Reply {
        tps: rate(tokens, started),
        usage,
        tool_calls,
    })
}

/// Tool calls arrive as fragments across deltas. `index` says which call, `id`
/// and `name` come once, and `arguments` is appended piece by piece — verified
/// against the shipped sidecar, which splits `{"path":"."}` over three chunks.
fn apply_tool_delta(calls: &mut Vec<ToolCall>, delta: &serde_json::Value) {
    let Some(list) = delta["tool_calls"].as_array() else {
        return;
    };
    for call in list {
        let index = call["index"].as_u64().unwrap_or(0) as usize;
        while calls.len() <= index {
            calls.push(ToolCall::empty());
        }
        let slot = &mut calls[index];
        if let Some(id) = call["id"].as_str()
            && !id.is_empty()
        {
            slot.id = id.to_string();
        }
        if let Some(name) = call["function"]["name"].as_str() {
            slot.function.name.push_str(name);
        }
        if let Some(arguments) = call["function"]["arguments"].as_str() {
            slot.function.arguments.push_str(arguments);
        }
    }
}

/// Providers that answer `stream_options: {include_usage: true}` send a final
/// chunk whose `choices` is empty and whose `usage` holds the real counts.
fn read_usage(value: &serde_json::Value) -> Option<Usage> {
    let reported = value.get("usage")?.as_object()?;
    let prompt = reported.get("prompt_tokens")?.as_u64()? as u32;
    let completion = reported.get("completion_tokens")?.as_u64()? as u32;
    if prompt == 0 && completion == 0 {
        return None;
    }
    Some(Usage { prompt, completion })
}

/// Turn a provider failure into one readable line. The useful part is
/// `error.message` and sometimes `error.metadata.raw`; ids, routing hints and
/// stack traces are noise in a chat bubble, so they never reach the UI.
fn explain(
    status: reqwest::StatusCode,
    retry_after: Option<&str>,
    detail: &str,
    source: &str,
) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_str(detail).ok();
    let error = parsed.as_ref().map(|value| &value["error"]);
    let text = |path: &[&str]| -> &str {
        let mut node = error;
        for key in path {
            node = node.and_then(|value| value.get(key));
        }
        node.and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
    };

    let message = text(&["message"]);
    let raw = text(&["metadata", "raw"]);
    let provider = text(&["metadata", "provider_name"]);
    let detail_text = detail.trim();
    let reason = if !raw.is_empty() {
        raw
    } else if !message.is_empty() {
        message
    } else {
        detail_text
    };

    let wait = retry_after.and_then(|value| value.trim().parse::<u64>().ok());

    let mut line = match status.as_u16() {
        429 => {
            let mut line = format!("{source} is rate-limiting this request (429)");
            if !provider.is_empty() {
                line.push_str(&format!("; {provider} answered: \"{}\"", clip(reason, 160)));
            } else if !reason.is_empty() {
                line.push_str(&format!(": \"{}\"", clip(reason, 160)));
            }
            line.push_str(
                ". That is the provider's shared pool, not this machine. Wait a moment and send \
                 again, pick a less busy model in Settings, or add your own key with the provider \
                 so the limits are yours.",
            );
            line
        }
        401 | 403 => {
            format!("{source} rejected the API key ({status}). Check the key in Settings.")
        }
        402 => format!(
            "{source} says the account has no credit left (402). Add credit with the provider."
        ),
        404 => format!(
            "{source} has no endpoint for that model (404). Check the model id in Settings."
        ),
        code if code >= 500 => {
            format!("{source} failed on its side ({status}). Try again in a moment.")
        }
        _ if reason.is_empty() => format!("{source} returned {status}."),
        _ => format!("{source} returned {status}: {}", clip(reason, 200)),
    };

    if status.as_u16() == 429
        && let Some(seconds) = wait
    {
        line.push_str(&format!(" The provider asks for a {seconds} s wait first."));
    }

    line
}

/// Keep a provider message inside one or two lines of a chat banner.
fn clip(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_string();
    }
    let cut: String = trimmed.chars().take(limit).collect();
    format!("{}…", cut.trim_end())
}

fn rate(tokens: u32, started: std::time::Instant) -> f32 {
    let seconds = started.elapsed().as_secs_f32();
    if tokens == 0 || seconds <= 0.0 {
        return 0.0;
    }
    tokens as f32 / seconds
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stop is a one-reply flag: set while reading, cleared by the next request,
    /// so a Stop cannot silently end a later answer.
    #[test]
    fn stop_applies_to_one_reply_only() {
        begin_reply();
        assert!(!stop_requested());
        stop_reply();
        assert!(stop_requested());
        begin_reply();
        assert!(!stop_requested());
    }

    #[test]
    fn a_reply_in_flight_blocks_idle_unload_until_it_ends() {
        let watch = watch_reply();
        assert!(reply_busy());
        drop(watch);
        assert!(!reply_busy());
    }

    fn msg(role: &str, text: &str) -> ChatMessage {
        ChatMessage {
            role: role.to_string(),
            content: text.to_string(),
            ..Default::default()
        }
    }

    /// A single oversized turn cannot be trimmed away, so it is refused before
    /// the request with the arithmetic, instead of the engine's own 400. A
    /// 32 KiB attachment is about 9,000 tokens: fine on 32k, too much on 8k.
    #[test]
    fn a_message_that_fills_the_window_is_refused_before_it_is_sent() {
        let messages = vec![
            msg("system", "be brief"),
            msg("user", &"a".repeat(32 * 1024)),
        ];
        let problem = window_overflow(&messages, 8192, 1024).expect("should be refused");
        assert!(problem.contains("8192"), "{problem}");
        assert!(problem.contains("smaller file"), "{problem}");
        assert!(window_overflow(&messages, 32768, 1024).is_none());
        // A normal message is untouched, and an unknown window is not guessed.
        assert!(window_overflow(&[msg("user", "hello")], 8192, 1024).is_none());
        assert!(window_overflow(&messages, 0, 1024).is_none());
    }

    #[test]
    fn a_short_conversation_is_untouched() {
        let messages = vec![msg("system", "be brief"), msg("user", "hello")];
        let (kept, dropped) = fit(messages.clone(), 8192, 1024);
        assert_eq!(dropped, 0);
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn the_oldest_turns_go_first_and_the_system_prompt_stays() {
        let messages = vec![
            msg("system", "be brief"),
            msg("user", &"a".repeat(4000)),
            msg("assistant", &"b".repeat(4000)),
            msg("user", "hi"),
        ];
        let (kept, dropped) = fit(messages, 2048, 512);
        // Only the newest turn fits beside the system prompt: the trim leaves
        // room for the next messages instead of filling the window again.
        assert_eq!(dropped, 2);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].role, "system");
        assert_eq!(kept[1].content, "hi");
    }

    #[test]
    fn trimming_leaves_room_for_the_next_few_turns() {
        // Each message costs ~347 tokens and the window holds four of them, but
        // once trimming starts the oldest goes too, so the next messages only
        // append to an unchanged prefix.
        let messages: Vec<ChatMessage> = std::iter::once(msg("system", "be brief"))
            .chain((0..5).map(|_| msg("user", &"a".repeat(1200))))
            .collect();
        let (kept, dropped) = fit(messages, 2048, 512);
        assert_eq!(kept.len(), 4);
        assert_eq!(dropped, 2);
        assert_eq!(kept[0].role, "system");
    }

    #[test]
    fn the_newest_turn_is_kept_even_when_it_is_over_budget() {
        let (kept, dropped) = fit(vec![msg("user", &"a".repeat(40_000))], 2048, 512);
        assert_eq!(dropped, 0);
        assert_eq!(kept.len(), 1);
    }

    #[test]
    fn non_ascii_text_costs_more_than_its_byte_length_suggests() {
        assert!(estimate("हिन्दी पाठ") > estimate("hindi text"));
    }

    #[test]
    fn a_streamed_tool_call_is_reassembled_from_its_fragments() {
        // The three deltas below are copied from the shipped sidecar's stream.
        let mut calls: Vec<ToolCall> = Vec::new();
        for chunk in [
            r#"{"tool_calls":[{"index":0,"id":"abc","type":"function","function":{"name":"list_files","arguments":"{"}}]}"#,
            r#"{"tool_calls":[{"index":0,"function":{"arguments":"\"path\":\""}}]}"#,
            r#"{"tool_calls":[{"index":0,"function":{"arguments":".\""}}]}"#,
            r#"{"tool_calls":[{"index":0,"function":{"arguments":"}"}}]}"#,
        ] {
            let delta: serde_json::Value = serde_json::from_str(chunk).unwrap();
            apply_tool_delta(&mut calls, &delta);
        }
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "abc");
        assert_eq!(calls[0].function.name, "list_files");
        assert_eq!(calls[0].function.arguments, r#"{"path":"."}"#);
    }

    #[test]
    fn a_plain_delta_adds_no_tool_calls() {
        let mut calls: Vec<ToolCall> = Vec::new();
        let delta: serde_json::Value = serde_json::from_str(r#"{"content":"hello"}"#).unwrap();
        apply_tool_delta(&mut calls, &delta);
        assert!(calls.is_empty());
    }

    #[test]
    fn a_rate_limited_free_model_is_explained_without_the_json_blob() {
        let detail = r#"{"error":{"message":"Provider returned error","code":429,"metadata":{"raw":"google/gemma-4-26b-a4b-it:free is temporarily rate-limited upstream. Please retry shortly","provider_name":"Google AI Studio","user_id":"user_2xMJn1eEwkjK1OY89fhp3l9pQT6"}}}"#;
        let text = explain(
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            Some("20"),
            detail,
            "OpenRouter",
        );
        assert!(text.contains("rate-limiting"), "{text}");
        assert!(text.contains("Google AI Studio"), "{text}");
        assert!(text.contains("temporarily rate-limited upstream"), "{text}");
        assert!(text.contains("20 s"), "{text}");
        assert!(!text.contains("user_2xMJn1eEwkjK1OY89fhp3l9pQT6"), "{text}");
    }

    #[test]
    fn a_rejected_key_says_where_to_fix_it() {
        let text = explain(reqwest::StatusCode::UNAUTHORIZED, None, "", "OpenRouter");
        assert!(text.contains("rejected the API key"), "{text}");
        assert!(text.contains("Settings"), "{text}");
    }

    #[test]
    fn a_long_plain_body_is_clipped() {
        let body = "x".repeat(5000);
        let text = explain(reqwest::StatusCode::BAD_REQUEST, None, &body, "OpenRouter");
        assert!(text.chars().count() < 400, "{} chars", text.chars().count());
    }
}
