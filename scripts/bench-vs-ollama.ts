/**
 * One-to-one: NanoMind's CPU sidecar against Ollama, same GGUF, same prompt,
 * same context, same thread count (this machine's physical cores).
 *
 *   bun scripts/bench-vs-ollama.ts
 *   bun scripts/bench-vs-ollama.ts cold
 *
 * Five scenarios: warm short chat, long prefill, a follow-up, the 4B file,
 * and a cold start to the first token. One engine at a time.
 *
 * The shipped exe is llama-server-x86_64-pc-windows-msvc.exe, so its process
 * name is not `llama-server`. Memory for that side is the spawned pid.
 * Ollama's runner is a separate llama-server.exe; the `ollama` process is
 * only the daemon.
 */
import { mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const MODELS = join(process.env.APPDATA ?? "", "NanoMind", "models");
const SERVER = "src-tauri/binaries/llama-server-x86_64-pc-windows-msvc.exe";
const SMALL = join(MODELS, "Qwen3.5-0.8B-Q4_K_M.gguf");
const FOUR = join(MODELS, "Qwen3.5-4B-Q4_K_M.gguf");
const PORT = 18440;
const CTX = 8192;
let llamaPid = 0;

const SHORT = `${[
  "The window opens on a conversation list, sorted by the time each was last used.",
  "A model card names the file, its quantisation and the memory it needs.",
  "Folders are allowed one at a time, and every write asks first.",
  "Keys live in the Windows credential store, never in a settings file.",
  "The engine is a child process; closing the window closes it too.",
  "Cloud replies are opt-in per message and priced before sending.",
  "A dropped file is read as text and refused if it is binary.",
  "Stopping a reply keeps the tokens that already arrived.",
  "The audit log records which folders were read and when.",
  "Tier two machines get a wider window than tier one.",
  "Crash reports stay off unless the user turns them on.",
  "Updates are signed, and a failed check leaves the old version running.",
].join(
  " ",
)}\n\nWrite a two-paragraph explanation, in plain English, of why a local model answers follow-up questions faster than the first one. Avoid repeating any sentence from the notes above.`;

const LONG = `${"A local assistant keeps the model on the machine, so the first question of a session is paid for in prompt processing rather than network time. Prompt processing reads the whole window at once, while generation reads one token at a time, which is why the two rates differ by an order of magnitude. Memory bandwidth, not arithmetic, sets the ceiling on a CPU: every generated token streams the active weights again. Batch size changes how many tokens prefill can handle per pass, and quantising the key and value caches trades a little quality for a smaller working set. ".repeat(6)}\n\nReply with one short sentence: what limits generation speed on a CPU?`;

const FOLLOW = "In one sentence, what should the user do when the laptop gets hot?";
const COLD = "Reply with exactly: hello";

type Timings = {
  promptN: number;
  promptS: number;
  outN: number;
  outS: number;
  wallS: number;
  rssGb: number;
  content: string;
};

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function cores(): number {
  const out = Bun.spawnSync(
    [
      "powershell.exe",
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      "(Get-CimInstance Win32_Processor | Select-Object -First 1).NumberOfCores",
    ],
    { stdout: "pipe", stderr: "ignore" },
  );
  const n = Number(new TextDecoder().decode(out.stdout).trim());
  return Number.isFinite(n) && n > 0 ? n : 16;
}

function rssPid(pid: number): number {
  const out = Bun.spawnSync(
    [
      "powershell.exe",
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      `(Get-Process -Id ${pid} -ErrorAction SilentlyContinue).WorkingSet64`,
    ],
    { stdout: "pipe", stderr: "ignore" },
  );
  const n = Number(new TextDecoder().decode(out.stdout).trim());
  return Number.isFinite(n) && n > 0 ? n / 1024 ** 3 : 0;
}

function rssGb(image: string): number {
  const out = Bun.spawnSync(
    [
      "powershell.exe",
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      `(Get-Process -Name '${image}' -ErrorAction SilentlyContinue | Measure-Object WorkingSet64 -Maximum).Maximum`,
    ],
    { stdout: "pipe", stderr: "ignore" },
  );
  const n = Number(new TextDecoder().decode(out.stdout).trim());
  return Number.isFinite(n) && n > 0 ? n / 1024 ** 3 : 0;
}

async function waitHealthy(proc: { exitCode: number | null }): Promise<void> {
  const deadline = Date.now() + 120_000;
  while (Date.now() < deadline) {
    if (proc.exitCode !== null) throw new Error(`server exited ${proc.exitCode}`);
    try {
      if ((await fetch(`http://127.0.0.1:${PORT}/health`)).ok) return;
    } catch {
      /* starting */
    }
    await sleep(300);
  }
  throw new Error("llama-server did not become healthy");
}

function spawnLlama(model: string, threads: number) {
  return Bun.spawn(
    [
      SERVER,
      "-m",
      model,
      "--host",
      "127.0.0.1",
      "--port",
      String(PORT),
      "-c",
      String(CTX),
      "-t",
      String(threads),
      "-np",
      "1",
      "--jinja",
      "--no-webui",
    ],
    { stdout: "ignore", stderr: "ignore" },
  );
}

async function askLlama(
  messages: { role: string; content: string }[],
  maxTokens: number,
): Promise<Timings> {
  const started = Date.now();
  const res = await fetch(`http://127.0.0.1:${PORT}/v1/chat/completions`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      messages,
      max_tokens: maxTokens,
      temperature: 0,
      stream: false,
      chat_template_kwargs: { enable_thinking: false },
    }),
  });
  const wallS = (Date.now() - started) / 1000;
  if (!res.ok)
    throw new Error(`llama HTTP ${res.status} ${(await res.text()).slice(0, 240)}`);
  const json = (await res.json()) as {
    choices?: { message?: { content?: string } }[];
    timings?: {
      prompt_n: number;
      prompt_ms: number;
      predicted_n: number;
      predicted_ms: number;
    };
  };
  const t = json.timings;
  if (!t) throw new Error("llama reply had no timings");
  return {
    promptN: t.prompt_n,
    promptS: t.prompt_ms / 1000,
    outN: t.predicted_n,
    outS: t.predicted_ms / 1000,
    wallS,
    rssGb: llamaPid === 0 ? 0 : rssPid(llamaPid),
    content: json.choices?.[0]?.message?.content ?? "",
  };
}

