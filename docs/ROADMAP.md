# Roadmap

Phase 1 (2026-12-08): Rust core loop + safety gate + mock/scripted runs [done], Android shell skeleton [done].

Phase 2: On-device JNI bridge, real UI-tree perception, gesture execution, foreground STOP UI, audit log.
- [done] Bridge protocol v1 in Rust: dependency-free JSON codec, screen parsing, action
  parse/serialize with validation, `handle_message` ops (classify / find / visible_text), 7 bridge tests.
- [done] Kotlin shell serializes the live UI tree to protocol JSON (`uiTreeJson`), and implements
  tap / long-press / swipe / type / global keys (BACK/HOME/RECENTS/...).
- [done] Foreground service with persistent notification + STOP action; MainActivity control panel.
- [done] Gradle project scaffolded around the shell (AGP 8.5.2, Kotlin 2.0.20, compileSdk 34).
- [done] JNI entry points over `handle_message` (`Java_dev_salver_app_NativeBridge_*`, jni crate)
  + Kotlin `NativeBridge`. The .so is built with cargo-ndk per ABI into `app/src/main/jniLibs/`.
- [done] `assembleDebug` verified on GitHub Actions; release v0.1.1 ships the APK.
  On-device run still needs a real phone or CI emulator.
- [todo] Bundle the bridge .so into the APK (cargo-ndk in CI) — the app currently
  runs through the NativeBridge fallback without it.

Phase 3: LLM planner integration, OCR/vision fallback, notifications, calls/SMS/settings/file tools.
- [done in core] Action validation before the safety gate; `find_tap_point` (text/desc -> tap point);
  OCR text already merges into `visible_text`.
- [done] LLM planner behind the `Planner` trait (`LlmPlanner` + `LlmTransport`), prompts are
  redacted, replies parsed with the bridge protocol parser. CLI ships a curl-based
  OpenAI-compatible transport (`agent-cli llm "<goal>"`, key from `SALVER_LLM_API_KEY`).
- [done in shell] `AgentNotificationListener` (perception), `ActionExecutor` (tap/swipe/type/keys,
  launch, URL, call, SMS, settings, install/uninstall intents, delete file, wait),
  `ScreenCapture` (MediaProjection one-frame PNG for OCR/vision).

Phase 4: Device Owner provisioning (QR/NFC), app install/uninstall, multi-step task engine, scheduled/recurring tasks, learned per-app flows.
- [done in core] Task engine data model: `TaskQueue` with one-shot + repeating tasks, due ordering, roll-forward.
- [done in core] Learned flows stored in `Memory.flows` (package -> action sequence).
- [partial] Install/uninstall executors exist in the shell (system intents); Device Owner
  provisioning flow (QR/NFC enrollment) is not built yet.

Phase 5: Hardening for public users: onboarding, permission explanations, per-app controls, privacy (on-device redaction of passwords/OTP screens), beta on real devices.
- [done in core] Per-app / per-setting deny lists via `GuardedApprover` (blocked targets refused without asking).
- [done in core] `redact()`: OTP-shaped digit runs and password lines are masked before screen
  text can leave the device (applied in every LLM prompt).
- [partial] MainActivity is a working control panel (start/stop, accessibility, notification
  access, device admin, screen-capture grant). A guided onboarding flow and a real-device beta remain.
