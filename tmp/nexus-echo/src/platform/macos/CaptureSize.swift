import Foundation

/// Maps the source pixel size to the fixed 720p capture profile. Does not
/// upscale; rounds down to even dimensions required by common H.264 formats.
struct CaptureSize: Equatable {
    let width: Int
    let height: Int

    static func fit(sourceWidth: Double, sourceHeight: Double) -> CaptureSize? {
        guard sourceWidth.isFinite, sourceHeight.isFinite,
              sourceWidth >= 2, sourceHeight >= 2 else { return nil }
        let scale = min(1, 1280 / sourceWidth, 720 / sourceHeight)
        let w = (sourceWidth * scale / 2).rounded(.down) * 2
        let h = (sourceHeight * scale / 2).rounded(.down) * 2
        guard w >= 2, h >= 2, w <= 1280, h <= 720 else { return nil }
        return CaptureSize(width: Int(w), height: Int(h))
    }
}
