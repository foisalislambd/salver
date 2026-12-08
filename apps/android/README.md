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

**On GitHub (the normal path):** the `Android APK` workflow builds the debug
APK on every change and uploads it as a run artifact; every Release attaches
the same APK as `salver-v<version>.apk`. Users just download and install it.

**Locally:** JDK 17 + Android SDK (platform 34, build-tools 34) + Gradle 8.7:

```bash
cd apps/android
./gradlew assembleDebug   # APK at app/build/outputs/apk/debug/app-debug.apk
./gradlew lint
```

`versionName` is the first line of the repo's `VERSION.md`. The app asks
for `CALL_PHONE`, `SEND_SMS` and (Android 13+) `POST_NOTIFICATIONS` at
startup. Screen capture is a `mediaProjection` foreground service so it
can run on Android 14. Release minify stays off; `proguard-rules.pro`
keeps the JNI entry points for when it is turned on.

The Rust bridge (`packages/android-bridge`) ships as a JNI library: build it
per ABI with cargo-ndk into `app/src/main/jniLibs/<abi>/libagent_android_bridge.so`.
Without the .so the app still builds and runs; `NativeBridge.ensureLoaded()`
reports false and the shell falls back to direct executor calls.
