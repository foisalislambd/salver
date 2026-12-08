package dev.salver.app

/**
 * Kotlin side of the Rust bridge (packages/android-bridge, protocol v1).
 * Loads libagent_android_bridge.so — built with cargo-ndk for each ABI and
 * dropped into app/src/main/jniLibs/<abi>/ (see apps/android/README.md).
 * All messages are JSON; see the Rust crate's handle_message for the ops.
 */
object NativeBridge {
    @Volatile private var loaded = false

    fun ensureLoaded(): Boolean {
        if (loaded) return true
        synchronized(this) {
            if (loaded) return true
            return try {
                System.loadLibrary("agent_android_bridge")
                loaded = true
                true
            } catch (_: UnsatisfiedLinkError) {
                false
            }
        }
    }

    external fun handleMessage(json: String): String
    external fun protocolVersion(): Int
}
