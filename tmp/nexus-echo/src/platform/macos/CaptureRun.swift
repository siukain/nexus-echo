import CoreMedia
import CoreVideo
import Foundation
import ScreenCaptureKit

@available(macOS 14.2, *)
@MainActor
final class CaptureRun {
    enum Failure: Error { case permissionDenied, firstSamplesTimeout, captureLag, ackTimeout, unexpectedAck }

    private struct PendingSegment {
        let file: String
        let deadline: CMTime
        var announced = false
    }

    private let directory: URL
    private let emit: @MainActor ([String: Any]) -> Void
    private let session = UUID().uuidString.lowercased()
    private let video = WindowVideoSource()
    private let inbox = SegmentAudioInbox()
    private let microphoneQueue = DispatchQueue(label: "nexus-echo.microphone-control")
    private var encoder: SegmentEncoder?
    private var pending: PendingSegment?
    private var failure: Error?
    private var stopping = false
    private var audio: [SegmentAudio] = []
    private var audioWatermark: CMTime?
    private var audioCursor: CMTime?

    init(directory: URL, emit: @escaping @MainActor ([String: Any]) -> Void) {
        self.directory = directory
        self.emit = emit
    }

    func stop() { stopping = true }

    func acknowledge(file: String) throws {
        guard let pending, pending.announced, pending.file == file else { throw Failure.unexpectedAck }
        self.pending = nil
    }

    func record(filter: SCContentFilter) async throws {
        let authorized = await withCheckedContinuation { (continuation: CheckedContinuation<Bool, Never>) in
            MicrophoneSource.requestPermission { continuation.resume(returning: $0) }
        }
        guard !stopping else { return }
        guard authorized else { throw Failure.permissionDenied }
        let inbox = self.inbox
        let microphone = MicrophoneSource(consume: inbox.receive)
        do {
            try await video.start(filter: filter)
            try await setMicrophone(microphone, running: true)
            try await writeSegments()
        } catch {
            pending = nil
            encoder?.cancel()
            try? await setMicrophone(microphone, running: false)
            try? await video.stop()
            throw error
        }
        try await setMicrophone(microphone, running: false)
        try await video.stop()
    }

