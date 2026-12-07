"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { answerAdvice } = require("./voicenote.js");

const phone = "aa-bb-cc-00-11-22";

test("ready and set to Mac: answer plays on the Mac, no warning", () => {
  const a = answerAdvice({ address: phone, link: "connected", prefer: "mac" });
  assert.equal(a.warn, false);
  assert.equal(a.answerLabel, "Answer");
  assert.match(a.note, /this Mac/);
});

test("set to Mac but not connected: warn and say the answer goes to the phone", () => {
  for (const link of ["off", "connecting"]) {
    const a = answerAdvice({ address: phone, link, prefer: "mac" });
    assert.equal(a.warn, true, link);
    assert.equal(a.answerLabel, "Answer on phone", link);
    assert.match(a.note, /not ready.*phone/);
  }
});

test("calls on phone is a choice, not a problem", () => {
  for (const link of ["off", "connected"]) {
    const a = answerAdvice({ address: phone, link, prefer: "phone" });
    assert.equal(a.warn, false, link);
    assert.equal(a.answerLabel, "Answer", link);
    assert.match(a.note, /phone/);
  }
});

test("not set up, or status not loaded yet: neutral, never a warning", () => {
  for (const voice of [null, undefined, {}, { address: null, link: "off", prefer: "mac" }]) {
    const a = answerAdvice(voice);
    assert.equal(a.warn, false);
    assert.equal(a.answerLabel, "Answer");
    assert.match(a.note, /phone/);
  }
});
