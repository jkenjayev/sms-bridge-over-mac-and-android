// Connects to the paired phone as a Bluetooth hands-free device (the role a car kit or
// headset plays), so Android sends the call's voice to this Mac.

import AVFoundation
import Foundation
import IOBluetooth

private let handsFreeGatewayUUID: BluetoothSDPUUID16 = 0x111F
private let reconnectDelay: TimeInterval = 15
private let deviceLookupTries = 10
private let deviceLookupPause: TimeInterval = 0.3
/// After a call goes active on a "Calls on Mac" setup, wait this long for the phone to open the
/// voice channel by itself, then ask it to, up to `voicePullAttempts` times.
private let voicePullDelay: TimeInterval = 2
private let voicePullAttempts = 3
private let microphoneDeniedMessage =
    "Allow the microphone for SMS Bridge in System Settings, Privacy & Security, so the caller can hear you."

final class HandsFreeController: NSObject, IOBluetoothHandsFreeDeviceDelegate {
    private let emit: (String) -> Void
    private var handsFree: IOBluetoothHandsFreeDevice?
    private var address: String?
    private var callActive = false
    private var callSetup = 0
    private let bridge = AudioBridge()
    private var lastSent: HelperState?
    private var state = HelperState() { didSet { publish() } }
    private var reconnectTimer: Timer?
    // Per call: where the user moved the voice by hand, and how hard we have asked the phone.
    private var routeOverride: AudioRoute?
    private var pullAttempts = 0
    private var pullGaveUp = false
    private var pullTimer: Timer?

    init(emit: @escaping (String) -> Void) {
        self.emit = emit
    }

    func handle(_ command: HelperCommand) {
        switch command {
        case .devices: emit(devicesEvent(pairedPhones()))
        case .connect(let address): connect(address)
        case .disconnect: disconnect(forget: true)
        case .route(let route): self.route(route)
        case .prefer(let route): state.prefer = route
        case .quit: break
        }
    }

    func publish(force: Bool = false) {
        if force || lastSent != state {
            lastSent = state
            emit(stateEvent(state))
        }
    }

    // MARK: Devices

    private func pairedPhones() -> [DeviceInfo] {
        let paired = (IOBluetoothDevice.pairedDevices() as? [IOBluetoothDevice]) ?? []
        return paired.compactMap { device in
            let isPhone = device.deviceClassMajor == BluetoothDeviceClassMajor(kBluetoothDeviceClassMajorPhone)
            let hasGateway = device.getServiceRecord(for: IOBluetoothSDPUUID(uuid16: handsFreeGatewayUUID)) != nil
            guard isPhone || hasGateway, let raw = device.addressString, let address = normalizeAddress(raw) else { return nil }
            return DeviceInfo(name: device.name ?? "Phone", address: address, connected: device.isConnected())
        }
    }

    // MARK: Connection

    private func connect(_ address: String) {
        disconnect(forget: true)
        guard let device = IOBluetoothDevice(addressString: address), device.isPaired() else {
            emit(errorEvent("This phone is not paired with the Mac. Pair it in System Settings, Bluetooth."))
            return
        }
        self.address = address
        state.device = device.name
        requestMicrophone()
        open(device)
    }

