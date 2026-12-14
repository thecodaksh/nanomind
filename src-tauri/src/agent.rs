//! The agent loop: the model may ask for file tools, and only inside folders
//! the user added by hand. Reads run at once; every write pauses the loop until
//! the user allows it in the chat. Rounds are bounded, so a model that keeps
//! asking cannot spin forever.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::ipc::Channel;
use tokio::sync::oneshot;

use crate::db::Store;
use crate::engine::Endpoint;
use crate::llm::{self, ChatEvent, ChatMessage};
use crate::tools;

/// Enough for list → read → answer. Past that the model is looping, and the
/// last round answers with what it already has.
const MAX_ROUNDS: usize = 3;

/// A write waits this long for a click. After that it is refused, so a closed
/// window or a walked-away user can never leave the model writing.
const APPROVAL_WAIT: Duration = Duration::from_secs(180);

const SYSTEM: &str = "You can look at files on this machine with list_files, read_file and \
search_files, and change things with write_file and make_folder, but only inside the folders the \
user allowed. Every write_file or make_folder call waits for the user to allow it in the chat, and \
a replaced file's previous contents are copied to NanoMind's trash first, so ask only for a change \
they asked for. Use tools when the question needs a file's contents or a change; otherwise answer \
directly and say nothing about tools. Name the path you used. You cannot delete, rename or run \
anything, so never claim you did.";

#[derive(Default)]
pub struct Approvals {
    pending: Mutex<HashMap<u64, oneshot::Sender<bool>>>,
    next: AtomicU64,
}

impl Approvals {
    /// Register a request and hand back the receiver the loop waits on.
    fn open(&self) -> Option<(u64, oneshot::Receiver<bool>)> {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (sender, receiver) = oneshot::channel();
        let mut pending = self.pending.lock().ok()?;
        pending.insert(id, sender);
        Some((id, receiver))
    }

    /// Called by the `tool_approve` command. An unknown id is a click on a
    /// request that already timed out, which needs no error of its own.
    pub fn answer(&self, id: u64, allow: bool) {
        if let Ok(mut pending) = self.pending.lock()
            && let Some(sender) = pending.remove(&id)
        {
            let _ = sender.send(allow);
        }
    }
}

pub async fn chat(
    endpoint: Endpoint,
    request: llm::ChatRequest,
    store: Option<&Store>,
    approvals: &Approvals,
    channel: Channel<ChatEvent>,
) -> Result<f32, String> {
    chat_with(
        endpoint,
        request,
        store,
        approvals,
        channel,
        APPROVAL_WAIT,
        &tools::trash_dir(),
    )
    .await
}