async function askOllama(
  model: string,
  messages: { role: string; content: string }[],
  maxTokens: number,
  threads: number,
): Promise<Timings> {
  const started = Date.now();
  const res = await fetch("http://127.0.0.1:11434/api/chat", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      model,
      messages,
      stream: false,
      think: false,
      options: {
        num_ctx: CTX,
        num_predict: maxTokens,
        temperature: 0,
        num_thread: threads,
      },
    }),
  });
  const wallS = (Date.now() - started) / 1000;
  if (!res.ok)
    throw new Error(`ollama HTTP ${res.status} ${(await res.text()).slice(0, 240)}`);
  const json = (await res.json()) as {
    message?: { content?: string };
    prompt_eval_count?: number;
    prompt_eval_duration?: number;
    eval_count?: number;
    eval_duration?: number;
  };
  return {
    promptN: json.prompt_eval_count ?? 0,
    promptS: (json.prompt_eval_duration ?? 0) / 1e9,
    outN: json.eval_count ?? 0,
    outS: (json.eval_duration ?? 0) / 1e9,
    wallS,
    rssGb: rssGb("llama-server"),
    content: json.message?.content ?? "",
  };
}

function line(scenario: string, side: string, t: Timings) {
  const prefill = t.promptS > 0 ? t.promptN / t.promptS : 0;
  const decode = t.outS > 0 ? t.outN / t.outS : 0;
  const text = `${scenario} | ${side} | prefill ${prefill.toFixed(1)} tok/s (${t.promptS.toFixed(2)} s, ${t.promptN} tok) | decode ${decode.toFixed(2)} tok/s (${t.outN} tok) | wall ${t.wallS.toFixed(2)} s | rss ${t.rssGb.toFixed(2)} GB`;
  console.log(text);
  return text;
}

async function withLlama<T>(
  model: string,
  threads: number,
  body: () => Promise<T>,
): Promise<T> {
  const proc = spawnLlama(model, threads);
  llamaPid = proc.pid;
  try {
    await waitHealthy(proc);
    return await body();
  } finally {
    proc.kill();
    await proc.exited;
    llamaPid = 0;
  }
}

function ensureModel(name: string, file: string) {
  const dir = join(tmpdir(), "nm-ollama-bench");
  mkdirSync(dir, { recursive: true });
  const modelfile = join(dir, `${name}.Modelfile`);
  writeFileSync(
    modelfile,
    `FROM ${file.replaceAll("\\", "/")}\nPARAMETER num_ctx ${CTX}\n`,
  );
  const created = Bun.spawnSync(["ollama", "create", name, "-f", modelfile], {
    stdout: "pipe",
    stderr: "pipe",
  });
  if (created.exitCode !== 0) {
    throw new Error(
      `ollama create ${name} failed: ${new TextDecoder().decode(created.stderr).slice(0, 400)}`,
    );
  }
}

async function firstTokenLlama(threads: number): Promise<string> {
  const proc = spawnLlama(SMALL, threads);
  const spawned = Date.now();
  try {
    await waitHealthy(proc);
    const healthyS = (Date.now() - spawned) / 1000;
    const res = await fetch(`http://127.0.0.1:${PORT}/v1/chat/completions`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        messages: [{ role: "user", content: COLD }],
        max_tokens: 16,
        temperature: 0,
        stream: true,
        chat_template_kwargs: { enable_thinking: false },
      }),
    });
    if (!res.ok || !res.body) throw new Error(`llama stream HTTP ${res.status}`);
    const reader = res.body.getReader();
    const dec = new TextDecoder();
    let buf = "";
    let firstS = 0;
    while (true) {
      const chunk = await reader.read();
      if (chunk.done) break;
      buf += dec.decode(chunk.value);
      if (firstS === 0 && /"content":"[^"\\]/.test(buf)) {
        firstS = (Date.now() - spawned) / 1000;
        await reader.cancel();
        break;
      }
    }
    const text = `5 cold start | nanomind | healthy ${healthyS.toFixed(2)} s | first token ${firstS.toFixed(2)} s from spawn | rss ${rssPid(proc.pid).toFixed(2)} GB`;
    console.log(text);
    return text;
  } finally {
    proc.kill();
    await proc.exited;
  }
}

