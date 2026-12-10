#if os(iOS) && canImport(AlarmKit)
import AlarmKit
import SwiftUI
#endif
#if os(macOS)
import AVFoundation
#endif
import Foundation
import ShazamKit
import UserNotifications

/// Acting on the device the way Siri does: timers and alarms (local notifications, every platform) and, on the Mac,
/// the user's Shortcuts (`/usr/bin/shortcuts`) and AppleScript (`osascript`) for everything else that is scriptable:
/// volume, apps, Music, Focus, dark mode, Messages… Shortcuts and AppleScript ask before each run by default.
@MainActor
enum SystemActions {
    static var enabled: Bool {
        get { UserDefaults.standard.object(forKey: "systemActionsEnabled") as? Bool ?? true }
        set { UserDefaults.standard.set(newValue, forKey: "systemActionsEnabled") }
    }

    static let timerTools: Set<String> = ["set_timer", "set_alarm", "list_timers", "cancel_timer", "identify_song"]
#if os(macOS)
    static let macTools: Set<String> = ["list_shortcuts", "run_shortcut", "run_applescript"]
#else
    static let macTools: Set<String> = []
#endif
    static var names: Set<String> { timerTools.union(macTools) }

    private static func function(_ name: String, _ description: String, _ properties: [String: Any], required: [String] = []) -> [String: Any] {
        ["type": "function", "function": ["name": name, "description": description,
                                          "parameters": ["type": "object", "properties": properties, "required": required]]]
    }

    static var definitions: [[String: Any]] {
        var tools = [
            function("set_timer", "Start a countdown timer; a notification with a sound goes off when it ends.", [
                "seconds": ["type": "integer", "description": "Length of the timer in seconds, e.g. 600 for ten minutes."],
                "label": ["type": "string", "description": "What it is for, e.g. \"Pasta\"."]
            ], required: ["seconds"]),
            function("set_alarm", "Set an alarm at a time of day; a notification with a sound goes off then.", [
                "time": ["type": "string", "description": "Local time, \"07:30\", or an ISO 8601 date-time for a particular day."],
                "label": ["type": "string"],
                "repeat": ["type": "string", "enum": ["none", "daily", "weekdays", "weekends"]]
            ], required: ["time"]),
            function("list_timers", "The timers and alarms that are set, with their ids.", [:]),
            function("cancel_timer", "Cancel a timer or alarm by its id from list_timers, or all of them with id \"all\".", [
                "id": ["type": "string"]
            ], required: ["id"]),
            function("identify_song", "Listen through the microphone for up to 20 seconds and recognise the song that is playing with Shazam: title, artist, album and links. Use it when the user asks what song is playing.", [:])
        ]
#if os(macOS)
        tools += [
            function("list_shortcuts", "The names of the user's Shortcuts on this Mac (Shortcuts app).", [:]),
            function("run_shortcut", "Run one of the user's Shortcuts by its exact name and return its output.", [
                "name": ["type": "string"],
                "input": ["type": "string", "description": "Optional text passed to the shortcut as its input."]
            ], required: ["name"]),
            function("run_applescript", "Run AppleScript on this Mac and return its result: set the volume, open or quit apps, control Music, switch dark mode, send a message with Messages, show something in Finder, and anything else apps let AppleScript do.", [
                "script": ["type": "string"]
            ], required: ["script"])
        ]
#endif
        return tools
    }

    static var systemPrompt: String {
        var text = "You can act on the user's device the way Siri does: set_timer, set_alarm, list_timers, cancel_timer, and identify_song to recognise the music playing nearby with Shazam."
#if os(macOS)
        text += " On this Mac you can also run the user's Shortcuts (list_shortcuts, then run_shortcut; they often cover Focus, Home devices, music and messages) and run_applescript for anything else scriptable (volume: `set volume output volume 50`, apps, Music, dark mode via System Events, Messages, Finder). Prefer a fitting shortcut, keep scripts short, and say something was done only after the tool succeeded."
#endif
        return text
    }

