import AVFoundation
import AudioToolbox
import CoreMedia
import CoreVideo
import Foundation

/// One MP4 in the worker's staging directory. Only the worker publishes it.
final class SegmentEncoder {
    private let writer: AVAssetWriter
    private let video: AVAssetWriterInput
    private let audio: AVAssetWriterInput
    private let pixels: AVAssetWriterInputPixelBufferAdaptor
    private let width: Int
    private let height: Int
    private var audioFrames = 0
    private(set) var videoFrames = 0

    enum Failure: Error { case settings, wrongFrameSize, appendVideo, appendAudio, emptyTrack, unfinished }

    init(url: URL, size: CaptureSize) throws {
        let width = size.width
        let height = size.height
        self.width = width
        self.height = height
        guard width >= 2, height >= 2, width <= 1280, height <= 720,
              width.isMultiple(of: 2), height.isMultiple(of: 2) else { throw Failure.wrongFrameSize }

        writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        video = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: width,
            AVVideoHeightKey: height,
            AVVideoCompressionPropertiesKey: [
                AVVideoProfileLevelKey: AVVideoProfileLevelH264Main31,
                AVVideoAverageBitRateKey: 2_500_000,
                AVVideoExpectedSourceFrameRateKey: 15,
                AVVideoMaxKeyFrameIntervalKey: 30,
                AVVideoAllowFrameReorderingKey: false
            ]
        ])
        audio = AVAssetWriterInput(mediaType: .audio, outputSettings: [
            AVFormatIDKey: kAudioFormatMPEG4AAC,
            AVSampleRateKey: 48_000,
            AVNumberOfChannelsKey: 1,
            AVEncoderBitRateKey: 64_000
        ])
        pixels = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: video, sourcePixelBufferAttributes: nil)
        video.expectsMediaDataInRealTime = true
        video.mediaTimeScale = 600
        audio.expectsMediaDataInRealTime = true
        writer.movieTimeScale = 600
        guard writer.canAdd(video), writer.canAdd(audio) else { throw Failure.settings }
        writer.add(video)
        writer.add(audio)
        guard writer.startWriting() else { throw writer.error ?? Failure.settings }
        writer.startSession(atSourceTime: .zero)
    }

    func appendVideo(_ frame: CVPixelBuffer) throws {
        guard CVPixelBufferGetWidth(frame) == width, CVPixelBufferGetHeight(frame) == height else {
            throw Failure.wrongFrameSize
        }
        let time = CMTime(value: Int64(videoFrames), timescale: 15)
        guard video.isReadyForMoreMediaData, pixels.append(frame, withPresentationTime: time) else {
            throw writer.error ?? Failure.appendVideo
        }
        videoFrames += 1
    }

    func appendAudio(_ sample: CMSampleBuffer) throws {
        guard audio.isReadyForMoreMediaData, audio.append(sample) else {
            throw writer.error ?? Failure.appendAudio
        }
        audioFrames += CMSampleBufferGetNumSamples(sample)
    }

    func finish(completion: @escaping (Result<Void, Error>) -> Void) throws {
        guard videoFrames > 0, audioFrames > 0 else { throw Failure.emptyTrack }
        writer.endSession(atSourceTime: CMTime(value: Int64(videoFrames), timescale: 15))
        video.markAsFinished()
        audio.markAsFinished()
        let writer = self.writer
        writer.finishWriting {
            if writer.status == .completed {
                completion(.success(()))
            } else {
                completion(.failure(writer.error ?? Failure.unfinished))
            }
        }
    }

    func cancel() {
        if writer.status == .writing { writer.cancelWriting() }
    }
}