async function firstTokenOllama(threads: number): Promise<string> {
  Bun.spawnSync(["ollama", "stop", "nm-qwen08"]);
  const started = Date.now();
  const res = await fetch("http://127.0.0.1:11434/api/chat", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      model: "nm-qwen08",
      messages: [{ role: "user", content: COLD }],
      stream: true,
      think: false,
      options: { num_ctx: CTX, num_predict: 16, temperature: 0, num_thread: threads },
    }),
  });
  if (!res.ok || !res.body) throw new Error(`ollama stream HTTP ${res.status}`);
  const reader = res.body.getReader();
  const dec = new TextDecoder();
  let buf = "";
  let firstS = 0;
  while (true) {
    const chunk = await reader.read();
    if (chunk.done) break;
    buf += dec.decode(chunk.value);
    const hit = buf.match(/"content":"([^"\\])/);
    if (firstS === 0 && hit) {
      firstS = (Date.now() - started) / 1000;
      await reader.cancel();
      break;
    }
  }
  const text = `5 cold start | ollama | first token ${firstS.toFixed(2)} s after the model was stopped (daemon already up) | rss ${rssGb("llama-server").toFixed(2)} GB`;
  console.log(text);
  return text;
}

const threads = cores();
console.log(`threads ${threads} (physical cores) ctx ${CTX} temp 0`);
if (process.argv[2] === "cold") {
  await firstTokenLlama(threads);
  await firstTokenOllama(threads);
  process.exit(0);
}
console.log("registering the same GGUF files with Ollama");
ensureModel("nm-qwen08", SMALL);
ensureModel("nm-qwen4b", FOUR);

const lines: string[] = [];

console.log("\n-- nanomind 0.8B --");
await withLlama(SMALL, threads, async () => {
  await askLlama([{ role: "user", content: "Say hi." }], 8);
  lines.push(
    line(
      "1 warm short chat 0.8B",
      "nanomind",
      await askLlama([{ role: "user", content: SHORT }], 160),
    ),
  );
  lines.push(
    line(
      "2 long prefill 0.8B",
      "nanomind",
      await askLlama([{ role: "user", content: LONG }], 32),
    ),
  );
  const first = [{ role: "user", content: SHORT }];
  const opened = await askLlama(first, 64);
  lines.push(
    line(
      "3 follow-up 0.8B",
      "nanomind",
      await askLlama(
        [
          ...first,
          { role: "assistant", content: opened.content },
          { role: "user", content: FOLLOW },
        ],
        32,
      ),
    ),
  );
});

console.log("\n-- ollama 0.8B --");
await askOllama("nm-qwen08", [{ role: "user", content: "Say hi." }], 8, threads);
lines.push(
  line(
    "1 warm short chat 0.8B",
    "ollama",
    await askOllama("nm-qwen08", [{ role: "user", content: SHORT }], 160, threads),
  ),
);
lines.push(
  line(
    "2 long prefill 0.8B",
    "ollama",
    await askOllama("nm-qwen08", [{ role: "user", content: LONG }], 32, threads),
  ),
);
{
  const first = [{ role: "user", content: SHORT }];
  const opened = await askOllama("nm-qwen08", first, 64, threads);
  lines.push(
    line(
      "3 follow-up 0.8B",
      "ollama",
      await askOllama(
        "nm-qwen08",
        [
          ...first,
          { role: "assistant", content: opened.content },
          { role: "user", content: FOLLOW },
        ],
        32,
        threads,
      ),
    ),
  );
}

console.log("\n-- 4B --");
await withLlama(FOUR, threads, async () => {
  await askLlama([{ role: "user", content: "Say hi." }], 8);
  lines.push(
    line(
      "4 warm chat 4B",
      "nanomind",
      await askLlama([{ role: "user", content: SHORT }], 64),
    ),
  );
});
await askOllama("nm-qwen4b", [{ role: "user", content: "Say hi." }], 8, threads);
lines.push(
  line(
    "4 warm chat 4B",
    "ollama",
    await askOllama("nm-qwen4b", [{ role: "user", content: SHORT }], 64, threads),
  ),
);

console.log("\n-- cold --");
lines.push(await firstTokenLlama(threads));
lines.push(await firstTokenOllama(threads));

mkdirSync(".cache", { recursive: true });
writeFileSync(".cache/bench-vs-ollama.txt", `${lines.join("\n")}\n`);
console.log("\nwrote .cache/bench-vs-ollama.txt");
