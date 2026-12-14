#!/usr/bin/env bun
/**
 * Compare llama-server launch flags on this machine, one server at a time.
 *
 *   bun scripts/bench-flags.ts flags     # prompt processing + decode, 0.8B
 *   bun scripts/bench-flags.ts spec      # 2B target, 0.8B draft
 *   bun scripts/bench-flags.ts ollama    # the same GGUF through Ollama
 *
 * Every configuration gets the same prompt, temperature 0 and a 64-token
 * reply, and the numbers come from llama-server's own `timings` block, so a
 * run is comparable with the app's readout in Settings.
 */
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const MODELS = join(process.env.APPDATA ?? "", "NanoMind", "models");
const SERVER =
  process.env.NM_SERVER ??
  join(process.env.LOCALAPPDATA ?? "", "NanoMind", "llama-server.exe");
const SMALL = join(MODELS, "Qwen3.5-0.8B-Q4_K_M.gguf");
const MEDIUM = join(MODELS, "Qwen3.5-2B-Q4_K_M.gguf");

/** ~1,000 tokens of context: enough for prefill to matter, quick to run. */
const PARAGRAPH =
  "A local assistant keeps the model on the machine, so the first question of a session is paid for in prompt processing rather than network time. " +
  "Prompt processing reads the whole window at once, while generation reads one token at a time, which is why the two rates differ by an order of magnitude. " +
  "Memory bandwidth, not arithmetic, sets the ceiling on a CPU: every generated token streams the active weights again. " +
  "Batch size changes how many tokens prefill can handle per pass, and quantising the key and value caches trades a little quality for a smaller working set. ";

const PROMPT = `${PARAGRAPH.repeat(6)}\n\nReply with one short sentence: what limits generation speed on a CPU?`;

type Row = {
  config: string;
  prefill_tps: number;
  decode_tps: number;
  prefill_s: number;
  first_ms: number;
};

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function waitForHealth(
  port: number,
  proc: { exitCode: number | null },
): Promise<void> {
  const deadline = Date.now() + 90_000;
  while (Date.now() < deadline) {
    if (proc.exitCode !== null) throw new Error(`server exited with ${proc.exitCode}`);
    try {
      const res = await fetch(`http://127.0.0.1:${port}/health`);
      if (res.ok) return;
    } catch {
      /* not up yet */
    }
    await sleep(300);
  }
  throw new Error("server did not become healthy");
}

async function runLlama(
  label: string,
  model: string,
  extra: string[],
  port: number,
): Promise<Row> {
  const proc = Bun.spawn(
    [
      SERVER,
      "-m",
      model,
      "--host",
      "127.0.0.1",
      "--port",
      String(port),
      "-c",
      "8192",
      "-np",
      "1",
      "--jinja",
      "--no-webui",
      ...extra,
    ],
    { stdout: "ignore", stderr: "ignore" },
  );
  try {
    await waitForHealth(port, proc);
    // One warm-up call so the server's own allocation is not in the numbers.
    const body = {
      messages: [{ role: "user", content: PROMPT }],
      max_tokens: 64,
      temperature: 0,
      stream: false,
      chat_template_kwargs: { enable_thinking: false },
    };
    const started = Date.now();
    const res = await fetch(`http://127.0.0.1:${port}/v1/chat/completions`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!res.ok) throw new Error(`${label}: HTTP ${res.status} ${await res.text()}`);
    const json = (await res.json()) as {
      timings?: {
        prompt_n: number;
        prompt_ms: number;
        predicted_n: number;
        predicted_ms: number;
      };
    };
    const t = json.timings;
    if (!t) throw new Error(`${label}: no timings in the reply`);
    return {
      config: label,
      prefill_tps: (t.prompt_n / t.prompt_ms) * 1000,
      decode_tps: (t.predicted_n / t.predicted_ms) * 1000,
      prefill_s: t.prompt_ms / 1000,
      first_ms: started ? Date.now() - started : 0,
    };
  } finally {
    proc.kill();
    await proc.exited;
  }
}

