// Unit tests for the helper's pure code. Run: mac-app/voice-helper/test.sh
// Plain asserts so no XCTest or Xcode project is needed.

import Foundation

var failures = 0
func check(_ condition: Bool, _ name: String, line: Int = #line) {
    if condition { print("ok   \(name)") } else { print("FAIL \(name) (line \(line))"); failures += 1 }
}

// Addresses
check(normalizeAddress("AA:BB:CC:00:11:22") == "aa-bb-cc-00-11-22", "colon address normalised")
check(normalizeAddress("aa-bb-cc-00-11-22") == "aa-bb-cc-00-11-22", "dash address kept")
check(normalizeAddress("aa-bb-cc-00-11") == nil, "short address rejected")
check(normalizeAddress("zz-bb-cc-00-11-22") == nil, "non-hex rejected")
check(normalizeAddress("aaa-bb-cc-00-11-2") == nil, "wrong group size rejected")
check(normalizeAddress("aa-bb-cc-00-11-22; rm") == nil, "junk rejected")

// Commands
check(parseCommand(#"{"cmd":"devices"}"#) == .success(.devices), "devices command")
check(parseCommand(#"{"cmd":"connect","address":"AA:BB:CC:00:11:22"}"#) == .success(.connect(address: "aa-bb-cc-00-11-22")), "connect command")
check(parseCommand(#"{"cmd":"connect","address":"nope"}"#) == .failure(.badAddress), "connect with bad address")
check(parseCommand(#"{"cmd":"connect"}"#) == .failure(.badAddress), "connect without address")
check(parseCommand(#"{"cmd":"route","to":"mac"}"#) == .success(.route(.mac)), "route to mac")
check(parseCommand(#"{"cmd":"prefer","to":"phone"}"#) == .success(.prefer(.phone)), "prefer phone")
check(parseCommand(#"{"cmd":"route","to":"speaker"}"#) == .failure(.badRoute), "unknown route rejected")
check(parseCommand(#"{"cmd":"format_disk"}"#) == .failure(.unknownCommand), "unknown command rejected")
check(parseCommand("not json") == .failure(.notJSON), "non-JSON rejected")
check(parseCommand("[1,2]") == .failure(.notJSON), "JSON array rejected")

// Call state from HFP indicators
check(callState(callActive: false, callSetup: 0) == .idle, "idle")
check(callState(callActive: false, callSetup: 1) == .ringing, "incoming setup is ringing")
check(callState(callActive: false, callSetup: 3) == .ringing, "outgoing alerting is ringing")
check(callState(callActive: true, callSetup: 1) == .active, "active wins over waiting call")

// Audio device matching
let devices = [(uid: "BuiltInSpeakerDevice", name: "MacBook Pro Speakers"),
               (uid: "AA-BB-CC-00-11-22:output", name: "Hilola"),
               (uid: "11-22-33-44-55-66:input", name: "WH-1000XM4")]
check(matchAudioDevice(address: "aa-bb-cc-00-11-22", name: nil, candidates: devices) == 1, "matched by address in UID")
check(matchAudioDevice(address: "de-ad-be-ef-00-01", name: "WH-1000XM4", candidates: devices) == 2, "falls back to name")
check(matchAudioDevice(address: "de-ad-be-ef-00-01", name: "Other", candidates: devices) == nil, "no match")
check(matchAudioDevice(address: "de-ad-be-ef-00-01", name: "", candidates: devices) == nil, "empty name never matches")

// Events carry no numbers and are valid JSON
var s = HelperState()
s.link = .connected; s.device = "Phone"; s.call = .active; s.sco = true; s.audio = true
let event = stateEvent(s)
let parsed = try! JSONSerialization.jsonObject(with: Data(event.utf8)) as! [String: Any]
check(parsed["event"] as? String == "state" && parsed["call"] as? String == "active" && parsed["audio"] as? Bool == true, "state event round trip")
check(Set(parsed.keys) == ["event", "link", "sco", "call", "audio", "prefer", "device"], "state event has only known fields")
let devicesJSON = devicesEvent([DeviceInfo(name: "P", address: "aa-bb-cc-00-11-22", connected: true)])
check(devicesJSON.contains("\"address\":\"aa-bb-cc-00-11-22\""), "devices event")
check((try? JSONSerialization.jsonObject(with: Data(errorEvent("a \"quoted\" message").utf8))) != nil, "error event escapes text")

print(failures == 0 ? "All voice-helper tests passed." : "\(failures) voice-helper test(s) failed.")
exit(failures == 0 ? 0 : 1)
