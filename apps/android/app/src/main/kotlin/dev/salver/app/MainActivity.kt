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
            text = "Run demo flow (open Settings, tap Wi-Fi row)"
            setOnClickListener { runDemoFlow() }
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
        val dpm = getSystemService(android.app.admin.DevicePolicyManager::class.java)
        val owner = dpm?.isDeviceOwnerApp(packageName) == true
        val bridge = NativeBridge.ensureLoaded()
        status.text = buildString {
            append("Salver\n")
            append(if (running) "Agent service: running\n" else "Agent service: stopped\n")
            append(if (a11y) "Accessibility: connected\n" else "Accessibility: not enabled\n")
            append(if (owner) "Device owner: yes\n" else "Device owner: no\n")
            append(if (bridge) "Rust bridge: loaded (protocol v${NativeBridge.protocolVersion()})" else "Rust bridge: not loaded (fallback mode)")
        }
    }

    /**
     * Runs a small real flow through AgentRunner on a background thread:
     * launch Settings, perceive, tap the Wi-Fi row via the bridge's find op
     * coordinates (falls back to a fixed point when the bridge is absent).
     */
    private fun runDemoFlow() {
        AgentForegroundService.start(this)
        Thread {
            val a11y = AgentAccessibilityService.instance
            var tap = """{"type":"tap","x":540,"y":200}"""
            if (a11y != null && NativeBridge.ensureLoaded()) {
                try {
                    val screenJson = """{"package":"com.android.settings","root":${a11y.uiTreeJson()}}"""
                    val req = """{"op":"find","screen":$screenJson,"needle":"Wi-Fi"}"""
                    val reply = org.json.JSONObject(NativeBridge.handleMessage(req))
                    if (reply.optBoolean("found")) {
                        tap = """{"type":"tap","x":${reply.getInt("x")},"y":${reply.getInt("y")}}"""
                    }
                } catch (e: Exception) { /* keep fallback tap */ }
            }
            val flow = """[
                {"type":"launch_app","package":"com.android.settings"},
                {"type":"wait","ms":1200},
                $tap,
                {"type":"done","summary":"demo flow complete"}
            ]"""
            val runner = AgentRunner(
                executor = ActionExecutor(this),
                approver = { action -> askApproval(action) },
                log = { msg -> runOnUiThread { status.text = "Salver\n$msg" } },
            )
            val outcome = runner.runFlow(flow)
            runOnUiThread { status.text = "Salver\n$outcome"; refresh() }
        }.start()
    }

    /** Blocking approval prompt for the runner's background thread. */
    private fun askApproval(actionJson: String): Boolean {
        val latch = java.util.concurrent.CountDownLatch(1)
        val result = java.util.concurrent.atomic.AtomicBoolean(false)
        runOnUiThread {
            android.app.AlertDialog.Builder(this)
                .setTitle("Salver wants to do this:")
                .setMessage(actionJson)
                .setPositiveButton("Allow") { _, _ -> result.set(true); latch.countDown() }
                .setNegativeButton("Deny") { _, _ -> latch.countDown() }
                .setOnCancelListener { latch.countDown() }
                .show()
        }
        latch.await(60, java.util.concurrent.TimeUnit.SECONDS)
        return result.get()
    }

    companion object { const val REQ_CAPTURE = 42 }
}
