import AudioToolbox
import CoreMedia
import Foundation

@main
struct SystemAudioTests {
    static func sample<T>(_ values: [T], floating: Bool, frame: Int64) -> CMSampleBuffer {
        let width = UInt32(MemoryLayout<T>.size)
        var pcm = AudioStreamBasicDescription(mSampleRate: 48000, mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: (floating ? kAudioFormatFlagIsFloat : kAudioFormatFlagIsSignedInteger) | kAudioFormatFlagIsPacked,
            mBytesPerPacket: width, mFramesPerPacket: 1, mBytesPerFrame: width,
            mChannelsPerFrame: 1, mBitsPerChannel: width*8, mReserved: 0)
        var format: CMAudioFormatDescription?
        precondition(CMAudioFormatDescriptionCreate(allocator: nil, asbd: &pcm, layoutSize: 0, layout: nil,
            magicCookieSize: 0, magicCookie: nil, extensions: nil, formatDescriptionOut: &format) == 0)
        var block: CMBlockBuffer?
        let count = values.count * Int(width)
        precondition(CMBlockBufferCreateWithMemoryBlock(allocator:nil, memoryBlock:nil, blockLength:count,
            blockAllocator:nil, customBlockSource:nil, offsetToData:0, dataLength:count, flags:0, blockBufferOut:&block)==0)
        precondition(values.withUnsafeBytes { CMBlockBufferReplaceDataBytes(with:$0.baseAddress!, blockBuffer:block!,
            offsetIntoDestination:0, dataLength:count) } == 0)
        var result: CMSampleBuffer?
        precondition(CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator:nil, dataBuffer:block!,
            formatDescription:format!, sampleCount:values.count, presentationTimeStamp:CMTime(value:frame,timescale:48000),
            packetDescriptions:nil, sampleBufferOut:&result)==0)
        return result!
    }

    static func read(_ sample: CMSampleBuffer) -> [Int16] {
        var values = [Int16](repeating:0,count:sample.numSamples)
        precondition(values.withUnsafeMutableBytes {
            CMBlockBufferCopyDataBytes(sample.dataBuffer!, atOffset:0, dataLength:$0.count, destination:$0.baseAddress!)
        } == 0)
        return values
    }

    static func main() throws {
        let origin = CMTime(value:96000,timescale:48000)
        let mixer = SystemAudio()
        let signal: [Float] = [0.5,1,-1,0.25]
        mixer.receive(sample(signal,floating:true,frame:96001), at:CMTime(value:96001,timescale:48000))
        let mic = sample([Int16(50),0,2000],floating:false,frame:0)
        var meter = ChannelMeter()
        meter.add([Int16](repeating:0,count:480000),at:0,transcribe:false)
        precondition(meter.reading()["quiet"] == 10)
        precondition(meter.packet(channel:"yo",flush:true) == nil)
        meter.add([Int16.min,0,1],at:1234,transcribe:true)
        let level = meter.reading()
        precondition(level["quiet"] == 0 && level["peak"] == 32768)
        let packet = meter.packet(channel:"yo",flush:true)!
        let wav = Data(base64Encoded:packet["audio"] as! String)!
        precondition(wav.count == 50 && wav.prefix(4) == Data("RIFF".utf8))
        precondition(packet["chunkStartMs"] as? Int64 == 1234)
        let first = try mixer.mix(mic,origin:origin) { local, remote in
            precondition(local == [50,0,2000] && remote == [0,16384,32767])
        }
        precondition(read(first) == [50,16384,32767] && read(mic) == [50,0,2000])
        let next = try mixer.mix(sample([Int16(-500),0,60],floating:false,frame:0),
            origin:CMTime(value:96003,timescale:48000))
        precondition(read(next) == [-32768,8192,60])
        let silent = try mixer.mix(mic,origin:CMTime(value:97000,timescale:48000))
        precondition(read(silent) == read(mic))
        precondition(CaptureSize.fit(sourceWidth:3840,sourceHeight:2160) == CaptureSize(width:1280,height:720))
        print("OK · PCM 48 kHz, sincronía, saturación, silencio y escala 4K")
    }
}
