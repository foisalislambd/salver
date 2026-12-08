package agent
import android.app.Service
import android.content.Intent
import android.os.IBinder
// Keeps the agent alive in background, hosts the Rust core via JNI, and shows the
// always-visible "agent is working" indicator + STOP button (user stays in control).
class AgentForegroundService : Service() { override fun onBind(i: Intent?): IBinder? = null }
