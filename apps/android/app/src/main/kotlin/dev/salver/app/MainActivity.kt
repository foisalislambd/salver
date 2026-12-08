package dev.salver.app

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView

/**
 * The user's control panel: status, start/stop, and the jump into system
 * Accessibility settings where Salver is granted its eyes and hands.
 * The agent never enables anything itself — the user does, here and in
 * system settings, exactly like the onboarding promises.
 */
class MainActivity : Activity() {
    private lateinit var status: TextView
    private var capture: ScreenCapture? = null

    @Deprecated("session grant flow")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_CAPTURE && resultCode == RESULT_OK && data != null) {
            capture?.onGranted(resultCode, data)
        }
        refresh()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(48, 64, 48, 48)
        }
        status = TextView(this).apply { textSize = 18f }
        layout.addView(status)
        layout.addView(Button(this).apply {
            text = "Start agent"
            setOnClickListener { AgentForegroundService.start(this@MainActivity); refresh() }
        })
        layout.addView(Button(this).apply {
            text = "STOP agent"
            setOnClickListener { AgentForegroundService.stop(this@MainActivity); refresh() }
        })
        layout.addView(Button(this).apply {
            text = "Open Accessibility settings"
            setOnClickListener { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
        })
        layout.addView(Button(this).apply {
            text = "Open notification access settings"
            setOnClickListener { startActivity(Intent("android.settings.ACTION_NOTIFICATION_LISTENER_SETTINGS")) }
        })
        layout.addView(Button(this).apply {
            text = "Enable device admin"
            setOnClickListener {
                val admin = android.content.ComponentName(this@MainActivity, AgentDeviceAdmin::class.java)
                startActivity(Intent(android.app.admin.DevicePolicyManager.ACTION_ADD_DEVICE_ADMIN)
                    .putExtra(android.app.admin.DevicePolicyManager.EXTRA_DEVICE_ADMIN, admin))
            }
        })
        layout.addView(Button(this).apply {
            text = "Grant screen capture (per session)"
            setOnClickListener {
                capture = ScreenCapture(this@MainActivity)
                @Suppress("DEPRECATION")
                startActivityForResult(capture!!.intent(), REQ_CAPTURE)
            }
        })
        setContentView(layout)
        refresh()
    }

    override fun onResume() { super.onResume(); refresh() }

    private fun refresh() {
        val running = AgentForegroundService.isRunning
        val a11y = AgentAccessibilityService.instance != null
        status.text = buildString {
            append("Salver\n")
            append(if (running) "Agent service: running\n" else "Agent service: stopped\n")
            append(if (a11y) "Accessibility: connected" else "Accessibility: not enabled")
        }
    }

    companion object { const val REQ_CAPTURE = 42 }
}