    /// Ask now, while the user is setting this up, not in the middle of the first call (where
    /// the caller would hear silence until the prompt is answered).
    private func requestMicrophone() {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized:
            return
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .audio) { granted in
                if !granted { DispatchQueue.main.async { self.emit(errorEvent(microphoneDeniedMessage)) } }
            }
        default:
            emit(errorEvent(microphoneDeniedMessage))
        }
    }

    private func open(_ device: IOBluetoothDevice) {
        reconnectTimer?.invalidate()
        guard let handsFree = IOBluetoothHandsFreeDevice(device: device, delegate: self) else {
            emit(errorEvent("macOS refused to start the hands-free connection."))
            scheduleReconnect()
            return
        }
        handsFree.supportedFeatures = IOBluetoothHandsFreeDeviceFeatures.cliPresentation.rawValue
            | IOBluetoothHandsFreeDeviceFeatures.enhancedCallStatus.rawValue
            | IOBluetoothHandsFreeDeviceFeatures.remoteVolumeControl.rawValue
        self.handsFree = handsFree
        state.link = .connecting
        handsFree.connect()
    }

    private func disconnect(forget: Bool) {
        reconnectTimer?.invalidate()
        reconnectTimer = nil
        stopAudio()
        resetCall()
        handsFree?.delegate = nil
        handsFree?.disconnect()
        handsFree = nil
        callActive = false
        callSetup = 0
        if forget {
            address = nil
            state = HelperState(prefer: state.prefer)
        } else {
            state.link = .off
            state.sco = false
            state.call = .idle
        }
    }

    /// The phone went out of range or Bluetooth was off: try again quietly.
    private func scheduleReconnect() {
        guard address != nil else { return }
        reconnectTimer?.invalidate()
        reconnectTimer = Timer.scheduledTimer(withTimeInterval: reconnectDelay, repeats: false) { [weak self] _ in
            guard let self, let address = self.address, let device = IOBluetoothDevice(addressString: address) else { return }
            self.open(device)
        }
    }

    // MARK: Audio route

    private func route(_ route: AudioRoute) {
        guard let handsFree, state.link == .connected else {
            emit(errorEvent("The phone is not connected over Bluetooth hands-free."))
            return
        }
        // Only a move during a call counts as a manual choice; it ends with the call.
        routeOverride = state.call == .idle ? nil : route
        pullAttempts = 0
        pullGaveUp = false
        switch route {
        case .mac:
            if !handsFree.isSCOConnected() { handsFree.transferAudioToComputer() }
            scheduleVoiceCheck()
        case .phone:
            cancelVoiceCheck()
            stopAudio()
            handsFree.transferAudioToPhone()
        }
    }

    // MARK: Getting the voice onto the Mac

    private var wantedRoute: AudioRoute { effectiveRoute(prefer: state.prefer, override: routeOverride) }

    private func currentPull() -> VoicePull {
        voicePull(route: wantedRoute, link: state.link, call: state.call, sco: state.sco,
                  attempts: pullAttempts, maxAttempts: voicePullAttempts)
    }

    private func cancelVoiceCheck() {
        pullTimer?.invalidate()
        pullTimer = nil
    }

    /// If the call is on the Mac's side but the phone has not opened the voice channel, check
    /// again shortly and ask the phone to send it.
    private func scheduleVoiceCheck() {
        cancelVoiceCheck()
        guard !pullGaveUp, currentPull() != .nothing else { return }
        pullTimer = Timer.scheduledTimer(withTimeInterval: voicePullDelay, repeats: false) { [weak self] _ in
            self?.checkVoice()
        }
    }

    private func checkVoice() {
        pullTimer = nil
        switch currentPull() {
        case .nothing:
            return
        case .pull:
            pullAttempts += 1
            handsFree?.transferAudioToComputer()
            scheduleVoiceCheck()
        case .giveUp:
            pullGaveUp = true
            emit(errorEvent("The phone kept the call voice on the phone. Press Move to Mac, or check that Phone calls is on for this Mac in the phone's Bluetooth settings."))
        }
    }

    /// A call ended (or the link dropped): forget the per-call state.
    private func resetCall() {
        cancelVoiceCheck()
        routeOverride = nil
        pullAttempts = 0
        pullGaveUp = false
    }

    private func startAudio() {
        guard !bridge.running, let address else { return }
        AVCaptureDevice.requestAccess(for: .audio) { granted in
            DispatchQueue.main.async {
                guard granted else {
                    self.emit(errorEvent(microphoneDeniedMessage))
                    return
                }
                self.attachAudio(address: address, triesLeft: deviceLookupTries)
            }
        }
    }

    /// macOS creates the Bluetooth voice device a moment after the channel opens.
    private func attachAudio(address: String, triesLeft: Int) {
        guard state.sco, !bridge.running else { return }
        guard let device = AudioBridge.findDevice(address: address, name: state.device) else {
            if triesLeft > 0 {
                DispatchQueue.main.asyncAfter(deadline: .now() + deviceLookupPause) {
                    self.attachAudio(address: address, triesLeft: triesLeft - 1)
                }
            } else {
                emit(errorEvent("The phone's Bluetooth voice channel opened, but macOS did not create an audio device for it."))
            }
            return
        }
        do {
            try bridge.start(device: device)
            state.audio = true
        } catch {
            bridge.stop()
            emit(errorEvent("Could not start call audio: \(error)"))
        }
    }

    private func stopAudio() {
        if bridge.running { bridge.stop() }
        state.audio = false
    }

    private func updateCall() {
        state.call = callState(callActive: callActive, callSetup: callSetup)
        if state.call == .idle { resetCall() } else { scheduleVoiceCheck() }
    }

    // MARK: IOBluetoothHandsFreeDelegate

    func handsFree(_ device: IOBluetoothHandsFree!, connected status: NSNumber!) {
        if status?.int32Value == kIOReturnSuccess {
            reconnectTimer?.invalidate()
            state.link = .connected
        } else {
            emit(errorEvent(connectFailedMessage(code: status?.int32Value ?? -1)))
            disconnect(forget: false)
            scheduleReconnect()
        }
    }

    func handsFree(_ device: IOBluetoothHandsFree!, disconnected status: NSNumber!) {
        disconnect(forget: false)
        scheduleReconnect()
    }

    func handsFree(_ device: IOBluetoothHandsFree!, scoConnectionOpened status: NSNumber!) {
        guard status?.int32Value == kIOReturnSuccess else {
            emit(errorEvent(scoFailedMessage(code: status?.int32Value ?? -1)))
            return
        }
        state.sco = true
        cancelVoiceCheck()
        pullAttempts = 0
        pullGaveUp = false
        // The call is meant to stay on the phone: hand the voice straight back.
        if wantedRoute == .phone && state.call != .idle {
            handsFree?.transferAudioToPhone()
            return
        }
        startAudio()
    }

    func handsFree(_ device: IOBluetoothHandsFree!, scoConnectionClosed status: NSNumber!) {
        state.sco = false
        stopAudio()
        // The phone dropped the voice while the call should be on the Mac: bring it back.
        scheduleVoiceCheck()
    }

    // MARK: IOBluetoothHandsFreeDeviceDelegate

    func handsFree(_ device: IOBluetoothHandsFreeDevice!, isCallActive: NSNumber!) {
        callActive = (isCallActive?.intValue ?? 0) != 0
        updateCall()
    }

    func handsFree(_ device: IOBluetoothHandsFreeDevice!, callSetupMode: NSNumber!) {
        callSetup = callSetupMode?.intValue ?? 0
        updateCall()
    }
}
