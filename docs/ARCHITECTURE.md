# Architecture

## Rust core — `packages/core` (crate `agent-core`)

Platform-independent perceive → plan → safety → act → verify loop.

- **Perception**: UI tree (primary), screenshot + OCR/vision (fallback), notifications, device state — all merged into `ScreenState` (`visible_text()` combines tree text, content-descriptions and OCR).
- **Planner**: behind the `Planner` trait.
  - `LlmPlanner` — builds a redacted prompt (goal, history, screen), asks an `LlmTransport` for one JSON action per step, parses the reply. The transport (HTTP, API key, endpoint) is owned by the app/CLI, never by the core.
  - `ScriptedPlanner` — deterministic flows, demos and tests.
- **Actions**: the full human set — tap/long-press/swipe/type/keys, launch/open URL, call/SMS, settings, install/uninstall, delete file, wait, done, need-user. Every action passes `Action::validate()` (shape/range checks) before the gate.
- **Safety gate**: `Sensitivity` classification (Auto / Notify / Approve). Approve actions need the `Approver`'s yes; `GuardedApprover` adds per-app and per-setting deny lists that refuse without asking. `NeedUser` covers OTP / fingerprint / CAPTCHA / payments. Denied actions are logged as DENIED and never executed; the episode log is the audit log (bounded at 1000 entries).
- **Memory**: facts, episodes, and learned per-app flows (`Memory.flows`).
- **Tasks**: `TaskQueue` — one-shot and repeating scheduled tasks with due ordering and roll-forward.
- **Privacy**: `redact()` masks OTP-shaped digit runs and password lines in screen text before it can leave the device; it is applied to every LLM prompt.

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

## Desktop — `apps/cli`

Same core, two modes: the scripted mock demo, and `agent-cli llm "<goal>"` with a curl-based OpenAI-compatible transport (key from `SALVER_LLM_API_KEY`). ADB device mode is planned on the same `Device` trait.

## Build & release

- Rust: `cargo test` at the root tests the whole workspace (24 tests).
- Android: built on GitHub Actions (`.github/workflows/android.yml`, setup-gradle 8.7, JDK 17) — an APK artifact per change.
- Releases: root `VERSION.md` is the source of truth; `.github/workflows/release.yml` releases only when the version rises, attaching the APK + CLI tarball.

## Distribution model

The user installs the APK on their own phone, grants Accessibility (+ optionally notification access / Device Owner) during onboarding; sensitive actions always ask first by default.
