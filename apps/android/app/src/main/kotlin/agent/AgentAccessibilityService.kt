package agent
import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.graphics.Path
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
// The hands of the agent: reads the UI tree and performs gestures exactly like a human finger.
class AgentAccessibilityService : AccessibilityService() {
    override fun onAccessibilityEvent(e: AccessibilityEvent?) {}
    override fun onInterrupt() {}
    fun tap(x: Float, y: Float) {
        val p = Path().apply { moveTo(x, y) }
        dispatchGesture(GestureDescription.Builder().addStroke(GestureDescription.StrokeDescription(p, 0, 60)).build(), null, null)
    }
    fun swipe(x1: Float, y1: Float, x2: Float, y2: Float, ms: Long) {
        // StrokeDescription rejects a zero/negative duration; clamp it.
        val dur = ms.coerceAtLeast(1)
        val p = Path().apply { moveTo(x1, y1); lineTo(x2, y2) }
        dispatchGesture(GestureDescription.Builder().addStroke(GestureDescription.StrokeDescription(p, 0, dur)).build(), null, null)
    }
    fun typeFocused(text: String) {
        val root = rootInActiveWindow ?: return
        try {
            val f = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) ?: return
            try {
                val args = android.os.Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) }
                f.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)
            } finally { f.recycle() }
        } finally { root.recycle() }
    }
    fun uiTree(): AccessibilityNodeInfo? = rootInActiveWindow
}
