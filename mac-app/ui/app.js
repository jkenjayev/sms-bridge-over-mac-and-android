// SMS Bridge UI. Message text comes from other people's phones, so it is only ever
// inserted with textContent, never as HTML.
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const state = { messages: [], selected: null, status: null, call: null, hiddenCall: null, voice: null };


// The three links the user can choose. The relay is only an automatic fallback.
const modes = [
  { id: "wifi", label: "Wi-Fi", hint: "Phone and Mac on the same Wi-Fi network." },
  { id: "usb", label: "USB", hint: "Plug the phone in and allow USB debugging. This app sets up the rest." },
  { id: "bluetooth", label: "Bluetooth", hint: "Keep Bluetooth on, on both devices. Pick Bluetooth on the phone too." },
];

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function initials(text) {
  const words = String(text).trim().split(/\s+/).filter(Boolean);
  if (!words.length) return "?";
  const letters = /^[+\d]/.test(words[0]) ? "#" : words.slice(0, 2).map((w) => w[0].toUpperCase()).join("");
  return letters || "?";
}

function formatTime(ms) {
  const d = new Date(ms);
  const sameDay = d.toDateString() === new Date().toDateString();
  return sameDay
    ? d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    : d.toLocaleDateString([], { day: "numeric", month: "short" });
}

function showError(id, message) {
  const node = $(id);
  node.textContent = message || "";
  node.hidden = !message;
}

// ---------- status & views ----------

// ---------- connection picker ----------

function buildPickers() {
  for (const picker of document.querySelectorAll("[data-picker]")) {
    for (const mode of modes) {
      const button = el("button");
      button.type = "button";
      button.dataset.mode = mode.id;
      button.append(el("span", "label", mode.label));
      button.addEventListener("click", () => chooseMode(mode.id));
      picker.append(button);
    }
  }
}

async function chooseMode(id) {
  try {
    await invoke("set_link_mode", { mode: id });
  } catch (e) {
    showError(state.status?.paired ? "compose-error" : "pair-error", String(e));
  }
}

function renderPickers(status) {
  const mode = modes.find((m) => m.id === status.mode) || modes[0];
  for (const button of document.querySelectorAll("[data-picker] button")) {
    button.setAttribute("aria-pressed", String(button.dataset.mode === mode.id));
  }
  for (const hint of document.querySelectorAll("[data-link-hint]")) {
    hint.textContent = status.hint || mode.hint;
    hint.classList.toggle("problem", Boolean(status.hint));
  }
}

// ---------- latest code banner ----------

function latestCodeMessage() {
  for (let i = state.messages.length - 1; i >= 0; i--) {
    if (state.messages[i].direction === "in" && state.messages[i].otp) return state.messages[i];
  }
  return null;
}

function renderCodeBanner() {
  const message = latestCodeMessage();
  $("code-banner").hidden = !message;
  if (!message) return;
  $("code-banner-digits").textContent = message.otp;
  $("code-banner-from").textContent = message.contact_name || message.address;
  state.bannerMessageId = message.id;
}

$("code-banner-button").addEventListener("click", async (event) => {
  try {
    await invoke("copy_otp", { messageId: state.bannerMessageId });
    const button = event.currentTarget;
    button.dataset.copied = "true";
    setTimeout(() => delete button.dataset.copied, 2000);
  } catch (e) {
    showError("compose-error", String(e));
  }
});

function renderStatus(status) {
  state.status = status;
  renderPickers(status);
  $("pair-view").hidden = status.paired;
  $("chat-view").hidden = !status.paired;
  if (status.paired) {
    $("phone-name").textContent = status.phone_name || "Phone";
    renderConnection();
  } else if (!status.pairing && $("pair-qr-block").hidden) {
    $("pair-start").hidden = false;
  } else {
    renderPairing();
  }
  updateCompose();
}

// The connection line in the sidebar: a spinner while connecting, what to check when it takes long.
function renderConnection() {
  const status = state.status;
  if (!status?.paired) return;
  const view = ConnectionStatus.connectionView(status, Date.now());
  $("link-text").textContent = view.title;
  $("link-detail").textContent = view.detail;
  $("link-detail").classList.toggle("problem", view.tone === "warn");
  const dot = $("link-dot");
  dot.dataset.link = status.link;
  dot.dataset.tone = view.tone;
}

// The steps under the pairing code: waiting, phone found, expired with a way to get a new code.
function renderPairing() {
  const status = state.status;
  if (!status || status.paired || $("pair-qr-block").hidden) return;
  const view = ConnectionStatus.pairingView(status, Date.now());
  $("pair-spinner").hidden = !view.busy;
  $("pair-progress-text").textContent = view.text;
  $("pair-countdown").textContent = view.expired ? "Codes work once and for 10 minutes." : `${view.countdown}. The code works once.`;
  $("pair-qr").classList.toggle("expired", view.expired);
  $("pair-renew").hidden = !view.expired;
}

