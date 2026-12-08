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
until a person approves them. On the CLI that is `--yes`. Over MCP and HTTP,
`confirm: true` only asks; someone at the computer running the server has
to type `yes`. HTTP mode binds to 127.0.0.1 and requires the bearer token
printed at startup (`SALVER_HTTP_TOKEN` to choose it).

The first run downloads the binary for your OS and CPU and checks it
against `salver-mcp-v<version>-sha256.txt` on the GitHub release.
