#if os(iOS)
    import AVFAudio
    import WebRTC

    /// The sound of a call over WebRTC, by the phone's own microphone and speaker or what is
    /// connected to it.
    @MainActor
    final class SoundLine: NSObject, CallLine {
        /// The channel the agent's maker looks for beside the sound (`thread/realtime/start`).
        private static let events = "oai-events"

        var changed: ((Bool) -> Void)?
        private let factory: RTCPeerConnectionFactory
        private let asksToHear: Bool
        private var connection: RTCPeerConnection?
        private var voice: RTCAudioTrack?
        private var channel: RTCDataChannel?
        private var interruptions: Task<Void, Never>?

        override init() {
            // As a phone call sounds, but from the speaker, since the phone is looked at.
            let sound = RTCAudioSessionConfiguration.webRTC()
            sound.category = AVAudioSession.Category.playAndRecord.rawValue
            sound.mode = AVAudioSession.Mode.voiceChat.rawValue
            sound.categoryOptions = [.defaultToSpeaker, .allowBluetoothHFP]
            RTCAudioSessionConfiguration.setWebRTC(sound)
            // Else the phone plays no system sound and does not vibrate while it hears the person, who
            // may count on another app's alert.
            try? AVAudioSession.sharedInstance().setAllowHapticsAndSystemSoundsDuringRecording(true)
            #if DEBUG
                let check = CheckSound.asked()
                asksToHear = check == nil
                factory = RTCPeerConnectionFactory(encoderFactory: nil, decoderFactory: nil, audioDevice: check)
            #else
                asksToHear = true
                factory = RTCPeerConnectionFactory()
            #endif
            super.init()
        }

        func mayHear() async -> Bool {
            asksToHear ? await AVAudioApplication.requestRecordPermission() : true
        }

        func offer() async throws -> String {
            let settings = RTCConfiguration()
            settings.sdpSemantics = .unifiedPlan
            let asks = RTCMediaConstraints(mandatoryConstraints: nil, optionalConstraints: nil)
            guard let made = factory.peerConnection(with: settings, constraints: asks, delegate: self) else {
                throw CallFailure.unanswered
            }
            connection = made
            endsWhenInterrupted()
            let track = factory.audioTrack(with: factory.audioSource(with: asks), trackId: "voice")
            made.add(track, streamIds: ["voice"])
            voice = track
            channel = made.dataChannel(forLabel: Self.events, configuration: RTCDataChannelConfiguration())
            let offer = try await made.offer(for: asks)
            try await made.setLocalDescription(offer)
            return offer.sdp
        }

        func connect(by answer: String) async throws {
            guard let connection else { throw CallFailure.unanswered }
            try await connection.setRemoteDescription(RTCSessionDescription(type: .answer, sdp: answer))
        }

        func mute(_ muted: Bool) { voice?.isEnabled = !muted }

        func close() {
            interruptions?.cancel()
            channel?.close()
            connection?.close()
            (channel, voice, connection) = (nil, nil, nil)
        }

        /// Another call, or whatever else takes the sound, ends this one: WebRTC would have the
        /// microphone on again by itself afterwards.
        private func endsWhenInterrupted() {
            interruptions = Task { [weak self] in
                let told = NotificationCenter.default.notifications(
                    named: AVAudioSession.interruptionNotification
                ).compactMap { $0.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt }
                for await kind in told where kind == AVAudioSession.InterruptionType.began.rawValue {
                    self?.changed?(false)
                }
            }
        }

        private func stands(_ state: RTCPeerConnectionState) {
            switch state {
            case .connected: changed?(true)
            // One that is only disconnected finds its way back or fails.
            case .failed, .closed: changed?(false)
            default: break
            }
        }
    }

    extension SoundLine: RTCPeerConnectionDelegate {
        nonisolated func peerConnection(_: RTCPeerConnection, didChange state: RTCPeerConnectionState) {
            Task { @MainActor in stands(state) }
        }

        nonisolated func peerConnection(_: RTCPeerConnection, didChange _: RTCSignalingState) {}
        nonisolated func peerConnection(_: RTCPeerConnection, didAdd _: RTCMediaStream) {}
        nonisolated func peerConnection(_: RTCPeerConnection, didRemove _: RTCMediaStream) {}
        nonisolated func peerConnectionShouldNegotiate(_: RTCPeerConnection) {}
        nonisolated func peerConnection(_: RTCPeerConnection, didChange _: RTCIceConnectionState) {}
        nonisolated func peerConnection(_: RTCPeerConnection, didChange _: RTCIceGatheringState) {}
        nonisolated func peerConnection(_: RTCPeerConnection, didGenerate _: RTCIceCandidate) {}
        nonisolated func peerConnection(_: RTCPeerConnection, didRemove _: [RTCIceCandidate]) {}
        nonisolated func peerConnection(_: RTCPeerConnection, didOpen _: RTCDataChannel) {}
    }
#endif
