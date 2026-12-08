# Every way to control the phone with Salver

Users already have their own AIs — ChatGPT, Claude, and others. Salver does
not ask anyone to switch: **Salver is the medium, your AI is the driver.**
Pick whichever surface fits; every one of them passes through the same
Rust safety gate (sensitive actions need your explicit approval).

| # | Way | Who it's for | Where |
|---|---|---|---|
| 1 | **On the phone itself** (APK) | End users, no computer | Salver app + Accessibility |
| 2 | **MCP over stdio** | Claude Desktop, Claude Code, Cursor, any MCP client | `salver-mcp` (default mode) |
| 3 | **HTTP API** | Web agents, frameworks, your own scripts/servers | `salver-mcp --http 8930` |
| 4 | **ChatGPT Actions** | Custom GPTs | HTTP mode + `/openapi.json` import |
| 5 | **OpenAI / Anthropic tool formats** | Anyone building with those SDKs | `GET /tools/openai.json`, `GET /tools/anthropic.json` |
| 6 | **One-shot CLI** | Terminal users, shell scripts, other agents that can run a command | `salver-mcp tap 100 200` etc. |
| 7 | **LLM goal mode** | "Just do the whole task" | `salver_run_goal` tool / `salver-mcp run-goal "..."` |

## 1. On the phone (no computer)

Install the APK from Releases, grant Accessibility, use the app. The
on-device `AgentRunner` loop perceives, classifies, asks, and acts.
See the README's Install section.

## 2. MCP (stdio)

The default when you run `salver-mcp` with no arguments. Config for Claude
Desktop / Claude Code / Cursor is in [docs/MCP.md](MCP.md).

## 3. HTTP API

```bash
salver-mcp --http 8930
curl localhost:8930/health
curl -X POST localhost:8930/call \
  -d '{"tool":"salver_tap_text","arguments":{"text":"Wi-Fi"}}'
```

Endpoints: `GET /health`, `GET /tools`, `GET /tools/openai.json`,
`GET /tools/anthropic.json`, `GET /openapi.json`, `POST /call`
(`{"tool": "...", "arguments": {...}}`). Binds to 127.0.0.1 only — expose it
further (tunnel/LAN) only if you understand that anyone who can reach it
can drive the phone within the gate's rules.

## 4. ChatGPT Actions

In a Custom GPT: Actions → Create new action → Import from URL. ChatGPT
needs a publicly reachable URL, so run HTTP mode behind a tunnel you
control (e.g. your own reverse proxy) and import
`https://<your-host>/openapi.json`. The phone stays on your desk; only the
API endpoint is exposed, and Approve-level tools still refuse without
`confirm: true`, which the GPT must obtain from you in chat.

## 5. SDK tool formats

Fetch the definitions and hand them to the model SDK of your choice:

```bash
curl localhost:8930/tools/openai.json     # OpenAI function-calling format
curl localhost:8930/tools/anthropic.json  # Anthropic tool-use format
```

When the model calls a function, POST it to `/call`. That is the whole
integration — about twenty lines in any language.

## 6. One-shot CLI

```bash
salver-mcp perceive
salver-mcp tap-text "Wi-Fi"
salver-mcp type "hello"
salver-mcp key BACK
salver-mcp call 0123456789 --yes     # --yes = your explicit approval
```

Exit code 0 on success, 1 on error, 2 on bad usage (`--help` lists all).

## 7. Whole-goal mode

With `SALVER_LLM_API_KEY` set (any OpenAI-compatible endpoint), the
`salver_run_goal` tool / `run-goal` command plans step-by-step with an LLM
and executes through the full agent loop with `DenySensitive`: a planned
call/SMS/install stops the run with `NeedUser` instead of executing.

## The phone side, once

Computer modes (2–7) talk to the phone over **ADB**: enable Developer
options + USB/Wireless debugging once and allow the computer
([docs/MCP.md](MCP.md) §1). No Salver cloud, no account, no relay.