// Countdowns and "for N min" move on their own, so redraw once a second.
setInterval(() => {
  renderConnection();
  renderPairing();
}, 1000);

async function refreshStatus() {
  try {
    renderStatus(await invoke("get_status"));
  } catch (e) {
    console.error("status failed", e);
  }
}

// ---------- pairing ----------

// Shows a busy state on a button while `work` runs, and puts the button back afterwards.
async function withBusy(button, busyText, work) {
  const label = button.textContent;
  button.disabled = true;
  button.classList.add("loading");
  button.textContent = busyText;
  try {
    return await work();
  } finally {
    button.disabled = false;
    button.classList.remove("loading");
    button.textContent = label;
  }
}

async function showPairingCode(button) {
  showError("pair-error", "");
  await withBusy(button, "Preparing code…", async () => {
    try {
      await invoke("cancel_pairing"); // an expired code may still be pending
      const { qr_svg } = await invoke("start_pairing", { relayUrl: $("relay-url").value });
      $("pair-qr").innerHTML = qr_svg; // generated by the app itself, not by message data
      $("pair-start").hidden = true;
      $("pair-qr-block").hidden = false;
      await refreshStatus();
    } catch (e) {
      showError("pair-error", String(e));
    }
  });
}

$("pair-button").addEventListener("click", () => showPairingCode($("pair-button")));
$("pair-renew").addEventListener("click", () => showPairingCode($("pair-renew")));

$("pair-cancel").addEventListener("click", async () => {
  await invoke("cancel_pairing");
  $("pair-qr").replaceChildren();
  $("pair-start").hidden = false;
  $("pair-qr-block").hidden = true;
});

// The webview can't show window.confirm, so confirmation is an in-page dialog.
$("unpair").addEventListener("click", () => {
  $("unpair-name").textContent = state.status?.phone_name || "this phone";
  showError("unpair-error", "");
  $("unpair-confirm").disabled = false;
  $("unpair-dialog").showModal();
});

$("unpair-cancel").addEventListener("click", () => $("unpair-dialog").close());

$("unpair-confirm").addEventListener("click", async () => {
  const confirm = $("unpair-confirm");
  confirm.disabled = true;
  showError("unpair-error", "");
  try {
    await invoke("unpair");
    $("unpair-dialog").close();
    state.messages = [];
    state.selected = null;
    await refreshStatus();
    render();
  } catch (e) {
    showError("unpair-error", String(e));
    confirm.disabled = false;
  }
});

// ---------- conversations ----------

function threads() {
  const byAddress = new Map();
  for (const m of state.messages) {
    const t = byAddress.get(m.address) || { address: m.address, name: null, messages: [] };
    if (m.contact_name) t.name = m.contact_name;
    t.messages.push(m);
    byAddress.set(m.address, t);
  }
  return [...byAddress.values()].sort((a, b) => b.messages.at(-1).at - a.messages.at(-1).at);
}

function render() {
  const list = threads();
  if (!state.selected && list.length) state.selected = list[0].address;
  renderThreadList(list);
  renderCodeBanner();
  renderThread(list.find((t) => t.address === state.selected));
}

function renderThreadList(list) {
  const nav = $("threads");
  nav.replaceChildren();
  $("threads-empty").hidden = list.length > 0;
  for (const t of list) {
    const last = t.messages.at(-1);
    const item = el("button", "thread-item");
    item.type = "button";
    item.setAttribute("aria-current", String(t.address === state.selected));
    const row = el("div", "row");
    row.append(el("span", "name", t.name || t.address), el("span", "time", formatTime(last.at)));
    const main = el("div", "thread-main");
    main.append(row, el("div", "preview", last.direction === "out" ? `You: ${last.body}` : last.body));
    item.append(el("span", "avatar", initials(t.name || t.address)), main);
    item.addEventListener("click", () => {
      state.selected = t.address;
      render();
    });
    nav.append(item);
  }
}

function codeChip(message) {
  const chip = el("button", "code");
  chip.type = "button";
  chip.title = "Copy code";
  chip.append(el("span", "digits", message.otp), el("span", "action", message.auto_copied ? "Copied" : "Copy"));
  chip.addEventListener("click", async () => {
    try {
      await invoke("copy_otp", { messageId: message.id });
      chip.dataset.copied = "true";
      setTimeout(() => delete chip.dataset.copied, 2000);
    } catch (e) {
      showError("compose-error", String(e));
    }
  });
  return chip;
}

// ----- Call audio on the Mac: the phone sees this Mac as a Bluetooth hands-free device. -----

const voiceBadges = { off: "Off", connecting: "Connecting…", connected: "Ready" };

