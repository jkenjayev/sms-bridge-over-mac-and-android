// What to tell the user, while a call rings, about where the voice will be. Pure function, no
// DOM, so both the main window and the call banner use the same wording and it can be tested.
"use strict";

(function (root) {
  // `voice` is the status from the Rust side: { address, link, prefer, ... } or null.
  // Returns { note, warn, answerLabel }. `warn` means: the user chose "Calls on this Mac",
  // but Bluetooth hands-free is not connected, so answering puts the voice on the phone.
  function answerAdvice(voice) {
    const configured = Boolean(voice && voice.address);
    const ready = Boolean(voice && voice.link === "connected");
    if (ready && voice.prefer === "mac") {
      return { note: "Answer to talk on this Mac", warn: false, answerLabel: "Answer" };
    }
    if (configured && voice && voice.prefer === "mac") {
      return {
        note: "Mac audio not ready: voice on phone",
        warn: true,
        answerLabel: "Answer on phone",
      };
    }
    return { note: "Voice stays on your phone", warn: false, answerLabel: "Answer" };
  }

  const api = { answerAdvice };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.VoiceNote = api;
})(typeof window !== "undefined" ? window : globalThis);
