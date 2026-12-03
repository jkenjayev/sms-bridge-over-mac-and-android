// Plays the phone call's Bluetooth voice through this Mac's speakers and sends the Mac's
// microphone back to the call.
//
// Two engines:
//   * phoneEngine: input and output set to the Bluetooth hands-free audio device.
//   * macEngine:   default mic (with Apple's voice processing, so the caller does not hear
//                  themselves back) and default speakers.
// The caller's voice goes phone input -> macEngine speaker player. The Mac mic goes
// macEngine input (echo-cancelled) -> phoneEngine player -> phone output.

import AVFoundation
import CoreAudio
import Foundation

/// Drops audio instead of letting delay build up when one side runs faster than the other.
private let maxQueuedBuffers = 6

final class AudioBridge {
    private let phoneEngine = AVAudioEngine()
    private let macEngine = AVAudioEngine()
    private let toSpeakers = AVAudioPlayerNode()
    private let toPhone = AVAudioPlayerNode()
    private var speakerQueue = 0
    private var phoneQueue = 0
    private let lock = NSLock()
    private(set) var running = false

    /// Finds the Bluetooth voice device for this phone. Nil if macOS has not created one.
    static func findDevice(address: String, name: String?) -> AudioDeviceID? {
        let ids = allDeviceIDs()
        let candidates = ids.map { (uid: stringProperty($0, kAudioDevicePropertyDeviceUID) ?? "",
                                    name: stringProperty($0, kAudioObjectPropertyName) ?? "") }
        guard let index = matchAudioDevice(address: address, name: name, candidates: candidates) else { return nil }
        let id = ids[index]
        return hasStreams(id, scope: kAudioObjectPropertyScopeInput) && hasStreams(id, scope: kAudioObjectPropertyScopeOutput) ? id : nil
    }

    func start(device: AudioDeviceID) throws {
        guard !running else { return }

        // Phone side: both directions on the Bluetooth device.
        let phoneIn = phoneEngine.inputNode
        try setDevice(phoneIn.audioUnit, device)
        try setDevice(phoneEngine.outputNode.audioUnit, device)

        // Mac side: voice processing gives echo cancellation against what the speakers play.
        let macIn = macEngine.inputNode
        try macIn.setVoiceProcessingEnabled(true)

        let phoneInFormat = phoneIn.outputFormat(forBus: 0)
        let macInFormat = macIn.outputFormat(forBus: 0)
        guard phoneInFormat.sampleRate > 0, macInFormat.sampleRate > 0 else {
            throw BridgeError.noFormat
        }
        let speakerRate = macEngine.outputNode.outputFormat(forBus: 0).sampleRate
        let phoneOutRate = phoneEngine.outputNode.outputFormat(forBus: 0).sampleRate
        guard speakerRate > 0, phoneOutRate > 0,
              let speakerFormat = AVAudioFormat(standardFormatWithSampleRate: speakerRate, channels: 1),
              let phoneOutFormat = AVAudioFormat(standardFormatWithSampleRate: phoneOutRate, channels: 1),
              let callerConverter = AVAudioConverter(from: phoneInFormat, to: speakerFormat),
              let micConverter = AVAudioConverter(from: macInFormat, to: phoneOutFormat)
        else { throw BridgeError.noFormat }

        macEngine.attach(toSpeakers)
        macEngine.connect(toSpeakers, to: macEngine.mainMixerNode, format: speakerFormat)
        phoneEngine.attach(toPhone)
        phoneEngine.connect(toPhone, to: phoneEngine.mainMixerNode, format: phoneOutFormat)

        phoneIn.installTap(onBus: 0, bufferSize: 512, format: phoneInFormat) { [weak self] buffer, _ in
            self?.forward(buffer, converter: callerConverter, format: speakerFormat, to: self?.toSpeakers, queue: \.speakerQueue)
        }
        macIn.installTap(onBus: 0, bufferSize: 512, format: macInFormat) { [weak self] buffer, _ in
            self?.forward(buffer, converter: micConverter, format: phoneOutFormat, to: self?.toPhone, queue: \.phoneQueue)
        }

        do {
            phoneEngine.prepare()
            macEngine.prepare()
            try phoneEngine.start()
            try macEngine.start()
        } catch {
            stop()
            throw error
        }
        toSpeakers.play()
        toPhone.play()
        running = true
    }

