# Monorepo layout
One repo, one version, one lockfile - every product builds from the same core.
- apps/android/   - the Android phone app (Kotlin shell: Accessibility, Device Owner, MediaProjection, foreground STOP UI). This is the mobile version.
- apps/cli/       - desktop CLI: mock scripted demo and `agent-cli llm` (no ADB; ADB is salver-mcp).
- apps/mcp-server/ - salver-mcp: MCP server (stdio JSON-RPC) exposing the phone as tools
  to any desktop AI, over ADB, through the core safety gate.
- apps/mcp-npm/    - the npm launcher package (name: salver-mcp): npx downloads the
  matching GitHub Release binary and runs it. Version must equal root VERSION.md.
- packages/core/  - agent-core: perceive -> plan -> safety -> act -> verify loop, actions, memory. Shared by every app.
- packages/android-bridge/ - Rust native library the Android app loads (JNI boundary, protocol v1).
- tools/          - shared build / provisioning / release scripts.
- docs/           - ARCHITECTURE.md, ROADMAP.md, this file.
Rules: apps may depend on packages, packages never depend on apps; core never depends on Android;
a change to core + the app that uses it lands in ONE commit/PR; `cargo test` at the root tests everything.
