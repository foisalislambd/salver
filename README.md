# Salver — AI agent for your Android phone

**Salver** (named for the tray a butler presents things on) is a powerful AI agent that operates an Android phone like a human — for the phone's owner. You say the task; Salver carries it out and brings back the result.

One repo containing every app and shared package. Layout: see docs/MONOREPO.md.
- Mobile version: apps/android/ (Kotlin shell over the Rust core)
- Shared brain: packages/core/  |  Android native bridge: packages/android-bridge/  |  Desktop/ADB: apps/cli/
Run the demo: `cargo run -p agent-cli`  |  Test everything: `cargo test` (root)
Status: Phase 1 - core loop, safety gate, bridge protocol and tests green.
