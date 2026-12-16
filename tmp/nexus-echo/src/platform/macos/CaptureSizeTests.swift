import XCTest

final class CaptureSizeTests: XCTestCase {
    func test4KIsScaledRatherThanRejected() {
        XCTAssertEqual(CaptureSize.fit(sourceWidth: 3840, sourceHeight: 2160), CaptureSize(width: 1280, height: 720))
    }
    func testPortraitAndOddDimensions() {
        XCTAssertEqual(CaptureSize.fit(sourceWidth: 2160, sourceHeight: 3840), CaptureSize(width: 404, height: 720))
        XCTAssertEqual(CaptureSize.fit(sourceWidth: 641, sourceHeight: 361), CaptureSize(width: 640, height: 360))
    }
    func testInvalidSizes() {
        XCTAssertNil(CaptureSize.fit(sourceWidth: 0, sourceHeight: 100))
        XCTAssertNil(CaptureSize.fit(sourceWidth: .infinity, sourceHeight: 100))
        XCTAssertNil(CaptureSize.fit(sourceWidth: 100, sourceHeight: .nan))
    }
}