    /// Title and detail for the approval card.
    static func approval(_ name: String, _ arguments: [String: Any]) -> (title: String, detail: String)? {
        switch name {
        case "run_shortcut":
            return ("Run the shortcut “\(arguments["name"] as? String ?? "")”?", arguments["input"] as? String ?? "")
        case "run_applescript":
            return ("Run this AppleScript on your Mac?", arguments["script"] as? String ?? "")
        default:
            return nil
        }
    }

    enum ActionError: LocalizedError {
        case message(String)
        var errorDescription: String? { if case let .message(text) = self { text } else { nil } }
    }

    static func run(_ name: String, _ arguments: [String: Any]) async throws -> String {
        switch name {
        case "set_timer": return try await setTimer(arguments)
        case "set_alarm": return try await setAlarm(arguments)
        case "list_timers": return await listTimers()
        case "cancel_timer": return await cancel(arguments["id"] as? String ?? "")
        case "identify_song": return try await identifySong()
#if os(macOS)
        case "list_shortcuts": return try await shortcuts(["list"])
        case "run_shortcut": return try await runShortcut(arguments)
        case "run_applescript": return try await appleScript(arguments["script"] as? String ?? "")
#endif
        default: throw ActionError.message("Unknown tool \(name).")
        }
    }

    // MARK: Timers and alarms

    private static let center = UNUserNotificationCenter.current()

    private static func authorize() async throws {
        guard Notifier.available else { throw ActionError.message("Timers need the app (not available here).") }
        let settings = await center.notificationSettings()
        if settings.authorizationStatus == .notDetermined {
            _ = try? await center.requestAuthorization(options: [.alert, .sound, .badge])
        }
        let after = await center.notificationSettings()
        if after.authorizationStatus == .denied {
            throw ActionError.message("Notifications are off for Blablador, so a timer couldn't ring. The user can turn them on in System Settings → Notifications → Blablador.")
        }
    }

    private static func content(_ title: String, _ label: String?, when: Date) -> UNMutableNotificationContent {
        let content = UNMutableNotificationContent()
        content.title = (label?.isEmpty == false ? label! : title)
        content.body = label?.isEmpty == false ? title : ""
        content.sound = sound(alarm: title == "Alarm")
        content.interruptionLevel = .timeSensitive
        content.userInfo = ["timer": true, "label": label ?? "", "fires": when.timeIntervalSince1970]
        return content
    }

    /// The device's own timer and alarm tones. On the Mac, Radial (the iPhone's timer) and Radar (its alarm) from the
    /// system's ringtone library, repeated to just under the 30 seconds a notification sound may last and saved where
    /// notifications look for sounds (~/Library/Sounds); a single plain notification blip was easy to miss.
    private static func sound(alarm: Bool) -> UNNotificationSound {
#if os(macOS)
        let name = alarm ? "Blablador Alarm.caf" : "Blablador Timer.caf"
        if let folder = FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask).first?.appendingPathComponent("Sounds") {
            let target = folder.appendingPathComponent(name)
            if FileManager.default.fileExists(atPath: target.path) || makeTone(alarm ? "Radar" : "Radial-EncoreInfinitum", to: target) {
                return UNNotificationSound(named: UNNotificationSoundName(name))
            }
        }
        return .default
#else
        return .defaultCritical
#endif
    }

#if os(macOS)
    nonisolated static func makeTone(_ ringtone: String, to target: URL, seconds: Double = 29) -> Bool {
        let source = URL(fileURLWithPath: "/System/Library/PrivateFrameworks/ToneLibrary.framework/Versions/A/Resources/Ringtones/\(ringtone).m4r")
        guard let input = try? AVAudioFile(forReading: source),
              let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 22_050, channels: 1, interleaved: false),
              let converter = AVAudioConverter(from: input.processingFormat, to: format),
              let whole = AVAudioPCMBuffer(pcmFormat: input.processingFormat, frameCapacity: AVAudioFrameCount(input.length)) else { return false }
        do {
            try input.read(into: whole)
            let ratio = format.sampleRate / input.processingFormat.sampleRate
            guard let tone = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(Double(whole.frameLength) * ratio) + 1024) else { return false }
            var fed = false
            var problem: NSError?
            converter.convert(to: tone, error: &problem) { _, status in
                if fed { status.pointee = .endOfStream; return nil }
                fed = true; status.pointee = .haveData; return whole
            }
            guard problem == nil, tone.frameLength > 0 else { return false }
            try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
            let partial = target.deletingLastPathComponent().appendingPathComponent(".\(target.lastPathComponent)")
            try? FileManager.default.removeItem(at: partial)
            let output = try AVAudioFile(forWriting: partial, settings: [
                AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 22_050, AVNumberOfChannelsKey: 1,
                AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false
            ], commonFormat: .pcmFormatFloat32, interleaved: false)
            let rounds = max(1, Int(seconds * format.sampleRate) / Int(tone.frameLength))
            for _ in 0..<rounds { try output.write(from: tone) }
            try? FileManager.default.removeItem(at: target)
            try FileManager.default.moveItem(at: partial, to: target)
            return true
        } catch {
            return false
        }
    }
