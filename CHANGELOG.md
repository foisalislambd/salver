# Changelog

All notable changes to Salver. Versions follow the root `VERSION.md`;
every entry here shipped as a GitHub Release with an APK, the CLI
tarball, and (from 0.3.0) `salver-mcp` binaries for Linux, macOS and
Windows.

## Unreleased

- Safety gate: deny lists apply to Auto and Notify actions, not only Approve. MCP and HTTP no longer treat `confirm: true` as approval; a person at the computer must accept a prompt (CLI `--yes` still counts). HTTP binds to loopback, requires a bearer token, and rejects browser `Origin` headers.
- Redaction covers digit runs of 4 or more, credential labels, and the value line under them. `visible_text()` is redacted, so MCP perception and the bridge op do not return OTP or password text. Planner history no longer includes typed secrets.
- ADB commands are shell-quoted, and `validate()` rejects package names, setting keys, paths and URLs that could escape that quoting. JSON numbers that are not integers, or that do not fit, are rejected. The JSON parser caps nesting and decodes surrogate pairs.
- Android: runtime permissions, Android 14 foreground-service types for screen capture, gesture completion waits, fail-closed classification when the bridge returns an error, and an APK `versionName` read from `VERSION.md`.
- Release binaries are per architecture, with a sha256 manifest the npm launcher checks. CI runs fmt, clippy and tests on pull requests.
- Docs corrected where they claimed the task queue, learned flows, OCR and notifications were already driven by the on-device loop.

## 0.5.1
- Production polish: README easy guide + npm badge, roadmap Phase 6,
  this changelog. npm releases are now fully automatic — the release
  workflow publishes `salver-mcp` to npm via trusted publishing (OIDC,
  no stored token) after the one-time maintainer setup.

## 0.5.0
- npm distribution: the `salver-mcp` launcher package — `npx -y salver-mcp`
  downloads the matching release binary for your OS and runs it.
- README gains the "Easy guide — running in 5 minutes" (3 ways).
- Release workflow fails if the npm package version drifts from VERSION.md,
  and packs the npm tarball into every release.

## 0.4.1
- Fixed MCP release asset names (the Linux and macOS binaries overwrote
  each other in 0.3.0/0.4.0; assets are now versioned per OS).

## 0.4.0
- Every way in: `salver-mcp` HTTP mode (REST `/call`, OpenAI and Anthropic
  tool-definition formats, OpenAPI spec for ChatGPT Actions) and one-shot
  CLI mode — all over the same safety gate as MCP. docs/CONTROL.md maps
  all seven control ways.

## 0.3.0
- MCP server: any desktop AI (Claude Desktop/Code, Cursor, …) drives the
  phone over ADB — 16 tools through the core safety gate; sensitive tools
  refuse without explicit confirmation. `salver_run_goal` runs whole tasks
  with an LLM planner and DenySensitive.

## 0.2.0
- On-device agent loop (`AgentRunner`): perceive → Rust-bridge classify →
  approval dialog → execute. ML Kit on-device OCR. The Rust bridge `.so`
  (3 ABIs) is built with cargo-ndk in CI and bundled into the APK.
  Device Owner provisioning documented (adb + QR).

## 0.1.1
- First installable APK from GitHub Actions (Kotlin app compiles in CI).

## 0.1.0
- First release: Rust core (perceive → plan → safety gate → act → verify),
  bridge protocol v1 with real JNI exports, CLI (scripted + LLM modes),
  Android shell (Accessibility, foreground STOP service, notification
  listener, screen capture), and the VERSION.md-driven release system.
