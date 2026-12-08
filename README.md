# Salver

**Your phone, at your service.**

Salver is an AI agent that operates your Android phone the way you do — by looking at the screen, tapping, swiping, typing, opening apps, changing settings, sending messages and finishing multi-step tasks — while you stay in control of anything that matters.

> Named for the *salver*: the tray a butler presents things on. You ask; Salver does the work and brings back the result.

---

## What it does

Give Salver a goal in plain language — *"open Settings and turn on Wi-Fi"*, *"reply to that message"*, *"book the usual ride"* — and it works through the same loop a person does:

```
perceive ──► plan ──► safety gate ──► act ──► verify ──► (repeat until done)
```

1. **Perceive** — reads the live UI tree (Accessibility), with screenshot + OCR/vision as a fallback for canvas apps, games and images.
2. **Plan** — a planner decides the next step. An LLM planner sits behind a small `Planner` trait; a deterministic `ScriptedPlanner` covers flows and tests.
3. **Safety gate** — every action is classified before it runs:
   - `Auto` — ordinary taps, swipes, typing, app launches.
   - `Notify` — things you should know about as they happen, e.g. changing a system setting.
   - `Approve` — calls, SMS, installing/uninstalling apps, deleting files: **never run without your explicit approval**.
   - `NeedUser` — OTPs, fingerprints, CAPTCHAs and payment confirmations always come back to you.
4. **Act** — gestures and input are performed exactly like a human finger.
5. **Verify** — the next perception pass confirms the action actually worked; a full audit log records every step, including denied ones.

## Design principles

- **Rust core, thin shell.** All intelligence lives in a platform-independent Rust core. The Android app is a thin Kotlin shell that only owns the permissions and APIs Rust cannot: Accessibility, Device Owner, MediaProjection, foreground service.
- **Powerful, but the user is the boss.** A visible *"agent is working"* indicator and a STOP control are always available. Sensitive actions ask first — by default, forever.
- **Honest by construction.** An action that was not approved is never executed and never logged as if it happened.
- **One core, every surface.** The same core drives the on-device app and a desktop CLI (ADB mode for developers and fleets).

## Monorepo layout

```
salver/
├── apps/
│   ├── android/            # the phone app — Kotlin shell over the Rust core
│   │   └── app/src/main/kotlin/agent/
│   │       ├── AgentAccessibilityService.kt   # eyes + hands: UI tree, gestures, typing
│   │       ├── AgentDeviceAdmin.kt            # Device Owner entry point
│   │       ├── AgentForegroundService.kt      # lifetime, working indicator, STOP
│   │       └── ScreenCapture.kt               # MediaProjection screenshots
│   └── cli/                # desktop CLI — mock/scripted demos, ADB mode later
├── packages/
│   ├── core/               # agent-core: the brain (loop, actions, safety, memory)
│   └── android-bridge/     # native library the Android app loads (JNI boundary, protocol v1)
├── tools/                  # shared build / provisioning / release scripts
└── docs/
    ├── ARCHITECTURE.md
    ├── MONOREPO.md         # layout + dependency rules
    └── ROADMAP.md
```

Dependency rules: apps may depend on packages; packages never depend on apps; the core never depends on Android. See [docs/MONOREPO.md](docs/MONOREPO.md).

## The action set

`Tap` · `LongPress` · `Swipe` · `TypeText` · `Key` (BACK/HOME/ENTER/RECENTS…) · `LaunchApp` · `OpenUrl` · `Call` *(approve)* · `SendSms` *(approve)* · `SetSetting` *(notify)* · `InstallApk` *(approve)* · `UninstallApp` *(approve)* · `DeleteFile` *(approve)* · `Wait` · `Done` · `NeedUser`

## Getting started

Requirements: a stable Rust toolchain. That's all for the core and the demo.

```bash
# run every test in the workspace
cargo test

# run the demo: a scripted flow on a mock device
cargo run -p agent-cli
# → Done("demo flow complete")
```

The Android app additionally needs JDK 17 + the Android SDK. A Gradle project now wraps the shell in `apps/android/` (AGP 8.5.2, Kotlin 2.0.20, compileSdk 34); see [apps/android/README.md](apps/android/README.md). The JNI wiring of the Rust bridge is the remaining Phase 2 step — see the roadmap for exactly what is done and what is not.

## Status & roadmap

| Phase | Scope | Status |
|---|---|---|
| 1 | Rust core loop, safety gate, mock/scripted runs, Android shell skeleton | ✅ Done |
| 2 | On-device JNI bridge, real UI-tree perception, gesture execution, STOP UI, audit log | In progress — protocol v1, UI-tree JSON, gestures/keys, STOP UI, Gradle scaffold and JNI entry points done; verified APK build in progress |
| 3 | LLM planner, OCR/vision fallback, notifications, calls/SMS/settings/file tools | Mostly done — planner + redaction + executors + notification listener + screen capture in; on-device OCR wiring remains |
| 4 | Device Owner provisioning, app install/uninstall, multi-step task engine, scheduled tasks, learned per-app flows | Partial — task queue, learned flows and install/uninstall executors in; Device Owner provisioning remains |
| 5 | Public-user hardening: onboarding, permission explanations, per-app controls, on-device redaction of password/OTP screens, beta on real devices | Partial — deny lists, redaction and control panel in; guided onboarding + beta remain |

Current state: workspace tests **24/24 green** (16 core + 8 bridge). The core has action validation, per-app deny lists, a scheduled/repeating task queue, learned per-app flows, an LLM planner (bring your own key — see `agent-cli llm`) and privacy redaction of OTP/password text before anything leaves the device. The Android shell has a Gradle project, JNI bridge entry points, a full action executor, notification listener and screen capture. The APK build is being verified on this machine; a real-device run is still ahead.

Details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · [docs/ROADMAP.md](docs/ROADMAP.md)

## Install (for users)

1. Open the [latest Release](https://github.com/foisalislambd/salver/releases/latest) and download **`salver-v<version>.apk`**.
2. Open the downloaded file and allow "install from this source" when Android asks — the APK is built by GitHub Actions from this repo's source.
3. Open Salver, start the agent, then grant Accessibility (and optionally notification access / device admin) from the buttons in the app — Salver never enables anything itself.

## Releasing

Releases are driven by **[VERSION.md](VERSION.md)** at the repo root — it is the single source of truth:

- Bump the version in `VERSION.md` to a number **higher** than the latest release and merge to `main` → the release workflow tags `v<version>`, creates a GitHub Release with generated notes, and attaches the built CLI tarball (and the debug APK when the Gradle wrapper is present).
- Same or lower number → the workflow runs, decides there is nothing to do, and releases nothing.

`tools/check-release.sh` runs the same comparison locally.

## Distribution model

Salver is built for end users running it on **their own phones**: install the app, grant Accessibility + Device Owner once during onboarding, and the agent works for you — asking first whenever an action is sensitive.

## License

Apache-2.0. See [LICENSE](LICENSE).
