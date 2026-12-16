import AppKit
import Darwin
import Foundation
import ScreenCaptureKit

@available(macOS 14.2, *)
@main
@MainActor
final class CaptureHelper {
    private struct Command: Decodable {
        let version: Int
        let command: String
        let file: String?
    }

    private enum State {
        case idle, selecting, selected(SCContentFilter), capturing(CaptureRun), finished
    }

    private let selector = WindowSelector()
    private let directory: URL
    private var state = State.idle
    private var exitingAfterStop = false

    private init(directory: URL) { self.directory = directory }

    static func main() {
        _ = signal(SIGPIPE, SIG_IGN)
        let arguments = CommandLine.arguments
        guard arguments.count == 2, arguments[1].hasPrefix("/") else {
            fail("Se requiere la ruta absoluta del directorio de grabación")
        }
        let directory = URL(fileURLWithPath: arguments[1], isDirectory: true)
        guard (try? directory.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true else {
            fail("El directorio de grabación no existe o no es accesible")
        }

        let helper = CaptureHelper(directory: directory)
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        helper.listen()
        emit(["event": "ready"])
        app.run()
    }

    private func listen() {
        DispatchQueue.global(qos: .userInitiated).async {
            // Only the parent worker supplies commands on this private pipe.
            while let line = readLine() {
                DispatchQueue.main.sync { self.handle(line) }
            }
            // The parent may have died. Leave any unconfirmed temporary in place.
            Darwin.exit(EXIT_SUCCESS)
        }
    }

    private func handle(_ line: String) {
        guard line.utf8.count <= 4_096,
              let request = try? JSONDecoder().decode(Command.self, from: Data(line.utf8)),
              request.version == 1 else { Self.fail("Mensaje inválido para el helper macOS") }
        switch (request.command, state) {
        case ("select", .idle):
            state = .selecting
            selector.present { [weak self] result in
                guard let self, case .selecting = self.state else { return }
                switch result {
                case .success(.some(let filter)):
                    self.state = .selected(filter)
                    Self.emit(["event": "selected"])
                case .success(.none):
                    self.state = .finished
                    Self.emit(["event": "selection_cancelled"])
                case .failure(let error):
                    Self.fail("Error al seleccionar la ventana: \(error.localizedDescription)")
                }
            }
        case ("start", .selected(let filter)):
            let capture = CaptureRun(directory: directory, emit: Self.emit)
            state = .capturing(capture)
            Task {
                do {
                    try await capture.record(filter: filter)
                    stopped()
                } catch {
                    Self.fail("Error de captura macOS: \(error)")
                }
            }
        case ("segment_ack", .capturing(let capture)):
            guard let file = request.file else { Self.fail("segment_ack sin archivo") }
            do {
                try capture.acknowledge(file: file)
            } catch {
                Self.fail("segment_ack no corresponde al temporal pendiente")
            }
        case ("stop", .capturing(let capture)), ("shutdown", .capturing(let capture)):
            if request.command == "shutdown" { exitingAfterStop = true }
            capture.stop()
        case ("stop", .selecting):
            state = .finished
            selector.cancel()
            stopped()
        case ("stop", .idle), ("stop", .selected):
            stopped()
        case ("stop", .finished):
            break
        case ("shutdown", _):
            Darwin.exit(EXIT_SUCCESS)
        default:
            Self.fail("Comando inesperado para el estado del helper macOS")
        }
    }

    private func stopped() {
        state = .finished
        Self.emit(["event": "stopped"])
        if exitingAfterStop { Darwin.exit(EXIT_SUCCESS) }
    }

    private static func emit(_ event: [String: Any]) {
        var response = event
        response["version"] = 1
        do {
            var data = try JSONSerialization.data(withJSONObject: response)
            data.append(0x0a)
            try FileHandle.standardOutput.write(contentsOf: data)
        } catch {
            Darwin.exit(EXIT_FAILURE)
        }
    }

    private static func fail(_ message: String) -> Never {
        emit(["event": "error", "message": message])
        Darwin.exit(EXIT_FAILURE)
    }
}