/// The loop itself, with the click timeout and the trash folder as parameters
/// so a test can run it against a stub engine without touching app data.
async fn chat_with(
    endpoint: Endpoint,
    request: llm::ChatRequest,
    store: Option<&Store>,
    approvals: &Approvals,
    channel: Channel<ChatEvent>,
    wait: Duration,
    trash: &Path,
) -> Result<f32, String> {
    let allowed = tools::roots(store);
    if allowed.is_empty() {
        return llm::stream_chat(endpoint, request, channel).await;
    }

    let max_tokens = request.max_tokens.unwrap_or(1024);
    let temperature = request.temperature.unwrap_or(0.7);

    let mut messages = Vec::with_capacity(request.messages.len() + 1);
    messages.push(ChatMessage {
        role: "system".to_string(),
        content: SYSTEM.to_string(),
        ..Default::default()
    });
    messages.extend(request.messages);
    let (mut messages, _) = llm::fit(messages, endpoint.ctx, max_tokens);

    for round in 0..MAX_ROUNDS {
        let reply = llm::round(
            &endpoint,
            messages.clone(),
            max_tokens,
            temperature,
            Some(tools::schema()),
            &channel,
        )
        .await?;
        // A stopped reply has nothing more to do: no tool round follows it.
        if llm::stop_requested() || reply.tool_calls.is_empty() {
            return Ok(reply.tps);
        }

        messages.push(ChatMessage {
            role: "assistant".to_string(),
            content: String::new(),
            tool_calls: Some(reply.tool_calls.clone()),
            ..Default::default()
        });
        for (index, call) in reply.tool_calls.iter().enumerate() {
            let name = call.function.name.clone();
            let arguments = call.function.arguments.clone();

            // A write is resolved and shown first; it runs only after a click.
            // An unusable request is answered without bothering the user.
            let refusal = if tools::needs_approval(&name) {
                match tools::preview(&allowed, &name, &arguments) {
                    Ok(preview) => {
                        let allowed_now = match approvals.open() {
                            Some((id, receiver)) => {
                                let _ = channel.send(llm::ask("approval", preview.summary(), id));
                                tokio::time::timeout(wait, receiver)
                                    .await
                                    .ok()
                                    .and_then(Result::ok)
                                    .unwrap_or(false)
                            }
                            None => false,
                        };
                        if allowed_now {
                            None
                        } else {
                            Some("the user did not allow this write".to_string())
                        }
                    }
                    Err(error) => Some(error),
                }
            } else {
                None
            };

            let (result, summary, ok) = match refusal {
                Some(error) => (
                    format!("error: {error}"),
                    format!("{name} refused: {error}"),
                    false,
                ),
                None => tools::call_with(&allowed, &name, &arguments, trash),
            };
            let _ = channel.send(llm::event("tool", summary.clone()));
            if let Some(store) = store {
                // Audit the request, not the file's contents.
                let _ = store.audit_tool(&name, &tools::detail(&name, &arguments), ok);
            }
            messages.push(ChatMessage {
                role: "tool".to_string(),
                content: result,
                // Some servers omit the id; the OpenAI shape needs one.
                tool_call_id: Some(if call.id.is_empty() {
                    format!("call_{round}_{index}")
                } else {
                    call.id.clone()
                }),
                ..Default::default()
            });
        }
    }

    let _ = channel.send(llm::event(
        "tool",
        "stopped after three tool rounds; answering with what it has".to_string(),
    ));
    let reply = llm::round(&endpoint, messages, max_tokens, temperature, None, &channel).await?;
    Ok(reply.tps)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use tauri::ipc::InvokeResponseBody;

    use super::*;

    #[test]
    fn an_approval_id_answers_only_its_own_request() {
        let approvals = Approvals::default();
        let (first, mut one) = approvals.open().unwrap();
        let (_second, mut two) = approvals.open().unwrap();

        approvals.answer(first, true);
        assert!(one.try_recv().unwrap());
        // The other request is untouched: one click must not allow both.
        assert!(two.try_recv().is_err());

        // A click on an id that already timed out is ignored, not a panic.
        approvals.answer(first, true);
    }

    fn fixture(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nanomind-agent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A two-reply OpenAI-compatible SSE server: first a `write_file` call, then
    /// a plain answer. Every request body is kept so a test can read what the
    /// loop sent back to the model.
    struct Stub {
        base: String,
        requests: Arc<Mutex<Vec<serde_json::Value>>>,
    }

    fn sse(delta: serde_json::Value) -> String {
        let chunk = serde_json::json!({ "choices": [{ "delta": delta }] });
        format!("data: {chunk}\n\ndata: [DONE]\n\n")
    }

    fn write_call(path: &str, content: &str) -> String {
        let arguments = serde_json::json!({ "path": path, "content": content }).to_string();
        sse(serde_json::json!({
            "tool_calls": [{
                "index": 0,
                "id": "call_1",
                "type": "function",
                "function": { "name": "write_file", "arguments": arguments }
            }]
        }))
    }

    fn answer(text: &str) -> String {
        sse(serde_json::json!({ "content": text }))
    }

    fn stub(replies: Vec<String>) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for reply in replies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap_or(0) == 0 {
                        break;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; length];
                let _ = stream.read_exact(&mut body);
                if let Ok(value) = serde_json::from_slice(&body) {
                    seen.lock().unwrap().push(value);
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                let _ = stream.flush();
            }
        });
        Stub { base, requests }
    }

    fn endpoint(stub: &Stub) -> Endpoint {
        Endpoint {
            base: stub.base.clone(),
            key: String::new(),
            ctx: 8192,
        }
    }

    fn request() -> llm::ChatRequest {
        llm::ChatRequest {
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "change note.txt".to_string(),
                ..Default::default()
            }],
            max_tokens: Some(64),
            temperature: Some(0.0),
        }
    }

    type Events = Arc<Mutex<Vec<serde_json::Value>>>;

    fn collect() -> (Channel<ChatEvent>, Events) {
        let seen: Events = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let channel: Channel<ChatEvent> = Channel::new(move |body: InvokeResponseBody| {
            if let InvokeResponseBody::Json(json) = body
                && let Ok(value) = serde_json::from_str(&json)
            {
                sink.lock().unwrap().push(value);
            }
            Ok(())
        });
        (channel, seen)
    }

    fn approval_id(events: &Events) -> Option<u64> {
        events.lock().unwrap().iter().find_map(|event| {
            if event["kind"] == "approval" {
                event["id"].as_u64()
            } else {
                None
            }
        })
    }

    /// Answer the card as soon as the loop asks, the way the chat does.
    fn click(approvals: &Arc<Approvals>, events: &Events, allow: bool) {
        let approvals = approvals.clone();
        let events = events.clone();
        tokio::spawn(async move {
            for _ in 0..1000 {
                if let Some(id) = approval_id(&events) {
                    approvals.answer(id, allow);
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
    }

    struct Case {
        dir: PathBuf,
        trash: PathBuf,
        store: Store,
        approvals: Arc<Approvals>,
        channel: Channel<ChatEvent>,
        events: Events,
        stub: Stub,
    }

    fn folder_call(path: &str) -> String {
        let arguments = serde_json::json!({ "path": path }).to_string();
        sse(serde_json::json!({
            "tool_calls": [{
                "index": 0,
                "id": "call_2",
                "type": "function",
                "function": { "name": "make_folder", "arguments": arguments }
            }]
        }))
    }

    fn case(name: &str) -> Case {
        case_with(
            name,
            vec![write_call("note.txt", "new text"), answer("done")],
        )
    }

    fn case_with(name: &str, replies: Vec<String>) -> Case {
        let dir = fixture(name);
        std::fs::write(dir.join("note.txt"), "old text").unwrap();
        let store = Store::in_memory();
        tools::add_root(Some(&store), &dir.display().to_string()).unwrap();
        let stub = stub(replies);
        let (channel, events) = collect();
        Case {
            trash: dir.join("trash"),
            dir,
            store,
            approvals: Arc::new(Approvals::default()),
            channel,
            events,
            stub,
        }
    }

    impl Case {
        async fn run(self, allow: Option<bool>, wait: Duration) -> Self {
            if let Some(allow) = allow {
                click(&self.approvals, &self.events, allow);
            }
            chat_with(
                endpoint(&self.stub),
                request(),
                Some(&self.store),
                &self.approvals,
                self.channel.clone(),
                wait,
                &self.trash,
            )
            .await
            .unwrap();
            self
        }
    }

    #[tokio::test]
    async fn a_write_lands_only_after_an_allow_and_keeps_the_previous_text() {
        let case = case("allow").run(Some(true), Duration::from_secs(5)).await;

        assert_eq!(
            std::fs::read_to_string(case.dir.join("note.txt")).unwrap(),
            "new text"
        );

        let backups: Vec<PathBuf> = std::fs::read_dir(&case.trash)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read_to_string(&backups[0]).unwrap(), "old text");

        let rows = case.store.tool_audit(10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].tool, "write_file");
        assert!(rows[0].ok);
        // The row names the request, not the text that was written.
        assert_eq!(rows[0].detail, "write note.txt");
        assert!(!rows[0].detail.contains("new text"));

        let _ = std::fs::remove_dir_all(&case.dir);
    }

    #[tokio::test]
    async fn a_denied_write_leaves_the_file_and_tells_the_model() {
        let case = case("deny").run(Some(false), Duration::from_secs(5)).await;

        assert_eq!(
            std::fs::read_to_string(case.dir.join("note.txt")).unwrap(),
            "old text"
        );
        assert!(!case.trash.exists());

        let rows = case.store.tool_audit(10).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].ok);
        assert_eq!(rows[0].detail, "write note.txt");

        // The refusal is sent back as the tool result, not silently dropped.
        let requests = case.stub.requests.lock().unwrap();
        assert_eq!(requests.len(), 2, "one round for the call, one to answer");
        let messages = requests[1]["messages"].as_array().unwrap();
        let tool = messages
            .iter()
            .find(|message| message["role"] == "tool")
            .expect("the tool result must be sent back");
        assert!(tool["content"].as_str().unwrap().contains("did not allow"));

        let _ = std::fs::remove_dir_all(&case.dir);
    }

    #[tokio::test]
    async fn a_folder_is_created_only_after_an_allow() {
        let case = case_with("mkdir", vec![folder_call("notes"), answer("done")])
            .run(Some(true), Duration::from_secs(5))
            .await;

        assert!(case.dir.join("notes").is_dir());
        assert!(!case.trash.exists(), "no file was replaced, so no backup");

        let rows = case.store.tool_audit(10).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].ok);
        assert_eq!(rows[0].detail, "mkdir notes");

        let _ = std::fs::remove_dir_all(&case.dir);
    }

    #[tokio::test]
    async fn an_unanswered_write_is_denied_when_the_wait_expires() {
        let case = case("timeout").run(None, Duration::from_millis(80)).await;

        assert_eq!(
            std::fs::read_to_string(case.dir.join("note.txt")).unwrap(),
            "old text"
        );
        assert!(!case.trash.exists());
        assert!(!case.store.tool_audit(10).unwrap()[0].ok);

        let _ = std::fs::remove_dir_all(&case.dir);
    }
}
