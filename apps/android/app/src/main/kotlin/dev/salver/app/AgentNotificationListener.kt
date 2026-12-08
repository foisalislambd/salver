package dev.salver.app

import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification

/**
 * Lets Salver perceive notifications (a perception channel in the core
 * design) — e.g. "reply when the delivery arrives". The user grants this in
 * Settings > Notifications > Device & app notifications. Salver only reads
 * notifications while it is running a task; the latest batch is kept in
 * memory for the agent loop and never persisted.
 */
class AgentNotificationListener : NotificationListenerService() {
    override fun onListenerConnected() { instance = this }
    override fun onListenerDisconnected() { if (instance === this) instance = null }
    override fun onDestroy() {
        if (instance === this) instance = null
        super.onDestroy()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification) {
        val extras = sbn.notification.extras
        val title = extras.getCharSequence("android.title")?.toString().orEmpty()
        val text = extras.getCharSequence("android.text")?.toString().orEmpty()
        synchronized(recent) {
            recent.add(0, Note(sbn.packageName, title, text, sbn.postTime))
            while (recent.size > 50) recent.removeAt(recent.lastIndex)
        }
    }

    data class Note(val pkg: String, val title: String, val text: String, val at: Long)

    companion object {
        @Volatile var instance: AgentNotificationListener? = null
            private set
        val recent: MutableList<Note> = mutableListOf()
    }
}
