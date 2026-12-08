# Android shell

Thin Kotlin layer only for Android permissions/APIs the Rust core cannot own:
AccessibilityService (see + touch), MediaProjection (screenshot), DeviceAdminReceiver
(Device Owner: install, settings, lock), ForegroundService (lifetime + STOP UI),
NotificationListener (read/respond notifications), Call/SMS via system intents/APIs
with the Rust safety gate in front. Rust core is loaded as a native library (JNI).

## Layout

- `settings.gradle.kts`, `build.gradle.kts`, `gradle.properties` — project scaffold
  (AGP 8.5.2, Kotlin 2.0.20, compileSdk/targetSdk 34, minSdk 26, JDK 17).
- `app/src/main/AndroidManifest.xml` — launcher activity, accessibility service,
  foreground service, device-admin receiver.
- `app/src/main/kotlin/dev/salver/app/` — MainActivity (control panel),
  AgentAccessibilityService (UI tree -> protocol JSON, gestures, keys, typing),
  AgentForegroundService (working notification + STOP), AgentDeviceAdmin, ScreenCapture.
- `app/src/main/res/` — accessibility + device-admin policy XML, strings.

## Build

Requires JDK 17 + Android SDK (platform 34, build-tools 34):

```bash
cd apps/android
./gradlew assembleDebug
```

The Rust bridge (`packages/android-bridge`) is wired in as a JNI library in
Phase 2; until then the shell builds and runs standalone, and the core logic
is exercised by the Rust workspace tests.
