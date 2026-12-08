# Architecture

## Rust core — `packages/core` (crate `agent-core`)

Platform-independent perceive → plan → safety → act → verify loop.

- **Perception**: UI tree (primary), screenshot + OCR/vision (fallback), notifications, device state — all merged into `ScreenState` (`visible_text()` combines tree text, content-descriptions and OCR).
- **Planner**: behind the `Planner` trait.
  - `LlmPlanner` — builds a redacted prompt (goal, history, screen), asks an `LlmTransport` for one JSON action per step, parses the reply. The transport (HTTP, API key, endpoint) is owned by the app/CLI, never by the core.
  - `ScriptedPlanner` — deterministic flows, demos and tests.
- **Actions**: the full human set — tap/long-press/swipe/type/keys, launch/open URL, call/SMS, settings, install/uninstall, delete file, wait, done, need-user. Every action passes `Action::validate()` (shape/range checks) before the gate.
- **Safety gate**: `Sensitivity` classification (Auto / Notify / Approve). Approve actions need the `Approver`'s yes. `Approver::policy_allow` is checked for every non-terminal action, so `GuardedApprover` deny lists also stop Auto launches and Notify settings. `NeedUser` covers OTP / fingerprint / CAPTCHA / payments. Denied actions are logged as DENIED and never executed. A failed `execute` is logged as FAILED, not as if it happened. The episode log is the audit log (bounded at 1000 entries). Planner history uses `Action::audit_summary`, which omits typed text and message bodies.
- **Memory**: facts, episodes, and learned per-app flows (`Memory.flows`).
- **Tasks**: `TaskQueue` — one-shot and repeating scheduled tasks with due ordering and roll-forward.
- **Privacy**: `redact()` masks digit runs of 4 or more (OTP, PIN, card numbers) and credential lines. `ScreenState::visible_text()` applies it, so every consumer (LLM prompt, MCP `salver_perceive`, the bridge `visible_text` op) gets redacted text. A line that is only a label such as `Password` or `PIN` also masks the following line. Screenshots are pixels: they are not redacted.

## Bridge — `packages/android-bridge` (crate `agent-android-bridge`)

The JNI boundary between Kotlin and Rust, **protocol v1 (JSON)**:

- A small dependency-free JSON codec (the bridge's only dependency besides `agent-core` is the `jni` crate).
- `screen_from_json` (Kotlin UI tree → `ScreenState`), `action_from_json` / `action_to_json` (validated both ways), and one entry point `handle_message` with ops `classify`, `find`, `visible_text`.
- JNI exports `Java_dev_salver_app_NativeBridge_handleMessage` / `..._protocolVersion`; errors return as `{"error": ...}` JSON. The native library is built per ABI with cargo-ndk into `apps/android/app/src/main/jniLibs/`.

## Android shell — `apps/android/`

Kotlin, only for what Rust cannot own:

- `AgentAccessibilityService` — reads the live UI tree and serializes it to protocol JSON (`uiTreeJson`); performs tap/long-press/swipe/typing and global keys.
- `ActionExecutor` — executes one validated, gate-approved action JSON: gestures, launch, URL, call, SMS, settings, install/uninstall intents, file delete, wait.
- `AgentForegroundService` — lifetime + the always-visible "agent is working" notification with STOP.
- `AgentNotificationListener` — notification perception (in-memory only, never persisted).
- `ScreenCapture` — MediaProjection one-frame PNG for OCR/vision; `FLAG_SECURE` screens return black by Android design and fall back to `NeedUser`.
- `AgentDeviceAdmin` — Device Admin / Device Owner entry point (provisioning flow is Phase 4 remainder).
- `MainActivity` — the user's control panel: start/stop and every permission grant lives here or in system settings; the agent enables nothing itself.

## Desktop — `apps/cli` and `apps/mcp-server`

`agent-cli` is a mock-device demo: scripted, or `agent-cli llm "<goal>"` with a curl transport. The API key is passed to curl via a mode-`0600` config file, not on the process command line. ADB lives in `salver-mcp` (`AdbDevice`), not in the CLI.

`salver-mcp` turns every tool call into an `Action`, validates it, applies `SALVER_BLOCK_PACKAGES` / `SALVER_BLOCK_SETTINGS`, then the sensitivity gate:

- **Approve** (call, SMS, install, uninstall, delete) refuses without `confirm: true`. On MCP and HTTP that flag only requests a prompt on the computer running the server (`/dev/tty`, 120s, deny on timeout or if there is no terminal). The CLI treats `--yes` as that person, because they typed it.
- **Notify** (settings) is printed to stderr and then runs.
- **HTTP** binds to `127.0.0.1` only, requires `Authorization: Bearer <token>` (printed at startup, or `SALVER_HTTP_TOKEN`), rejects a missing/non-loopback `Host`, and rejects any `Origin` header so a web page cannot call it.
- ADB shell arguments are single-quoted. `validate()` rejects package names, setting keys, URLs and paths that could break out of that quoting. `SendSms` over ADB opens the composer; it does not press Send. The on-device executor does send, after the approval dialog and the `SEND_SMS` permission.

## Build & release

- Rust: `cargo test` at the root tests the whole workspace (46 tests: 24 core, 11 bridge, 11 MCP/ADB). CI (`.github/workflows/ci.yml`) also runs `cargo fmt` and `cargo clippy -- -D warnings` on Rust 1.83.
- Android: built on GitHub Actions (`.github/workflows/android.yml`, setup-gradle 8.7, JDK 17) when the app **or** the Rust packages change — an APK artifact per change.
- Releases: root `VERSION.md` is the source of truth and must match `apps/mcp-npm/package.json`. `.github/workflows/release.yml` releases only when the version rises. MCP binaries are published per OS and CPU (`linux-x86_64`, `linux-aarch64`, `macos-aarch64`, `macos-x86_64`, `windows-x86_64`). A sha256 manifest is uploaded before npm publish. The launcher refuses a binary whose checksum is missing or wrong, and it does not follow `http://` redirects.

## Not wired yet

These are real gaps, not unfinished sentences in the code. They are left as-is because wiring them changes product behavior and needs a device:

- `TaskQueue` and `Memory.flows` are not driven by a clock or by the phone app. Nothing schedules a goal or replays a learned flow.
- `AgentNotificationListener` keeps the latest 50 notifications in memory and never persists them, but `AgentRunner` does not read that list.
- `ScreenCapture` and `OcrHelper` work, and `visible_text()` would include OCR if a caller set `ocr_text`. `AgentRunner` does not take screenshots.
- Device Owner can be provisioned (see [PROVISIONING.md](PROVISIONING.md)). The app shows the status and does not call `DevicePolicyManager` to install or lock.
- Release builds keep R8 disabled. `app/proguard-rules.pro` keeps the JNI and manifest components for when minify is turned on after a device pass.
- The on-device beta has not been run. Gesture timing, MediaProjection on Android 14, and SMS sending need that pass.

## Distribution model

The user installs the APK on their own phone, grants Accessibility (+ optionally notification access / Device Owner) during onboarding; sensitive actions always ask first by default.
