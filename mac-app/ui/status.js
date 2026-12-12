// What the window says about the connection and pairing. Pure functions, no DOM, so they can
// be tested with `node --test`. The Rust side sends `phase`, `link`, `since_ms`,
// `pairing_expires_ms` and an optional `hint` (see state.rs `Status`).
"use strict";

(function (root) {
  const LINK_NAMES = { wifi: "Wi-Fi", usb: "USB", bluetooth: "Bluetooth" };
  const CONNECTED = {
    wifi: "Connected over Wi-Fi",
    usb: "Connected over USB",
    bluetooth: "Connected over Bluetooth",
    relay: "Connected through relay",
  };
  /** After this long offline, the window stops just spinning and says what to check. */
  const SLOW_MS = 20_000;
  /** After this long offline, the state is shown as a problem rather than "in progress". */
  const STUCK_MS = 60_000;

  /** "9:05" for a remaining time; never negative. */
  function formatCountdown(ms) {
    const total = Math.max(0, Math.ceil(ms / 1000));
    const m = Math.floor(total / 60);
    const s = String(total % 60).padStart(2, "0");
    return `${m}:${s}`;
  }

  function clock(ms) {
    return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  }

  /**
   * The sidebar connection line. `tone` is "ok", "busy" (spinner) or "warn".
   * `detail` is a second, quieter line.
   */
  function connectionView(status, now) {
    const phone = status.phone_name || "the phone";
    const linkName = LINK_NAMES[status.mode] || "Wi-Fi";
    if (status.phase === "connected") {
      return {
        tone: "ok",
        busy: false,
        title: CONNECTED[status.link] || "Connected",
        detail: status.since_ms ? `Since ${clock(status.since_ms)}` : "",
      };
    }
    const waited = status.since_ms ? Math.max(0, now - status.since_ms) : 0;
    if (status.hint) {
      return { tone: "warn", busy: waited < STUCK_MS, title: `Connecting to ${phone}…`, detail: status.hint };
    }
    if (waited < SLOW_MS) {
      return { tone: "busy", busy: true, title: `Connecting to ${phone}…`, detail: `Looking over ${linkName}` };
    }
    return {
      tone: waited < STUCK_MS ? "busy" : "warn",
      busy: true,
      title: waited < STUCK_MS ? `Still looking for ${phone}…` : `Can't reach ${phone} for ${Math.floor(waited / 60_000)} min`,
      detail: `Open SMS Bridge on the phone and check it is set to ${linkName}. It keeps trying on its own.`,
    };
  }

  /** The line under the pairing QR code. */
  function pairingView(status, now) {
    const left = status.pairing_expires_ms ? status.pairing_expires_ms - now : 0;
    if (status.phase === "pairing") {
      return { busy: true, expired: false, text: "Phone found. Finishing pairing…", countdown: "" };
    }
    if (!status.pairing || left <= 0) {
      return { busy: false, expired: true, text: "This code has expired.", countdown: "" };
    }
    return {
      busy: true,
      expired: false,
      text: "Waiting for the phone to scan the code…",
      countdown: `Code expires in ${formatCountdown(left)}`,
    };
  }

  /** The message box placeholder; replies only work while the phone is connected. */
  function composePlaceholder(status) {
    return status.phase === "connected" ? "Text message" : "Waiting for the phone to reconnect…";
  }

  const api = { connectionView, pairingView, composePlaceholder, formatCountdown, SLOW_MS, STUCK_MS };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.ConnectionStatus = api;
})(typeof window !== "undefined" ? window : globalThis);
