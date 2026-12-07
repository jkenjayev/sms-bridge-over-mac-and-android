// Line protocol between the SMS Bridge app (Rust) and this helper.
// One JSON object per line on stdin (commands) and stdout (events).
// Pure code only, so it can be unit-tested without Bluetooth or audio hardware.
//
// Privacy: events never carry phone numbers or caller names. The app already gets
// caller details over its own encrypted link; this helper only reports states.

import Foundation

enum AudioRoute: String {
    case mac
    case phone
}

enum HelperCommand: Equatable {
    case devices
    case connect(address: String)
    case disconnect
    case route(AudioRoute)
    case prefer(AudioRoute)
    case quit
}

enum CommandError: Error, Equatable {
    case notJSON
    case unknownCommand
    case badAddress
    case badRoute
}

/// Bluetooth addresses come as "aa-bb-cc-dd-ee-ff" or "aa:bb:cc:dd:ee:ff". Returns the
/// lower-case dash form IOBluetooth uses, or nil if the text is not an address.
func normalizeAddress(_ raw: String) -> String? {
    let parts = raw.split(whereSeparator: { $0 == "-" || $0 == ":" })
    guard parts.count == 6 else { return nil }
    for part in parts {
        guard part.count == 2, part.allSatisfy({ $0.isHexDigit }) else { return nil }
    }
    return parts.map { $0.lowercased() }.joined(separator: "-")
}

func parseCommand(_ line: String) -> Result<HelperCommand, CommandError> {
    guard let data = line.data(using: .utf8),
          let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
          let cmd = object["cmd"] as? String
    else { return .failure(.notJSON) }

    switch cmd {
    case "devices": return .success(.devices)
    case "disconnect": return .success(.disconnect)
    case "quit": return .success(.quit)
    case "connect":
        guard let raw = object["address"] as? String, let address = normalizeAddress(raw) else {
            return .failure(.badAddress)
        }
        return .success(.connect(address: address))
    case "route", "prefer":
        guard let raw = object["to"] as? String, let route = AudioRoute(rawValue: raw) else {
            return .failure(.badRoute)
        }
        return .success(cmd == "route" ? .route(route) : .prefer(route))
    default:
        return .failure(.unknownCommand)
    }
}

struct DeviceInfo: Equatable {
    let name: String
    let address: String
    let connected: Bool
}

enum LinkState: String {
    case off
    case connecting
    case connected
}

enum CallState: String {
    case idle
    case ringing
    case active
}

/// Everything the app needs to draw the voice controls.
struct HelperState: Equatable {
    var link: LinkState = .off
    var device: String? = nil      // device name, never a phone number
    var sco: Bool = false          // Bluetooth voice channel open
    var call: CallState = .idle
    var audio: Bool = false        // voice is playing through this Mac's speakers and mic
    var prefer: AudioRoute = .mac
}

/// HFP indicators: call (0/1) and callsetup (0 none, 1 incoming, 2 outgoing, 3 alerting).
func callState(callActive: Bool, callSetup: Int) -> CallState {
    if callActive { return .active }
    return callSetup == 0 ? .idle : .ringing
}

/// Where this call's voice should be. A manual "Move to ..." during the call beats the saved
/// preference, and lasts until the call ends.
func effectiveRoute(prefer: AudioRoute, override: AudioRoute?) -> AudioRoute {
    override ?? prefer
}

enum VoicePull: Equatable {
    case nothing   // nothing to do
    case pull      // ask the phone to send the voice to this Mac
    case giveUp    // asked enough times; tell the user
}

/// During a call that should be on the Mac, but whose voice channel is not open, decide whether
/// to ask the phone again. Android does not always open the channel by itself after the call
/// was answered from the Mac.
func voicePull(route: AudioRoute, link: LinkState, call: CallState, sco: Bool,
               attempts: Int, maxAttempts: Int) -> VoicePull {
    guard route == .mac, link == .connected, call == .active, !sco else { return .nothing }
    return attempts >= maxAttempts ? .giveUp : .pull
}

/// Shown when macOS reports that the hands-free connection to the phone failed. `code` is the
/// IOReturn value, kept in the text so a report says exactly what macOS answered.
func connectFailedMessage(code: Int32) -> String {
    "The phone did not accept the Bluetooth hands-free connection (code \(code)). "
        + "On the phone, open Bluetooth settings, open this Mac's entry and turn on Phone calls (Call audio)."
}

/// Shown when the phone's voice channel (SCO) fails to open.
func scoFailedMessage(code: Int32) -> String {
    "The phone's voice channel to this Mac failed to open (code \(code)). Try Move to Mac again."
}

/// Picks the Core Audio device that carries this phone's Bluetooth voice.
/// macOS puts the Bluetooth address in the device UID; the name is the fallback.
func matchAudioDevice(address: String, name: String?, candidates: [(uid: String, name: String)]) -> Int? {
    let plain = address.replacingOccurrences(of: "-", with: "").lowercased()
    for (index, candidate) in candidates.enumerated() {
        let uid = candidate.uid.lowercased()
            .replacingOccurrences(of: "-", with: "")
            .replacingOccurrences(of: ":", with: "")
        if uid.contains(plain) { return index }
    }
    if let name, !name.isEmpty {
        return candidates.firstIndex(where: { $0.name == name })
    }
    return nil
}

private func encode(_ object: [String: Any]) -> String {
    guard let data = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys]),
          let text = String(data: data, encoding: .utf8)
    else { return "{\"event\":\"error\",\"message\":\"encode failed\"}" }
    return text
}

func stateEvent(_ state: HelperState) -> String {
    var object: [String: Any] = [
        "event": "state",
        "link": state.link.rawValue,
        "sco": state.sco,
        "call": state.call.rawValue,
        "audio": state.audio,
        "prefer": state.prefer.rawValue,
    ]
    if let device = state.device { object["device"] = device }
    return encode(object)
}

func devicesEvent(_ devices: [DeviceInfo]) -> String {
    encode([
        "event": "devices",
        "devices": devices.map { ["name": $0.name, "address": $0.address, "connected": $0.connected] },
    ])
}

func errorEvent(_ message: String) -> String {
    encode(["event": "error", "message": message])
}
