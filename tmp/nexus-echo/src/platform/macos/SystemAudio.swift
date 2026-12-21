import AudioToolbox
import CoreMedia
import Foundation

/// The screen stream and microphone use the host clock. Keep the original
/// microphone timeline, even if the selected application is silent.
final class SystemAudio {
    private let lock = NSLock()
    private var packets: [(start: Int64, values: [Float])] = []
    private var failed = false
    private static func frame(_ time: CMTime) -> Int64 {
        CMTimeConvertScale(time, timescale: 48_000, method: .roundHalfAwayFromZero).value
    }

    func receive(_ sample: CMSampleBuffer, at time: CMTime) {
        guard time.isNumeric, let format = sample.formatDescription,
              let pcm = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee,
              pcm.mFormatID == kAudioFormatLinearPCM,
              pcm.mFormatFlags & kAudioFormatFlagIsFloat != 0,
              pcm.mChannelsPerFrame == 1, pcm.mSampleRate == 48_000,
              pcm.mBytesPerFrame == 4, let data = sample.dataBuffer,
              sample.numSamples > 0, sample.numSamples <= 5760 else {
            lock.withLock { failed = true }
            return
        }
        var values = [Float](repeating: 0, count: sample.numSamples)
        let result = values.withUnsafeMutableBytes {
            CMBlockBufferCopyDataBytes(data, atOffset: 0, dataLength: $0.count, destination: $0.baseAddress!)
        }
        lock.withLock {
            guard result == 0, packets.count < 128 else { failed = true; return }
            packets.append((Self.frame(time), values))
        }
    }

    static func overlay(_ samples: [Float], offset: Int, onto mic: inout [Int16]) {
        let first = max(0, -offset)
        let end = min(samples.count, mic.count - offset)
        guard first < end else { return }
        for i in first..<end where samples[i].isFinite {
            let value = Float(mic[offset+i]) + min(1, max(-1, samples[i])) * 32767
            mic[offset+i] = Int16(clamping: Int(value.rounded()))
        }
    }

    static func samples(_ sample: CMSampleBuffer) throws -> [Int16] {
        guard sample.numSamples > 0, let data = sample.dataBuffer else { throw SegmentAudio.Failure.unsupportedPCM }
        var values = [Int16](repeating:0,count:sample.numSamples)
        let status = values.withUnsafeMutableBytes {
            CMBlockBufferCopyDataBytes(data, atOffset:0, dataLength:$0.count, destination:$0.baseAddress!)
        }
        guard status == 0 else { throw SegmentAudio.Failure.copyFailed(status) }
        return values
    }

    func mix(_ sample: CMSampleBuffer, origin: CMTime, observe: (([Int16],[Int16])->Void)? = nil) throws -> CMSampleBuffer {
        let first = Self.frame(origin + sample.presentationTimeStamp)
        let count = sample.numSamples
        guard let format = sample.formatDescription else { throw SegmentAudio.Failure.unsupportedPCM }
        var mic = try Self.samples(sample)
        let original = mic
        var remote = [Int16](repeating:0,count:count)
        try lock.withLock {
            guard !failed else { throw AudioError.unsupportedOrOverloaded }
            for packet in packets where packet.start < first + Int64(count) {
                Self.overlay(packet.values, offset: Int(packet.start - first), onto: &mic)
                Self.overlay(packet.values, offset: Int(packet.start - first), onto: &remote)
            }
            packets.removeAll { $0.start + Int64($0.values.count) <= first + Int64(count) }
        }
        observe?(original,remote)
        // Core Media slices share their source buffer. Write to a private copy.
        var block: CMBlockBuffer?
        var status = CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil,
            blockLength: count * 2, blockAllocator: nil, customBlockSource: nil,
            offsetToData: 0, dataLength: count * 2, flags: 0, blockBufferOut: &block)
        guard status == 0, let block else { throw SegmentAudio.Failure.copyFailed(status) }
        status = mic.withUnsafeBytes {
            CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block,
                                          offsetIntoDestination: 0, dataLength: $0.count)
        }
        guard status == 0 else { throw SegmentAudio.Failure.copyFailed(status) }
        var result: CMSampleBuffer?
        status = CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator: nil,
            dataBuffer: block, formatDescription: format, sampleCount: count,
            presentationTimeStamp: sample.presentationTimeStamp, packetDescriptions: nil,
            sampleBufferOut: &result)
        guard status == 0, let result else { throw SegmentAudio.Failure.copyFailed(status) }
        return result
    }

    enum AudioError: Error { case unsupportedOrOverloaded }
}

// Read each channel before mixing. Only the opt-in transcription path buffers PCM.
struct ChannelMeter {
    private var peak = 0
    private var quietFrames = 0
    private var frames = 0
    private var voiced = 0
    private var pcm: [Int16] = []
    private var firstMS: Int64 = 0

    mutating func add(_ values: [Int16], at ms: Int64, transcribe: Bool) {
        let level = values.reduce(0) { max($0, abs(Int($1))) }
        peak = max(peak, level)
        frames += values.count
        if level < 104 { quietFrames += values.count } else { quietFrames = 0 }
        if level >= 328 { voiced += values.count }
        if transcribe {
            if pcm.isEmpty { firstMS = ms }
            pcm.append(contentsOf: values)
        }
    }

    mutating func reading() -> [String:Int] {
        defer { peak = 0 }
        return ["peak":peak, "quiet":quietFrames / 48000, "activeMs":voiced / 48, "totalMs":frames / 48]
    }

    mutating func packet(channel: String, flush: Bool) -> [String:Any]? {
        // Prefer pauses between phrases. Bound continuous speech to six seconds.
        guard !pcm.isEmpty && (flush || pcm.count >= 288000 || (pcm.count >= 48000 && quietFrames >= 16800)) else { return nil }
        defer { pcm.removeAll(keepingCapacity:true) }
        guard pcm.contains(where: { abs(Int($0)) >= 104 }) else { return nil }
        let length = UInt32(pcm.count * 2)
        var wav = Data("RIFF".utf8)
        func put<T: FixedWidthInteger>(_ n: T) {
            var le = n.littleEndian
            withUnsafeBytes(of:&le) { wav.append(contentsOf:$0) }
        }
        put(length + 36)
        wav.append(Data("WAVEfmt ".utf8))
        put(UInt32(16)); put(UInt16(1)); put(UInt16(1)); put(UInt32(48000))
        put(UInt32(96000)); put(UInt16(2)); put(UInt16(16))
        wav.append(Data("data".utf8)); put(length)
        pcm.withUnsafeBytes { wav.append(contentsOf:$0) }
        return ["event":"local_pcm","speaker":channel,"chunkStartMs":firstMS,"durationMs":pcm.count / 48,"audio":wav.base64EncodedString()]
    }
}

struct CaptureUsage {
    private var lastTime = ProcessInfo.processInfo.systemUptime
    private var lastCPU = clock()
    mutating func read() -> [String:Int] {
        let time = ProcessInfo.processInfo.systemUptime
        let cpu = clock()
        let percent = Double(cpu - lastCPU) * 100 / Double(CLOCKS_PER_SEC) / max(0.001,time-lastTime)
        lastTime = time
        lastCPU = cpu
        var usage = rusage()
        getrusage(RUSAGE_SELF, &usage)
        return ["cpu":max(0,Int(percent.rounded())),"peakMiB":Int(usage.ru_maxrss)/1048576]
    }
}
