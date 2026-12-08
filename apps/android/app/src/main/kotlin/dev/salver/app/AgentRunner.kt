package dev.salver.app

import org.json.JSONArray
import org.json.JSONObject

/**
 * The on-device agent loop: perceive -> classify (Rust safety gate via the
 * bridge) -> approve if needed -> execute -> perceive again.
 *
 * A "flow" is a JSON array of protocol-v1 actions. Planning (scripted or
 * LLM) produces flows; this runner is the part that must never skip the
 * gate, so classification happens here for EVERY action, right before it
 * runs — not when the flow was created.
 *
 * If the Rust bridge library is not loaded, a local mirror of the core's
 * sensitivity table is used and anything above Auto still requires the
 * user's approval in person. Approval is synchronous from the runner's
 * (background) thread: [approver] blocks until the user decides.
 */
class AgentRunner(
    private val executor: ActionExecutor,
    private val approver: (actionJson: String) -> Boolean,
    private val log: (String) -> Unit,
) {
    /** Returns a human-readable outcome: Done / NeedUser / Failed summary. */
    fun runFlow(flowJson: String): String {
        val flow = try { JSONArray(flowJson) } catch (e: Exception) {
            return "Failed: flow is not a JSON array"
        }
        val a11y = AgentAccessibilityService.instance
            ?: return "NeedUser: accessibility service is not enabled"
        for (i in 0 until flow.length()) {
            val action = flow.getJSONObject(i)
            val type = action.optString("type")
            if (type == "done") return "Done: ${action.optString("summary", "flow complete")}"
            if (type == "need_user") return "NeedUser: ${action.optString("reason", "user input needed")}"

            // Perceive (also proves the previous action's effect is visible).
            val screen = a11y.uiTreeJson()
            log("step $i on screen (${screen.length} bytes): $type")

            when (val gate = classify(action)) {
                is Gate.Invalid -> return "Failed at step $i ($type): ${gate.error}"
                is Gate.Ok -> when (gate.sensitivity) {
                    "approve" -> {
                        if (!approver(action.toString())) {
                            log("step $i DENIED by user: $type")
                            return "NeedUser: approval denied for $type"
                        }
                    }
                    "notify" -> log("step $i NOTIFY: $type")
                }
            }
            val err = executor.execute(action.toString())
            if (err != null) return "Failed at step $i ($type): $err"
        }
        return "Done: flow finished"
    }

    private sealed class Gate {
        data class Ok(val sensitivity: String) : Gate()
        data class Invalid(val error: String) : Gate()
    }

    /**
     * Ask the Rust bridge, which also runs [agent_core::Action::validate].
     * A bridge error is a failed step — it must not fall through to "approve"
     * and then execute. Without the bridge, a local mirror of the same rules
     * still refuses unknown and malformed actions.
     */
    private fun classify(action: JSONObject): Gate {
        if (NativeBridge.ensureLoaded()) {
            try {
                val req = JSONObject().put("op", "classify").put("action", action).toString()
                val reply = JSONObject(NativeBridge.handleMessage(req))
                if (reply.has("error")) return Gate.Invalid(reply.getString("error"))
                return when (val sensitivity = reply.optString("sensitivity", "")) {
                    "auto", "notify", "approve" -> Gate.Ok(sensitivity)
                    else -> Gate.Invalid("bridge did not classify the action")
                }
            } catch (_: Exception) {
                // The library loaded but the reply was unusable. Fall through
                // to the local mirror rather than executing unclassified.
            }
        }
        localValidate(action)?.let { return Gate.Invalid(it) }
        val sensitivity = when (action.optString("type")) {
            "call", "send_sms", "install_apk", "uninstall_app", "delete_file" -> "approve"
            "set_setting" -> "notify"
            "tap", "long_press", "swipe", "type_text", "key", "launch_app", "open_url", "wait" -> "auto"
            else -> return Gate.Invalid("unknown action type")
        }
        return Gate.Ok(sensitivity)
    }

    /** Subset of agent-core `Action::validate`, used only when the .so is absent. */
    private fun localValidate(action: JSONObject): String? {
        fun coord(key: String): String? {
            if (!action.has(key)) return "missing $key"
            val v = action.optDouble(key, Double.NaN)
            if (!v.isFinite() || v < 0 || v > 100_000 || v != kotlin.math.floor(v)) {
                return "$key coordinate out of range"
            }
            return null
        }
        fun dur(key: String): String? {
            if (!action.has(key)) return "missing $key"
            val v = action.optLong(key, -1)
            return if (v < 0 || v > 600_000) "duration out of range" else null
        }
        fun pkg(): String? {
            val p = action.optString("package")
            val ok = p.length in 3..255 &&
                p.matches(Regex("^[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+$"))
            return if (ok) null else "bad package name"
        }
        fun phone(): String? {
            val number = action.optString("number")
            val digits = number.count { it.isDigit() }
            val ok = digits in 1..15 && number.length <= 32 &&
                number.all { it.isDigit() || it in "+#* " }
            return if (ok) null else "bad phone number"
        }
        return when (action.optString("type")) {
            "tap" -> coord("x") ?: coord("y")
            "long_press" -> coord("x") ?: coord("y") ?: dur("ms")
            "swipe" -> coord("x1") ?: coord("y1") ?: coord("x2") ?: coord("y2") ?: dur("ms")
            "wait" -> dur("ms")
            "type_text" -> if (action.optString("text").length > 10_000) "type text too long" else null
            "key" -> if (action.optString("name").matches(Regex("^[A-Z0-9_]{1,32}$"))) null else "bad key name"
            "launch_app", "uninstall_app" -> pkg()
            "open_url" -> {
                val url = action.optString("url")
                if ((url.startsWith("https://") || url.startsWith("http://")) &&
                    url.length <= 4096 && url.none { it.isWhitespace() || it.isISOControl() }
                ) null else "url must be http(s)"
            }
            "call" -> phone()
            "send_sms" -> phone() ?: if (action.optString("body").length > 2000) "sms body too long" else null
            "set_setting" -> {
                val key = action.optString("key")
                if (key.isNotEmpty() && key.length <= 128 && !key.startsWith('.') && !key.endsWith('.') &&
                    key.none { !(it.isLetterOrDigit() || it == '_' || it == '.') }
                ) null else "bad setting key"
            }
            "install_apk" -> {
                val path = action.optString("path")
                if (path.endsWith(".apk") && !path.startsWith("-") && path.split('/', '\\').none { it == ".." }) {
                    null
                } else "not an apk path"
            }
            "delete_file" -> {
                val path = action.optString("path")
                if (path.isNotEmpty() && path != "/" && path.trimEnd('/', '\\').isNotEmpty() &&
                    path.split('/', '\\').none { it == ".." }
                ) null else "refusing to delete"
            }
            else -> "unknown action type"
        }
    }
}
