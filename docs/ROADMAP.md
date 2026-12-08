# Roadmap

Phase 1 (2026-12-08): Rust core loop + safety gate + mock/scripted runs [done], Android shell skeleton [done].

Phase 2: On-device JNI bridge, real UI-tree perception, gesture execution, foreground STOP UI, audit log.
- [done] Bridge protocol v1 in Rust: dependency-free JSON codec (depth-capped, surrogate pairs), screen parsing, action
  parse/serialize with validation, `handle_message` ops (classify / find / visible_text). `visible_text` is redacted.
- [done] Kotlin shell serializes the live UI tree to protocol JSON (`uiTreeJson`), and implements
  tap / long-press / swipe / type / global keys (BACK/HOME/RECENTS/...).
- [done] Foreground service with persistent notification + STOP action; MainActivity control panel.
- [done] Gradle project scaffolded around the shell (AGP 8.5.2, Kotlin 2.0.20, compileSdk 34).
- [done] JNI entry points over `handle_message` (`Java_dev_salver_app_NativeBridge_*`, jni crate)
  + Kotlin `NativeBridge`. The .so is built with cargo-ndk per ABI into `app/src/main/jniLibs/`.
- [done] `assembleDebug` verified on GitHub Actions; release v0.1.1 ships the APK.
- [done] The bridge .so is built with cargo-ndk in CI (arm64-v8a, armeabi-v7a, x86_64)
  and bundled into the APK; the NativeBridge fallback remains for safety.
- [todo] On-device run verification — needs a real phone or a CI emulator job.

Phase 3: LLM planner integration, OCR/vision fallback, notifications, calls/SMS/settings/file tools.
- [done in core] Action validation before the safety gate; `find_tap_point` (text/desc -> tap point);
  OCR text already merges into `visible_text`.
- [done] LLM planner behind the `Planner` trait (`LlmPlanner` + `LlmTransport`), prompts are
  redacted, replies parsed with the bridge protocol parser. CLI ships a curl-based
  OpenAI-compatible transport (`agent-cli llm "<goal>"`, key from `SALVER_LLM_API_KEY`).
- [done in shell] `AgentNotificationListener` (perception), `ActionExecutor` (tap/swipe/type/keys,
  launch, URL, call, SMS, settings, install/uninstall intents, delete file, wait),
  `ScreenCapture` (MediaProjection one-frame PNG) + `OcrHelper` (ML Kit on-device OCR),
  `AgentRunner` (the on-device perceive -> classify -> approve -> execute loop
  over the UI tree; OCR, screenshots and notifications are not inputs to that loop yet).

Phase 4: Device Owner provisioning (QR/NFC), app install/uninstall, multi-step task engine, scheduled/recurring tasks, learned per-app flows.
- [done in core, not scheduled] Task engine data model: `TaskQueue` with one-shot + repeating tasks, due ordering, overflow-safe roll-forward. No caller runs the queue on a clock.
- [done in core, not replayed] Learned flows stored in `Memory.flows` (package -> action sequence).
- [done] Install/uninstall executors exist in the shell (system intents); Device Owner
  provisioning is documented end-to-end in docs/PROVISIONING.md (adb + QR enrollment)
  and the control panel shows live device-owner status. Enrollment itself is a
  device-side action by Android's design.

Phase 5: Hardening for public users: onboarding, permission explanations, per-app controls, privacy (on-device redaction of passwords/OTP screens), beta on real devices.
- [done in core] Per-app / per-setting deny lists via `GuardedApprover`. `policy_allow` runs for every action, so an Auto launch or a Notify setting on the list is refused. MCP honors `SALVER_BLOCK_PACKAGES` and `SALVER_BLOCK_SETTINGS`. The phone UI does not edit the lists yet.
- [done in core] `redact()`: digit runs of 4+, credential lines, and the line after a Password/PIN label. `visible_text()` applies it, so prompts and MCP perception both get masked text.
- [done] MainActivity is the onboarding/control surface: live status (service, accessibility,
  device owner, bridge), start/stop, every permission grant, approval dialogs, demo flow.
- [todo] Real-device beta — the one item no amount of code can finish from here.

Phase 6: Every way in + distribution.
- [done] `salver-mcp` in four modes over one gated call path: MCP stdio (16 tools),
  HTTP API (REST + OpenAI/Anthropic tool formats + OpenAPI for ChatGPT Actions),
  one-shot CLI, whole-goal LLM mode. docs/CONTROL.md maps all seven ways.
- [done] npm distribution: the `salver-mcp` launcher package (npx downloads the
  matching GitHub Release binary). First publish done under npm's staged
  publishing (0.0.0 live); Trusted Publisher (GitHub Actions, release.yml)
  configured by the maintainer + `NPM_PUBLISH=true` repo variable, so releases
  auto-publish with OIDC provenance — no npm token stored anywhere.
- [done] README easy guide (5 minutes, 3 ways) and CHANGELOG.md.
- [todo] Real-device beta — still the one item that needs a physical phone.
