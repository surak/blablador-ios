import Foundation
import SwiftUI
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// The key hand-off with the Blablador Token Generator, modelled on the OAuth device flow (RFC 8628): the app starts
/// a request, the user approves it in the browser with one click, and the app collects the key by polling. The same
/// requests and answers are `blablador_models::handoff` in Rust and `data/KeyHandoff.kt` on Android.
enum KeyHandoff {
    /// The link the approval page's "Back to the app" button opens on a phone; the app only comes forward.
    static let returnURL = "blablador://key"

    struct Started: Equatable {
        let requestID: String
        /// XXXX-XXXX, shown here and on the approval page so the user can check they match.
        let userCode: String
        let approveURL: URL
        let expiresIn: Int
        let interval: Int
    }

    enum Poll: Equatable {
        case pending
        case approved(token: String)
        case denied
        /// Also a request already collected, or unknown.
        case expired
        /// 429: polled too fast.
        case slowDown
        /// A 5xx, a broken answer, no network: try again at the next interval.
        case failed
    }

    static func startBody(name: String, date: Date = Date(), days: Int = 365, returnURL: String?) -> Data {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(identifier: "UTC")
        formatter.dateFormat = "yyyy-MM-dd"
        var body: [String: Any] = ["name": name, "description": "API key for \(name), made \(formatter.string(from: date))", "days": days]
        if let returnURL { body["return_url"] = returnURL }
        return (try? JSONSerialization.data(withJSONObject: body, options: [.sortedKeys])) ?? Data()
    }

    static func pollBody(_ requestID: String) -> Data {
        (try? JSONSerialization.data(withJSONObject: ["request_id": requestID])) ?? Data()
    }

