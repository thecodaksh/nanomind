import type { ReactNode } from "react";
import BuiltBy from "../components/BuiltBy";

/**
 * Help: the answers a first-run user needs without leaving the window. It is
 * deliberately static — the full guide in `docs/USER-GUIDE.md` stays the place
 * for detail — and uses the same card language as Settings.
 */
function Section({
  title,
  intro,
  children,
}: {
  title: string;
  intro?: string;
  children: ReactNode;
}) {
  return (
    <section>
      <h2 className="text-body font-medium">{title}</h2>
      <div className="mt-3 rounded-panel border border-line bg-surface">
        {intro && (
          <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">{intro}</p>
        )}
        {children}
      </div>
    </section>
  );
}

/** A label and a value on one line; used for paths and facts. */
function Fact({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex flex-wrap items-baseline justify-between gap-x-6 gap-y-1 px-4 py-2.5">
      <dt className="text-note text-ink-muted">{label}</dt>
      <dd className="font-mono text-meta break-all text-ink-soft">{value}</dd>
    </div>
  );
}

function Key({ children }: { children: ReactNode }) {
  return (
    <kbd className="rounded-key border border-line bg-paper px-1.5 py-0.5 font-mono text-meta leading-none text-ink-soft">
      {children}
    </kbd>
  );
}

/** A fixed-width block: a command to run, or a config file to paste. */
function Code({ children }: { children: string }) {
  return (
    <pre className="overflow-x-auto px-4 py-3 font-mono text-meta leading-relaxed text-ink-soft">
      {children}
    </pre>
  );
}

/** One term and its explanation, on a row of its own. */
function Line({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1 px-4 py-2.5 sm:flex-row sm:items-baseline sm:justify-between sm:gap-6">
      <dt className="shrink-0 font-mono text-meta text-ink">{label}</dt>
      <dd className="text-note text-ink-soft sm:text-right">{children}</dd>
    </div>
  );
}

const CURL_EXAMPLE = String.raw`curl -s http://127.0.0.1:11435/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{"messages":[{"role":"user","content":"What is a token?"}],"max_tokens":64,"chat_template_kwargs":{"enable_thinking":false}}'`;

const CLI_EXAMPLE = `scripts/nanomind.sh "Explain CRDTs in two sentences"
echo "summarise this" | scripts/nanomind.sh
scripts/nanomind.sh -n 512 "..."`;

const MCP_CLAUDE_CONFIG = String.raw`{
  "mcpServers": {
    "nanomind": {
      "command": "C:\\Users\\<you>\\AppData\\Local\\NanoMind\\nanomind-mcp.exe",
      "args": [],
      "env": { "NANOMIND_PORT": "11435" }
    }
  }
}`;

const MCP_VSCODE_CONFIG = String.raw`{
  "mcpServers": {
    "nanomind": {
      "type": "stdio",
      "command": "C:\\Users\\<you>\\AppData\\Local\\NanoMind\\nanomind-mcp.exe",
      "args": [],
      "env": { "NANOMIND_PORT": "11435" }
    }
  }
}`;

