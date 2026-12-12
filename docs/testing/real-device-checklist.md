# Real-device test checklist: Mac and Android phone

Covers the link selector (Wi-Fi, USB, Bluetooth), fallback, SMS in both directions and verification-code copy.
Tick each box. If a step fails, note the step number and the line from the logs (see "Logs"), never message bodies, phone numbers or codes.

Use a spare SIM or a test number. Do not paste real guest or staff data anywhere.

## 0. Setup

- [ ] Mac on macOS 11 or later, phone on Android 10 or later with a SIM that can send and receive SMS.
- [ ] Mac: `brew install --cask android-platform-tools`, then `adb version` prints a version.
- [ ] Phone: Developer options on, **USB debugging** on.
- [ ] Phone: Battery for SMS Bridge set to **Unrestricted**. If the SMS permission is greyed out on a sideloaded APK: App info, ⋮, **Allow restricted settings**.
- [ ] Mac: start the app with logs: `cd mac-app/src-tauri && RUST_LOG=info cargo tauri dev`.
- [ ] Phone: install the debug build from Android Studio (`android/`).
- [ ] Phone and Mac on the **same Wi-Fi** for now. Bluetooth on for both.
- [ ] Second phone number ready to send test texts to this phone (a colleague's phone or a service).

## 1. First launch and permissions

- [ ] Phone: tap **Allow SMS and contacts**, grant everything. Screen says "Permissions: all granted".
- [ ] Phone: the three buttons **Wi-Fi / USB / Bluetooth** are visible, **Wi-Fi** is highlighted, hint text under them changes when you tap each.
- [ ] Phone: tap **Bluetooth**. Android asks for "Nearby devices" permission. Allow it. Hint changes to "Keep Bluetooth on…". Tap **Wi-Fi** again.
- [ ] Mac: pairing screen shows the same three buttons, **Wi-Fi** selected.
- [ ] Mac: macOS may ask to allow **Local Network** access. Allow it.

## 2. Pairing (Wi-Fi)

- [ ] Mac: pick **Wi-Fi**, click **Show pairing code**. A QR code appears.
- [ ] Phone: **Pair with Mac**, scan. Phone says "Connected to <Mac name> over Wi-Fi".
- [ ] Mac: switches to the conversation view; top of the sidebar shows the phone name and "Connected over Wi-Fi" with a green dot.
- [ ] Pairing code can't be reused: click **Unpair** on the Mac, show a new code, and confirm the old QR no longer works.

## 3. SMS both ways (Wi-Fi)

- [ ] Send a normal text to the phone. It appears on the Mac within a few seconds, with a macOS notification.
- [ ] Mac: type a reply, press Enter. Bubble shows "Sending…" then "Sent". The other phone receives it.
- [ ] Send a long text (over 160 characters). It arrives complete on the Mac.
- [ ] Send a text from an alphanumeric sender (for example a service name). It shows on the Mac, the reply box says it can't receive replies.
- [ ] Send a text containing an emoji and Cyrillic and Uzbek letters. Text is intact.

## 4. Verification codes (the main goal)

- [ ] Send "Your verification code is 482913" to the phone (any 4 to 8 digit code works).
- [ ] Mac: notification title says "Code 482913 copied".
- [ ] Mac: the yellow **Latest verification code** banner at the top shows 482913.
- [ ] Paste anywhere (Cmd+V): 482913 pastes. **Auto-copy works.**
- [ ] Copy something else, wait: the clipboard is **not** overwritten by the code later.
- [ ] Click the code in the banner: it shows "Copy ✓" and 482913 is on the clipboard again. **Copyable works.**
- [ ] Click the code chip under the message bubble: same result.
- [ ] Menu bar icon, **Copy latest code** (or Cmd+Shift+C when the app menu is active): copies the latest code.
- [ ] Wait 60 seconds after an auto-copy without copying anything else: clipboard is empty.
- [ ] Send a second code (for example 771204). Banner updates to the new code.
- [ ] Codes in Russian and Uzbek wording (for example "Tasdiqlash kodi: 123456", "Код подтверждения: 123456") are detected.
- [ ] Text with no code (for example a 10-digit phone number in the text) does not produce a code banner.

## 5. USB link

- [ ] Plug the phone into the Mac with a data cable. Phone asks "Allow USB debugging?": tap **Allow** (tick "Always allow" for this Mac).
- [ ] Phone: tap **USB**. Mac: tap **USB**.
- [ ] Mac hint under the buttons is empty or says nothing is wrong. If it says "adb" or "No phone found", fix and wait 5 seconds.
- [ ] In a terminal: `adb reverse --list` shows `tcp:48484 tcp:48484`. The Mac app created it, you did not.
- [ ] Turn **Wi-Fi off on the phone**. Within about 30 seconds the Mac sidebar says **Connected over USB**.
- [ ] Send a text to the phone and a code. Both arrive. Reply from the Mac works.
- [ ] Unplug the cable. Mac falls back or shows "Phone offline" (not stuck on USB). Replug: reconnects within about 30 seconds without touching either app.
- [ ] Revoke authorisation to test the hint: phone Developer options, **Revoke USB debugging authorizations**, replug. Mac hint says to allow USB debugging.
- [ ] Unplug adb check: `brew uninstall --cask android-platform-tools` (optional), the Mac hint says to install it. Reinstall afterwards.

## 6. Bluetooth link

- [ ] Phone Wi-Fi back **on** is fine, but unplug USB so only Bluetooth can win.
- [ ] Phone: tap **Bluetooth**. Mac: tap **Bluetooth**.
- [ ] macOS asks to allow **Bluetooth** for SMS Bridge the first time. Allow it. (If you denied: System Settings, Privacy & Security, Bluetooth.)
- [ ] Mac hint says it is looking for the phone, then clears. Phone status says "Waiting for <Mac> over Bluetooth…" then "Connected to <Mac> over Bluetooth".
- [ ] Mac sidebar says **Connected over Bluetooth**.
- [ ] Send a normal text, a long text (over 500 characters) and a code to the phone. All arrive intact; the code is auto-copied.
- [ ] Reply from the Mac, including one of about 300 characters. It arrives.
- [ ] Phone Bluetooth off: Mac status drops within about 30 seconds. Turn it on: reconnects without touching the apps.
- [ ] Walk to the edge of Bluetooth range (about 10 m or another room). Link drops. Return: it reconnects.
- [ ] Lock the phone screen for 5 minutes, then send a code. It still arrives. If not, note the phone model and Android version.

## 7. Fallback and switching

- [ ] Both on **Bluetooth**, Bluetooth off on the phone, Wi-Fi on and same network. The phone connects over **Wi-Fi** within a few seconds and says so.
- [ ] Both on **USB**, cable unplugged, Wi-Fi on. Connects over Wi-Fi.
- [ ] Switch the selector on the phone while connected (Wi-Fi to Bluetooth). The current link closes and the new one is used within about 30 seconds.
- [ ] Switch the selector on the Mac. Status updates, nothing crashes, messages still flow.
- [ ] Phone on Wi-Fi, Mac on Bluetooth (mismatch): it should still connect over the phone's link. Note which link shows on the Mac.
- [ ] Quit and reopen the Mac app: the selected link is remembered. Same for the phone after force-stop.
- [ ] Reboot the phone: the service restarts (notification "SMS Bridge" appears) and reconnects.

## 8. Unpair and re-pair

- [ ] Mac **Unpair**: back to the pairing screen, conversations cleared.
- [ ] Phone **Re-pair with Mac** works with a new code on each link (Wi-Fi, USB, Bluetooth).
- [ ] Phone **Unpair**: status says "Not paired".

## 9. Security and privacy spot checks

- [ ] `RUST_LOG=info` output and `adb logcat | grep -i smsbridge` contain no message text, phone numbers or codes.
- [ ] Mac: Keychain Access, search "uz.bellissimo.smsbridge": one entry, no pairing file on disk.
- [ ] Bluetooth: with a third phone running a BLE scanner app, the SMS Bridge service is visible but the tag value is not recognisable as your Wi-Fi tag. Connecting to it from the scanner and writing random bytes does nothing (no crash, no message on the Mac).

## 10. Install behaviour on a second Mac (after signing)

Only when you have a Developer ID (see `docs/changes/2026-12-02-mac-install-signing.md`).

- [ ] Run `scripts/release-mac.sh`. It ends with `codesign`, `spctl` and `stapler` checks passing.
- [ ] Download the DMG on a second Mac (for example through a chat app or browser, so it is quarantined), drag to Applications, open. **No "damaged" or "unidentified developer" warning.**
- [ ] First launch asks only for Bluetooth, Local Network and Notifications.

## 11. Call audio on the Mac (Bluetooth hands-free)

- [ ] Mac System Settings, Bluetooth: pair the phone. On the phone, the Mac's Bluetooth details have **Phone calls** on.
- [ ] SMS Bridge sidebar, **Calls on this Mac**: Find phone lists the phone. **Use for calls**: badge goes "Connecting…" then **Ready**.
- [ ] Incoming call: Mac banner says "Answer to talk on this Mac". Answer on the Mac. macOS asks for the microphone the first time: allow.
- [ ] Caller is heard on the Mac speakers; the caller hears you through the Mac mic, with no echo.
- [ ] **Move to phone** during the call: voice goes to the phone. **Move to Mac**: back on the Mac.
- [ ] Hang up from the Mac. Badge back to **Ready**.
- [ ] Call from the Mac (Call button in a conversation): voice on the Mac.
- [ ] Pick **Calls on phone**, call again: voice stays on (or returns within a second to) the phone.
- [ ] Phone Bluetooth off then on: badge "Connecting…" then **Ready** within about 30 seconds.
- [ ] Call answered on the Mac while the phone keeps the voice: within about 2 to 6 s the voice moves to the Mac by itself.
- [ ] First run only: macOS asks for the microphone right after **Use for calls**, not during the call.
- [ ] Turn the phone's Bluetooth off (Calls on Mac still selected), then call: banner shows the amber "Mac audio not ready: voice on phone" and the button says **Answer on phone**.
- [ ] **Calls on phone**, call, **Move to Mac**: the voice stays on the Mac until hang-up.
- [ ] If the hint says "macOS did not create an audio device", note macOS version and phone model.

## 12. Shared clipboard

- [ ] Mac sidebar: **Share copied text** is on.
- [ ] On the Mac, copy a short word (Cmd+C). Within about 1 s the phone shows Android's "Copied" bar; paste it in any phone app.
- [ ] Copy 101 characters or more on the Mac: the phone clipboard does not change.
- [ ] Turn the switch off, copy on the Mac: the phone clipboard does not change. Turn it on again: the old copy is not sent; the next copy is.
- [ ] Phone: pull down Quick Settings, edit, add **Send clipboard to Mac**. Copy text on the phone, tap the tile: toast "Sent to Mac", Mac notification "Copied from phone", Cmd+V pastes it.
- [ ] Phone: select text in any app, Share, **Copy to Mac**: same result.
- [ ] Text that arrived from the phone does not bounce back: the phone gets no "Copied" bar right after sending.
- [ ] A verification code auto-copied on the Mac is not sent back to the phone.
- [ ] Mac app closed or link down: tapping the tile says "Mac not connected".
- [ ] Logs on both sides never contain the copied text.

## 13. Connection speed and recovery

Time each step with a stopwatch; write down the seconds.
- [ ] Phone Wi-Fi off, then on again (same network): connected again within about 5 s.
- [ ] Mac app quit and reopened: the phone reconnects within about 15 s.
- [ ] Move the Mac to another Wi-Fi network and back (its address changes): the phone finds it again without re-pairing.
- [ ] Both on **USB** and connected. Unplug the cable: the phone moves to Wi-Fi within about 5 s. Plug it back in: within about 30 s it moves back to USB, and no message is lost in between.
- [ ] Turn the Mac's Wi-Fi off. Send the phone an SMS from another phone. Turn the Mac's Wi-Fi on: the SMS appears on the Mac, once.
- [ ] Mac on, phone in flight mode. Reply to a message on the Mac: it shows "Phone is offline". With the link up, reply, then turn on flight mode within a second: the message ends as **sent** (resent after reconnect) or **failed** after 2 minutes, never stuck on "sending" and never sent twice.
- [ ] Leave both running for an hour with the phone locked: still connected and SMS still arrive.
- [ ] Phone status never says "Looking for…" for more than a few seconds while the Mac is on the same Wi-Fi.
- [ ] Unpair on the Mac only (phone stays paired): within a few seconds the phone says the Mac doesn't recognise it and offers **Re-pair**.
- [ ] Both on **Bluetooth**, USB cable plugged in with the forward set: pairing finishes over USB within about 3 s, then the link moves to Bluetooth within about 20 s, with no "different Mac" hint on the Mac.

## Logs

- Mac: terminal running `cargo tauri dev` (set `RUST_LOG=debug` for more).
- Phone: `adb logcat | grep -i -E "smsbridge|bridge"`.
- Link state quick check: `adb reverse --list`, `adb devices`.

## Report

For each failure write: step number, phone model, Android version, macOS version, selected link on each side, what the Mac hint and phone status said, and the one relevant log line.

## 14. Connection progress
- [ ] Mac: click **Show pairing code**. A spinner says "Waiting for the phone to scan the code…" and the countdown ticks down.
- [ ] Scan on the phone. The Mac says "Phone found. Finishing pairing…" and the phone shows a spinner with "Pairing with <Mac>…", then both say Connected.
- [ ] Phone: turn the Mac's Wi-Fi and Bluetooth off (or quit the Mac app). The phone shows "Reconnecting…", then a spinner with "Next try in N s" and **Try now**. Tap it: the attempt starts at once.
- [ ] Mac sidebar: while the phone is away, a spinning ring and "Connecting to <phone>…"; after a minute an amber "Can't reach <phone> for 1 min". Send is disabled and the message box says it is waiting.
- [ ] Mac menu bar icon: green dot when connected, amber while connecting, grey when unpaired; the menu's first line matches.
- [ ] Connected over Bluetooth, force-stop SMS Bridge on the phone and open it again: it is connected again within about 40 s, without re-pairing.
- [ ] Leave the pairing code open for 10 minutes: the code greys out and **Show a new code** works.

