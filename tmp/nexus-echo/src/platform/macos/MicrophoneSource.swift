import AVFoundation
import AudioToolbox
import CoreMedia
import Foundation

/// Experimental, unintegrated microphone source. The owner serializes start and
/// stop on a non-main control queue and must retain this object until stopped.
/// The callback runs synchronously on the capture queue: it must return quickly,
/// and any downstream asynchronous queue must have an explicit bound.
@available(macOS 13.0, *)
final class MicrophoneSource: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate {
    enum SourceError: Error { case unauthorized, noDevice, cannotAddInput, cannotAddOutput, alreadyStarted, failedToStart }
    private let session = AVCaptureSession()
    private let output = AVCaptureAudioDataOutput()
    private let sampleQueue = DispatchQueue(label: "nexus-echo.microphone-samples")
    private let consume: (CMSampleBuffer, CMTime) -> Void
    private var started = false

    /// The second argument is the sample's presentation time in the Core Media
    /// host clock. The sample itself retains its original timing.
    init(consume: @escaping (CMSampleBuffer, CMTime) -> Void) {
        self.consume = consume
        super.init()
    }

    /// The app must include NSMicrophoneUsageDescription and request access
    /// before start(). The system may call the completion on any queue.
    static func requestPermission(_ completion: @escaping (Bool) -> Void) {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: completion(true)
        case .notDetermined: AVCaptureDevice.requestAccess(for: .audio, completionHandler: completion)
        default: completion(false)
        }
    }

    func start() throws {
        dispatchPrecondition(condition: .notOnQueue(.main))
        guard !started else { throw SourceError.alreadyStarted }
        guard AVCaptureDevice.authorizationStatus(for: .audio) == .authorized else { throw SourceError.unauthorized }
        guard let device = AVCaptureDevice.default(for: .audio) else { throw SourceError.noDevice }
        let input = try AVCaptureDeviceInput(device: device)
        session.beginConfiguration()
        guard session.canAddInput(input) else { session.commitConfiguration(); throw SourceError.cannotAddInput }
        session.addInput(input)
        guard session.canAddOutput(output) else {
            session.removeInput(input)
            session.commitConfiguration()
            throw SourceError.cannotAddOutput
        }
        output.audioSettings = [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: 48_000,
            AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
            AVLinearPCMIsNonInterleaved: false
        ]
        session.addOutput(output)
        output.setSampleBufferDelegate(self, queue: sampleQueue)
        session.commitConfiguration()
        session.startRunning()
        guard session.isRunning else {
            output.setSampleBufferDelegate(nil, queue: nil)
            session.removeOutput(output)
            session.removeInput(input)
            throw SourceError.failedToStart
        }
        started = true
    }

    func stop() {
        dispatchPrecondition(condition: .notOnQueue(.main))
        guard started else { return }
        session.stopRunning()
        output.setSampleBufferDelegate(nil, queue: nil)
        // Drain callbacks before the consumer releases its state.
        sampleQueue.sync {}
        for input in session.inputs { session.removeInput(input) }
        session.removeOutput(output)
        started = false
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard CMSampleBufferIsValid(sampleBuffer), let clock = session.synchronizationClock else { return }
        let time = CMSyncConvertTime(sampleBuffer.presentationTimeStamp, from: clock, to: CMClockGetHostTimeClock())
        guard time.isNumeric else { return }
        consume(sampleBuffer, time)
    }
}