export default function Help() {
  return (
    <div className="mx-auto w-full max-w-3xl px-8 py-10">
      <h1 className="text-title font-medium tracking-[-0.01em]">Help</h1>
      <p className="mt-1 text-note text-ink-soft">
        The parts people ask about first. The full guide ships with the source in{" "}
        <span className="font-mono text-meta">docs/USER-GUIDE.md</span>.
      </p>

      <div className="mt-8 flex flex-col gap-8">
        <Section
          title="Getting a model"
          intro="NanoMind does not download anything until you ask. A model lives in one folder and is read in place, never copied."
        >
          <div className="divide-y divide-line border-t border-line">
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              Open <span className="text-ink">Models</span>. Installed shows what is
              already here. Add models holds the pinned catalog for your tier and the
              Hugging Face browser. A catalog download only takes its final name after the
              SHA-256 matches; a mismatch deletes the partial file.
            </p>
            <dl className="divide-y divide-line">
              <Fact label="Models folder" value="%APPDATA%\NanoMind\models" />
              <Fact
                label="Ollama"
                value="found in .ollama\models, loaded from its store"
              />
            </dl>
          </div>
        </Section>

        <Section
          title="Chat"
          intro="Replies stream. The rate in the footer is measured from the reply you just watched, not estimated."
        >
          <div className="divide-y divide-line border-t border-line">
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              While a reply runs the send button becomes{" "}
              <span className="text-ink">Stop</span>. Stopping keeps the partial answer
              and leaves the engine loaded. <span className="text-ink">Regenerate</span>{" "}
              asks again from the same prompt; <span className="text-ink">edit</span> on
              your own message rewrites it and drops what followed, in the conversation
              and in the saved history.
            </p>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              Long chats are trimmed to the context window: the oldest turns go first and
              a line above the composer says how many were left out.
            </p>
            <dl className="divide-y divide-line">
              <div className="flex flex-wrap items-center gap-x-6 gap-y-2 px-4 py-2.5">
                <dt className="flex items-center gap-1.5 text-note text-ink-muted">
                  <Key>Enter</Key>
                </dt>
                <dd className="text-note text-ink-soft">send</dd>
              </div>
              <div className="flex flex-wrap items-center gap-x-6 gap-y-2 px-4 py-2.5">
                <dt className="flex items-center gap-1.5 text-note text-ink-muted">
                  <Key>Shift</Key>
                  <Key>Enter</Key>
                </dt>
                <dd className="text-note text-ink-soft">new line</dd>
              </div>
              <div className="flex flex-wrap items-center gap-x-6 gap-y-2 px-4 py-2.5">
                <dt className="flex items-center gap-1.5 text-note text-ink-muted">
                  <Key>Esc</Key>
                </dt>
                <dd className="text-note text-ink-soft">stop the reply</dd>
              </div>
              <div className="flex flex-wrap items-center gap-x-6 gap-y-2 px-4 py-2.5">
                <dt className="flex items-center gap-1.5 text-note text-ink-muted">
                  <Key>Ctrl</Key>
                  <Key>K</Key>
                </dt>
                <dd className="text-note text-ink-soft">
                  search history — two or more characters search message text too
                </dd>
              </div>
            </dl>
          </div>
        </Section>

        <Section title="Where things live">
          <dl className="divide-y divide-line">
            <Fact label="History" value="%APPDATA%\NanoMind\nanomind.db" />
            <Fact label="Replaced files" value="%APPDATA%\NanoMind\trash" />
            <Fact
              label="Database key"
              value="Windows Credential Manager — NanoMind / database-key"
            />
            <Fact
              label="Cloud key"
              value="Windows Credential Manager — NanoMind / cloud-key:<provider>"
            />
          </dl>
          <p className="border-t border-line px-4 py-3 text-meta leading-relaxed text-ink-muted">
            Titles and messages are encrypted before they reach SQLite; the key is not in
            the database. Exports are plaintext Markdown, because that is what you asked
            for.
          </p>
        </Section>

        <Section
          title="Letting the model read your files"
          intro="Off by default: the model sees only what you type until you add a folder."
        >
          <div className="divide-y divide-line border-t border-line">
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              <span className="text-ink">Settings → File access</span>, paste a folder
              path, press Add folder. Read tools stop at 32 KiB a file.{" "}
              <span className="font-mono text-meta">write_file</span> and{" "}
              <span className="font-mono text-meta">make_folder</span> wait for{" "}
              <span className="text-ink">Allow</span> in the chat, and the previous
              version of a replaced file is copied to the trash folder first. Nothing is
              deleted, renamed or run, and a path that climbs out with{" "}
              <span className="font-mono text-meta">..</span> is refused.
            </p>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              Tools belong to the local engine only. A cloud reply never gets them.
            </p>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              Press the paperclip in the message box, or drop a text file on the window,
              to attach it: one file, read once and sent with your next message. The
              paperclip shows this machine's cap: 32 KiB at most, and smaller when the
              loaded model has a small context window, so the file still fits in one
              message. That is consent for that file only and does not add a folder. The
              chat shows the file name. Hover it for View or Delete. Delete takes the file
              out of the saved chat. A cloud reply sees the attached text, because it is
              part of the message until you delete it.
            </p>
          </div>
        </Section>

        <Section
          title="Local API (from other programs)"
          intro="The loaded model can also answer for an editor or a script, in the OpenAI API shape. Off by default."
        >
          <div className="divide-y divide-line border-t border-line">
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              <span className="text-ink">Settings → Local API</span> on, then start the
              engine. Point the tool at{" "}
              <span className="font-mono text-meta">http://127.0.0.1:11435/v1</span> and
              model id <span className="font-mono text-meta">nanomind-local</span>. No key
              is needed unless you make one under API keys in Settings: then every client
              sends <span className="font-mono text-meta">Authorization: Bearer …</span>{" "}
              with the copied value. Port 11435 leaves Ollama&apos;s 11434 free.
            </p>
            <dl className="divide-y divide-line border-t border-line">
              <Line label="POST /v1/chat/completions">
                One reply. <span className="font-mono text-meta">messages</span> is the
                chat history and its last message is the prompt. Defaults:{" "}
                <span className="font-mono text-meta">max_tokens</span> 256,{" "}
                <span className="font-mono text-meta">temperature</span> 0.
              </Line>
              <Line label="POST /v1/completions">
                Legacy text completion. The app and the script both use chat.
              </Line>
              <Line label="GET /v1/models">
                The running model. NanoMind reports the id{" "}
                <span className="font-mono text-meta">nanomind-local</span>, not the file
                name.
              </Line>
              <Line label="GET /v1/health">
                <span className="font-mono text-meta">200</span> while the model is loaded
                and ready.
              </Line>
            </dl>
            <Code>{CURL_EXAMPLE}</Code>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              While it is on, any program running as you can use the model and read its
              replies. There is no key. It exists only while NanoMind runs with the engine
              on, so turn it off again on a shared machine.{" "}
              <span className="text-ink">Keep running in the tray</span> (Settings →
              Engine) lets the window close while the engine stays up for these clients.
            </p>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              A script can call it with <span className="text-ink">curl</span> and an
              editor can take the same base URL as an OpenAI endpoint. The{" "}
              <span className="font-mono text-meta">model</span> field is ignored: the
              model already loaded in NanoMind answers. Send{" "}
              <span className="font-mono text-meta">
                chat_template_kwargs: {`{ enable_thinking: false }`}
              </span>{" "}
              with each request. Without it, this model writes its answer into a separate
              reasoning field and the reply text stays empty.
            </p>
            <p className="px-4 py-3 text-meta leading-relaxed text-ink-muted">
              Model switching, chat history and file tools are not on this port. A change
              of model needs an engine restart. The{" "}
              <span className="font-mono text-meta">/v1/tools/*</span> endpoints do not
              exist: the folder allowlist and the approval click stay in the app. If the
              governor stops the engine, requests fail until it starts again.
            </p>
          </div>
        </Section>

        <Section
          title="Command line"
          intro="One question from a terminal, one answer. The script uses the Local API above, so that switch must be on."
        >
          <div className="divide-y divide-line border-t border-line">
            <Code>{CLI_EXAMPLE}</Code>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              The prompt is everything after the options, joined with spaces. With no
              argument it is read from stdin, and an empty prompt is refused.{" "}
              <span className="font-mono text-meta">-n</span> sets the token budget and{" "}
              <span className="font-mono text-meta">-p</span> the port;{" "}
              <span className="font-mono text-meta">-h</span> prints the usage.{" "}
              <span className="font-mono text-meta">scripts/nanomind.cmd</span> runs the
              same script from cmd.exe or Explorer and needs Git for Windows.
            </p>
            <dl className="divide-y divide-line">
              <Line label="NANOMIND_PORT">
                Port the Local API listens on. Default 11435.
              </Line>
              <Line label="NANOMIND_MAX_TOKENS">Tokens to generate. Default 256.</Line>
              <Line label="NANOMIND_API_KEY">
                The key to send, when you made one in Settings → Local API.
              </Line>
            </dl>
            <dl className="divide-y divide-line">
              <Line label="exit 0">The answer text is printed.</Line>
              <Line label="exit 1">No reply text. The raw JSON goes to stderr.</Line>
              <Line label="exit 2">
                Bad use, an empty prompt, or no Local API at the port.
              </Line>
            </dl>
            <p className="px-4 py-3 text-meta leading-relaxed text-ink-muted">
              There is no <span className="font-mono text-meta">nanomind</span> binary.
              This is a script that needs <span className="text-ink">curl</span> and the
              Local API on. It sends one user message: no history, no tools, no model
              switch, no session. It never starts the app for you.
            </p>
          </div>
        </Section>

        <Section
          title="MCP server"
          intro="Claude Desktop, Claude Code and VS Code can ask the loaded model through a small stdio server. Chat only."
        >
          <div className="divide-y divide-line border-t border-line">
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              The server is the crate in <span className="font-mono text-meta">mcp/</span>
              . Build it, then point your client at the exe:
            </p>
            <Code>{`cd mcp\ncargo build --release\n# -> mcp/target/release/nanomind-mcp.exe`}</Code>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              <span className="text-ink">Claude Desktop</span>: add this entry to{" "}
              <span className="font-mono text-meta">
                %APPDATA%\Claude\claude_desktop_config.json
              </span>{" "}
              and keep any entries already there. Write each{" "}
              <span className="font-mono text-meta">\</span> as{" "}
              <span className="font-mono text-meta">\\</span>.
            </p>
            <Code>{MCP_CLAUDE_CONFIG}</Code>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              Close Claude Desktop completely and open it again. The tools appear in the
              tools menu. Try: “Use the nanomind chat tool and ask what 7 times 6 is.”
            </p>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              <span className="text-ink">VS Code</span>: put the same entry in{" "}
              <span className="font-mono text-meta">.mcp.json</span> at the workspace
              root, plus <span className="font-mono text-meta">"type": "stdio"</span>.
              Reload the window, open Chat, and switch the session to{" "}
              <span className="text-ink">agent mode</span>. The{" "}
              <span className="font-mono text-meta">command</span> must be the full path:
              VS Code starts the exe itself.
            </p>
            <Code>{MCP_VSCODE_CONFIG}</Code>
            <dl className="divide-y divide-line border-t border-line">
              <Line label="chat">
                <span className="font-mono text-meta">prompt</span> (required),{" "}
                <span className="font-mono text-meta">max_tokens</span> 1–2048 (default
                256), <span className="font-mono text-meta">system</span> (optional).
                Returns the answer text.
              </Line>
              <Line label="list_models">
                The Local API address, its status, and the model id it reports.
              </Line>
            </dl>
            <p className="px-4 py-3 text-meta leading-relaxed text-ink-muted">
              A failure is a tool error with a readable message, not a crash. With the
              Local API off you get “No NanoMind Local API at …” and the Settings step.
              File tools, streaming, prompts, resources and model switching are not
              offered: the server can only ask the loaded model a question. The app must
              already be running. When Settings → Local API has a key, start the server
              with <span className="font-mono text-meta">NANOMIND_API_KEY</span> set to
              it.
            </p>
          </div>
        </Section>

        <Section
          title="Cloud replies"
          intro="Local is the default and is never bypassed silently. Cloud needs your own key and a tick in the chat footer."
        >
          <div className="divide-y divide-line border-t border-line">
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              <span className="text-ink">Settings → Cloud</span>: pick a provider or give
              a custom https endpoint, paste the key, set the model id. Then tick{" "}
              <span className="text-ink">Cloud</span> in the chat footer and choose what
              leaves the machine — this prompt only, or the last six messages. The footer
              shows what will be sent and, where the provider publishes prices, the
              worst-case cost.
            </p>
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              A monthly budget refuses the next cloud message before it is sent and offers
              to retry locally. Spend is counted only for providers whose prices NanoMind
              can read.
            </p>
          </div>
        </Section>

        <Section
          title="Privacy"
          intro="No telemetry, no account, no background requests."
        >
          <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
            Local replies never leave the machine. The only outbound requests are the ones
            you start: a model download, a Hugging Face search, a cloud message with Cloud
            ticked, or a price lookup for the armed provider.
          </p>
        </Section>
      </div>
      <div className="mt-10">
        <BuiltBy />
      </div>
    </div>
  );
}
