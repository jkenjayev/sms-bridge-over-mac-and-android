package uz.bellissimo.smsbridge

import android.content.ClipboardManager
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Invisible screen that sends one piece of text to the Mac's clipboard, shows the result, and closes. */
abstract class SendToMacActivity : ComponentActivity() {
    private var sent = false

    protected fun send(text: CharSequence?) {
        if (sent) return
        sent = true
        lifecycleScope.launch {
            val outcome = withContext(Dispatchers.IO) { ClipBridge.send(text) }
            Toast.makeText(applicationContext, ClipBridge.message(outcome), Toast.LENGTH_SHORT).show()
            finish()
        }
    }
}

/**
 * Opened by the Quick Settings tile. Android lets only the app in front read the clipboard,
 * so this screen reads it as soon as it has focus. Not exported: only the tile starts it.
 */
class ClipboardToMacActivity : SendToMacActivity() {
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) return
        val clipboard = getSystemService(ClipboardManager::class.java)
        // Plain text only: coerceToText() could open content URIs from other apps.
        val text = clipboard?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text
        send(text)
    }
}

/** "SMS Bridge" in the Share menu for selected text. Only ACTION_SEND with text is accepted. */
class ShareToMacActivity : SendToMacActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent?.action == Intent.ACTION_SEND && intent.type == "text/plain") {
            send(intent.getCharSequenceExtra(Intent.EXTRA_TEXT))
        } else {
            finish()
        }
    }
}