function voiceReady() {
  return state.voice?.link === "connected";
}

function renderVoice() {
  const v = state.voice;
  if (!v) return;
  const configured = Boolean(v.address);
  $("voice-setup").hidden = configured;
  $("voice-ready").hidden = !configured;
  const badge = $("voice-badge");
  const link = configured ? v.link : "off";
  badge.dataset.state = link;
  badge.textContent = v.audio ? "On call" : voiceBadges[link] || "Off";
  $("voice-device-name").textContent = v.device || "Phone";
  for (const button of document.querySelectorAll("[data-prefer]")) {
    button.setAttribute("aria-pressed", String(button.dataset.prefer === v.prefer));
  }
  let hint = "";
  if (v.error) hint = v.error;
  else if (configured && v.link !== "connected") hint = "Waiting for the phone over Bluetooth. Keep Bluetooth on and the phone nearby.";
  else if (configured) hint = v.prefer === "mac" ? "Answered calls play on this Mac." : "Calls stay on the phone. You can move one to the Mac while it runs.";
  $("voice-hint").textContent = hint;
  $("voice-hint").classList.toggle("problem", Boolean(v.error));
  renderCall();
}

$("voice-find").addEventListener("click", async () => {
  const select = $("voice-device");
  $("voice-find").disabled = true;
  $("voice-hint").textContent = "Looking for paired phones…";
  try {
    const devices = await invoke("voice_devices");
    select.replaceChildren(...devices.map((d) => {
      const option = el("option", "", d.name);
      option.value = d.address;
      return option;
    }));
    const found = devices.length > 0;
    select.hidden = !found;
    $("voice-connect").hidden = !found;
    $("voice-hint").textContent = found
      ? "Pick your phone, then “Use for calls”."
      : "No paired phone found. Pair it in System Settings, Bluetooth, then try again.";
  } catch (e) {
    $("voice-hint").textContent = String(e);
  } finally {
    $("voice-find").disabled = false;
  }
});

$("voice-connect").addEventListener("click", async () => {
  try {
    state.voice = await invoke("voice_connect", { address: $("voice-device").value });
    renderVoice();
  } catch (e) {
    $("voice-hint").textContent = String(e);
  }
});

$("voice-forget").addEventListener("click", async () => {
  try {
    state.voice = await invoke("voice_forget");
    renderVoice();
  } catch (e) {
    $("voice-hint").textContent = String(e);
  }
});

for (const button of document.querySelectorAll("[data-prefer]")) {
  button.addEventListener("click", async () => {
    try {
      state.voice = await invoke("voice_prefer", { to: button.dataset.prefer });
      renderVoice();
    } catch (e) {
      $("voice-hint").textContent = String(e);
    }
  });
}

$("call-voice").addEventListener("click", async () => {
  showError("compose-error", "");
  try {
    await invoke("voice_route", { to: state.voice?.audio ? "phone" : "mac" });
  } catch (e) {
    showError("compose-error", String(e));
  }
});

// ----- Shared clipboard: short copies on this Mac go to the phone. -----
$("clip-sync").addEventListener("change", async (event) => {
  const wanted = event.target.checked;
  $("clip-error").hidden = true;
  try {
    event.target.checked = await invoke("set_clipboard_sync", { on: wanted });
  } catch (e) {
    event.target.checked = !wanted;
    $("clip-error").textContent = String(e);
    $("clip-error").hidden = false;
  }
});

// ----- Calls: the phone carries the call; the voice is on the phone or, over Bluetooth, on this Mac. -----
let callTimer = null;

function callName(call) {
  return call.contact_name || call.address || "Unknown number";
}

function renderCall() {
  const call = state.call;
  const banner = $("call-banner");
  const visible = Boolean(call) && call.call_id !== state.hiddenCall;
  banner.hidden = !visible;
  clearTimeout(callTimer);
  if (!visible) return;
  const ringing = call.phase === "ringing";
  const active = call.phase === "active";
  $("call-status").textContent = ringing ? "Incoming call" : active ? "On a call" : call.phase === "missed" ? "Missed call" : "Call ended";
  $("call-who").textContent = callName(call);
  const onMac = Boolean(state.voice?.audio);
  let note = "";
  if (active) note = onMac ? "You're talking on this Mac." : "The voice is on your phone.";
  const advice = window.VoiceNote.answerAdvice(state.voice);
  if (ringing) note = `${advice.note}.`;
  $("call-note").textContent = note;
  $("call-note").classList.toggle("warn", ringing && advice.warn);
  $("call-answer").textContent = ringing ? advice.answerLabel : "Answer";
  $("call-voice").hidden = !(active && voiceReady());
  $("call-voice").textContent = onMac ? "Move to phone" : "Move to Mac";
  $("call-answer").hidden = !(ringing && call.incoming);
  $("call-decline").hidden = !ringing;
  $("call-hangup").hidden = !active;
  banner.dataset.phase = call.phase;
  if (!ringing && !active) {
    callTimer = setTimeout(() => {
      state.hiddenCall = call.call_id;
      renderCall();
    }, 8000);
  }
}

