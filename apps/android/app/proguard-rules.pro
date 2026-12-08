# JNI looks methods up by their Java names. R8 must not rename or remove them.
-keepclasseswithmembernames class dev.salver.app.NativeBridge {
    native <methods>;
}

# The accessibility service, notification listener, and device admin are
# instantiated by the system from the manifest.
-keep class dev.salver.app.AgentAccessibilityService { *; }
-keep class dev.salver.app.AgentNotificationListener { *; }
-keep class dev.salver.app.AgentDeviceAdmin { *; }
-keep class dev.salver.app.AgentForegroundService { *; }
