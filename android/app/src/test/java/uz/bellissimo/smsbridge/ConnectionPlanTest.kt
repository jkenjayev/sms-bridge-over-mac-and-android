package uz.bellissimo.smsbridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ConnectionPlanTest {
    private fun plan(selected: LinkMode, lanHost: String? = null, relay: String = "") =
        ConnectionPlan.attempts(selected, lanHost, 48484, 48484, "tag123", relay, "pid456")

    private fun labels(p: List<ConnectionPlan.Attempt>) = p.map { it.label }

    @Test fun selectedWifiGoesFirstThenUsbThenRelay() {
        val attempts = plan(LinkMode.WIFI, lanHost = "192.168.1.5", relay = "wss://relay.example")
        assertEquals(listOf("Wi-Fi", "USB", "relay"), labels(attempts))
        assertEquals("ws://192.168.1.5:48484/ws/tag123", attempts[0].url)
        assertEquals("wss://relay.example/ws/pid456?role=phone", attempts[2].url)
    }

    @Test fun selectedUsbGoesFirstThenWifi() {
        val attempts = plan(LinkMode.USB, lanHost = "192.168.1.5")
        assertEquals(listOf("USB", "Wi-Fi"), labels(attempts))
        assertEquals("ws://127.0.0.1:48484/ws/tag123", attempts[0].url)
    }

    @Test fun wifiNotFoundIsSkippedButUsbStillTried() {
        assertEquals(listOf("USB"), labels(plan(LinkMode.WIFI)))
    }

    @Test fun bluetoothOnlyWhenSelectedAndHasNoUrl() {
        val selected = plan(LinkMode.BLUETOOTH, lanHost = "10.0.0.2", relay = "wss://r.example")
        assertEquals(listOf("Bluetooth", "Wi-Fi", "USB", "relay"), labels(selected))
        assertNull(selected[0].url)
        for (mode in listOf(LinkMode.WIFI, LinkMode.USB)) {
            assertFalse("Bluetooth must not be a fallback", labels(plan(mode, "10.0.0.2", "wss://r.example")).contains("Bluetooth"))
        }
    }

    @Test fun noRelayMeansNoRelayAttempt() {
        for (mode in LinkMode.entries) assertFalse(labels(plan(mode, "10.0.0.2")).contains("relay"))
    }

    @Test fun directLinksAreWifiAndUsbOnly() {
        assertTrue(ConnectionPlan.isDirect("Wi-Fi"))
        assertTrue(ConnectionPlan.isDirect("USB"))
        assertFalse(ConnectionPlan.isDirect("Bluetooth"))
        assertFalse(ConnectionPlan.isDirect("relay"))
    }

    @Test fun linkModeParsingDefaultsToWifi() {
        assertEquals(LinkMode.BLUETOOTH, LinkMode.parse("bluetooth"))
        assertEquals(LinkMode.USB, LinkMode.parse("usb"))
        assertEquals(LinkMode.WIFI, LinkMode.parse(null))
        assertEquals(LinkMode.WIFI, LinkMode.parse("carrier-pigeon"))
    }

    @Test fun rememberedWifiAddressIsTriedWhenMdnsHasNotAnswered() {
        val attempts = ConnectionPlan.attempts(LinkMode.WIFI, null, 48484, 48484, "tag123", "", "pid456", cachedHost = "192.168.1.7")
        assertEquals(listOf("Wi-Fi", "USB"), labels(attempts))
        assertEquals("ws://192.168.1.7:48484/ws/tag123", attempts[0].url)
        assertEquals("192.168.1.7", attempts[0].host)
    }

    @Test fun rememberedAddressIsSkippedWhenMdnsFoundTheSameOne() {
        val same = ConnectionPlan.attempts(LinkMode.WIFI, "10.0.0.2", 48484, 48484, "t", "", "p", cachedHost = "10.0.0.2")
        assertEquals(listOf("Wi-Fi", "USB"), labels(same))
        val moved = ConnectionPlan.attempts(LinkMode.WIFI, "10.0.0.2", 48484, 48484, "t", "", "p", cachedHost = "10.0.0.9")
        assertEquals(listOf("ws://10.0.0.2:48484/ws/t", "ws://10.0.0.9:48484/ws/t", "ws://127.0.0.1:48484/ws/t"), moved.map { it.url })
    }

    @Test fun prioritiesFollowTheOrderAndTheRelayStartsLater() {
        val attempts = plan(LinkMode.USB, lanHost = "10.0.0.2", relay = "wss://r.example")
        assertEquals(listOf(0, 1, 2), attempts.map { it.priority })
        assertEquals(listOf(0L, 0L, ConnectionPlan.RELAY_HEAD_START_MS), attempts.map { it.startDelayMs })
        assertEquals(ConnectionPlan.DIRECT_TIMEOUT_MS, attempts[0].timeoutMs)
        assertEquals(ConnectionPlan.RELAY_TIMEOUT_MS, attempts[2].timeoutMs)
    }

    @Test fun selectedLinkGetsTheLongerGraceButBluetoothIsNotWaitedFor() {
        val attempts = plan(LinkMode.USB, lanHost = "10.0.0.2")
        assertEquals(ConnectionPlan.SELECTED_GRACE_MS, ConnectionPlan.graceMs(attempts[0], LinkMode.USB))
        assertEquals(ConnectionPlan.OTHER_GRACE_MS, ConnectionPlan.graceMs(attempts[1], LinkMode.USB))
        // Bluetooth takes seconds; the open link is used at once and Bluetooth takes over later.
        val ble = plan(LinkMode.BLUETOOTH)[0]
        assertEquals(ConnectionPlan.OTHER_GRACE_MS, ConnectionPlan.graceMs(ble, LinkMode.BLUETOOTH))
        assertTrue(ConnectionPlan.FIRST_UPGRADE_CHECK_MS < ConnectionPlan.UPGRADE_CHECK_MS)
    }

    @Test fun upgradesOnlyToBetterKindsOfLink() {
        val all = plan(LinkMode.WIFI, lanHost = "10.0.0.2", relay = "wss://r.example")
        assertEquals(listOf("Wi-Fi", "USB"), labels(ConnectionPlan.better(all, "relay", LinkMode.WIFI)))
        assertEquals(listOf("Wi-Fi"), labels(ConnectionPlan.better(all, "USB", LinkMode.WIFI)))
        assertTrue(ConnectionPlan.better(all, "Wi-Fi", LinkMode.WIFI).isEmpty())
        val usbFirst = plan(LinkMode.USB, lanHost = "10.0.0.2")
        assertEquals(listOf("USB"), labels(ConnectionPlan.better(usbFirst, "Wi-Fi", LinkMode.USB)))
        val ble = plan(LinkMode.BLUETOOTH, lanHost = "10.0.0.2")
        assertEquals(listOf("Bluetooth"), labels(ConnectionPlan.better(ble, "Wi-Fi", LinkMode.BLUETOOTH)))
    }

    @Test fun retryDelayMatchesTheMacSide() {
        assertEquals(1_000L, ConnectionPlan.retryDelayMs(0, 0))
        assertEquals(2_000L, ConnectionPlan.retryDelayMs(1, 0))
        assertEquals(8_000L, ConnectionPlan.retryDelayMs(3, 0))
        assertEquals(15_000L, ConnectionPlan.retryDelayMs(4, 0))
        assertEquals(15_000L, ConnectionPlan.retryDelayMs(Int.MAX_VALUE, 0))
        assertEquals(1_250L, ConnectionPlan.retryDelayMs(0, 1000))
        assertEquals(1_250L, ConnectionPlan.retryDelayMs(0, 99_999))
        assertEquals(18_750L, ConnectionPlan.retryDelayMs(9, 1000))
    }
}