async function callAction(action, address) {
  showError("compose-error", "");
  try {
    await invoke("call_action", { action, address: address ?? null });
    if (action === "decline") {
      state.hiddenCall = state.call?.call_id ?? null;
      renderCall();
    }
  } catch (e) {
    showError("compose-error", String(e));
  }
}

$("call-answer").addEventListener("click", () => callAction("answer"));
$("call-decline").addEventListener("click", () => callAction("decline"));
$("call-hangup").addEventListener("click", () => callAction("hangup"));
$("call-start").addEventListener("click", () => {
  if (state.selected) callAction("dial", state.selected);
});

// A message body with its web links as buttons. The link text is the URL itself, so what
// the user sees is what opens; the Rust side re-validates it before the browser gets it.
function messageBody(m) {
  const bubble = el("div", `bubble ${m.direction}`);
  for (const part of window.Links.splitLinks(m.body)) {
    if (!part.url) {
      bubble.append(document.createTextNode(part.text));
      continue;
    }
    const link = el("a", "link", part.text);
    link.href = "#";
    link.title = `Open ${part.url}`;
    link.addEventListener("click", async (event) => {
      event.preventDefault();
      try {
        await invoke("open_link", { url: part.url });
      } catch (e) {
        showError("compose-error", String(e));
      }
    });
    bubble.append(link);
  }
  return bubble;
}

function renderThread(thread) {
  const box = $("bubbles");
  box.replaceChildren();
  const canReply = Boolean(thread) && /^\+?[0-9]{3,20}$/.test(thread.address);
  state.canReply = canReply;
  state.threadSelected = Boolean(thread);
  updateCompose();
  $("call-start").hidden = !canReply;
  if (!thread) {
    $("thread-title").textContent = "No conversation selected";
    $("thread-sub").textContent = "";
    return;
  }
  $("thread-title").textContent = thread.name || thread.address;
  $("thread-sub").textContent = thread.name ? thread.address : "";
  for (const m of thread.messages) {
    box.append(messageBody(m));
    if (m.otp) box.append(codeChip(m));
    if (m.direction === "out") {
      const label = m.status === "failed" ? "Not sent" : m.status === "sent" ? "Sent" : "Sending…";
      box.append(el("div", `meta out ${m.status === "failed" ? "failed" : ""}`, label));
    }
  }
  box.scrollTop = box.scrollHeight;
}

// Replies go through the phone, so Send waits while the phone is offline. Typing still works.
function updateCompose() {
  const canReply = Boolean(state.canReply);
  const online = state.status?.phase === "connected";
  $("compose-text").disabled = !canReply;
  $("send").disabled = !canReply || !online || state.sending;
  $("compose-text").placeholder = state.threadSelected && !canReply
    ? "This sender can't receive replies"
    : canReply ? ConnectionStatus.composePlaceholder(state.status || {}) : "Text message";
}

$("compose").addEventListener("submit", async (event) => {
  event.preventDefault();
  const input = $("compose-text");
  const body = input.value;
  if (!body.trim() || !state.selected) return;
  showError("compose-error", "");
  state.sending = true;
  $("send").classList.add("loading");
  updateCompose();
  try {
    const sent = await invoke("send_reply", { address: state.selected, body });
    state.messages.push(sent);
    input.value = "";
    render();
  } catch (e) {
    showError("compose-error", String(e));
  } finally {
    state.sending = false;
    $("send").classList.remove("loading");
    updateCompose();
    input.focus();
  }
});

$("compose-text").addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    $("compose").requestSubmit();
  }
});

// ---------- live updates ----------

listen("status", (event) => renderStatus(event.payload));
listen("call", (event) => {
  state.call = event.payload;
  renderCall();
});
listen("message", (event) => {
  state.messages.push(event.payload);
  render();
});
listen("message_updated", (event) => {
  const i = state.messages.findIndex((m) => m.id === event.payload.id);
  if (i >= 0) state.messages[i] = event.payload;
  render();
});
listen("voice", (event) => {
  state.voice = event.payload;
  renderVoice();
});
listen("pairing_failed", (event) => showError("pair-error", String(event.payload)));

(async function start() {
  buildPickers();
  await refreshStatus();
  state.messages = await invoke("list_messages");
  state.call = await invoke("current_call");
  state.voice = await invoke("voice_status");
  $("clip-sync").checked = await invoke("clipboard_sync");
  render();
  renderVoice();
  renderCall();
  setInterval(refreshStatus, 5000);
})();