    private func setMicrophone(_ source: MicrophoneSource, running: Bool) async throws {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            microphoneQueue.async {
                do {
                    if running { try source.start() } else { source.stop() }
                    continuation.resume()
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private func writeSegments() async throws {
        let warmupDeadline = now + CMTime(seconds: 2, preferredTimescale: 1_000)
        var firstFrame: WindowVideoSource.Frame?
        while !stopping {
            try collectAudio()
            firstFrame = video.snapshot()
            if firstFrame != nil, !audio.isEmpty { break }
            guard now < warmupDeadline else { throw Failure.firstSamplesTimeout }
            try await pause()
        }
        guard !stopping, var frame = firstFrame, let firstAudio = audio.first else { return }
        let origin = max(frame.hostTime, firstAudio.start)
        let dimensions = CaptureSize(width: CVPixelBufferGetWidth(frame.pixelBuffer),
                                     height: CVPixelBufferGetHeight(frame.pixelBuffer))
        var index: Int64 = 0
        var segmentStart = origin
        var file = filename(index)
        var writer = try makeEncoder(file, dimensions)
        emit(["event": "recording"])

        while true {
            try checkPending()
            try collectAudio()
            let time = now
            let frameDuration = CMTime(value: 1, timescale: 15)
            let nextFrame = segmentStart + CMTime(value: Int64(writer.videoFrames), timescale: 15)
            if !stopping, writer.videoFrames < 30, nextFrame <= time {
                guard time - nextFrame < CMTime(value: 1, timescale: 5) else { throw Failure.captureLag }
                if let latest = video.snapshot(), latest.hostTime < nextFrame + frameDuration { frame = latest }
                try writer.appendVideo(frame.pixelBuffer)
            }

            let frameCount = writer.videoFrames
            if stopping && frameCount == 0 { writer.cancel(); break }
            let end = segmentStart + CMTime(value: Int64(frameCount), timescale: 15)
            let closing = stopping || frameCount == 30
            let audioComplete = audioWatermark.map { $0 >= end } ?? false
            try appendAudio(to: writer, origin: segmentStart, until: end, clipLastChunk: closing && audioComplete)

            if closing && audioComplete {
                guard audioCursor.map({ end - $0 <= CMTime(value: 2, timescale: 1_000) }) == true else {
                    throw SegmentAudio.Failure.discontinuity
                }
                if stopping { try await waitForAck() }
                guard pending == nil else { throw Failure.ackTimeout }
                let startMS = index * 2_000
                let endMS = startMS + Int64((frameCount * 1_000 + 7) / 15)
                try finish(writer, file: file, startMS: startMS, endMS: endMS)
                if stopping { break }
                index += 1
                segmentStart = end
                file = filename(index)
                writer = try makeEncoder(file, dimensions)
                audioCursor = nil
            } else if let watermark = audioWatermark, time - watermark > CMTime(value: 1, timescale: 5) {
                throw SegmentAudio.Failure.discontinuity
            }
            try await pause()
        }
        try await waitForAck()
    }

    private func collectAudio() throws {
        if let error = video.failure() { throw error }
        let tolerance = CMTime(value: 1, timescale: 20)
        for chunk in try inbox.drain() {
            if let watermark = audioWatermark,
               chunk.start - watermark > tolerance || watermark - chunk.start > tolerance {
                throw SegmentAudio.Failure.discontinuity
            }
            audioWatermark = max(audioWatermark ?? chunk.end, chunk.end)
            guard audio.count < SegmentAudioInbox.capacity else { throw SegmentAudio.Failure.overflow }
            audio.append(chunk)
        }
    }

    private func appendAudio(to writer: SegmentEncoder, origin: CMTime, until end: CMTime,
                             clipLastChunk: Bool) throws {
        while let chunk = audio.first, chunk.start < end {
            let lower = max(origin, audioCursor ?? origin)
            if chunk.end <= lower {
                audio.removeFirst()
                continue
            }
            if chunk.end > end && !clipLastChunk { break }
            if let sample = try chunk.slice(from: lower, until: end, relativeTo: origin) {
                guard chunk.start - lower <= CMTime(value: 1, timescale: 20) else {
                    throw SegmentAudio.Failure.discontinuity
                }
                try writer.appendAudio(sample)
                audioCursor = min(chunk.end, end)
            }
            if chunk.end > end { break }
            audio.removeFirst()
        }
    }

    private func finish(_ writer: SegmentEncoder, file: String, startMS: Int64, endMS: Int64) throws {
        pending = PendingSegment(file: file, deadline: now + CMTime(value: 2, timescale: 1))
        try writer.finish { result in
            DispatchQueue.main.async { [weak self] in
                guard let self, self.pending?.file == file else { return }
                switch result {
                case .success:
                    self.pending?.announced = true
                    self.emit(["event": "segment_ready", "file": file, "start_ms": startMS, "end_ms": endMS])
                case .failure(let error):
                    self.failure = error
                }
            }
        }
        encoder = nil
    }

    private func makeEncoder(_ file: String, _ dimensions: CaptureSize) throws -> SegmentEncoder {
        let created = try SegmentEncoder(url: directory.appendingPathComponent(file), size: dimensions)
        encoder = created
        return created
    }

    private func checkPending() throws {
        if let failure { throw failure }
        if let pending, pending.deadline <= now { throw Failure.ackTimeout }
    }

    private func waitForAck() async throws {
        while pending != nil {
            try checkPending()
            try await pause()
        }
    }

    private var now: CMTime { CMClockGetTime(CMClockGetHostTimeClock()) }

    private func pause() async throws {
        try await Task.sleep(nanoseconds: 4_000_000)
    }

    private func filename(_ index: Int64) -> String { "helper-\(session)-\(index).mp4.tmp" }
}
