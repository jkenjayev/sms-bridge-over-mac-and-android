package uz.bellissimo.smsbridge

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.telecom.TelecomManager

/**
 * Answers, declines, ends and places calls for the Mac. Only call control is handled here:
 * the voice always stays on the phone. Returns null on success or a short reason.
 */
class CallControl(private val context: Context) {
    private val telecom = context.getSystemService(TelecomManager::class.java)

    private fun has(permission: String) = context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

    @Suppress("MissingPermission")
    fun answer(): String? {
        if (!has(Manifest.permission.ANSWER_PHONE_CALLS)) return "permission"
        return runCatching { telecom.acceptRingingCall() }.fold({ null }, { it.javaClass.simpleName })
    }

    /** Ends the active call or rejects a ringing one. */
    @Suppress("MissingPermission", "DEPRECATION")
    fun hangup(): String? {
        if (!has(Manifest.permission.ANSWER_PHONE_CALLS)) return "permission"
        return runCatching { if (telecom.endCall()) null else "failed" }.getOrElse { it.javaClass.simpleName }
    }

    @Suppress("MissingPermission")
    fun dial(number: String): String? {
        if (!NUMBER.matches(number)) return "invalid number"
        if (!has(Manifest.permission.CALL_PHONE)) return "permission"
        return runCatching { telecom.placeCall(Uri.fromParts("tel", number, null), null) }
            .fold({ null }, { it.javaClass.simpleName })
    }

    companion object {
        val NUMBER = Regex("^\\+?[0-9]{3,20}$")
        val PERMISSIONS = arrayOf(
            Manifest.permission.READ_PHONE_STATE,
            Manifest.permission.READ_CALL_LOG,
            Manifest.permission.ANSWER_PHONE_CALLS,
            Manifest.permission.CALL_PHONE,
        )
    }
}
