import EventKit
import Foundation

// Only the picker asks for access. A refresh never triggers a new permission prompt.
@available(macOS 14.2, *)
enum CalendarReader {
    static func run(_ request: [String: Any], reply: @escaping ([String: Any]) -> Void) {
        let store = EKEventStore()
        let selected = request["id"] as? String
        let read = {
            let calendars = store.calendars(for: .event)
            guard let id = selected else {
                let choices = calendars.map { calendar in
                    ["name": calendar.title, "account": calendar.source.title,
                     "id": calendar.calendarIdentifier]
                }
                reply(["calendars": choices])
                return
            }
            guard let calendar = calendars.first(where: { $0.calendarIdentifier == id }) else {
                reply(["error": "missing"])
                return
            }
            let now = Date()
            let end = Calendar.current.date(byAdding: .day, value: 7, to: now)!
            let predicate = store.predicateForEvents(withStart: now, end: end, calendars: [calendar])
            let formatter = DateFormatter()
            formatter.dateStyle = .medium
            formatter.timeStyle = .short
            let rows = store.events(matching: predicate)
                .filter { $0.status != .canceled && $0.startDate >= now && $0.startDate < end }
                .sorted { $0.startDate < $1.startDate }
                .prefix(25).map { event -> [String: Any] in
                    let title = (event.title ?? "").components(separatedBy: .newlines).joined(separator: " ")
                    return ["kind": "event", "name": String(title.prefix(180)),
                            "start": formatter.string(from: event.startDate),
                            "time": Int64(event.startDate.timeIntervalSince1970 * 1000)]
                }
            reply(["rows": rows, "name": calendar.title])
        }
        switch EKEventStore.authorizationStatus(for: .event) {
        case .fullAccess: read()
        case .notDetermined, .writeOnly:
            guard selected == nil else { reply(["error": "denied"]); return }
            store.requestFullAccessToEvents { granted, _ in
                if granted { read() } else { reply(["error": "denied"]) }
            }
        default: reply(["error": "denied"])
        }
    }
}
