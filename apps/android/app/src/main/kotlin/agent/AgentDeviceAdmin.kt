package agent
import android.app.admin.DeviceAdminReceiver
// Device Owner / Profile Owner entry point: app install/uninstall, lock, settings, kiosk policies.
class AgentDeviceAdmin : DeviceAdminReceiver()
