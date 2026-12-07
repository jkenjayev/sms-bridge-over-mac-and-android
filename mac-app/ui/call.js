// The small always-on-top banner for an incoming call. Text goes in with textContent only.
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

function initials(text) {
  const letters = String(text).replace(/[^\p{L}\p{N} ]/gu, "").trim().split(/\s+/).filter(Boolean);
  if (letters.length === 0) return "#";
  return letters.slice(0, 2).map((w) => Array.from(w)[0]).join("").toUpperCase();
}

let voice = null;

function renderNote() {
  const advice = window.VoiceNote.answerAdvice(voice);
  const note = document.getElementById("note");
  note.textContent = advice.note;
  note.classList.toggle("warn", advice.warn);
  const answer = document.getElementById("answer");
  answer.title = advice.answerLabel;
  answer.setAttribute("aria-label", advice.answerLabel);
}

function render(call) {
  if (!call) return;
  const who = call.contact_name || call.address || "Unknown number";
  document.getElementById("who").textContent = who;
  document.getElementById("avatar").textContent = call.contact_name ? initials(call.contact_name) : "#";
}

async function act(action) {
  try {
    await invoke("call_action", { action, address: null });
  } catch (_) {
    // The main window shows errors; this banner just closes when the call changes.
  }
}

document.getElementById("answer").addEventListener("click", () => act("answer"));
document.getElementById("decline").addEventListener("click", () => act("decline"));
listen("call", (event) => render(event.payload));
listen("voice", (event) => { voice = event.payload; renderNote(); });
invoke("voice_status").then((v) => { voice = v; renderNote(); }).catch(() => {});
invoke("current_call").then(render).catch(() => {});