function table(rows: Row[]): string {
  const head =
    "config".padEnd(26) +
    "prefill tok/s".padStart(15) +
    "decode tok/s".padStart(15) +
    "prefill s".padStart(11);
  const body = rows
    .map(
      (r) =>
        r.config.padEnd(26) +
        r.prefill_tps.toFixed(0).padStart(15) +
        r.decode_tps.toFixed(1).padStart(15) +
        r.prefill_s.toFixed(2).padStart(11),
    )
    .join("\n");
  return `${head}\n${body}`;
}

async function flags() {
  const runs: { label: string; extra: string[] }[] = [
    { label: "baseline (t16)", extra: ["-t", "16"] },
    { label: "t22 (all threads)", extra: ["-t", "22"] },
    { label: "t8 (P-cores only)", extra: ["-t", "8"] },
    { label: "fa on", extra: ["-t", "16", "-fa", "on"] },
    {
      label: "fa on + q8_0 KV",
      extra: ["-t", "16", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0"],
    },
    { label: "ub 1024", extra: ["-t", "16", "-ub", "1024"] },
    { label: "ub 256", extra: ["-t", "16", "-ub", "256"] },
    { label: "ub 1024 + fa on", extra: ["-t", "16", "-ub", "1024", "-fa", "on"] },
  ];
  const rows: Row[] = [];
  let port = 18100;
  for (const run of runs) {
    process.stdout.write(`${run.label} ... `);
    try {
      const row = await runLlama(run.label, SMALL, run.extra, port++);
      rows.push(row);
      console.log(
        `${row.prefill_tps.toFixed(0)} tok/s prefill, ${row.decode_tps.toFixed(1)} tok/s decode`,
      );
    } catch (error) {
      console.log(`failed: ${(error as Error).message}`);
    }
  }
  console.log(`\n${table(rows)}`);
  return rows;
}

/** Prefill and decode want different thread counts; try them apart. */
async function threads() {
  const runs: { label: string; extra: string[] }[] = [
    { label: "t16 / tb16", extra: ["-t", "16", "-tb", "16"] },
    { label: "t16 / tb22", extra: ["-t", "16", "-tb", "22"] },
    { label: "t8 / tb22", extra: ["-t", "8", "-tb", "22"] },
    { label: "t22 / tb22", extra: ["-t", "22", "-tb", "22"] },
  ];
  const rows: Row[] = [];
  let port = 18130;
  for (const run of runs) {
    process.stdout.write(`${run.label} ... `);
    try {
      const row = await runLlama(run.label, SMALL, run.extra, port++);
      rows.push(row);
      console.log(
        `${row.prefill_tps.toFixed(0)} tok/s prefill, ${row.decode_tps.toFixed(1)} tok/s decode`,
      );
    } catch (error) {
      console.log(`failed: ${(error as Error).message}`);
    }
  }
  console.log(`\n${table(rows)}`);
  return rows;
}

/**
 * What the second message of a chat costs: if the prefix is still in the slot's
 * cache, only the new turn is processed. This is the difference between a
 * snappy follow-up and re-reading the whole conversation.
 */
async function cache() {
  const port = 18140;
  const proc = Bun.spawn(
    [
      SERVER,
      "-m",
      SMALL,
      "--host",
      "127.0.0.1",
      "--port",
      String(port),
      "-c",
      "8192",
      "-t",
      "16",
      "-np",
      "1",
      "--jinja",
      "--no-webui",
    ],
    { stdout: "ignore", stderr: "ignore" },
  );
  const ask = async (messages: { role: string; content: string }[]) => {
    const res = await fetch(`http://127.0.0.1:${port}/v1/chat/completions`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        messages,
        max_tokens: 64,
        temperature: 0,
        stream: false,
        chat_template_kwargs: { enable_thinking: false },
      }),
    });
    const json = (await res.json()) as {
      timings?: {
        prompt_n: number;
        prompt_ms: number;
        predicted_n: number;
        predicted_ms: number;
      };
      choices?: { message?: { content?: string } }[];
    };
    return { timings: json.timings, text: json.choices?.[0]?.message?.content ?? "" };
  };
  try {
    await waitForHealth(port, proc);
    const first = await ask([{ role: "user", content: PROMPT }]);
    const history = [
      { role: "user", content: PROMPT },
      { role: "assistant", content: first.text },
      { role: "user", content: "Say the same thing in five words." },
    ];
    const second = await ask(history);
    for (const [label, turn] of [
      ["turn 1", first],
      ["turn 2", second],
    ] as const) {
      const t = turn.timings;
      if (!t) continue;
      console.log(
        `${label}: ${t.prompt_n} prompt tokens in ${(t.prompt_ms / 1000).toFixed(2)} s (${((t.prompt_n / t.prompt_ms) * 1000).toFixed(0)} tok/s), ${t.predicted_n} generated at ${((t.predicted_n / t.predicted_ms) * 1000).toFixed(1)} tok/s`,
      );
    }
  } finally {
    proc.kill();
    await proc.exited;
  }
}

