import Foundation
import ScreenCaptureKit

/// Experimental selection boundary. All public calls and completions are
/// delivered on the main queue. Retain this object until a completion arrives.
/// It intentionally passes an in-process filter, never a media buffer or an
/// unstable window identifier through the worker's NDJSON protocol.
@available(macOS 14.2, *)
final class WindowSelector: NSObject, SCContentSharingPickerObserver {
    enum SelectionError: Error { case alreadySelecting, unexpectedContent }
    typealias Completion = (Result<SCContentFilter?, Error>) -> Void
    private var completion: Completion?
    private let picker = SCContentSharingPicker.shared

    func present(completion: @escaping Completion) {
        dispatchPrecondition(condition: .onQueue(.main))
        guard self.completion == nil else {
            completion(.failure(SelectionError.alreadySelecting))
            return
        }
        self.completion = completion
        var configuration = SCContentSharingPickerConfiguration()
        configuration.allowedPickerModes = [.singleWindow]
        configuration.allowsChangingSelectedContent = false
        picker.defaultConfiguration = configuration
        picker.add(self)
        picker.isActive = true
        picker.present(using: .window)
    }

    func contentSharingPicker(_ picker: SCContentSharingPicker, didCancelFor stream: SCStream?) {
        guard stream == nil else { return }
        DispatchQueue.main.async { self.finish(.success(nil)) }
    }

    func contentSharingPicker(_ picker: SCContentSharingPicker, didUpdateWith filter: SCContentFilter, for stream: SCStream?) {
        guard stream == nil else { return }
        DispatchQueue.main.async {
            guard filter.style == .window else {
                self.finish(.failure(SelectionError.unexpectedContent))
                return
            }
            self.finish(.success(filter))
        }
    }

    func contentSharingPickerStartDidFailWithError(_ error: Error) {
        DispatchQueue.main.async { self.finish(.failure(error)) }
    }

    func cancel() {
        finish(.success(nil))
    }

    private func finish(_ result: Result<SCContentFilter?, Error>) {
        dispatchPrecondition(condition: .onQueue(.main))
        guard let callback = completion else { return }
        completion = nil
        picker.remove(self)
        picker.isActive = false
        callback(result)
    }
}
