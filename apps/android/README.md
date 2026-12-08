# Android shell
Thin Kotlin layer only for Android permissions/APIs the Rust core cannot own:
AccessibilityService (see + touch), MediaProjection (screenshot), DeviceAdminReceiver
(Device Owner: install, settings, lock), ForegroundService (lifetime + STOP UI),
NotificationListener (read/respond notifications), Call/SMS via system intents/APIs
with the Rust safety gate in front. Rust core is loaded as a native library (JNI).
Build requires Android SDK/NDK - not available on the dev VM, verified separately on device.
