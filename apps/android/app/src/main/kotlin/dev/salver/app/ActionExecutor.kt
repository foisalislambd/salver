package dev.salver.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.telephony.SmsManager
import org.json.JSONObject
import java.io.File

/**
 * Executes ONE protocol-v1 action JSON object on the device.
 *
 * The Rust core has already validated the action and run it through the
 * safety gate (Approve actions only reach here after the user approved).
 * Returns null on success, or an error string — errors are reported back to
 * the core as a failed step, never silently swallowed.
 */
class ActionExecutor(private val ctx: Context) {

    fun execute(actionJson: String): String? {
        val a = try { JSONObject(actionJson) } catch (e: Exception) { return "bad action json: ${e.message}" }
        val a11y = AgentAccessibilityService.instance
        return try {
            when (a.getString("type")) {
                "tap" -> need(a11y) { it.tap(a.getDouble("x").toFloat(), a.getDouble("y").toFloat()) }
                "long_press" -> need(a11y) { it.longPress(a.getDouble("x").toFloat(), a.getDouble("y").toFloat(), a.getLong("ms")) }
                "swipe" -> need(a11y) {
                    it.swipe(a.getDouble("x1").toFloat(), a.getDouble("y1").toFloat(),
                             a.getDouble("x2").toFloat(), a.getDouble("y2").toFloat(), a.getLong("ms"))
                }
                "type_text" -> need(a11y) { it.typeFocused(a.getString("text")) }
                "key" -> {
                    if (a11y == null) "accessibility service not enabled"
                    else if (a11y.key(a.getString("name"))) null else "unknown key: ${a.getString("name")}"
                }
                "launch_app" -> {
                    val pkg = a.getString("package")
                    val intent = ctx.packageManager.getLaunchIntentForPackage(pkg)
                    if (intent == null) "app not installed: $pkg"
                    else { ctx.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); null }
                }
                "open_url" -> {
                    ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(a.getString("url")))
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); null
                }
                "call" -> {
                    // Approve-gated in the core; CALL_PHONE permission required.
                    ctx.startActivity(Intent(Intent.ACTION_CALL, Uri.parse("tel:${a.getString("number")}"))
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); null
                }
                "send_sms" -> {
                    val sms = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                        ctx.getSystemService(SmsManager::class.java)
                    } else {
                        @Suppress("DEPRECATION") SmsManager.getDefault()
                    }
                    sms.sendTextMessage(a.getString("number"), null, a.getString("body"), null, null); null
                }
                "set_setting" -> setSetting(a.getString("key"), a.getString("value"))
                "install_apk" -> {
                    val uri = androidx.core.content.FileProvider.getUriForFile(
                        ctx, "${ctx.packageName}.files", File(a.getString("path")))
                    ctx.startActivity(Intent(Intent.ACTION_VIEW)
                        .setDataAndType(uri, "application/vnd.android.package-archive")
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)); null
                }
                "uninstall_app" -> {
                    ctx.startActivity(Intent(Intent.ACTION_DELETE, Uri.parse("package:${a.getString("package")}"))
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); null
                }
                "delete_file" -> {
                    val f = File(a.getString("path"))
                    if (f.exists() && f.delete()) null else "could not delete ${f.path}"
                }
                "wait" -> { Thread.sleep(a.getLong("ms")); null }
                "done", "need_user" -> null // terminal: handled by the agent loop, not executed
                else -> "unknown action type"
            }
        } catch (e: Exception) {
            "execute failed: ${e.message}"
        }
    }

    private inline fun need(a11y: AgentAccessibilityService?, block: (AgentAccessibilityService) -> Unit): String? {
        if (a11y == null) return "accessibility service not enabled"
        block(a11y)
        return null
    }

    /**
     * Settings the shell can actually change. Anything needing Device Owner
     * or WRITE_SETTINGS beyond this returns an error for the core to surface
     * (and Phase 4 wires the DevicePolicyManager paths).
     */
    private fun setSetting(key: String, value: String): String? = when (key) {
        "wifi", "bluetooth", "airplane_mode" -> {
            // Android no longer lets apps toggle radios directly; open the panel.
            val panel = when (key) {
                "wifi" -> Settings.Panel.ACTION_WIFI
                "bluetooth" -> Settings.ACTION_BLUETOOTH_SETTINGS
                else -> Settings.ACTION_AIRPLANE_MODE_SETTINGS
            }
            ctx.startActivity(Intent(panel).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            null
        }
        "brightness" -> {
            val v = value.toIntOrNull() ?: return "brightness needs an int value"
            val ok = Settings.System.putInt(ctx.contentResolver, Settings.System.SCREEN_BRIGHTNESS, v.coerceIn(0, 255))
            if (ok) null else "WRITE_SETTINGS not granted"
        }
        else -> "unsupported setting key: $key"
    }
}
