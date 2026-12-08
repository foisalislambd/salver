# Device Owner provisioning

Device Owner is Salver's strongest mode (silent app install/uninstall, settings
control, lock, kiosk policies). It is **optional** — Salver works with plain
Accessibility too — and Android only allows it on a fresh or factory-reset
device with no accounts added yet. That is Android's rule, not Salver's.

## Option A — adb (developer / test devices)

With USB debugging on and the APK installed:

```bash
adb shell dpm set-device-owner dev.salver.app/.AgentDeviceAdmin
```

Success prints `Success: Device owner set to package dev.salver.app`.
Remove it again with:

```bash
adb shell dpm remove-active-admin dev.salver.app/.AgentDeviceAdmin
```

## Option B — QR code (managed setup)

During the Android setup wizard, tap the welcome screen 6 times and scan a QR
code whose payload is:

```json
{
  "android.app.extra.PROVISIONING_DEVICE_ADMIN_COMPONENT_NAME": "dev.salver.app/.AgentDeviceAdmin",
  "android.app.extra.PROVISIONING_DEVICE_ADMIN_PACKAGE_DOWNLOAD_LOCATION": "https://github.com/foisalislambd/salver/releases/download/v0.5.1/salver-v0.5.1.apk",
  "android.app.extra.PROVISIONING_LEAVE_ALL_SYSTEM_APPS_ENABLED": true,
  "android.app.extra.PROVISIONING_SKIP_ENCRYPTION": false
}
```

The download URL must be the exact release APK, not the releases HTML page.
On some Android versions a package checksum is also required:
`android.app.extra.PROVISIONING_DEVICE_ADMIN_PACKAGE_CHECKSUM`
(URL-safe base64 of the APK's SHA-256).

Device-admin policies requested by the app are lock-only. Salver does not
request password reset or lock-screen watching, and it does not call
`DevicePolicyManager` itself after enrollment.

## Check status

Open Salver — the control panel's status block shows `Device owner: yes/no`,
plus Accessibility, agent-service and Rust-bridge status, all in one place.
