# salver-mcp

Let any AI control your Android phone — through the Salver safety gate.

This npm package is a tiny launcher: on first run it downloads the official
`salver-mcp` Rust binary for your OS from
[GitHub Releases](https://github.com/foisalislambd/salver/releases) and runs
it. No dependencies.

## Use with Claude Desktop / Claude Code / Cursor

```json
{
  "mcpServers": {
    "salver": { "command": "npx", "args": ["-y", "salver-mcp"] }
  }
}
```

## Use from a terminal

```bash
npx -y salver-mcp --help
npx -y salver-mcp --http 8930   # HTTP API mode
npx -y salver-mcp perceive      # one-shot CLI mode
```

## Before you start

- `adb` (Android platform-tools) on your PATH.
- Phone: Developer options → USB/Wireless debugging on, computer allowed.
- Full guide: https://github.com/foisalislambd/salver/blob/main/docs/CONTROL.md

Sensitive actions (call, SMS, install, uninstall, delete) refuse to run
without your explicit approval (`confirm: true` / `--yes`) — in every mode.
