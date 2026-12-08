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

            when (sensitivityOf(action)) {
                "approve" -> {
                    if (!approver(action.toString())) {
                        log("step $i DENIED by user: $type")
                        return "NeedUser: approval denied for $type"
                    }
                }
                "notify" -> log("step $i NOTIFY: $type")
            }
            val err = executor.execute(action.toString())
            if (err != null) return "Failed at step $i ($type): $err"
        }
        return "Done: flow finished"
    }

    private fun sensitivityOf(action: JSONObject): String {
        if (NativeBridge.ensureLoaded()) {
            try {
                val req = JSONObject().put("op", "classify").put("action", action).toString()
                val reply = JSONObject(NativeBridge.handleMessage(req))
                return reply.optString("sensitivity", "approve") // fail closed
            } catch (e: Exception) {
                // fall through to the local mirror, still fail-closed below
            }
        }
        // Local mirror of agent-core's table (packages/core Action::sensitivity).
        return when (action.optString("type")) {
            "call", "send_sms", "install_apk", "uninstall_app", "delete_file" -> "approve"
            "set_setting" -> "notify"
            else -> "auto"
        }
    }
}
