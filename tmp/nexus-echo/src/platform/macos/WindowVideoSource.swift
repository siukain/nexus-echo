import Foundation
import ScreenCaptureKit
import CoreMedia
import CoreVideo

/// Window video and optional application audio share a capture filter.
/// The caller supplies an explicitly selected window filter and owns audio,
/// encoding, timing, persistence and the lifetime of this object.
@available(macOS 13.0, *)
final class WindowVideoSource: NSObject, SCStreamOutput, SCStreamDelegate {
    struct Frame {
        let pixelBuffer: CVPixelBuffer
        let hostTime: CMTime
    }

    private let audio: SystemAudio?
    init(audio: SystemAudio?) {
        self.audio = audio
        super.init()
    }

    private let lock = NSLock()
    private var latest: Frame?
    private var terminalError: Error?
    private var stream: SCStream?
    private let queue = DispatchQueue(label: "nexus-echo.screen-frames")

    /// Holds at most one frame. The caller receives a retained reference and must
    /// bound its own encoder queue; it must not change the surface in place.
    func snapshot() -> Frame? {
        lock.withLock { latest }
    }

    func failure() -> Error? {
        lock.withLock { terminalError }
    }

    /// The encoder dimensions stay fixed for the whole recording so its
    /// segments can share the same stream signature.
    @available(macOS 14.0, *)
    func start(filter: SCContentFilter) async throws {
        let scale = Double(filter.pointPixelScale)
        let rect = filter.contentRect
        guard let size = CaptureSize.fit(sourceWidth: Double(rect.width) * scale,
                                         sourceHeight: Double(rect.height) * scale) else {
            throw AdapterError.invalidGeometry
        }
        try await start(filter: filter, width: size.width, height: size.height)
    }

    /// A filter must be obtained through an explicit system selection. Starting
    /// requires screen-recording permission, granted outside this adapter. Width
    /// and height are output dimensions, not source dimensions. Use CaptureSize.fit
    /// with the selected window pixel dimensions to apply the reference profile.
    func start(filter: SCContentFilter, width: Int, height: Int) async throws {
        guard lock.withLock({ stream == nil }),
              width >= 2, height >= 2, width <= 1280, height <= 720, width % 2 == 0, height % 2 == 0 else {
            throw AdapterError.invalidState
        }
        let configuration = SCStreamConfiguration()
        configuration.width = width
        configuration.height = height
        configuration.scalesToFit = true
        configuration.minimumFrameInterval = CMTime(value: 1, timescale: 15)
        configuration.queueDepth = 3
        configuration.pixelFormat = kCVPixelFormatType_32BGRA
        if audio != nil {
            configuration.capturesAudio = true
            configuration.excludesCurrentProcessAudio = true
            configuration.sampleRate = 48_000
            configuration.channelCount = 1
        }
        let next = SCStream(filter: filter, configuration: configuration, delegate: self)
        if audio != nil {
            try next.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue)
        }
        try next.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        lock.withLock {
            latest = nil
            terminalError = nil
            stream = next
        }
        do {
            try await next.startCapture()
        } catch {
            _ = detachStream()
            throw error
        }
    }

    func stop() async throws {
        guard let current = detachStream() else { return }
        try await current.stopCapture()
    }

    private func detachStream() -> SCStream? {
        lock.withLock {
            let current = stream
            stream = nil
            latest = nil
            return current
        }
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
                of outputType: SCStreamOutputType) {
        if outputType == .audio, let audio, sampleBuffer.isValid, let clock = stream.synchronizationClock {
            let time = CMSyncConvertTime(sampleBuffer.presentationTimeStamp, from: clock, to: CMClockGetHostTimeClock())
            audio.receive(sampleBuffer, at: time)
            return
        }
        guard outputType == .screen, CMSampleBufferIsValid(sampleBuffer),
              let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let rawStatus = attachments.first?[.status] as? Int,
              let status = SCFrameStatus(rawValue: rawStatus) else { return }
        if status == .stopped {
            self.stream(stream, didStopWithError: AdapterError.sourceStopped)
            return
        }
        guard status == .complete,
              let frame = CMSampleBufferGetImageBuffer(sampleBuffer),
              let clock = stream.synchronizationClock else { return }
        let time = CMSyncConvertTime(sampleBuffer.presentationTimeStamp, from: clock, to: CMClockGetHostTimeClock())
        guard time.isNumeric else { return }
        lock.withLock {
            guard self.stream === stream, terminalError == nil else { return }
            if let latest, CMTimeCompare(time, latest.hostTime) <= 0 { return }
            latest = Frame(pixelBuffer: frame, hostTime: time)
        }
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        lock.withLock {
            guard self.stream === stream else { return }
            terminalError = error
            latest = nil
        }
    }

    enum AdapterError: Error { case invalidState, invalidGeometry, sourceStopped }
}