/** Prose with no repeated phrases, and a request for a long answer. */
const VARIED_PROMPT = `${[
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

/** Ollama and this engine, same weights, same prompt, same answer length. */
async function versusOllama() {
  const rows: Row[] = [];
  rows.push(
    await runLlamaLong("nanomind flags", SMALL, ["-t", "16"], 18170, VARIED_PROMPT, 160),
  );
  const res = await fetch("http://127.0.0.1:11434/api/chat", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      model: "nm-qwen08",
      messages: [{ role: "user", content: VARIED_PROMPT }],
      stream: false,
      think: false,
      options: { num_ctx: 8192, num_predict: 160, temperature: 0 },
    }),
  });
  const json = (await res.json()) as {
    prompt_eval_count?: number;
    prompt_eval_duration?: number;
    eval_count?: number;
    eval_duration?: number;
  };
  const pn = json.prompt_eval_count ?? 0;
  const pd = (json.prompt_eval_duration ?? 0) / 1e9;
  const en = json.eval_count ?? 0;
  const ed = (json.eval_duration ?? 0) / 1e9;
  rows.push({
    config: "ollama same GGUF",
    prefill_tps: pd > 0 ? pn / pd : 0,
    decode_tps: ed > 0 ? en / ed : 0,
    prefill_s: pd,
    first_ms: 0,
  });
  console.log(`\n${table(rows)}`);
  console.log(`generated: ${en} tokens via ollama`);
  return rows;
}

/**
 * The honest check for ngram self-speculation: prose with no repeated phrases,
 * and a reply long enough for the draft to matter either way.
 */
async function ngramFair() {
  const prompt = VARIED_PROMPT;
  const runs: { label: string; extra: string[] }[] = [
    { label: "baseline (varied)", extra: ["-t", "16"] },
    { label: "ngram-cache (varied)", extra: ["-t", "16", "--spec-type", "ngram-cache"] },
    {
      label: "ngram-simple (varied)",
      extra: ["-t", "16", "--spec-type", "ngram-simple"],
    },
  ];
  const rows: Row[] = [];
  let port = 18160;
  for (const run of runs) {
    process.stdout.write(`${run.label} ... `);
    try {
      const row = await runLlamaLong(run.label, SMALL, run.extra, port++, prompt, 160);
      rows.push(row);
      console.log(
        `${row.prefill_tps.toFixed(0)} tok/s prefill, ${row.decode_tps.toFixed(1)} tok/s decode`,
      );
    } catch (error) {
      console.log(`failed: ${(error as Error).message}`);
    }
  }
  console.log(`\n${table(rows)}`);
  return rows;
}

async function runLlamaLong(
  label: string,
  model: string,
  extra: string[],
  port: number,
  prompt: string,
  maxTokens: number,
): Promise<Row> {
  const proc = Bun.spawn(
    [
      SERVER,
      "-m",
      model,
      "--host",
      "127.0.0.1",
      "--port",
      String(port),
      "-c",
      "8192",
      "-np",
      "1",
      "--jinja",
      "--no-webui",
      ...extra,
    ],
    { stdout: "ignore", stderr: "ignore" },
  );
  try {
    await waitForHealth(port, proc);
    const res = await fetch(`http://127.0.0.1:${port}/v1/chat/completions`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        messages: [{ role: "user", content: prompt }],
        max_tokens: maxTokens,
        temperature: 0,
        stream: false,
        chat_template_kwargs: { enable_thinking: false },
      }),
    });
    if (!res.ok) throw new Error(`${label}: HTTP ${res.status} ${await res.text()}`);
    const json = (await res.json()) as {
      timings?: {
        prompt_n: number;
        prompt_ms: number;
        predicted_n: number;
        predicted_ms: number;
      };
    };
    const t = json.timings;
    if (!t) throw new Error(`${label}: no timings`);
    return {
      config: label,
      prefill_tps: (t.prompt_n / t.prompt_ms) * 1000,
      decode_tps: (t.predicted_n / t.predicted_ms) * 1000,
      prefill_s: t.prompt_ms / 1000,
      first_ms: 0,
    };
  } finally {
    proc.kill();
    await proc.exited;
  }
}

