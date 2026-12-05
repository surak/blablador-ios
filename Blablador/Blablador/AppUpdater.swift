import Foundation
import SwiftUI
import CryptoKit
import Security
#if os(macOS)
import AppKit
#endif

/// Checks GitHub for a newer release. The Mac app downloads it and replaces itself;
/// iPhone and iPad only point to the release, since they can't install it themselves.
@MainActor
final class AppUpdater: ObservableObject {
    static let shared = AppUpdater()

    static let releasesURL = URL(string: "https://github.com/surak/blablador-ios/releases/latest")!
    private static let latestAPI = URL(string: "https://api.github.com/repos/surak/blablador-ios/releases/latest")!
    private static let checkInterval: TimeInterval = 6 * 60 * 60

    struct Release: Equatable {
        let version: String
        let page: URL
        let macZip: URL?
        let checksums: URL?
    }

    enum State: Equatable {
        case idle, downloading, installing
        case failed(String)
    }

    @Published private(set) var available: Release?
    @Published private(set) var state: State = .idle
    /// What the last check found when there was nothing to install: "You have 3.12.1, the latest version." Kept so
    /// that asking is answered rather than silently ignored.
    @Published private(set) var status: String?
    @AppStorage("dismissedUpdateVersion") private var dismissedVersion = ""

    private var lastCheck: Date?
    /// The banner for a newer version has had its few seconds; it comes back with the next check that finds one.
    @Published private var bannerExpired = false