    func stop() {
        phoneEngine.inputNode.removeTap(onBus: 0)
        macEngine.inputNode.removeTap(onBus: 0)
        toSpeakers.stop()
        toPhone.stop()
        phoneEngine.stop()
        macEngine.stop()
        if toSpeakers.engine != nil { macEngine.detach(toSpeakers) }
        if toPhone.engine != nil { phoneEngine.detach(toPhone) }
        lock.lock(); speakerQueue = 0; phoneQueue = 0; lock.unlock()
        running = false
    }

    private func forward(_ buffer: AVAudioPCMBuffer, converter: AVAudioConverter, format: AVAudioFormat,
                         to player: AVAudioPlayerNode?, queue: ReferenceWritableKeyPath<AudioBridge, Int>) {
        guard let player, let converted = convert(buffer, with: converter, to: format) else { return }
        lock.lock()
        let backlog = self[keyPath: queue]
        if backlog >= maxQueuedBuffers { lock.unlock(); return }
        self[keyPath: queue] = backlog + 1
        lock.unlock()
        player.scheduleBuffer(converted) { [weak self] in
            guard let self else { return }
            self.lock.lock(); self[keyPath: queue] = max(0, self[keyPath: queue] - 1); self.lock.unlock()
        }
    }

    private func convert(_ buffer: AVAudioPCMBuffer, with converter: AVAudioConverter, to format: AVAudioFormat) -> AVAudioPCMBuffer? {
        let ratio = format.sampleRate / buffer.format.sampleRate
        let capacity = AVAudioFrameCount(Double(buffer.frameLength) * ratio) + 32
        guard let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: capacity) else { return nil }
        var fed = false
        var error: NSError?
        let status = converter.convert(to: out, error: &error) { _, inputStatus in
            if fed { inputStatus.pointee = .noDataNow; return nil }
            fed = true
            inputStatus.pointee = .haveData
            return buffer
        }
        return (status == .error || out.frameLength == 0) ? nil : out
    }
}

enum BridgeError: Error, CustomStringConvertible {
    case noFormat
    case setDevice(OSStatus)

    var description: String {
        switch self {
        case .noFormat: return "The Bluetooth voice device has no usable audio format."
        case .setDevice(let status): return "Could not select the Bluetooth voice device (\(status))."
        }
    }
}

private func setDevice(_ unit: AudioUnit?, _ device: AudioDeviceID) throws {
    guard let unit else { throw BridgeError.setDevice(-1) }
    var id = device
    let status = AudioUnitSetProperty(unit, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0,
                                      &id, UInt32(MemoryLayout<AudioDeviceID>.size))
    if status != noErr { throw BridgeError.setDevice(status) }
}

private func allDeviceIDs() -> [AudioDeviceID] {
    var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices,
                                             mScope: kAudioObjectPropertyScopeGlobal,
                                             mElement: kAudioObjectPropertyElementMain)
    var size: UInt32 = 0
    guard AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size) == noErr else { return [] }
    var ids = [AudioDeviceID](repeating: 0, count: Int(size) / MemoryLayout<AudioDeviceID>.size)
    guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &ids) == noErr else { return [] }
    return ids
}

private func stringProperty(_ id: AudioDeviceID, _ selector: AudioObjectPropertySelector) -> String? {
    var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
                                             mElement: kAudioObjectPropertyElementMain)
    var value: Unmanaged<CFString>?
    var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
    guard AudioObjectGetPropertyData(id, &address, 0, nil, &size, &value) == noErr, let value else { return nil }
    return value.takeRetainedValue() as String
}

private func hasStreams(_ id: AudioDeviceID, scope: AudioObjectPropertyScope) -> Bool {
    var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyStreams, mScope: scope,
                                             mElement: kAudioObjectPropertyElementMain)
    var size: UInt32 = 0
    return AudioObjectGetPropertyDataSize(id, &address, 0, nil, &size) == noErr && size > 0
}
