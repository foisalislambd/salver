# Monorepo layout
One repo, one version, one lockfile - every product builds from the same core.
- apps/android/   - the Android phone app (Kotlin shell: Accessibility, Device Owner, MediaProjection, foreground STOP UI). This is the mobile version.
- apps/cli/       - desktop CLI: drives a phone over ADB / runs mock + scripted flows.
- packages/core/  - agent-core: perceive -> plan -> safety -> act -> verify loop, actions, memory. Shared by every app.
- packages/android-bridge/ - Rust native library the Android app loads (JNI boundary, protocol v1).
- tools/          - shared build / provisioning / release scripts.
- docs/           - ARCHITECTURE.md, ROADMAP.md, this file.
Rules: apps may depend on packages, packages never depend on apps; core never depends on Android;
a change to core + the app that uses it lands in ONE commit/PR; `cargo test` at the root tests everything.
