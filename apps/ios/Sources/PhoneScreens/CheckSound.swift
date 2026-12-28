#if os(iOS) && DEBUG
    import AudioToolbox
    import Foundation
    import WebRTC

    /// Sound for checking a call with nobody there: the file `NR_MICROPHONE_HEARS` names is heard in
    /// place of the microphone, once the call has stood for `silence`, and what comes back is
    /// written to `NR_SPEAKER_SAYS` in place of being played. Both are raw 16-bit samples, one channel,
    /// 48 kHz.
    final class CheckSound: NSObject, RTCAudioDevice, @unchecked Sendable {
        private static let rate = 48_000.0
        private static let frames = 480
        private static let silence = 1.5

        private let heard: [Int16]
        private let says: FileHandle?
        private let queue = DispatchQueue(label: "check-sound", qos: .userInteractive)
        private var timer: DispatchSourceTimer?
        private var delegate: RTCAudioDeviceDelegate?
        private var at = -Int(CheckSound.rate * CheckSound.silence)
        private var sampleTime = 0.0

        /// The one a check asked for.
        static func asked() -> CheckSound? {
            let set = ProcessInfo.processInfo.environment
            guard let file = set["NR_MICROPHONE_HEARS"], let bytes = FileManager.default.contents(atPath: file)
            else { return nil }
            return CheckSound(heard: bytes, says: set["NR_SPEAKER_SAYS"])
        }

        private init(heard: Data, says: String?) {
            self.heard = heard.withUnsafeBytes { Array($0.bindMemory(to: Int16.self)) }
            if let says { FileManager.default.createFile(atPath: says, contents: nil) }
            self.says = says.flatMap { FileHandle(forWritingAtPath: $0) }
        }

        let deviceInputSampleRate = rate, deviceOutputSampleRate = rate
        let inputIOBufferDuration = 0.01, outputIOBufferDuration = 0.01
        let inputNumberOfChannels = 1, outputNumberOfChannels = 1
        let inputLatency = 0.0, outputLatency = 0.0
        private(set) var isInitialized = false
        private(set) var isPlayoutInitialized = false, isPlaying = false
        private(set) var isRecordingInitialized = false, isRecording = false

        func initialize(with delegate: any RTCAudioDeviceDelegate) -> Bool {
            self.delegate = delegate
            isInitialized = true
            return true
        }

        func terminateDevice() -> Bool {
            timer?.cancel()
            (timer, delegate, isInitialized) = (nil, nil, false)
            return true
        }

        func initializePlayout() -> Bool { isPlayoutInitialized = true; return true }
        func startPlayout() -> Bool { isPlaying = true; run(); return true }
        func stopPlayout() -> Bool { isPlaying = false; return true }
        func initializeRecording() -> Bool { isRecordingInitialized = true; return true }
        func startRecording() -> Bool { isRecording = true; run(); return true }
        func stopRecording() -> Bool { isRecording = false; return true }

        private func run() {
            guard timer == nil else { return }
            let timer = DispatchSource.makeTimerSource(flags: .strict, queue: queue)
            timer.schedule(deadline: .now(), repeating: .milliseconds(10), leeway: .nanoseconds(0))
            timer.setEventHandler { [weak self] in self?.pass() }
            timer.resume()
            self.timer = timer
        }

        /// Ten milliseconds each way.
        private func pass() {
            guard let delegate else { return }
            var flags = AudioUnitRenderActionFlags()
            var time = AudioTimeStamp()
            time.mSampleTime = sampleTime
            time.mHostTime = mach_absolute_time()
            time.mFlags = [.sampleTimeValid, .hostTimeValid]
            sampleTime += Double(Self.frames)
            var samples = [Int16](repeating: 0, count: Self.frames)
            if isRecording {
                for index in samples.indices where heard.indices.contains(at + index) {
                    samples[index] = heard[at + index]
                }
                at += Self.frames
                _ = with(&samples) { delegate.deliverRecordedData(&flags, &time, 0, UInt32(Self.frames), $0, nil, nil) }
            }
            if isPlaying {
                _ = with(&samples) { delegate.getPlayoutData(&flags, &time, 0, UInt32(Self.frames), $0) }
                says?.write(samples.withUnsafeBytes { Data($0) })
            }
        }

        private func with(_ samples: inout [Int16], _ does: (UnsafeMutablePointer<AudioBufferList>) -> OSStatus) -> OSStatus {
            samples.withUnsafeMutableBytes { bytes in
                var list = AudioBufferList(
                    mNumberBuffers: 1,
                    mBuffers: AudioBuffer(
                        mNumberChannels: 1, mDataByteSize: UInt32(bytes.count), mData: bytes.baseAddress))
                return does(&list)
            }
        }
    }
#endif
