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
}
