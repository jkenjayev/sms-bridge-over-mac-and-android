package uz.bellissimo.smsbridge

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** One screen: connection status, link choice (Wi-Fi, USB, Bluetooth), pairing and permissions. */
class MainActivity : ComponentActivity() {
    private lateinit var store: SecureStore
    private lateinit var statusDot: View
    private lateinit var statusText: TextView
    private lateinit var statusSpinner: ProgressBar
    private lateinit var statusDetail: TextView
    private lateinit var retryButton: TextView
    private lateinit var linkHint: TextView
    private lateinit var permissionText: TextView
    private lateinit var pairButton: Button
    private lateinit var unpairButton: Button
    private val linkButtons = mutableMapOf<LinkMode, Button>()

    private val ink = Color.parseColor("#14213D")
    private val muted = Color.parseColor("#5B6475")
    private val brand = Color.parseColor("#D62828")
    private val surface = Color.parseColor("#F6F7F9")
    private val ok = Color.parseColor("#2E9E5B")
    private val warn = Color.parseColor("#E09F1F")

    private val required = buildList {
        add(Manifest.permission.RECEIVE_SMS)
        add(Manifest.permission.SEND_SMS)
        add(Manifest.permission.READ_CONTACTS)
        addAll(CallControl.PERMISSIONS)
        if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
    }.toTypedArray()

