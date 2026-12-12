"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { connectionView, pairingView, composePlaceholder, formatCountdown, SLOW_MS, STUCK_MS } = require("./status.js");

const NOW = 1_800_000_000_000;
const paired = (extra) => ({ paired: true, phone_name: "Galaxy", mode: "wifi", link: "offline", phase: "connecting", since_ms: NOW, ...extra });

test("connected shows the link without a spinner", () => {
  const v = connectionView(paired({ phase: "connected", link: "usb" }), NOW);
  assert.equal(v.title, "Connected over USB");
  assert.equal(v.tone, "ok");
  assert.equal(v.busy, false);
  assert.match(v.detail, /^Since /);
});

test("connecting spins and names the selected link", () => {
  const v = connectionView(paired({ mode: "bluetooth" }), NOW + 1000);
  assert.equal(v.title, "Connecting to Galaxy…");
  assert.equal(v.detail, "Looking over Bluetooth");
  assert.equal(v.busy, true);
  assert.equal(v.tone, "busy");
});

test("after a while it says what to check, then turns into a warning", () => {
  const slow = connectionView(paired(), NOW + SLOW_MS + 1);
  assert.equal(slow.title, "Still looking for Galaxy…");
  assert.match(slow.detail, /set to Wi-Fi/);
  assert.equal(slow.tone, "busy");
  const stuck = connectionView(paired(), NOW + STUCK_MS * 3);
  assert.equal(stuck.title, "Can't reach Galaxy for 3 min");
  assert.equal(stuck.tone, "warn");
});

test("a hint from the Mac (for example adb missing) is shown as the detail", () => {
  const v = connectionView(paired({ hint: "Install adb" }), NOW);
  assert.equal(v.detail, "Install adb");
  assert.equal(v.tone, "warn");
});

test("pairing steps: waiting with countdown, phone found, expired", () => {
  const waiting = pairingView({ pairing: true, phase: "waiting_for_scan", pairing_expires_ms: NOW + 581_000 }, NOW);
  assert.equal(waiting.busy, true);
  assert.equal(waiting.countdown, "Code expires in 9:41");
  const found = pairingView({ pairing: true, phase: "pairing", pairing_expires_ms: NOW + 1000 }, NOW);
  assert.equal(found.text, "Phone found. Finishing pairing…");
  const expired = pairingView({ pairing: true, phase: "waiting_for_scan", pairing_expires_ms: NOW - 1 }, NOW);
  assert.equal(expired.expired, true);
  assert.equal(pairingView({ pairing: false, phase: "unpaired" }, NOW).expired, true);
});

test("countdown and placeholder", () => {
  assert.equal(formatCountdown(0), "0:00");
  assert.equal(formatCountdown(-5000), "0:00");
  assert.equal(formatCountdown(61_001), "1:02");
  assert.equal(composePlaceholder({ phase: "connected" }), "Text message");
  assert.equal(composePlaceholder({ phase: "connecting" }), "Waiting for the phone to reconnect…");
});
