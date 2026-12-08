# Salver

[![Android APK](https://github.com/foisalislambd/salver/actions/workflows/android.yml/badge.svg)](https://github.com/foisalislambd/salver/actions/workflows/android.yml)
[![Release](https://github.com/foisalislambd/salver/actions/workflows/release.yml/badge.svg)](https://github.com/foisalislambd/salver/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/foisalislambd/salver)](https://github.com/foisalislambd/salver/releases/latest)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![npm](https://img.shields.io/npm/v/salver-mcp)](https://www.npmjs.com/package/salver-mcp)

**Your phone, at your service.**

📱 **[Download the latest APK](https://github.com/foisalislambd/salver/releases/latest)** — built by GitHub Actions from this source, ready to install.

Salver is an AI agent that operates your Android phone the way you do — by looking at the screen, tapping, swiping, typing, opening apps, changing settings, sending messages and finishing multi-step tasks — while you stay in control of anything that matters.

> Named for the *salver*: the tray a butler presents things on. You ask; Salver does the work and brings back the result.

---

## Easy guide — running in 5 minutes

No account, no sign-up, nothing to buy. Pick the way that fits you:

### Way 1 — Just the phone (easiest)

1. On your phone, open the [**latest release**](https://github.com/foisalislambd/salver/releases/latest) and download **`salver-v….apk`**.
2. Open the file → allow *"install from this source"* → **Install**.
3. Open **Salver** → tap **Start agent** → tap **Open Accessibility settings** → turn on **Salver agent**.
4. Done. Use **Run demo flow** to see it work; STOP is always one tap away in the notification.

### Way 2 — Your computer AI drives your phone (Claude / Cursor / …)

1. On the computer, install **Android platform-tools** (gives you `adb`) and connect the phone with a cable.
2. On the phone: Settings → About → tap **Build number** 7 times → back → **Developer options** → turn on **USB debugging** → tap **Allow** when the phone asks.
3. Add Salver to your AI app (Claude Desktop / Claude Code / Cursor config):
   ```json
   { "mcpServers": { "salver": { "command": "npx", "args": ["-y", "salver-mcp"] } } }
   ```
4. Restart the AI app and say: *"Open Settings on my phone and check if Wi-Fi is on."*
   That's it — the AI sees the screen and operates the phone through Salver.
   Sensitive things (calls, SMS, installs) do not run until a person approves
   them on the computer that is running Salver.

### Way 3 — Anything else (HTTP, ChatGPT, scripts)

```bash
npx -y salver-mcp --http 8930     # REST on 127.0.0.1; a bearer token is printed
npx -y salver-mcp perceive        # or one-shot commands from a terminal
```

Every way, with exact steps: **[docs/CONTROL.md](docs/CONTROL.md)**.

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
│   │   └── app/src/main/kotlin/dev/salver/app/
│   │       ├── MainActivity.kt                # control panel: start/stop, permission grants
│   │       ├── AgentAccessibilityService.kt   # eyes + hands: UI tree → JSON, gestures, keys, typing
│   │       ├── ActionExecutor.kt              # runs every protocol action (call, SMS, settings, files…)
│   │       ├── AgentForegroundService.kt      # lifetime, working indicator, STOP
│   │       ├── AgentNotificationListener.kt   # notification perception channel
│   │       ├── ScreenCapture.kt               # MediaProjection one-frame screenshots
│   │       ├── AgentDeviceAdmin.kt            # Device Owner entry point
│   │       └── NativeBridge.kt                # JNI handle to the Rust bridge
│   ├── cli/                # desktop CLI — scripted demo + LLM mode (`agent-cli llm`)
│   └── mcp-server/         # salver-mcp — MCP server: any desktop AI drives the phone over ADB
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

## Use Salver from anywhere — every way in

You already have an AI — ChatGPT, Claude, whatever you like. Salver doesn't
ask you to switch: **Salver is the medium, your AI is the driver.** Every
surface below passes through the same safety gate:

- **On the phone itself** — the APK, no computer (see Install).
- **MCP (stdio)** — Claude Desktop, Claude Code, Cursor: **[docs/MCP.md](docs/MCP.md)**.
- **HTTP API** — `salver-mcp --http`: REST `/call`, plus ready-made tool
  definitions for **OpenAI** and **Anthropic**, and an **OpenAPI** spec for
  **ChatGPT Actions**.
- **One-shot CLI** — `salver-mcp tap-text "Wi-Fi"`, scripts, other agents.
- **Whole-goal mode** — `salver_run_goal` plans with an LLM end-to-end.

The full map with setup for each way: **[docs/CONTROL.md](docs/CONTROL.md)**.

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

# plan with a real LLM (OpenAI-compatible endpoint, your own key):
SALVER_LLM_API_KEY=... cargo run -p agent-cli -- llm "tap the Wi-Fi row"
# optional: SALVER_LLM_ENDPOINT, SALVER_LLM_MODEL
```

The Android app is built **on GitHub** (JDK 17, AGP 8.5.2, Kotlin 2.0.20, compileSdk 34) — every change produces an APK artifact, and every release attaches one. Local builds work too; see [apps/android/README.md](apps/android/README.md).

## Status & roadmap

| Phase | Scope | Status |
|---|---|---|
| 1 | Rust core loop, safety gate, mock/scripted runs, Android shell skeleton | ✅ Done |
| 2 | On-device JNI bridge, real UI-tree perception, gesture execution, STOP UI, audit log | ✅ Done — protocol v1, UI-tree JSON, gestures/keys, STOP UI, JNI entry points, and the Rust .so is built in CI and bundled into the APK. On-device run is the remaining verification |
| 3 | LLM planner, OCR/vision fallback, notifications, calls/SMS/settings/file tools | Partial — planner, redaction, executors, notification listener, screen capture and ML Kit OCR are implemented. `AgentRunner` runs scripted flows from the UI tree; it does not yet merge OCR, screenshots or notifications into that loop |
| 4 | Device Owner provisioning, app install/uninstall, multi-step task engine, scheduled tasks, learned per-app flows | Partial — install/uninstall executors and provisioning docs are in, and the control panel shows device-owner status. `TaskQueue` and learned flows are core types with tests; nothing schedules or replays them yet, and the app does not call `DevicePolicyManager` |
| 5 | Public-user hardening: onboarding, permission explanations, per-app controls, on-device redaction of password/OTP screens, beta on real devices | Mostly done — deny lists are enforced for every sensitivity (not only Approve), redaction covers text that leaves the device, and approval dialogs are in. The phone UI does not edit deny lists yet (MCP reads `SALVER_BLOCK_PACKAGES` / `SALVER_BLOCK_SETTINGS`). Real-device beta remains |
| 6 | Every way in: MCP, HTTP API, ChatGPT Actions, OpenAI/Anthropic formats, one-shot CLI, npm distribution | ✅ Done — one `salver-mcp` binary. HTTP binds to `127.0.0.1`, requires a bearer token, and rejects browser `Origin` headers. Approve actions need a person at that computer (CLI `--yes`, or a yes/no prompt). npm downloads are checksum-verified |

Current state: workspace tests **46/46 green** (24 core + 11 bridge + 11 MCP server, including the ADB transport). The core validates actions before the gate, enforces per-app and per-setting deny lists on Auto and Notify as well as Approve, redacts OTP/password/card-shaped text in `visible_text()` (so MCP, HTTP and LLM prompts all see it), and keeps typed secrets out of planner history. The Android app asks for runtime permissions, classifies every on-device step through the bridge (and fails closed if classification errors), and builds an APK in CI with the Rust `.so` bundled. From a computer, an AI can drive the phone over ADB — MCP, HTTP, SDK formats or CLI ([docs/CONTROL.md](docs/CONTROL.md)). What is still not wired is listed in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#not-wired-yet). The real-device beta is still open.

Details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · [docs/ROADMAP.md](docs/ROADMAP.md)

## Install (for users)

1. Open the [latest Release](https://github.com/foisalislambd/salver/releases/latest) and download **`salver-v<version>.apk`**.
2. Open the downloaded file and allow "install from this source" when Android asks — the APK is built by GitHub Actions from this repo's source.
3. Open Salver, start the agent, then grant Accessibility (and optionally notification access / device admin) from the buttons in the app — Salver never enables anything itself.

## Releasing

Releases are driven by **[VERSION.md](VERSION.md)** at the repo root — it is the single source of truth:

- Bump the version in `VERSION.md` to a number **higher** than the latest release and merge to `main` → the release workflow runs the tests, tags `v<version>`, creates a GitHub Release with generated notes, and attaches the **APK** and the CLI tarball.
- Same or lower number → the workflow runs, decides there is nothing to do, and releases nothing.

`tools/check-release.sh` runs the same comparison locally.

## Distribution model

Salver is built for end users running it on **their own phones**: install the app, grant Accessibility + Device Owner once during onboarding, and the agent works for you — asking first whenever an action is sensitive.

## License

Apache-2.0. See [LICENSE](LICENSE).
