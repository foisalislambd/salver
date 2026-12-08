package dev.salver.app
import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.Intent
import android.graphics.Path
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
// The hands of the agent: reads the UI tree and performs gestures exactly like a human finger.
class AgentAccessibilityService : AccessibilityService() {
    override fun onServiceConnected() { instance = this }
    override fun onUnbind(intent: Intent?): Boolean {
        if (instance === this) instance = null
        return super.onUnbind(intent)
    }
    override fun onDestroy() { if (instance === this) instance = null; super.onDestroy() }
    override fun onAccessibilityEvent(e: AccessibilityEvent?) {}
    override fun onInterrupt() {}
    fun tap(x: Float, y: Float): Boolean {
        val p = Path().apply { moveTo(x, y) }
        return dispatchAndWait(GestureDescription.StrokeDescription(p, 0, 60), 2_000)
    }
    fun swipe(x1: Float, y1: Float, x2: Float, y2: Float, ms: Long): Boolean {
        // StrokeDescription rejects a zero/negative duration. Android also
        // rejects strokes longer than about a minute, so clamp both ends.
        val dur = ms.coerceIn(1, 60_000)
        val p = Path().apply { moveTo(x1, y1); lineTo(x2, y2) }
        return dispatchAndWait(GestureDescription.StrokeDescription(p, 0, dur), dur + 2_000)
    }
    fun typeFocused(text: String): Boolean {
        val root = rootInActiveWindow ?: return false
        try {
            val f = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) ?: return false
            try {
                val args = android.os.Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) }
                return f.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)
            } finally { f.recycle() }
        } finally { root.recycle() }
    }

    private fun dispatchAndWait(stroke: GestureDescription.StrokeDescription, timeoutMs: Long): Boolean {
        val latch = CountDownLatch(1)
        val ok = AtomicBoolean(false)
        val gesture = GestureDescription.Builder().addStroke(stroke).build()
        val dispatched = dispatchGesture(gesture, object : GestureResultCallback() {
            override fun onCompleted(gestureDescription: GestureDescription?) {
                ok.set(true)
                latch.countDown()
            }
            override fun onCancelled(gestureDescription: GestureDescription?) {
                latch.countDown()
            }
        }, null)
        if (!dispatched) return false
        latch.await(timeoutMs, TimeUnit.MILLISECONDS)
        return ok.get()
    }
    fun uiTree(): AccessibilityNodeInfo? = rootInActiveWindow

    /**
     * Serialize the active window's UI tree to the bridge protocol v1 JSON
     * shape consumed by the Rust core:
     * {"text","desc","class","package","clickable","editable","bounds":[l,t,r,b],"children":[...]}
     * Depth is capped (the core also caps at 256) to keep the IPC payload sane.
     */
    fun uiTreeJson(maxDepth: Int = 64): String {
        val root = rootInActiveWindow ?: return "{}"
        val sb = StringBuilder()
        try { appendNode(sb, root, 0, maxDepth) } finally { root.recycle() }
        return sb.toString()
    }

    private fun appendNode(sb: StringBuilder, n: AccessibilityNodeInfo, depth: Int, maxDepth: Int) {
        val b = android.graphics.Rect()
        n.getBoundsInScreen(b)
        sb.append('{')
        field(sb, "text", n.text?.toString()); sb.append(',')
        field(sb, "desc", n.contentDescription?.toString()); sb.append(',')
        field(sb, "class", n.className?.toString()); sb.append(',')
        field(sb, "package", n.packageName?.toString()); sb.append(',')
        sb.append("\"clickable\":").append(n.isClickable).append(',')
        sb.append("\"editable\":").append(n.isEditable).append(',')
        sb.append("\"bounds\":[").append(b.left).append(',').append(b.top).append(',')
            .append(b.right).append(',').append(b.bottom).append(']')
        if (depth < maxDepth && n.childCount > 0) {
            sb.append(",\"children\":[")
            var first = true
            for (i in 0 until n.childCount) {
                val c = n.getChild(i) ?: continue
                if (!first) sb.append(',')
                first = false
                try { appendNode(sb, c, depth + 1, maxDepth) } finally { c.recycle() }
            }
            sb.append(']')
        }
        sb.append('}')
    }

    private fun field(sb: StringBuilder, name: String, value: String?) {
        sb.append('"').append(name).append("\":")
        if (value == null) { sb.append("null"); return }
        sb.append('"')
        for (ch in value) {
            when (ch) {
                '"' -> sb.append("\\\"")
                '\\' -> sb.append("\\\\")
                '\n' -> sb.append("\\n")
                '\r' -> sb.append("\\r")
                '\t' -> sb.append("\\t")
                else -> if (ch < ' ') sb.append(String.format("\\u%04x", ch.code)) else sb.append(ch)
            }
        }
        sb.append('"')
    }

    /** Long-press at a point (core action: long_press). */
    fun longPress(x: Float, y: Float, ms: Long): Boolean {
        val dur = ms.coerceIn(1, 60_000)
        val p = Path().apply { moveTo(x, y) }
        return dispatchAndWait(GestureDescription.StrokeDescription(p, 0, dur), dur + 2_000)
    }

    /** Global keys (core action: key): BACK, HOME, RECENTS, NOTIFICATIONS... */
    fun key(name: String): Boolean = when (name) {
        "BACK" -> performGlobalAction(GLOBAL_ACTION_BACK)
        "HOME" -> performGlobalAction(GLOBAL_ACTION_HOME)
        "RECENTS" -> performGlobalAction(GLOBAL_ACTION_RECENTS)
        "NOTIFICATIONS" -> performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS)
        "QUICK_SETTINGS" -> performGlobalAction(GLOBAL_ACTION_QUICK_SETTINGS)
        "POWER" -> performGlobalAction(GLOBAL_ACTION_POWER_DIALOG)
        else -> false
    }

    companion object {
        @Volatile var instance: AgentAccessibilityService? = null
            private set
    }
}
