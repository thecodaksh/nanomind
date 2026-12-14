> **Status: implemented — chat only.** `mcp/` holds a Rust stdio MCP server built
> on the official `rmcp` crate (pinned `=3.13.0`). It exposes two tools, `chat`
> and `list_models`, and forwards them to the opt-in local API
> (`127.0.0.1:11435/v1`, no key, ADR-015). It does not expose file tools: the
> folder allowlist and the write approval live in the app, where an MCP client
> cannot reach them. There is no SSE/HTTP transport and no Python (ADR-001).

## Kay ahe

- `nanomind-mcp.exe` ek chota stdio server aahe. MCP client (Claude Desktop,
  Cursor, Claude Code) tila launch karto.
- **Tools:**
  - `chat` — `prompt` (required), `max_tokens` (1–2048, default 256), `system`
    (optional). Local API la `enable_thinking: false` sobat pathavte.
  - `list_models` — Local API cha address, status ani model id dakhavte.
- NanoMind app madhe **Settings → Local API** chalu asne garaj. Server app
  aapoaap suru karat nahi.
- Model badalnari nahi, history nahi, cloud nahi. Load zalele model uttar dete.

## Claude Desktop

1. Build kara:

   ```bash
   cd mcp
   cargo build --release
   ```

2. Binary `mcp/target/release/nanomind-mcp.exe` tayar hote. Havi asel tar
   `%LOCALAPPDATA%\NanoMind\nanomind-mcp.exe` madhe copy kara.

3. `%APPDATA%\Claude\claude_desktop_config.json` ughada (nasel tar tayar kara).
   `mcpServers` madhe hi entry takaa. Path madhe `\` dupaṭ (`\\`) liha:

   ```json
   {
     "mcpServers": {
       "nanomind": {
         "command": "C:\\Users\\web\\AppData\\Local\\NanoMind\\nanomind-mcp.exe",
         "args": [],
         "env": { "NANOMIND_PORT": "11435" }
       }
     }
   }
   ```

4. NanoMind ughada, engine suru kara, **Settings → Local API** chalu kara.

5. Claude Desktop poori band kara ani punha ughada. Chat box madhe tools icon
   madhe `chat` ani `list_models` disatil.

6. Test: "Use the nanomind chat tool and ask it what 7 times 6 is."

Claude Code sathi tech entry project madhlya `.mcp.json` madhe takaa.

## Maryada

- **File tools nahi.** `list_files` / `read_file` / `write_file` fakt app chya
  at madhe ahet. MCP client la te deṇe mhanje allowlist ani approval bypass
  karne. Mhanun te dilele nahit.
- **App adhich suru asave.** Local API band asel tar tool error dete: "No
  NanoMind Local API … Settings → Local API".
- **Streaming nahi.** MCP tool ekach uttar parat karte.
- **Context limit.** Load zalele model cha context (udaharan 2048 tokens) — motha
  prompt error deil.
- **Governor.** Engine thambavla tar madhli request error dete.
- **Key nahi.** Local API chalu asatana konatahi local process vaparu shakto.

## LangChain sathi

LangChain madhe `langchain-mcp-adapters` asel tar ha server stdio MCP server
mhanun jodta yeil. Dusra rasta: Local API ha OpenAI-compatible endpoint aahe,
mhanun `ChatOpenAI` la `base_url="http://127.0.0.1:11435/v1"`, `api_key` kahi
pan, `model="nanomind-local"` deuṇ vapara. Tyasathi MCP lavat nahi.