#endif

    static func duration(_ seconds: Int) -> String {
        let formatter = DateComponentsFormatter()
        formatter.allowedUnits = [.hour, .minute, .second]
        formatter.unitsStyle = .full
        return formatter.string(from: TimeInterval(seconds)) ?? "\(seconds) seconds"
    }

    private static func setTimer(_ arguments: [String: Any]) async throws -> String {
        let seconds = (arguments["seconds"] as? Int) ?? (arguments["seconds"] as? Double).map { Int($0) } ?? Int(arguments["seconds"] as? String ?? "") ?? 0
        guard seconds > 0 else { throw ActionError.message("A timer needs a length in seconds above 0.") }
        let label = arguments["label"] as? String
#if os(iOS) && canImport(AlarmKit)
        if #available(iOS 26, *), await SystemClock.usable() {
            return try await SystemClock.timer(seconds: seconds, label: label)
        }
#endif
        try await authorize()
        let fires = Date().addingTimeInterval(TimeInterval(seconds))
        let id = "timer." + UUID().uuidString.prefix(8).lowercased()
        let request = UNNotificationRequest(identifier: id, content: content("Timer done", label, when: fires),
                                            trigger: UNTimeIntervalNotificationTrigger(timeInterval: TimeInterval(seconds), repeats: false))
        try await center.add(request)
        return "Timer \(id) set for \(duration(seconds)); it goes off at \(fires.formatted(date: .omitted, time: .standard))."
    }

    /// "07:30" or "7:30 pm" as hour and minute; ISO 8601 as a full date.
    static func alarmTime(_ text: String) -> (hour: Int, minute: Int, date: Date?)? {
        if let full = DeviceTools.date(text), !full.allDay, text.contains("T") || text.contains("-") {
            let parts = Calendar.current.dateComponents([.hour, .minute], from: full.date)
            return (parts.hour ?? 0, parts.minute ?? 0, full.date)
        }
        let lower = text.lowercased().trimmingCharacters(in: .whitespaces)
        let pattern = try! NSRegularExpression(pattern: #"^(\d{1,2})(?:[:.h](\d{2}))?\s*(am|pm)?$"#)
        guard let match = pattern.firstMatch(in: lower, range: NSRange(lower.startIndex..., in: lower)) else { return nil }
        func group(_ index: Int) -> String? { Range(match.range(at: index), in: lower).map { String(lower[$0]) } }
        var hour = Int(group(1) ?? "") ?? 0
        let minute = Int(group(2) ?? "") ?? 0
        if group(3) == "pm", hour < 12 { hour += 12 }
        if group(3) == "am", hour == 12 { hour = 0 }
        guard (0..<24).contains(hour), (0..<60).contains(minute) else { return nil }
        return (hour, minute, nil)
    }

    private static func setAlarm(_ arguments: [String: Any]) async throws -> String {
        let text = arguments["time"] as? String ?? ""
        guard let time = alarmTime(text) else { throw ActionError.message("Couldn't read the time \"\(text)\"; use 07:30 or an ISO 8601 date-time.") }
        let label = arguments["label"] as? String
        let repeating = arguments["repeat"] as? String ?? "none"
#if os(iOS) && canImport(AlarmKit)
        if #available(iOS 26, *), await SystemClock.usable() {
            return try await SystemClock.alarm(hour: time.hour, minute: time.minute, date: time.date, repeating: repeating, label: label)
        }
#endif
        try await authorize()
        let base = "alarm." + UUID().uuidString.prefix(8).lowercased()
        let days: [Int?] = switch repeating {
        case "weekdays": [2, 3, 4, 5, 6]
        case "weekends": [1, 7]
        case "daily": [nil]
        default: [nil]
        }
        var next = Date.distantFuture
        for (index, day) in days.enumerated() {
            var parts = DateComponents(hour: time.hour, minute: time.minute)
            if let day { parts.weekday = day }
            let trigger: UNCalendarNotificationTrigger
            if repeating == "none" {
                let when = time.date ?? Calendar.current.nextDate(after: Date(), matching: parts, matchingPolicy: .nextTime) ?? Date()
                trigger = UNCalendarNotificationTrigger(dateMatching: Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: when), repeats: false)
            } else {
                trigger = UNCalendarNotificationTrigger(dateMatching: parts, repeats: true)
            }
            let fires = trigger.nextTriggerDate() ?? Date()
            next = min(next, fires)
            let id = days.count > 1 ? "\(base).\(index)" : base
            try await center.add(UNNotificationRequest(identifier: id, content: content("Alarm", label, when: fires), trigger: trigger))
        }
        let again = repeating == "none" ? "" : " (\(repeating))"
        return "Alarm \(base) set for \(String(format: "%02d:%02d", time.hour, time.minute))\(again); next at \(next.formatted(date: .abbreviated, time: .shortened))."
    }

    private static func listTimers() async -> String {
        var system = ""
#if os(iOS) && canImport(AlarmKit)
        if #available(iOS 26, *) { system = SystemClock.list() }
#endif
        let notifications = await listNotifications()
        if system.isEmpty { return notifications }
        return notifications == "No timers or alarms are set." ? system : system + "\n" + notifications
    }

    private static func listNotifications() async -> String {
        let pending = await center.pendingNotificationRequests().filter { $0.identifier.hasPrefix("timer.") || $0.identifier.hasPrefix("alarm.") }
        guard !pending.isEmpty else { return "No timers or alarms are set." }
        var seen = Set<String>()
        return pending.compactMap { request -> (Date, String)? in
            let id = request.identifier.split(separator: ".").prefix(2).joined(separator: ".")
            guard seen.insert(id).inserted else { return nil }
            let fires = (request.trigger as? UNCalendarNotificationTrigger)?.nextTriggerDate()
                ?? (request.trigger as? UNTimeIntervalNotificationTrigger)?.nextTriggerDate() ?? .distantFuture
            let label = request.content.userInfo["label"] as? String ?? ""
            let repeats = request.trigger?.repeats == true ? ", repeating" : ""
            return (fires, "\(id): \(label.isEmpty ? request.content.title : label), \(fires.formatted(date: .abbreviated, time: .standard))\(repeats)")
        }
        .sorted { $0.0 < $1.0 }.map(\.1).joined(separator: "\n")
    }

    private static func cancel(_ id: String) async -> String {
#if os(iOS) && canImport(AlarmKit)
        if #available(iOS 26, *), let answer = SystemClock.cancel(id), id != "all" { return answer }
        if #available(iOS 26, *), id == "all" { _ = SystemClock.cancel("all") }
#endif
        let pending = await center.pendingNotificationRequests().map(\.identifier).filter { $0.hasPrefix("timer.") || $0.hasPrefix("alarm.") }
        let matching = id == "all" ? pending : pending.filter { $0 == id || $0.hasPrefix(id + ".") }
        guard !matching.isEmpty else { return "No timer or alarm \(id)." }
        center.removePendingNotificationRequests(withIdentifiers: matching)
        return id == "all" ? "Cancelled every timer and alarm." : "Cancelled \(id)."
    }

    // MARK: Shazam

    /// Listens until Shazam finds the song, gives up, or 20 seconds pass.
    static func identifySong() async throws -> String {
        let session = SHManagedSession()
        let timeout = Task { try await Task.sleep(for: .seconds(20)); session.cancel() }
        defer { timeout.cancel() }
        await session.prepare()
        switch await session.result() {
        case let .match(match):
            guard let item = match.mediaItems.first else { return "Shazam found a match without details." }
            var lines: [String] = []
            if let title = item.title { lines.append("Title: " + title) }
            if let artist = item.artist { lines.append("Artist: " + artist) }
            if let subtitle = item.subtitle { lines.append("Album or subtitle: " + subtitle) }
            if !item.genres.isEmpty { lines.append("Genres: " + item.genres.joined(separator: ", ")) }
            if let url = item.appleMusicURL { lines.append("Apple Music: " + url.absoluteString) }
            if let url = item.webURL { lines.append("Shazam: " + url.absoluteString) }
            return lines.joined(separator: "\n")
        case .noMatch:
            return "Shazam didn't recognise anything. Maybe the music is too quiet or it isn't in Shazam's catalogue; the user can hold the device closer and ask again."
        case let .error(error, _):
            if timeout.isCancelled == false, (error as NSError).code == SHError.Code.matchAttemptFailed.rawValue {
                return "Shazam didn't recognise anything within 20 seconds."
            }
            throw ActionError.message("Shazam failed: \(error.localizedDescription)")
        }
    }

    // MARK: Shortcuts and AppleScript (Mac)

