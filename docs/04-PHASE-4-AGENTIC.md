> **Superseded — kept for history.** There is no LangChain and no Python tool
> loop. The first slice is a Rust loop over `/v1/chat/completions` with
> `--jinja` function calling: two read tools and one approval-gated write behind
> a user-chosen folder allowlist, bounded at three rounds (ADR-016, 3 Dec 2026).
> Rename, delete, execute and `code_interpreter` tools from this document are
> not implemented, and nothing here is a sandbox for them. See `DECISIONS.md`.

# docs/04-PHASE-4-AGENTIC.md
# Phase 4: Agentic AI & Security

## Objective
Integrate LangChain for agentic capabilities. Ensure secure tool execution and data privacy.

## Agent Architecture
User Query ↓ LLM (Local or Cloud) ↓ Planner: Decide which tools to use ↓ Tool Execution:

Calculator (Python eval)
FileSystem (read/write local files_
WebSearch (DuckDuckGo API or local)
CodeInterpreter (execute Python in sandbox) ↓ Observation → Reasoning → Action (Loop until done_



## LangChain Integration (Python)
```python
from langchain_community.llms import PythonLLM
from langchain_core.agents import create_openai_tools_agent
from langchain_core.tools import tool

@tool
def read_file(path: str) -> str:
    with open(path, 'r') as f:
        return f.read()

llm = PythonLLM(local_llm_instance)
tools = [read_file, write_file, calculator]
agent = create_openai_tools_agent(llm, tools, prompt)

#Security & Sandboxing
Tool Isolation: All tools run in restricted Python environment (restrictedpython or docker if needed)
File Access: Only allow access to user-selected directories
No Network for Local Agent: Unless WebSearch tool explicitly allowed
Input Sanitization: Strip dangerous characters from tool inputs
Audit Log: Log all agent actions to SQLite (who, what, when)

# Data Privacy
Local-first: All agent context stored in encrypted SQLite
Cloud fallback: Only send prompt, not full history (unless user opts in)
Zero telemetry: No analytics, no crash reports without explicit consent
Key Management: Use OS keyring (Windows Credential Manager, macOS Keychain_

#Agent Configuration
User can configure:

Max tool calls per turn
Max iterations
Allowed tools (disable FileSystem if paranoid_
Temperature / creativity