    static var currentVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
    }

    var showsBanner: Bool {
        guard let available else { return false }
        if state != .idle { return true }
        return available.version != dismissedVersion && !bannerExpired
    }

    /// How long a banner stays: long enough to read, short enough not to become furniture.
    static let bannerSeconds: UInt64 = 5

    private func expireBannerSoon() {
        bannerExpired = false
        let version = available?.version
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: Self.bannerSeconds * 1_000_000_000)
            if available?.version == version { bannerExpired = true }
        }
    }

    func dismiss() {
        if let available { dismissedVersion = available.version }
        state = .idle
        status = nil
    }

    /// Forgets what the last check said, after a few seconds: an answer on screen should not become furniture.
    private func clearStatusSoon() {
        let said = status
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: Self.bannerSeconds * 1_000_000_000)
            if status == said { status = nil }
        }
    }

    /// Checks at most every few hours unless forced. A forced check always answers: a newer version in `available`,
    /// and otherwise a word in `status`, since a person who asked "am I up to date?" deserves an answer either way.
    func check(force: Bool = false) async {
        if !force, let lastCheck, Date().timeIntervalSince(lastCheck) < Self.checkInterval { return }
        var request = URLRequest(url: Self.latestAPI)
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        guard let (data, response) = try? await URLSession.shared.data(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200,
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let tag = json["tag_name"] as? String,
              let page = (json["html_url"] as? String).flatMap(URL.init(string:)) else {
            if force { status = "Couldn't reach GitHub to check for updates."; clearStatusSoon() }
            return
        }
        lastCheck = Date()
        let version = tag.hasPrefix("v") ? String(tag.dropFirst()) : tag
        guard Self.isNewer(version, than: Self.currentVersion) else {
            available = nil
            // Being up to date is news only to someone who asked.
            guard force else { status = nil; return }
            let current = Self.currentVersion
            status = Self.isNewer(Self.currentVersion, than: version)
                ? "You have \(current), which is ahead of the latest release, \(version)."
                : "You have \(current), the latest version."
            clearStatusSoon()
            return
        }
        status = nil
        let assets = (json["assets"] as? [[String: Any]] ?? []).compactMap { asset -> (String, URL)? in
            guard let name = asset["name"] as? String,
                  let url = (asset["browser_download_url"] as? String).flatMap(URL.init(string:)) else { return nil }
            return (name, url)
        }
        available = Release(
            version: version,
            page: page,
            macZip: assets.first { $0.0 == "Blablador-\(version)-macOS.zip" }?.1,
            checksums: assets.first { $0.0 == "SHA256SUMS.txt" }?.1
        )
        if force { dismissedVersion = "" }
        expireBannerSoon()
    }

    static func isNewer(_ a: String, than b: String) -> Bool {
        let x = a.split(separator: ".").map { Int($0) ?? 0 }
        let y = b.split(separator: ".").map { Int($0) ?? 0 }
        for i in 0..<max(x.count, y.count) {
            let l = i < x.count ? x[i] : 0, r = i < y.count ? y[i] : 0
            if l != r { return l > r }
        }
        return false
    }

#if os(macOS)
    /// Homebrew, when the app was installed with `brew install --cask surak/tap/blablador`: the Caskroom keeps a
    /// folder per installed version. Then brew updates it, so its records stay right (and `brew upgrade` stops
    /// offering a version the app had already put in place by itself).
    static var homebrew: String? {
        for prefix in ["/opt/homebrew", "/usr/local"] {
            let brew = "\(prefix)/bin/brew"
            var folder: ObjCBool = false
            if FileManager.default.isExecutableFile(atPath: brew),
               FileManager.default.fileExists(atPath: "\(prefix)/Caskroom/blablador", isDirectory: &folder), folder.boolValue {
                return brew
            }
        }
        return nil
    }

    /// Whether the app can replace itself where it is installed.
    var canInstall: Bool {
        if available != nil, Self.homebrew != nil { return true }
        guard available?.macZip != nil, available?.checksums != nil else { return false }
        let bundle = Bundle.main.bundleURL
        return FileManager.default.isWritableFile(atPath: bundle.deletingLastPathComponent().path)
            && FileManager.default.isWritableFile(atPath: bundle.path)
    }

    /// Downloads the zip, checks it against SHA256SUMS.txt, swaps the app bundle after quitting and relaunches.
    /// Installed with Homebrew, brew does the update instead.
    func install() async {
        if let brew = Self.homebrew, let release = available {
            await installWithHomebrew(brew, release)
            return
        }
        guard let release = available, let zipURL = release.macZip, let sumsURL = release.checksums else { return }
        state = .downloading
        do {
            let (sums, _) = try await URLSession.shared.data(from: sumsURL)
            let (zip, response) = try await URLSession.shared.download(from: zipURL)
            guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw UpdateError("The download failed.") }
            // Lines are "<hash>  <name>"; the name must match exactly.
            var expected: String?
            for line in String(decoding: sums, as: UTF8.self).split(separator: "\n") {
                let parts = line.split(separator: " ")
                if parts.count == 2, String(parts[1]) == zipURL.lastPathComponent { expected = String(parts[0]) }
            }
            let actual = SHA256.hash(data: try Data(contentsOf: zip)).map { String(format: "%02x", $0) }.joined()
            guard let expected, expected == actual else { throw UpdateError("The download doesn't match its checksum.") }

            state = .installing
            let work = FileManager.default.temporaryDirectory.appendingPathComponent("BlabladorUpdate-\(UUID().uuidString)")
            try FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
            try run("/usr/bin/ditto", ["-x", "-k", zip.path, work.path])
            let newApp = work.appendingPathComponent("Blablador.app")
            let kind = try FileManager.default.attributesOfItem(atPath: newApp.path)[.type] as? FileAttributeType
            guard kind == .typeDirectory, let info = Bundle(url: newApp),
                  info.bundleIdentifier == Bundle.main.bundleIdentifier,
                  let newVersion = info.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
                  Self.isNewer(newVersion, than: Self.currentVersion) else {
                throw UpdateError("The download isn't a newer Blablador.")
            }
            try Self.verifySignature(of: newApp)
            try relaunch(replacingWith: newApp, work: work)
        } catch {
            state = .failed((error as? UpdateError)?.message ?? error.localizedDescription)
        }
    }

    /// The update must be signed by the same Apple developer team as the running app.
    /// A valid signature alone isn't enough: anyone can sign an app ad hoc.
    private static func verifySignature(of app: URL) throws {
        var running: SecStaticCode?
        var info: CFDictionary?
        guard SecStaticCodeCreateWithPath(Bundle.main.bundleURL as CFURL, [], &running) == errSecSuccess, let running,
              SecCodeCopySigningInformation(running, SecCSFlags(rawValue: kSecCSSigningInformation), &info) == errSecSuccess,
              let team = (info as? [String: Any])?[kSecCodeInfoTeamIdentifier as String] as? String,
              team.allSatisfy({ $0.isLetter || $0.isNumber }) else {
            throw UpdateError("This copy of Blablador isn't signed by a developer team, so it can't check updates. Download the new version instead.")
        }
        var requirement: SecRequirement?
        var candidate: SecStaticCode?
        guard SecRequirementCreateWithString("anchor apple generic and certificate leaf[subject.OU] = \"\(team)\"" as CFString, [], &requirement) == errSecSuccess,
              let requirement,
              SecStaticCodeCreateWithPath(app as CFURL, [], &candidate) == errSecSuccess, let candidate,
              SecStaticCodeCheckValidity(candidate, SecCSFlags(rawValue: kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSStrictValidate), requirement) == errSecSuccess else {
            throw UpdateError("The download isn't signed by Blablador's developer.")
        }
    }

    /// `brew upgrade` names the cask, so it upgrades even though the cask says the app updates itself (brew skips
    /// such casks unless asked); `--greedy` makes sure of it. The app is then opened again from where brew put it.
    private func installWithHomebrew(_ brew: String, _ release: Release) async {
        state = .installing
        let result: (status: Int32, output: String) = await Task.detached {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: brew)
            process.arguments = ["upgrade", "--cask", "--greedy", "surak/tap/blablador"]
            var environment = ProcessInfo.processInfo.environment
            environment["PATH"] = "\((brew as NSString).deletingLastPathComponent):/usr/bin:/bin:/usr/sbin:/sbin"
            environment["HOMEBREW_NO_ENV_HINTS"] = "1"
            process.environment = environment
            let pipe = Pipe()
            process.standardOutput = pipe
            process.standardError = pipe
            do { try process.run() } catch { return (-1, error.localizedDescription) }
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return (process.terminationStatus, String(decoding: data, as: UTF8.self))
        }.value
        // What is installed now, read from the bundle on disk rather than from the running copy.
        let plist = Bundle.main.bundleURL.appendingPathComponent("Contents/Info.plist")
        let installed = NSDictionary(contentsOf: plist)?["CFBundleShortVersionString"] as? String ?? Self.currentVersion
        guard result.status == 0, !Self.isNewer(release.version, than: installed) else {
            let last = result.output.split(separator: "\n").suffix(2).joined(separator: " ")
            state = .failed(result.status == 0
                ? "Homebrew doesn't have \(release.version) yet. Try again in a while, or run: brew upgrade --cask surak/tap/blablador"
                : "Homebrew couldn't update Blablador: \(last.isEmpty ? "brew failed" : last)")
            return
        }
        do {
            try reopen()
        } catch {
            state = .failed("Updated to \(installed). Quit Blablador and open it again to use it.")
        }
    }

    /// Opens the app again once this copy has quit.
    private func reopen() throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/zsh")
        process.arguments = ["-c", "while kill -0 \(ProcessInfo.processInfo.processIdentifier) 2>/dev/null; do sleep 0.2; done; open \"$1\"",
                             "updater", Bundle.main.bundleURL.path]
        try process.run()
        NSApp.terminate(nil)
    }

    private func relaunch(replacingWith newApp: URL, work: URL) throws {
        let target = Bundle.main.bundleURL.path
        let script = """
        while kill -0 \(ProcessInfo.processInfo.processIdentifier) 2>/dev/null; do sleep 0.2; done
        rm -rf "$1" && mv "$2" "$1" && xattr -dr com.apple.quarantine "$1"
        open "$1"
        rm -rf "$3"
        """
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/zsh")
        process.arguments = ["-c", script, "updater", target, newApp.path, work.path]
        try process.run()
        NSApp.terminate(nil)
    }

    private func run(_ tool: String, _ arguments: [String]) throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: tool)
        process.arguments = arguments
        try process.run()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { throw UpdateError("Couldn't unpack the update.") }
    }
