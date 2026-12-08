# Salver as an MCP server — any AI, your phone

Salver is the **medium** between an AI on your computer and your Android
phone. Give a task to any MCP-capable AI (Claude Desktop, Claude Code,
Cursor, …) and it drives your phone — opening apps, tapping, typing,
reading screens — through Salver's tools and Salver's safety gate.

```
┌──────────────┐   MCP (stdio)   ┌──────────────┐   ADB    ┌────────────┐
│  AI on your  │ ──────────────► │  salver-mcp  │ ───────► │  Android   │
│  computer    │ ◄────────────── │  (this repo) │ ◄─────── │  phone     │
└──────────────┘   screen/tools  └──────────────┘  input   └────────────┘
```

No Salver account, no cloud relay, nothing published anywhere: the server
runs on your machine and talks to your phone over your cable/Wi-Fi.

**Other surfaces** (HTTP API, ChatGPT Actions, OpenAI/Anthropic formats,
one-shot CLI) live in [docs/CONTROL.md](CONTROL.md) — MCP is one way in,
not the only one.

## 1. Prepare the phone

1. Enable **Developer options** (tap Build number 7 times in Settings → About).
2. Enable **USB debugging** (or **Wireless debugging** on Android 11+).
3. Connect USB and tap **Allow** on the phone's debugging prompt once.
   For Wi-Fi: `adb pair <phone-ip>:<pair-port>` once, then it just connects.
4. Check from the computer: `adb devices` should list the phone.

The Salver APK is **not** required for MCP mode (ADB input works on its
own) — the APK is what makes the phone run standalone, without a computer.

## 2. Get `salver-mcp`

- **From a Release:** download the asset for your OS and CPU from the
  [latest release](https://github.com/foisalislambd/salver/releases/latest):
  `salver-mcp-v<version>-linux-x86_64`, `linux-aarch64`, `macos-aarch64`,
  `macos-x86_64`, or `windows-x86_64.exe`. `salver-mcp-v<version>-sha256.txt`
  lists their sha256 sums. `npx salver-mcp` checks that file before it runs
  a downloaded binary.
- **From source:** `cargo build --release -p salver-mcp`
  (binary at `target/release/salver-mcp`).

Requires `adb` on the PATH (Android platform-tools).

## 3. Connect your AI

Claude Desktop / Claude Code (`claude_desktop_config.json` / `.mcp.json`):

```json
{
  "mcpServers": {
    "salver": {
      "command": "/path/to/salver-mcp",
      "env": { "SALVER_ADB_SERIAL": "" }
    }
  }
}
```

Set `SALVER_ADB_SERIAL` only when several devices are attached.
For the `salver_run_goal` tool also add `SALVER_LLM_API_KEY` (and optionally
`SALVER_LLM_ENDPOINT`, `SALVER_LLM_MODEL`) to `env`.

Restart the AI app, and ask it something like:
*"Open Settings on my phone and tell me whether Wi-Fi is on."*

## 4. Tools

| Tool | What it does |
|---|---|
| `salver_perceive` | Current app, visible text, tappable elements + coordinates |
| `salver_tap` / `salver_tap_text` | Tap by coordinates, or by element text |
| `salver_swipe`, `salver_type`, `salver_key` | Gestures, typing, BACK/HOME/ENTER/… |
| `salver_launch_app`, `salver_open_url` | Open apps and links |
| `salver_screenshot` | PNG screenshot (base64) |
| `salver_set_setting` | `settings put` (system/global/secure) |
| `salver_call`, `salver_send_sms` | **Sensitive — see below** |
| `salver_install_apk`, `salver_uninstall_app`, `salver_delete_file` | **Sensitive — see below** |
| `salver_run_goal` | Whole natural-language goal via the LLM planner |

## 5. Safety — the gate still applies

Every tool call becomes an agent-core `Action`, is validated, and is
classified by the same sensitivity table as the on-device agent:

- **Approve-level** actions (call, SMS, install, uninstall, delete) **refuse
  to run** unless the call passes `"confirm": true` **and** a person at this
  computer approves the prompt Salver prints on the terminal (120 seconds,
  anything other than `yes` denies, no terminal denies). The model cannot
  approve itself. Without the flag, Salver does not even prompt.
- `salver_send_sms` opens the SMS composer over ADB. It does not press Send.
- `salver_perceive` redacts OTP-shaped digits and credential lines before
  the text is returned. Screenshots are not redacted; the tool result says so.
- `salver_run_goal` runs the full agent loop with `DenySensitive`, so a
  planned sensitive step stops the run with `NeedUser` — it never executes.
  `SALVER_BLOCK_PACKAGES` and `SALVER_BLOCK_SETTINGS` (comma-separated) are
  applied there and on every other tool.
- OTP, fingerprint, CAPTCHA and payment screens stay yours, in every mode.
