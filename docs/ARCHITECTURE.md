# Architecture
Rust core (packages/core, crate agent-core): platform-independent perceive->plan->safety->act->verify loop.
- Perception: UI tree (primary), screenshot+OCR/vision (fallback), notifications, device state.
- Planner: LLM planner (cloud or on-device model) behind the Planner trait; ScriptedPlanner for flows/tests.
- Action: full human action set - tap/long-press/swipe/type/keys, app launch/install/uninstall,
  calls/SMS (approval-gated), settings, files, URLs, multi-step tasks, scheduled tasks.
- Memory: facts + episodes per user, per-app learned flows.
- Safety: Sensitivity gate (Auto/Notify/Approve), NeedUser for OTP/fingerprint/CAPTCHA/payments,
  visible working indicator + STOP, full audit log, per-app allow/deny lists.
Android shell (apps/android/): Accessibility + Device Owner + MediaProjection + ForegroundService, JNI to Rust.
Desktop/remote mode: same Rust core drives a phone over ADB (developer / fleet use).
Distribution model: user installs the app on their own phone, grants Accessibility + Device Owner
once during onboarding; sensitive actions always ask first by default.
