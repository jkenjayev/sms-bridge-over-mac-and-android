package uz.bellissimo.smsbridge

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.net.Inet4Address
import java.util.concurrent.Executors

data class LanEndpoint(val host: String, val port: Int)

/**
 * Finds the paired Mac on the local network via mDNS (_smsbridge._tcp), matching
 * the "tag" TXT record derived from the pairing token.
 */
class LanDiscovery(context: Context, private val expectedTag: String) {
    private val nsd = context.getSystemService(NsdManager::class.java)
    private val _endpoint = MutableStateFlow<LanEndpoint?>(null)
    val endpoint: StateFlow<LanEndpoint?> = _endpoint
    private var matchedName: String? = null
    private val resolveExecutor = Executors.newSingleThreadExecutor()
    private var running = false

    private val discovery = object : NsdManager.DiscoveryListener {
        override fun onDiscoveryStarted(serviceType: String) {}
        override fun onDiscoveryStopped(serviceType: String) {}
        override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) { running = false }
        override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
        override fun onServiceFound(info: NsdServiceInfo) {
            resolveExecutor.execute { resolve(info) }
        }
        override fun onServiceLost(info: NsdServiceInfo) {
            if (info.serviceName == matchedName) {
                matchedName = null
                _endpoint.value = null
            }
        }
    }

    fun start() {
        if (running) return
        running = true
        nsd.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, discovery)
    }

    fun stop() {
        if (!running) return
        running = false
        runCatching { nsd.stopServiceDiscovery(discovery) }
        _endpoint.value = null
    }

    /** Resolves one service at a time (older Android allows only one resolve in flight). */
    @Suppress("DEPRECATION")
    private fun resolve(info: NsdServiceInfo) {
        val lock = Object()
        var done = false
        nsd.resolveService(info, object : NsdManager.ResolveListener {
            override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) = finish()
            override fun onServiceResolved(resolved: NsdServiceInfo) {
                val tag = resolved.attributes["tag"]?.let { String(it) }
                if (tag != null && BridgeCrypto.constantTimeEquals(tag.toByteArray(), expectedTag.toByteArray())) {
                    hostOf(resolved)?.let { host ->
                        matchedName = resolved.serviceName
                        _endpoint.value = LanEndpoint(host, resolved.port)
                    }
                }
                finish()
            }
            fun finish() = synchronized(lock) { done = true; lock.notifyAll() }
        })
        synchronized(lock) { if (!done) lock.wait(5_000) }
    }

    @Suppress("DEPRECATION")
    private fun hostOf(info: NsdServiceInfo): String? {
        val addresses = if (Build.VERSION.SDK_INT >= 34) info.hostAddresses else listOfNotNull(info.host)
        // Prefer IPv4: IPv6 link-local addresses need a scope id that URLs handle poorly.
        return (addresses.firstOrNull { it is Inet4Address } ?: addresses.firstOrNull())?.hostAddress?.let {
            if (it.contains(':')) "[${it.substringBefore('%')}]" else it
        }
    }

    private companion object {
        const val SERVICE_TYPE = "_smsbridge._tcp"
    }
}