#endif

    private struct UpdateError: Error {
        let message: String
        init(_ message: String) { self.message = message }
    }
}

/// Banner above the chat when a newer version is out.
struct UpdateBanner: View {
    @ObservedObject private var updater = AppUpdater.shared
    @Environment(\.openURL) private var openURL

    var body: some View {
        // Not .task: SwiftUI cancels that whenever the chat view is rebuilt.
        VStack(spacing: 0) { content }
            .frame(maxWidth: .infinity)
            .onAppear { Task { await updater.check() } }
    }

    @ViewBuilder
    private var content: some View {
        if updater.showsBanner, let release = updater.available {
            HStack(spacing: 12) {
                Image(systemName: "arrow.down.circle.fill")
                    .scaledFont(.title2)
                    .foregroundStyle(.tint)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Blablador \(release.version) is available")
                        .scaledFont(.subheadline, weight: .semibold)
                    Text(detail).scaledFont(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                action(release)
                if updater.state == .idle || isFailed {
                    Button { updater.dismiss() } label: { Image(systemName: "xmark") }
                        .buttonStyle(.borderless)
                        .help("Hide until the next version")
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(.tint.opacity(0.1), in: RoundedRectangle(cornerRadius: 12))
            .padding(.horizontal)
            .padding(.top, 8)
        } else if let status = updater.status {
            // Nothing to install, but someone asked: say they are current instead of leaving them to wonder.
            HStack(spacing: 10) {
                Image(systemName: "checkmark.circle.fill")
                    .scaledFont(.title3)
                    .foregroundStyle(.green)
                Text(status).scaledFont(.subheadline).foregroundStyle(.secondary)
                Spacer()
                Button { updater.dismiss() } label: { Image(systemName: "xmark") }
                    .buttonStyle(.borderless)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .background(.green.opacity(0.1), in: RoundedRectangle(cornerRadius: 12))
            .padding(.horizontal)
            .padding(.top, 8)
        }
    }

    private var isFailed: Bool {
        if case .failed = updater.state { return true }
        return false
    }

    private var detail: String {
        switch updater.state {
        case .downloading: return "Downloading…"
        case .installing: return "Installing, Blablador will restart…"
        case .failed(let message): return message
        case .idle:
#if os(macOS)
            return updater.canInstall ? "You have \(AppUpdater.currentVersion). Update now and Blablador restarts." : "You have \(AppUpdater.currentVersion)."
#else
            return "You have \(AppUpdater.currentVersion)."
#endif
        }
    }

    @ViewBuilder
    private func action(_ release: AppUpdater.Release) -> some View {
#if os(macOS)
        if updater.canInstall {
            switch updater.state {
            case .downloading, .installing: ProgressView().controlSize(.small)
            default:
                Button("Update") { Task { await updater.install() } }
                    .buttonStyle(.borderedProminent)
                    .help(AppUpdater.homebrew != nil ? "Updates with Homebrew (brew upgrade --cask surak/tap/blablador)" : "Downloads the new version and restarts Blablador")
            }
        } else {
            Button("Download") { openURL(release.page) }.buttonStyle(.borderedProminent)
        }
#else
        Button("What's new") { openURL(release.page) }.buttonStyle(.borderedProminent)
#endif
    }
}