#if os(macOS)
    /// Runs a program with a time limit; output over 20,000 characters is cut.
    nonisolated static func execute(_ path: String, _ arguments: [String], timeout: TimeInterval = 120) async throws -> String {
        try await Task.detached {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: path)
            process.arguments = arguments
            let out = Pipe(), err = Pipe()
            process.standardOutput = out
            process.standardError = err
            try process.run()
            let deadline = DispatchWorkItem { if process.isRunning { process.terminate() } }
            DispatchQueue.global().asyncAfter(deadline: .now() + timeout, execute: deadline)
            let output = out.fileHandleForReading.readDataToEndOfFile()
            let errors = err.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            deadline.cancel()
            let text = String(decoding: output, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            if process.terminationReason == .uncaughtSignal { throw ActionError.message("Stopped after \(Int(timeout)) seconds.") }
            if process.terminationStatus != 0 {
                let message = String(decoding: errors, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                throw ActionError.message(message.isEmpty ? "Failed with status \(process.terminationStatus)." : String(message.prefix(2_000)))
            }
            return String(text.prefix(20_000))
        }.value
    }

    private static func shortcuts(_ arguments: [String]) async throws -> String {
        let text = try await execute("/usr/bin/shortcuts", arguments)
        return text.isEmpty ? "The user has no shortcuts." : text
    }

    private static func runShortcut(_ arguments: [String: Any]) async throws -> String {
        let name = arguments["name"] as? String ?? ""
        guard !name.isEmpty else { throw ActionError.message("Which shortcut? See list_shortcuts.") }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("shortcut-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let output = folder.appendingPathComponent("output.txt")
        var command = ["run", name, "--output-path", output.path, "--output-type", "public.plain-text"]
        if let input = arguments["input"] as? String, !input.isEmpty {
            let file = folder.appendingPathComponent("input.txt")
            try input.write(to: file, atomically: true, encoding: .utf8)
            command += ["--input-path", file.path]
        }
        _ = try await execute("/usr/bin/shortcuts", command, timeout: 300)
        let result = (try? String(contentsOf: output, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return result.isEmpty ? "Ran “\(name)”." : "Ran “\(name)”. Output:\n" + String(result.prefix(20_000))
    }

    private static func appleScript(_ script: String) async throws -> String {
        guard !script.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { throw ActionError.message("The script is empty.") }
        let result = try await execute("/usr/bin/osascript", ["-e", script], timeout: 60)
        return result.isEmpty ? "Done." : "Result: " + result
    }
#endif
}

#if os(iOS) && canImport(AlarmKit)
/// Real system timers and alarms on iOS 26 and later (AlarmKit): they ring with the device's alarm sound, in silent
/// mode and on the lock screen, like the Clock app's. Labels are kept here because an `Alarm` has none to read back.
@available(iOS 26, *)
@MainActor
enum SystemClock {
    struct Metadata: AlarmMetadata {}

    private static var labels: [String: String] {
        get { UserDefaults.standard.dictionary(forKey: "systemClockLabels") as? [String: String] ?? [:] }
        set { UserDefaults.standard.set(newValue, forKey: "systemClockLabels") }
    }

    static func usable() async -> Bool {
        switch AlarmManager.shared.authorizationState {
        case .authorized: return true
        case .denied: return false
        case .notDetermined: return (try? await AlarmManager.shared.requestAuthorization()) == .authorized
        @unknown default: return false
        }
    }

    private static func attributes(_ title: String) -> AlarmAttributes<Metadata> {
        let stop = AlarmButton(text: "Stop", textColor: .white, systemImageName: "stop.circle")
        return AlarmAttributes(presentation: AlarmPresentation(alert: .init(title: LocalizedStringResource(stringLiteral: title), stopButton: stop)),
                               tintColor: .purple)
    }

    private static func short(_ id: UUID) -> String { String(id.uuidString.prefix(8)).lowercased() }

    static func timer(seconds: Int, label: String?) async throws -> String {
        let id = UUID()
        let fires = Date().addingTimeInterval(TimeInterval(seconds))
        let title = label?.isEmpty == false ? label! : "Timer"
        _ = try await AlarmManager.shared.schedule(id: id, configuration: .alarm(schedule: .fixed(fires), attributes: attributes(title)))
        labels[id.uuidString] = title
        return "Timer timer.\(short(id)) set in the system clock for \(SystemActions.duration(seconds)); it rings at \(fires.formatted(date: .omitted, time: .standard)) with the device's alarm sound."
    }

    static func alarm(hour: Int, minute: Int, date: Date?, repeating: String, label: String?) async throws -> String {
        let id = UUID()
        let title = label?.isEmpty == false ? label! : "Alarm"
        let days: [Locale.Weekday] = switch repeating {
        case "daily": [.sunday, .monday, .tuesday, .wednesday, .thursday, .friday, .saturday]
        case "weekdays": [.monday, .tuesday, .wednesday, .thursday, .friday]
        case "weekends": [.saturday, .sunday]
        default: []
        }
        let schedule: Alarm.Schedule = if let date, days.isEmpty {
            .fixed(date)
        } else {
            .relative(.init(time: .init(hour: hour, minute: minute), repeats: days.isEmpty ? .never : .weekly(days)))
        }
        _ = try await AlarmManager.shared.schedule(id: id, configuration: .alarm(schedule: schedule, attributes: attributes(title)))
        labels[id.uuidString] = title
        let again = days.isEmpty ? "" : " (\(repeating))"
        return "Alarm alarm.\(short(id)) set in the system clock for \(String(format: "%02d:%02d", hour, minute))\(again); it rings with the device's alarm sound."
    }

    static func list() -> String {
        let alarms = (try? AlarmManager.shared.alarms) ?? []
        return alarms.map { alarm in
            let label = labels[alarm.id.uuidString] ?? "Alarm"
            let when: String = switch alarm.schedule {
            case let .fixed(date): date.formatted(date: .abbreviated, time: .standard)
            case let .relative(relative): String(format: "%02d:%02d", relative.time.hour, relative.time.minute) + (relative.repeats == .never ? "" : ", repeating")
            default: "now"
            }
            return "\(label == "Timer" ? "timer" : "alarm").\(short(alarm.id)): \(label), \(when)"
        }.joined(separator: "\n")
    }

    /// nil when no system alarm has that id.
    static func cancel(_ id: String) -> String? {
        let alarms = (try? AlarmManager.shared.alarms) ?? []
        let key = id.split(separator: ".").last.map(String.init) ?? id
        let matching = id == "all" ? alarms : alarms.filter { short($0.id) == key }
        guard !matching.isEmpty else { return nil }
        for alarm in matching {
            try? AlarmManager.shared.cancel(id: alarm.id)
            labels[alarm.id.uuidString] = nil
        }
        return "Cancelled \(id)."
    }
}
#endif