/** Self-speculation: no draft model, repeats of the prompt's own text are guessed. */
async function ngram() {
  const runs = [
    { label: "ngram-simple", extra: ["-t", "16", "--spec-type", "ngram-simple"] },
    { label: "ngram-cache", extra: ["-t", "16", "--spec-type", "ngram-cache"] },
  ];
  const rows: Row[] = [];
  let port = 18150;
  for (const run of runs) {
    process.stdout.write(`${run.label} ... `);
    try {
      const row = await runLlama(run.label, SMALL, run.extra, port++);
      rows.push(row);
      console.log(
        `${row.prefill_tps.toFixed(0)} tok/s prefill, ${row.decode_tps.toFixed(1)} tok/s decode`,
      );
    } catch (error) {
      console.log(`failed: ${(error as Error).message}`);
    }
  }
  console.log(`\n${table(rows)}`);
  return rows;
}

async function spec() {
  const rows: Row[] = [];
  const first = await runLlama("2B, no draft", MEDIUM, ["-t", "16"], 18110).catch((e) => {
    console.log(`2B baseline failed: ${e.message}`);
    return null;
  });
  if (first) rows.push(first);
  const specRuns = [
    {
      label: "2B + 0.8B draft (n4)",
      extra: [
        "-t",
        "16",
        "-md",
        SMALL,
        "--spec-type",
        "draft-simple",
        "--spec-draft-n-max",
        "4",
        "--spec-draft-n-min",
        "0",
      ],
    },
    {
      label: "2B + 0.8B draft (n8)",
      extra: [
        "-t",
        "16",
        "-md",
        SMALL,
        "--spec-type",
        "draft-simple",
        "--spec-draft-n-max",
        "8",
        "--spec-draft-n-min",
        "2",
      ],
    },
    {
      label: "2B + 0.8B draft (n16)",
      extra: [
        "-t",
        "16",
        "-md",
        SMALL,
        "--spec-type",
        "draft-simple",
        "--spec-draft-n-max",
        "16",
        "--spec-draft-n-min",
        "4",
      ],
    },
  ];
  let port = 18111;
  for (const run of specRuns) {
    process.stdout.write(`${run.label} ... `);
    try {
      const row = await runLlama(run.label, MEDIUM, run.extra, port++);
      rows.push(row);
      console.log(
        `${row.prefill_tps.toFixed(0)} tok/s prefill, ${row.decode_tps.toFixed(1)} tok/s decode`,
      );
    } catch (error) {
      console.log(`failed: ${(error as Error).message}`);
    }
  }
  console.log(`\n${table(rows)}`);
  return rows;
}

