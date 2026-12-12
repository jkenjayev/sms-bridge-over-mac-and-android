package uz.bellissimo.smsbridge

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothGattServer
import android.bluetooth.BluetoothGattServerCallback
import android.bluetooth.BluetoothGattService
import android.bluetooth.BluetoothStatusCodes
import android.bluetooth.BluetoothManager
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.ParcelUuid
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.withTimeoutOrNull
import java.lang.ref.WeakReference
import java.util.UUID
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit

/**
 * Bluetooth LE link, phone side. The phone is the GATT peripheral and the Mac is the central:
 * the Mac writes frames to RX, the phone sends frames by notifying TX, and the Mac reads TAG first
 * to check it is talking to its own phone. Frames are split into chunks ([BleChunks]).
 *
 * Nothing secret crosses this link in the clear: frames are end-to-end encrypted, the tag is a
 * keyed hash of the pairing token and says nothing about the key. Another device that connects
 * can only waste airtime, and only one central is accepted at a time.
 */
@SuppressLint("MissingPermission") // checked in [hasPermission] before anything starts
class BleLink(private val context: Context, private val tag: ByteArray) {

    companion object {
        val SERVICE: UUID = UUID.fromString("5b7d0001-9c1e-4a52-8f3a-6d2b0c0e5a10")
        val RX: UUID = UUID.fromString("5b7d0002-9c1e-4a52-8f3a-6d2b0c0e5a10")
        val TX: UUID = UUID.fromString("5b7d0003-9c1e-4a52-8f3a-6d2b0c0e5a10")
        val TAG: UUID = UUID.fromString("5b7d0004-9c1e-4a52-8f3a-6d2b0c0e5a10")
        private val CCCD: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
        private const val NOTIFY_TIMEOUT_MS = 3_000L

        /**
         * The one Bluetooth session allowed at a time. Android keeps a single GATT database per
         * phone, so two sessions (say, one from before a re-pair and a new one) would both show
         * our service; the Mac could read the old tag and turn the phone away as "paired with a
         * different Mac". Opening a session closes any older one first.
         */
        // Weak, so a finished session (and the service context it holds) can be collected.
        private var current: WeakReference<BleLink>? = null

        @Synchronized private fun claim(link: BleLink) {
            current?.get()?.takeIf { it !== link }?.close()
            current = WeakReference(link)
        }

        @Synchronized private fun release(link: BleLink) {
            if (current?.get() === link) current = null
        }

        fun requiredPermissions(): Array<String> =
            if (Build.VERSION.SDK_INT >= 31) {
                arrayOf(Manifest.permission.BLUETOOTH_ADVERTISE, Manifest.permission.BLUETOOTH_CONNECT)
            } else {
                emptyArray() // BLUETOOTH and BLUETOOTH_ADMIN are install-time permissions below Android 12
            }

        fun hasPermission(context: Context): Boolean =
            requiredPermissions().all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

        fun isSupported(context: Context): Boolean =
            context.packageManager.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE)
    }

    private val manager = context.getSystemService(BluetoothManager::class.java)
    private val reassembler = BleChunks.Reassembler()
    private val outgoing = LinkedBlockingQueue<ByteArray>()
    private val notifySlot = Semaphore(0)
    private var server: BluetoothGattServer? = null
    private var txCharacteristic: BluetoothGattCharacteristic? = null
    @Volatile private var central: BluetoothDevice? = null
    @Volatile private var subscribed = false
    @Volatile private var payload = BleChunks.MIN_PAYLOAD
    @Volatile private var closed = false
    private val ready = CompletableDeferred<Boolean>()
    private val gone = CompletableDeferred<Unit>()
    private var sender: Thread? = null

    /** Called for each complete frame from the Mac. */
    var onFrame: (ByteArray) -> Unit = {}

    private val advertiseCallback = object : AdvertiseCallback() {
        override fun onStartFailure(errorCode: Int) { ready.complete(false) }
    }

    private val callback = object : BluetoothGattServerCallback() {
        override fun onConnectionStateChange(device: BluetoothDevice, status: Int, newState: Int) {
            if (newState == android.bluetooth.BluetoothProfile.STATE_CONNECTED) {
                if (central != null && central?.address != device.address) {
                    server?.cancelConnection(device) // one Mac at a time
                    return
                }
                central = device
            } else if (central?.address == device.address) {
                central = null
                subscribed = false
                gone.complete(Unit)
            }
        }

        override fun onMtuChanged(device: BluetoothDevice, mtu: Int) {
            payload = (mtu - 3).coerceAtLeast(BleChunks.MIN_PAYLOAD)
        }

        override fun onCharacteristicReadRequest(
            device: BluetoothDevice, requestId: Int, offset: Int, characteristic: BluetoothGattCharacteristic,
        ) {
            if (characteristic.uuid == TAG && offset <= tag.size) {
                server?.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, offset, tag.copyOfRange(offset, tag.size))
            } else {
                server?.sendResponse(device, requestId, BluetoothGatt.GATT_READ_NOT_PERMITTED, offset, null)
            }
        }

        override fun onCharacteristicWriteRequest(
            device: BluetoothDevice, requestId: Int, characteristic: BluetoothGattCharacteristic,
            preparedWrite: Boolean, responseNeeded: Boolean, offset: Int, value: ByteArray?,
        ) {
            val ok = characteristic.uuid == RX && device.address == central?.address && !preparedWrite && value != null
            if (ok) reassembler.push(value!!)?.let(onFrame)
            if (responseNeeded) {
                server?.sendResponse(
                    device, requestId,
                    if (ok) BluetoothGatt.GATT_SUCCESS else BluetoothGatt.GATT_WRITE_NOT_PERMITTED, offset, null,
                )
            }
        }

        override fun onDescriptorWriteRequest(
            device: BluetoothDevice, requestId: Int, descriptor: BluetoothGattDescriptor,
            preparedWrite: Boolean, responseNeeded: Boolean, offset: Int, value: ByteArray?,
        ) {
            val enable = value?.contentEquals(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE) == true
            val ok = descriptor.uuid == CCCD && device.address == central?.address
            if (ok) {
                subscribed = enable
                if (enable) ready.complete(true)
            }
            if (responseNeeded) {
                server?.sendResponse(device, requestId, if (ok) BluetoothGatt.GATT_SUCCESS else BluetoothGatt.GATT_WRITE_NOT_PERMITTED, offset, null)
            }
        }

        override fun onNotificationSent(device: BluetoothDevice, status: Int) {
            notifySlot.release()
        }
    }

    /** Starts advertising and waits for the Mac to connect and subscribe. False on timeout or failure. */
    suspend fun open(timeoutMs: Long): Boolean {
        val adapter = manager?.adapter
        if (adapter == null || !adapter.isEnabled || !isSupported(context) || !hasPermission(context)) return false
        val advertiser = adapter.bluetoothLeAdvertiser ?: return false
        if (closed) return false
        claim(this)
        val gatt = manager.openGattServer(context, callback) ?: return false
        server = gatt

        val tx = BluetoothGattCharacteristic(TX, BluetoothGattCharacteristic.PROPERTY_NOTIFY, 0).apply {
            addDescriptor(BluetoothGattDescriptor(CCCD, BluetoothGattDescriptor.PERMISSION_READ or BluetoothGattDescriptor.PERMISSION_WRITE))
        }
        txCharacteristic = tx
        val rx = BluetoothGattCharacteristic(RX, BluetoothGattCharacteristic.PROPERTY_WRITE, BluetoothGattCharacteristic.PERMISSION_WRITE)
        val tagCharacteristic = BluetoothGattCharacteristic(TAG, BluetoothGattCharacteristic.PROPERTY_READ, BluetoothGattCharacteristic.PERMISSION_READ)
        gatt.addService(BluetoothGattService(SERVICE, BluetoothGattService.SERVICE_TYPE_PRIMARY).apply {
            addCharacteristic(rx); addCharacteristic(tx); addCharacteristic(tagCharacteristic)
        })

        advertiser.startAdvertising(
            AdvertiseSettings.Builder()
                .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_BALANCED)
                .setConnectable(true)
                .setTimeout(0)
                .build(),
            AdvertiseData.Builder().setIncludeDeviceName(false).addServiceUuid(ParcelUuid(SERVICE)).build(),
            advertiseCallback,
        )
        val connected = withTimeoutOrNull(timeoutMs) { ready.await() } == true
        if (connected) startSender() else close()
        return connected
    }

    /** Queues a frame; false if the link is closed. Frames go out in order on a worker thread. */
    fun send(frame: ByteArray): Boolean {
        if (closed || !subscribed) return false
        return outgoing.offer(frame)
    }

    suspend fun awaitClosed() = gone.await()

    fun close() {
        if (closed) return
        closed = true
        runCatching { manager?.adapter?.bluetoothLeAdvertiser?.stopAdvertising(advertiseCallback) }
        runCatching { central?.let { server?.cancelConnection(it) } }
        // Remove the service from the phone's GATT database at once, not whenever close() gets to it.
        runCatching { server?.clearServices() }
        runCatching { server?.close() }
        release(this)
        sender?.interrupt()
        gone.complete(Unit)
        ready.complete(false)
    }

    private fun startSender() {
        sender = Thread {
            try {
                while (!closed) {
                    val frame = outgoing.poll(500, TimeUnit.MILLISECONDS) ?: continue
                    for (chunk in BleChunks.split(frame, payload)) {
                        if (!notify(chunk)) { close(); return@Thread }
                    }
                }
            } catch (_: InterruptedException) {
                // closing
            }
        }.apply { isDaemon = true; name = "ble-sender"; start() }
    }

    /** Sends one notification and waits until the stack has taken it. */
    private fun notify(chunk: ByteArray): Boolean {
        val device = central ?: return false
        val characteristic = txCharacteristic ?: return false
        val gatt = server ?: return false
        notifySlot.drainPermits()
        val accepted = if (Build.VERSION.SDK_INT >= 33) {
            gatt.notifyCharacteristicChanged(device, characteristic, false, chunk) == BluetoothStatusCodes.SUCCESS
        } else {
            @Suppress("DEPRECATION")
            run {
                characteristic.value = chunk
                gatt.notifyCharacteristicChanged(device, characteristic, false)
            }
        }
        return accepted && notifySlot.tryAcquire(NOTIFY_TIMEOUT_MS, TimeUnit.MILLISECONDS)
    }
}
