import AudioToolbox
import CoreMedia
import Foundation

struct SegmentAudio {
    let sample: CMSampleBuffer
    let start: CMTime
    private let rate: CMTimeScale
    private let frames: Int
    var end: CMTime { start + CMTime(value: Int64(frames), timescale: rate) }

    enum Failure: Error { case unsupportedPCM, copyFailed(OSStatus), overflow, discontinuity }

    init(sample: CMSampleBuffer, start: CMTime) throws {
        guard let format = CMSampleBufferGetFormatDescription(sample),
              let description = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee,
              description.mFormatID == kAudioFormatLinearPCM,
              description.mFormatFlags & kAudioFormatFlagIsNonInterleaved == 0,
              description.mChannelsPerFrame == 1,
              description.mSampleRate == 48_000,
              description.mBytesPerFrame == 2,
              let data = CMSampleBufferGetDataBuffer(sample) else { throw Failure.unsupportedPCM }
        let frames = CMSampleBufferGetNumSamples(sample)
        guard frames > 0, Double(frames) / description.mSampleRate <= 0.12,
              CMBlockBufferGetDataLength(data) <= 12 * 1024 else { throw Failure.unsupportedPCM }
        self.sample = sample
        self.start = start
        self.rate = CMTimeScale(description.mSampleRate)
        self.frames = frames
    }

    /// Each PCM frame belongs to the half-open interval containing its PTS.
    func slice(from lower: CMTime, until upper: CMTime, relativeTo origin: CMTime) throws -> CMSampleBuffer? {
        let first = index(at: lower)
        let limit = index(at: upper)
        guard first < limit else { return nil }
        var clipped: CMSampleBuffer? = sample
        if first != 0 || limit != frames {
            let status = CMSampleBufferCopySampleBufferForRange(
                allocator: nil, sampleBuffer: sample, sampleRange: CFRange(location: first, length: limit - first),
                sampleBufferOut: &clipped
            )
            guard status == 0 else { throw Failure.copyFailed(status) }
        }
        guard let clipped else { throw Failure.unsupportedPCM }

        let chunkTime = start + CMTime(value: Int64(first), timescale: rate)
        var timing = CMSampleTimingInfo(duration: CMTime(value: 1, timescale: rate),
                                       presentationTimeStamp: chunkTime - origin, decodeTimeStamp: .invalid)
        var retimed: CMSampleBuffer?
        let status = CMSampleBufferCreateCopyWithNewTiming(
            allocator: nil, sampleBuffer: clipped, sampleTimingEntryCount: 1, sampleTimingArray: &timing,
            sampleBufferOut: &retimed
        )
        guard status == 0, let retimed else { throw Failure.copyFailed(status) }
        return retimed
    }

    private func index(at time: CMTime) -> Int {
        let offset = CMTimeConvertScale(time - start, timescale: rate, method: .roundTowardPositiveInfinity)
        return Int(max(0, min(offset.value, Int64(frames))))
    }
}

/// The device callback never schedules an unbounded task per sample.
final class SegmentAudioInbox {
    static let capacity = 48
    private let lock = NSLock()
    private var chunks: [SegmentAudio] = []
    private var failure: Error?

    func receive(_ sample: CMSampleBuffer, _ time: CMTime) {
        lock.withLock {
            guard failure == nil else { return }
            guard chunks.count < Self.capacity else {
                failure = SegmentAudio.Failure.overflow
                return
            }
            do {
                chunks.append(try SegmentAudio(sample: sample, start: time))
            } catch {
                failure = error
            }
        }
    }

    func drain() throws -> [SegmentAudio] {
        try lock.withLock {
            if let failure { throw failure }
            let batch = chunks
            chunks.removeAll()
            return batch
        }
    }
}