    /// `nil` for an older token generator (404/405) or a broken answer: then the prefilled form.
    static func parseStarted(status: Int, data: Data) -> Started? {
        guard (200..<300).contains(status),
              let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else { return nil }
        func text(_ key: String) -> String? {
            let value = (object[key] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            return value?.isEmpty == false ? value : nil
        }
        guard let id = text("request_id"), let code = text("user_code"), let link = text("approve_url"),
              let url = URL(string: link), url.scheme == "https" || url.scheme == "http" else { return nil }
        let interval = (object["interval"] as? Int) ?? 2
        return Started(requestID: id, userCode: formatUserCode(code), approveURL: url,
                       expiresIn: (object["expires_in"] as? Int) ?? 600, interval: min(max(interval, 1), 60))
    }

    static func formatUserCode(_ code: String) -> String {
        let clean = String(code.uppercased().filter { $0.isASCII && ($0.isLetter || $0.isNumber) })
        guard clean.count == 8 else { return clean }
        return "\(clean.prefix(4))-\(clean.suffix(4))"
    }

    static func parsePoll(status: Int, data: Data) -> Poll {
        if status == 429 { return .slowDown }
        guard status == 200, let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else { return .failed }
        switch object["status"] as? String {
        case "pending": return .pending
        case "denied": return .denied
        case "expired": return .expired
        case "approved":
            let token = (object["token"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return token.isEmpty ? .failed : .approved(token: token)
        default: return .failed
        }
    }

    /// The wait after a poll: the interval, doubled after a 429 (up to a minute), which stays the new pace.
    static func nextInterval(_ interval: Int, after answer: Poll) -> Int {
        answer == .slowDown ? min(max(interval, 1) * 2, 60) : max(interval, 1)
    }

    /// After a key arrives: Settings stays open only when the user opened it; opened because there was no key, the
    /// whole setup closes.
    static func settingsStaysOpen(openedForMissingKey: Bool) -> Bool { !openedForMissingKey }
}

/// One "Get a Blablador API key" at a time, as Settings shows it.
@MainActor
final class KeyRequester: ObservableObject {
    enum State: Equatable {
        case idle
        case starting
        case waiting(code: String, url: URL)
        /// Denied or expired: the message, and Try again.
        case ended(String)
        case saved
    }

    @Published private(set) var state: State = .idle
    /// BLABLADOR_TOKEN_GENERATOR points the hand-off at another token generator (a test copy, or someone's own).
    var base = ProcessInfo.processInfo.environment["BLABLADOR_TOKEN_GENERATOR"].map { $0.hasSuffix("/") ? String($0.dropLast()) : $0 }
        .flatMap { $0.isEmpty ? nil : $0 } ?? BlabladorAPI.tokenGenerator
    /// Seconds per interval step; the tests make it short.
    var unit: Double = 1
    /// Opens the approval page, or the prefilled form when the hand-off is not there.
    var openURL: (URL) -> Void = { url in
#if os(macOS)
        NSWorkspace.shared.open(url)
#else
        UIApplication.shared.open(url)
#endif
    }
    private var task: Task<Void, Never>?

    /// Starts a request; `save` gets the key once it is approved, and is the same path a pasted key takes.
    func start(name: String, returnURL: String?, save: @escaping @MainActor (String) -> Void) {
        task?.cancel()
        state = .starting
        let base = base
        task = Task { [weak self] in
            guard let started = await Self.start(base: base, name: name, returnURL: returnURL) else {
                guard let self, !Task.isCancelled else { return }
                // An older token generator, or none reachable: the prefilled form, as before.
                self.state = .idle
                self.openURL(BlabladorAPI.newKeyURL(name: name))
                return
            }
            guard let self, !Task.isCancelled else { return }
            self.state = .waiting(code: started.userCode, url: started.approveURL)
            self.openURL(started.approveURL)
            let answer = await Self.wait(base: base, started: started, unit: self.unit)
            guard !Task.isCancelled else { return }
            switch answer {
            case .approved(let token):
                save(token)
                self.state = .saved
#if os(macOS)
                NSApp?.activate(ignoringOtherApps: true)
#endif
            case .denied: self.state = .ended("The request was denied in the browser.")
            default: self.state = .ended("The request expired before it was approved.")
            }
        }
    }

    func cancel() {
        task?.cancel()
        task = nil
        state = .idle
    }

    private static func post(_ url: URL, body: Data) async -> (Int, Data)? {
        var request = URLRequest(url: url, timeoutInterval: 15)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = body
        guard let (data, response) = try? await URLSession.shared.data(for: request) else { return nil }
        return ((response as? HTTPURLResponse)?.statusCode ?? 0, data)
    }

    nonisolated static func start(base: String, name: String, returnURL: String?) async -> KeyHandoff.Started? {
        guard let url = URL(string: "\(base)/api/v1/key-requests"),
              let (status, data) = await post(url, body: KeyHandoff.startBody(name: name, returnURL: returnURL)) else { return nil }
        return KeyHandoff.parseStarted(status: status, data: data)
    }

    /// Polls until approved, denied or expired (or cancelled, which answers `.expired` to nobody).
    nonisolated static func wait(base: String, started: KeyHandoff.Started, unit: Double) async -> KeyHandoff.Poll {
        let url = URL(string: "\(base)/api/v1/key-requests/poll")!
        let deadline = Date().addingTimeInterval(Double(started.expiresIn + 30) * unit)
        var interval = started.interval
        while !Task.isCancelled {
            try? await Task.sleep(nanoseconds: UInt64(Double(interval) * unit * 1_000_000_000))
            if Task.isCancelled { break }
            let answer: KeyHandoff.Poll
            if Date() > deadline {
                answer = .expired
            } else if let (status, data) = await post(url, body: KeyHandoff.pollBody(started.requestID)) {
                answer = KeyHandoff.parsePoll(status: status, data: data)
            } else {
                answer = .failed
            }
            switch answer {
            case .approved, .denied, .expired: return answer
            default: interval = KeyHandoff.nextInterval(interval, after: answer)
            }
        }
        return .expired
    }
}

/// "Get a Blablador API key" in Settings: the button, then the code with a spinner and Cancel while it waits.
struct KeyRequestView: View {
    @ObservedObject var requester: KeyRequester
    let begin: () -> Void

    var body: some View {
        switch requester.state {
        case .idle:
            Button("Get a Blablador API key", action: begin)
        case .starting:
            HStack { ProgressView().controlSize(.small); Text("Asking the token generator…") }
        case .waiting(let code, let url):
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("Approve the request in your browser. Code:")
                    Text(code).font(.system(.title3, design: .monospaced).bold()).textSelection(.enabled)
                }
                HStack {
                    Link("Open the page again", destination: url)
                    Spacer()
                    Button("Cancel", role: .cancel) { requester.cancel() }
                }
            }
        case .ended(let message):
            VStack(alignment: .leading, spacing: 6) {
                Text(message).foregroundStyle(.secondary)
                Button("Try again", action: begin)
            }
        case .saved:
            Label("Key saved", systemImage: "checkmark.circle.fill").foregroundStyle(.green)
        }
    }
}
