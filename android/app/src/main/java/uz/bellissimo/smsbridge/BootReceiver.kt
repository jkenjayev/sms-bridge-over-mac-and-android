package uz.bellissimo.smsbridge

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED && SecureStore(context).load() != null) {
            BridgeService.ensureRunning(context)
        }
    }
}