    private val permissionLauncher = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        render()
    }

    private val scanLauncher = registerForActivityResult(ScanContract()) { result ->
        val text = result.contents ?: return@registerForActivityResult
        try {
            val qr = PairingQr.parse(text)
            store.save(
                StoredPairing(
                    pid = qr.pid,
                    macPublic = qr.macPublic,
                    token = qr.token,
                    phoneSecret = BridgeCrypto.generateSecret(),
                    relayUrl = qr.relayUrl,
                    port = qr.port,
                    macName = qr.macName,
                    confirmed = false,
                ),
            )
            BridgeService.stop(this)
            BridgeService.ensureRunning(this)
        } catch (e: Exception) {
            Toast.makeText(this, e.message ?: "Couldn't read that code", Toast.LENGTH_LONG).show()
        }
        render()
    }

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    private fun rounded(color: Int, radiusDp: Int = 14, strokeColor: Int? = null) = GradientDrawable().apply {
        setColor(color)
        cornerRadius = dp(radiusDp).toFloat()
        strokeColor?.let { setStroke(dp(1), it) }
    }

    private fun card(vararg children: View) = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        background = rounded(surface, 16)
        setPadding(dp(16), dp(14), dp(16), dp(14))
        children.forEach(::addView)
        layoutParams = LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(12) }
    }

    private fun label(text: String, size: Float = 14f, color: Int = ink, bold: Boolean = false) = TextView(this).apply {
        this.text = text
        textSize = size
        setTextColor(color)
        if (bold) setTypeface(typeface, Typeface.BOLD)
    }

    private fun actionButton(text: String, primary: Boolean, onClick: () -> Unit) = Button(this).apply {
        this.text = text
        isAllCaps = false
        textSize = 15f
        setTextColor(if (primary) Color.WHITE else ink)
        background = if (primary) rounded(brand, 12) else rounded(Color.WHITE, 12, Color.parseColor("#D5D9E0"))
        stateListAnimator = null
        setOnClickListener { onClick() }
        layoutParams = LinearLayout.LayoutParams(-1, dp(48)).apply { topMargin = dp(8) }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        store = SecureStore(this)
        BridgeService.loadLink(this)

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(36), dp(20), dp(24))
        }
        root.addView(label("SMS Bridge", 26f, ink, bold = true))
        root.addView(label("Your texts and verification codes, on your Mac.", 14f, muted).apply { setPadding(0, dp(2), 0, dp(16)) })

        // Status card: a dot when settled, a spinner while connecting or pairing.
        statusDot = View(this).apply { layoutParams = LinearLayout.LayoutParams(dp(10), dp(10)).apply { rightMargin = dp(18); topMargin = dp(6) } }
        statusSpinner = ProgressBar(this).apply {
            isIndeterminate = true
            indeterminateTintList = android.content.res.ColorStateList.valueOf(warn)
            layoutParams = LinearLayout.LayoutParams(dp(18), dp(18)).apply { rightMargin = dp(10); topMargin = dp(2) }
            visibility = View.GONE
        }
        statusText = label("", 16f, ink, bold = true).apply { layoutParams = LinearLayout.LayoutParams(0, -2, 1f) }
        val statusRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(statusDot); addView(statusSpinner); addView(statusText)
        }
        statusDetail = label("", 13f, muted).apply { setPadding(dp(28), dp(4), 0, 0) }
        retryButton = label("Try now", 14f, brand, bold = true).apply {
            setPadding(dp(28), dp(10), dp(12), dp(4))
            contentDescription = "Try to connect now"
            setOnClickListener {
                BridgeService.retryNow()
                Toast.makeText(this@MainActivity, "Trying to connect…", Toast.LENGTH_SHORT).show()
            }
            visibility = View.GONE
        }
        root.addView(card(statusRow, statusDetail, retryButton))

        // Link selector: exactly one of three, chosen here and on the Mac.
        val selector = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            LinkMode.entries.forEach { mode ->
                val b = Button(this@MainActivity).apply {
                    text = mode.label
                    isAllCaps = false
                    textSize = 14f
                    stateListAnimator = null
                    setOnClickListener { chooseLink(mode) }
                    layoutParams = LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginEnd = dp(6) }
                }
                linkButtons[mode] = b
                addView(b)
            }
        }
        linkHint = label("", 13f, muted).apply { setPadding(0, dp(8), 0, 0) }
        root.addView(card(label("Connection", 13f, muted, bold = true).apply { setPadding(0, 0, 0, dp(8)) }, selector, linkHint))

        // Permissions
        permissionText = label("", 14f, ink)
        root.addView(card(permissionText, actionButton("Allow SMS, contacts and calls", primary = false) { permissionLauncher.launch(required) }))

        pairButton = actionButton("Pair with Mac", primary = true) {
            scanLauncher.launch(
                ScanOptions()
                    .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                    .setPrompt("Scan the code shown on your Mac")
                    .setBeepEnabled(false)
                    .setOrientationLocked(false),
            )
        }
        root.addView(pairButton)
        root.addView(actionButton("Keep running in background", primary = false) {
            startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
        })
        unpairButton = actionButton("Unpair", primary = false) {
            BridgeService.stop(this)
            store.clear()
            render()
        }
        root.addView(unpairButton)
        root.addView(label(
            "To keep texts arriving on the Mac, set Battery to “Unrestricted” in App info. " +
                "If Android blocks the SMS permission, open App info, tap ⋮ and choose “Allow restricted settings”.",
            12f, muted,
        ).apply { setPadding(0, dp(16), 0, 0) })

        setContentView(ScrollView(this).apply { setBackgroundColor(Color.WHITE); addView(root) })

        lifecycleScope.launch { BridgeService.status.collect { render() } }
        lifecycleScope.launch { BridgeService.needsRepair.collect { render() } }
        lifecycleScope.launch { BridgeService.linkMode.collect { render() } }
        lifecycleScope.launch { BridgeService.state.collect { renderStatus() } }
        // The countdown and "since" line move on their own: redraw once a second while visible.
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (true) {
                    renderStatus()
                    delay(1_000)
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        if (store.load() != null) BridgeService.ensureRunning(this)
        render()
    }

    private fun chooseLink(mode: LinkMode) {
        BridgeService.selectLink(this, mode)
        if (mode == LinkMode.BLUETOOTH && !BleLink.hasPermission(this)) {
            permissionLauncher.launch(BleLink.requiredPermissions())
        }
        render()
    }

    private fun linkHintFor(mode: LinkMode): String = when (mode) {
        LinkMode.WIFI -> "Phone and Mac on the same Wi-Fi. Pick Wi-Fi on the Mac too."
        LinkMode.USB -> "Plug the phone into the Mac and turn on USB debugging. The Mac app sets up the rest."
        LinkMode.BLUETOOTH -> when {
            !BleLink.isSupported(this) -> "This phone doesn't support Bluetooth LE."
            !BleLink.hasPermission(this) -> "Allow the Bluetooth permission, then pick Bluetooth on the Mac too."
            else -> "Keep Bluetooth on. Pick Bluetooth on the Mac too."
        }
    } + " If it fails, the other links are tried as a fallback."

    private fun render() {
        val pairing = store.load()
        val text = if (pairing == null) "Not paired. Tap “Pair with Mac” and scan the code on your Mac." else BridgeService.status.value
        statusText.text = text
        renderStatus()
        val selected = BridgeService.linkMode.value
        linkButtons.forEach { (mode, b) ->
            val on = mode == selected
            b.setTextColor(if (on) Color.WHITE else ink)
            b.background = if (on) rounded(ink, 12) else rounded(Color.WHITE, 12, Color.parseColor("#D5D9E0"))
            b.isSelected = on
        }
        linkHint.text = linkHintFor(selected)
        val missing = required.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        permissionText.text = if (missing.isEmpty()) "Permissions: all granted" else "Still needed: " +
            missing.joinToString { it.substringAfterLast('.').lowercase().replace('_', ' ') }
        pairButton.text = when {
            pairing == null -> "Pair with Mac"
            BridgeService.needsRepair.value -> "Re-pair with Mac"
            else -> "Pair with a different Mac"
        }
        unpairButton.isEnabled = pairing != null
    }

    /** The dot or spinner, the detail line and "Try now". Cheap, so it runs every second. */
    private fun renderStatus() {
        if (!::statusText.isInitialized) return
        val state = if (store.load() == null) LinkState(LinkPhase.NOT_PAIRED) else BridgeService.state.value
        val view = StatusView.of(state, System.currentTimeMillis())
        statusSpinner.visibility = if (view.spinner) View.VISIBLE else View.GONE
        statusDot.visibility = if (view.spinner) View.GONE else View.VISIBLE
        statusDot.background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(
                when (view.tone) {
                    StatusView.Tone.OK -> ok
                    StatusView.Tone.WARN, StatusView.Tone.BUSY -> warn
                    StatusView.Tone.IDLE -> Color.parseColor("#9AA1AE")
                },
            )
        }
        statusDetail.text = view.detail
        statusDetail.visibility = if (view.detail.isEmpty()) View.GONE else View.VISIBLE
        retryButton.visibility = if (view.canRetryNow) View.VISIBLE else View.GONE
    }
}
