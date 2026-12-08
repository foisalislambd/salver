package dev.salver.app

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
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
            capture?.onGranted(this, resultCode, data)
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
            text = getString(R.string.btn_start)
            setOnClickListener { AgentForegroundService.start(this@MainActivity); refresh() }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.btn_stop)
            setOnClickListener { AgentForegroundService.stop(this@MainActivity); refresh() }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.btn_demo)
            setOnClickListener { runDemoFlow() }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.btn_accessibility)
            setOnClickListener { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.btn_notifications)
            setOnClickListener { startActivity(Intent("android.settings.ACTION_NOTIFICATION_LISTENER_SETTINGS")) }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.btn_admin)
            setOnClickListener {
                val admin = android.content.ComponentName(this@MainActivity, AgentDeviceAdmin::class.java)
                startActivity(Intent(android.app.admin.DevicePolicyManager.ACTION_ADD_DEVICE_ADMIN)
                    .putExtra(android.app.admin.DevicePolicyManager.EXTRA_DEVICE_ADMIN, admin))
            }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.btn_capture)
            setOnClickListener {
                capture = ScreenCapture()
                @Suppress("DEPRECATION")
                startActivityForResult(capture!!.intent(this@MainActivity), REQ_CAPTURE)
            }
        })
        setContentView(layout)
        requestAgentPermissions()
        refresh()
    }

    private fun requestAgentPermissions() {
        val needed = mutableListOf<String>()
        if (checkSelfPermission(Manifest.permission.CALL_PHONE) != PackageManager.PERMISSION_GRANTED) {
            needed.add(Manifest.permission.CALL_PHONE)
        }
        if (checkSelfPermission(Manifest.permission.SEND_SMS) != PackageManager.PERMISSION_GRANTED) {
            needed.add(Manifest.permission.SEND_SMS)
        }
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            needed.add(Manifest.permission.POST_NOTIFICATIONS)
        }
        if (needed.isNotEmpty()) {
            requestPermissions(needed.toTypedArray(), REQ_PERMS)
        }
    }

    override fun onResume() { super.onResume(); refresh() }

    private fun refresh() {
        val running = AgentForegroundService.isRunning
        val a11y = AgentAccessibilityService.instance != null
        val dpm = getSystemService(android.app.admin.DevicePolicyManager::class.java)
        val owner = dpm?.isDeviceOwnerApp(packageName) == true
        val bridge = NativeBridge.ensureLoaded()
        val bridgeLine = if (bridge) {
            getString(R.string.status_bridge_loaded, NativeBridge.protocolVersion())
        } else {
            getString(R.string.status_bridge_missing)
        }
        status.text = listOf(
            getString(R.string.app_name),
            getString(if (running) R.string.status_service_running else R.string.status_service_stopped),
            getString(if (a11y) R.string.status_a11y_on else R.string.status_a11y_off),
            getString(if (owner) R.string.status_owner_yes else R.string.status_owner_no),
            bridgeLine,
        ).joinToString("\n")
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
                log = { msg -> runOnUiThread { status.text = getString(R.string.status_event, msg) } },
            )
            val outcome = runner.runFlow(flow)
            runOnUiThread {
                status.text = getString(R.string.status_event, outcome)
                refresh()
            }
        }.start()
    }

    /** Blocking approval prompt for the runner's background thread. */
    private fun askApproval(actionJson: String): Boolean {
        val latch = java.util.concurrent.CountDownLatch(1)
        val result = java.util.concurrent.atomic.AtomicBoolean(false)
        runOnUiThread {
            if (isFinishing || isDestroyed) {
                latch.countDown()
                return@runOnUiThread
            }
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

    companion object {
        const val REQ_CAPTURE = 42
        const val REQ_PERMS = 43
    }
}