async function ollama() {
  const dir = join(tmpdir(), "nm-ollama");
  mkdirSync(dir, { recursive: true });
  const modelfile = join(dir, "Modelfile");
  writeFileSync(
    modelfile,
    `FROM ${SMALL.replaceAll("\\", "/")}\nPARAMETER num_ctx 8192\n`,
  );

  const create = Bun.spawnSync(["ollama", "create", "nm-qwen08", "-f", modelfile]);
  if (create.exitCode !== 0) {
    console.log(`ollama create failed: ${create.stderr.toString()}`);
    rmSync(dir, { recursive: true, force: true });
    return [] as Row[];
  }

  const models = ["nm-qwen08", "qwen2.5:0.5b"];
  const rows: Row[] = [];
  for (const model of models) {
    const res = await fetch("http://127.0.0.1:11434/api/chat", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        model,
        messages: [{ role: "user", content: PROMPT }],
        stream: false,
        think: false,
        options: { num_ctx: 8192, num_predict: 64, temperature: 0 },
      }),
    });
    if (!res.ok) {
      console.log(`${model}: HTTP ${res.status} ${await res.text()}`);
      continue;
    }
    const json = (await res.json()) as {
      prompt_eval_count?: number;
      prompt_eval_duration?: number;
      eval_count?: number;
      eval_duration?: number;
      response?: string;
    };
    const pn = json.prompt_eval_count ?? 0;
    const pd = (json.prompt_eval_duration ?? 0) / 1e9;
    const en = json.eval_count ?? 0;
    const ed = (json.eval_duration ?? 0) / 1e9;
    rows.push({
      config: `ollama ${model}`,
      prefill_tps: pd > 0 ? pn / pd : 0,
      decode_tps: ed > 0 ? en / ed : 0,
      prefill_s: pd,
      first_ms: 0,
    });
    console.log(
      `ollama ${model}: ${(pd > 0 ? pn / pd : 0).toFixed(0)} tok/s prefill, ${(ed > 0 ? en / ed : 0).toFixed(1)} tok/s decode (${pn} prompt tokens, ${en} generated)`,
    );
  }
  console.log(`\n${table(rows)}`);
  rmSync(dir, { recursive: true, force: true });
  return rows;
}

/**
 * Load time: spawn llama-server and time until /health answers. This is the
 * wait a user sees after pressing Start, before the first token is possible.
 * NM_THREADS sets the thread count; it defaults to 8 physical cores.
 */
async function load() {
  const models = [
    { label: "0.8B", path: SMALL, ctx: 2048 },
    { label: "2B", path: MEDIUM, ctx: 4096 },
    { label: "4B", path: join(MODELS, "Qwen3.5-4B-Q4_K_M.gguf"), ctx: 4096 },
  ];
  const threads = process.env.NM_THREADS ?? "8";
  let port = 18190;
  for (const model of models) {
    process.stdout.write(`${model.label} loading ... `);
    const started = Date.now();
    const proc = Bun.spawn(
      [
        SERVER,
        "-m",
        model.path,
        "--host",
        "127.0.0.1",
        "--port",
        String(port),
        "-c",
        String(model.ctx),
        "-t",
        threads,
        "-np",
        "1",
        "--jinja",
        "--no-webui",
      ],
      { stdout: "ignore", stderr: "ignore" },
    );
    try {
      await waitForHealth(port, proc);
      console.log(`${((Date.now() - started) / 1000).toFixed(2)} s to healthy`);
    } catch (error) {
      console.log(`failed: ${(error as Error).message}`);
    } finally {
      proc.kill();
      await proc.exited;
    }
    port++;
  }
}

const mode = process.argv[2] ?? "flags";
if (mode === "flags") await flags();
else if (mode === "load") await load();
else if (mode === "spec") await spec();
else if (mode === "threads") await threads();
else if (mode === "ngram") await ngram();
else if (mode === "ngram-fair") await ngramFair();
else if (mode === "vs-ollama") await versusOllama();
else if (mode === "gpu") {
  // Same checks, but every layer offered to the GPU. NM_EXTRA adds flags.
  const extra = [
    "-t",
    "16",
    "-ngl",
    "99",
    ...(process.env.NM_EXTRA ?? "").split(" ").filter(Boolean),
  ];
  const row = await runLlamaLong(
    `gpu ${extra.join(" ")}`,
    SMALL,
    extra,
    18180,
    VARIED_PROMPT,
    160,
  );
  console.log(`\n${table([row])}`);
} else if (mode === "cache") await cache();
else if (mode === "ollama") await ollama();
else
  console.log(
    "usage: bun scripts/bench-flags.ts flags|threads|cache|load|spec|ngram|ngram-fair|vs-ollama|gpu|ollama",
  );
