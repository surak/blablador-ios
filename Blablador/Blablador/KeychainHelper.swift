import Foundation
import CryptoKit
import Security

enum KeychainHelper {

    /// Another service than the app's own. The app never passes one; a test does, so that it can neither read
    /// nor overwrite what the app keeps: a test that saved its fake key under "de.fz-juelich.blablador" emptied the
    /// user's API key and its storage key, and the app asked for the key again.
    nonisolated(unsafe) static var service = "de.fz-juelich.blablador"

    static func read(_ account: String) -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne
        ]
        guard let data = Keychain.copy(query, accessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly).data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// Writes the value over the entry of that account, or removes it when the value is empty.
    ///
    /// The new value goes in **before** anything is deleted: emptying the slot first leaves the key gone whenever
    /// the write can't reach where the read looks — a failed `SecItemAdd`, or an entry in the file keychain while
    /// the write lands in the data protection one — and the app then starts with no key and asks for it again,
    /// with nothing the user did to blame. In place where it can be, which never leaves a moment without an entry.
    static func save(_ value: String, for account: String) {
        var attributes: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account
        ]
        guard !value.isEmpty else {
            Keychain.delete(attributes)
            return
        }
        attributes[kSecValueData as String] = Data(value.utf8)
        attributes[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        // In place where the entry already is — which keeps the one that is there readable, ACL and all. A new one
        // where there is none. If both refuse, the old value is left where it is: a key that did not change is a
        // hundred times better than a key that is gone, and the next save updates in place.
        if Keychain.update(attributes) != errSecSuccess { _ = Keychain.add(attributes) }
    }
}

/// SecItem calls that, on the Mac, use the data protection keychain (the iOS-style one, shared through the app
/// group): the old file-based keychain asks for the login password after every update and doesn't take Touch ID.
/// Items from older versions are moved over the first time they are read.
///
/// A test process (`swift test`, whose xctest binary is signed by the ad-hoc signature of the moment) has no app
/// group, and the file-based keychain then mints a new ACL bound to that signature with every write, so every read
/// asked for the login password: the prompt that came up again and again during the tests. A test process therefore
/// keeps its entries in memory, which is all a test needs and leaves the real keychain alone.
///
/// That decision rests on what the process **is**, never on a keychain error it happens to get. Deciding it from
/// `errSecMissingEntitlement` was a mistake: any momentary keychain failure in the app took the same branch, and the
/// app then stopped seeing its own key and its storage key — "no API key, no chats" — without losing a byte.
enum Keychain {
#if os(macOS)
    private static let accessGroup = "4Q84Z7RZ3Z.de.fz-juelich.blablador"

    /// Entries of a test process, which has no keychain of its own; guarded, as tests read it from several threads.
    private static let memory = NSLock()
    nonisolated(unsafe) private static var memoryItems: [String: Data] = [:]
    /// A process that runs tests: XCTest is loaded into it. The app never has it, so the app always uses the real
    /// keychain, whatever the system answers.
    static let isTestProcess = NSClassFromString("XCTestCase") != nil
    /// What a process starts with: the real keychain, except in a test run.
    static let defaultUseKeychain = !isTestProcess
    /// Set by a test that wants the memory store whatever the process looks like.
    nonisolated(unsafe) static var useKeychain = defaultUseKeychain

    /// A stable name for an entry, of the parts of its query that identify it.
    private static func name(_ query: [String: Any]) -> String {
        let service = query[kSecAttrService as String] as? String ?? ""
        let account = query[kSecAttrAccount as String] as? String ?? ""
        return service + "\u{0}" + account
    }

    /// Whether an entry is the one a query names: `SecItemDelete` works on the whole service when no account is
    /// given, and the storage empties a service that way.
    private static func matches(_ name: String, _ query: [String: Any]) -> Bool {
        guard let account = query[kSecAttrAccount as String] as? String else {
            let service = query[kSecAttrService as String] as? String ?? ""
            return name.hasPrefix(service + "\u{0}")
        }
        return name == self.name(query)
    }

    private static func modern(_ query: [String: Any]) -> [String: Any] {
        var query = query
        query[kSecUseDataProtectionKeychain as String] = true
        query[kSecAttrAccessGroup as String] = accessGroup
        return query
    }
#endif

    static func copy(_ query: [String: Any], accessible: CFString) -> (status: OSStatus, data: Data?) {
        var item: CFTypeRef?
#if os(macOS)
        guard useKeychain else {
            memory.lock()
            defer { memory.unlock() }
            let data = memoryItems[name(query)]
            return (data != nil ? errSecSuccess : errSecItemNotFound, data)
        }
        let status = SecItemCopyMatching(modern(query) as CFDictionary, &item)
        if status != errSecItemNotFound && status != errSecMissingEntitlement { return (status, item as? Data) }
        // No entitlement this moment (or no item yet): the file-based keychain, where older versions kept things.
        item = nil
        let legacy = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound, legacy == errSecSuccess, let data = item as? Data {
            var attributes = modern(query)
            for key in [kSecReturnData, kSecMatchLimit] { attributes.removeValue(forKey: key as String) }
            attributes[kSecValueData as String] = data
            attributes[kSecAttrAccessible as String] = accessible
            if SecItemAdd(attributes as CFDictionary, nil) == errSecSuccess {
                var old = query
                for key in [kSecReturnData, kSecMatchLimit] { old.removeValue(forKey: key as String) }
                SecItemDelete(old as CFDictionary)
            }
        }
        return (legacy, item as? Data)
#else
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        return (status, item as? Data)
#endif
    }

    @discardableResult
    static func add(_ attributes: [String: Any]) -> OSStatus {
#if os(macOS)
        guard useKeychain else {
            guard let data = attributes[kSecValueData as String] as? Data else { return errSecParam }
            memory.lock()
            memoryItems[name(attributes)] = data
            memory.unlock()
            return errSecSuccess
        }
        let status = SecItemAdd(modern(attributes) as CFDictionary, nil)
        if status != errSecMissingEntitlement { return status }
        // No entitlement this moment: write where the app has always been able to.
        return SecItemAdd(attributes as CFDictionary, nil)
#endif
        return SecItemAdd(attributes as CFDictionary, nil)
    }

    /// Changes an existing entry in place. `errSecItemNotFound` when there is none — never a gap where the entry used
    /// to be. `errSecSuccess` means the new value is where the read looks.
    static func update(_ attributes: [String: Any]) -> OSStatus {
        var changes = attributes
        var lookup = attributes
        // kSecAttrAccessible is not searchable: it can be changed, not used to find the entry.
        changes.removeValue(forKey: kSecAttrAccessible as String)
        lookup.removeValue(forKey: kSecAttrAccessible as String)
        lookup.removeValue(forKey: kSecValueData as String)
#if os(macOS)
        guard useKeychain else {
            guard let data = attributes[kSecValueData as String] as? Data else { return errSecParam }
            memory.lock()
            defer { memory.unlock() }
            guard memoryItems[name(lookup)] != nil else { return errSecItemNotFound }
            memoryItems[name(lookup)] = data
            return errSecSuccess
        }
        let status = SecItemUpdate(modern(lookup) as CFDictionary, changes as CFDictionary)
        if status != errSecItemNotFound && status != errSecMissingEntitlement { return status }
        // Not in the data protection keychain this moment: the item an older version left in the file keychain.
        return SecItemUpdate(lookup as CFDictionary, changes as CFDictionary)
#else
        return SecItemUpdate(lookup as CFDictionary, changes as CFDictionary)
#endif
    }

    static func delete(_ query: [String: Any]) {
#if os(macOS)
        guard useKeychain else {
            memory.lock()
            for key in memoryItems.keys where matches(key, query) { memoryItems.removeValue(forKey: key) }
            memory.unlock()
            return
        }
        SecItemDelete(modern(query) as CFDictionary)
#endif
        SecItemDelete(query as CFDictionary)
    }
}

/// App files encrypted with AES-GCM; the key is kept in the Keychain. Used for chats, memories, images, audio,
/// videos, voice samples, knowledge bases and custom instructions.
enum EncryptedStorage {
    /// The app's own account, not the desktop app's "storageKey": the two kept the key in the same Keychain item
    /// with different encodings (raw bytes here, base64 there), so each wrote the other's key out of shape and
    /// neither could read what it had saved.
    private static let keyAccount = "appStorageKey"
    /// The account older versions used, next to the desktop app's; adopted when it holds raw bytes.
    private static let legacyKeyAccount = "storageKey"
    /// Keychain service of the key; tests use their own.
    nonisolated(unsafe) static var keychainService = "de.fz-juelich.blablador"

    /// Reads and decrypts a JSON file. Files saved by older versions in plain JSON are read as they are and
    /// rewritten encrypted. A file that can't be decrypted is moved aside (".unreadable") rather than overwritten.
    static func read(_ url: URL) -> Data? {
        if let data = readFile(url, isPlain: isJSON) { return data }
        if FileManager.default.fileExists(atPath: url.path), keychainAvailable {
            try? FileManager.default.moveItem(at: url, to: url.appendingPathExtension("unreadable"))
        }
        return nil
    }

    /// Set once the old plain files have been encrypted on first launch. After that a plain file where an encrypted
    /// one is expected is not read: whoever can write to the app's folder could otherwise replace the data this way.
    nonisolated(unsafe) static var migrationDoneKey = "storageMigrationDone"

    /// Whether plain files from versions before 3.0 may still be read and converted.
    static var acceptsPlainFiles: Bool { !UserDefaults.standard.bool(forKey: migrationDoneKey) }

    /// Reads and decrypts any file; `isPlain` recognises unencrypted files from older versions, which are converted
    /// while the migration is still open. Once it is done, a plain file is treated like an unreadable one.
    static func readFile(_ url: URL, isPlain: (Data) -> Bool) -> Data? {
        guard let stored = try? Data(contentsOf: url) else { return nil }
        if let key = key(create: false), let box = try? AES.GCM.SealedBox(combined: stored),
           let data = try? AES.GCM.open(box, using: key) {
            return data
        }
        guard keychainAvailable, acceptsPlainFiles, isPlain(stored) else { return nil }
        write(stored, to: url)
        return stored
    }

    /// Encrypts and saves; nothing is written in plain text when the Keychain is unavailable.
    static func write(_ data: Data, to url: URL) {
        guard let key = key(create: true), let sealed = try? AES.GCM.seal(data, using: key).combined else { return }
        try? sealed.write(to: url, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    static func isJSON(_ data: Data) -> Bool {
        (data.first == UInt8(ascii: "[") || data.first == UInt8(ascii: "{")) && (try? JSONSerialization.jsonObject(with: data)) != nil
    }

    /// Recognises unencrypted JPEG, PNG, MP3 and MP4/M4A files.
    static func isMedia(_ data: Data) -> Bool {
        let bytes = [UInt8](data.prefix(12))
        guard bytes.count >= 12 else { return false }
        return bytes.starts(with: [0xFF, 0xD8]) || bytes.starts(with: [0x89, 0x50, 0x4E, 0x47])
            || bytes.starts(with: Array("ID3".utf8)) || (bytes[0] == 0xFF && bytes[1] & 0xE0 == 0xE0)
            || Array(bytes[4..<8]) == Array("ftyp".utf8)
    }

    /// Encrypts files saved unencrypted by versions before 3.0: media in Images, Audio, Videos and Voices, and
    /// each knowledge base's chunks and vectors.
    static func encryptOldFiles() {
        let support = AppFolder.url
        let files = { (folder: URL) in (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [] }
        for folder in ["Images", "Audio", "Videos", "Voices"] {
            for file in files(support.appendingPathComponent(folder)) {
                guard let data = try? Data(contentsOf: file), isMedia(data) else { continue }
                write(data, to: file)
            }
        }
        for index in ["Knowledge/bases.json", "Voices/voices.json"] {
            _ = read(support.appendingPathComponent(index))
        }
        for base in files(support.appendingPathComponent("Knowledge")) {
            let chunks = base.appendingPathComponent("chunks.json")
            guard let data = try? Data(contentsOf: chunks), isJSON(data) else { continue }
            let vectors = base.appendingPathComponent("vectors.bin")
            if let floats = try? Data(contentsOf: vectors) { write(floats, to: vectors) }
            write(data, to: chunks)
        }
        // Only now, when everything old has been converted, plain files stop being accepted.
        UserDefaults.standard.set(true, forKey: migrationDoneKey)
    }

    // MARK: - Decrypted copies

    /// Players, share sheets and exporters need a real file: a decrypted copy in a temporary folder,
    /// removed when the app starts and when the original is deleted.
    static func decryptedCopy(of url: URL) -> URL {
        let copy = decryptedDirectory.appendingPathComponent(url.lastPathComponent)
        if !FileManager.default.fileExists(atPath: copy.path), let data = readFile(url, isPlain: isMedia) {
            try? writePrivate(data, to: copy)
        }
        return copy
    }

    static func delete(_ url: URL) {
        try? FileManager.default.removeItem(at: url)
        try? FileManager.default.removeItem(at: decryptedDirectory.appendingPathComponent(url.lastPathComponent))
    }

    /// Removes the plain copy made under a name, keeping the encrypted original.
    static func removeCopy(named name: String) {
        try? FileManager.default.removeItem(at: decryptedDirectory.appendingPathComponent(name))
    }

    static func removeDecryptedCopies() {
        try? FileManager.default.removeItem(at: decryptedDirectory)
        try? FileManager.default.removeItem(at: privateTemporary.appendingPathComponent("Exports"))
    }

    static var decryptedDirectory: URL {
        let url = privateTemporary.appendingPathComponent("Decrypted", isDirectory: true)
        try? privateDirectory(url)
        return url
    }

    /// A folder for plain copies, owner-only: a decrypted file in the shared temp folder is readable by other apps
    /// and users of the machine, and the copy stays there until the next start otherwise.
    static var privateTemporary: URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("private-\(KeychainHelper.service)", isDirectory: true)
        try? privateDirectory(url)
        return url
    }

    /// Creates a folder only its owner can enter, and narrows one that already exists.
    static func privateDirectory(_ url: URL) throws {
        let manager = FileManager.default
        try manager.createDirectory(at: url, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        try manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: url.path)
    }

    /// A plain copy only its owner can read, written atomically under a restricted name and narrowed again after.
    static func writePrivate(_ data: Data, to url: URL) throws {
        try privateDirectory(url.deletingLastPathComponent())
        let fileManager = FileManager.default
        if fileManager.fileExists(atPath: url.path) {
            try fileManager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
        }
        try fileManager.createFile(atPath: url.path, contents: nil, attributes: [.posixPermissions: 0o600])
        let handle = try FileHandle(forWritingTo: url)
        defer { try? handle.close() }
        try handle.write(contentsOf: data)
        restrict(url)
    }

    static func restrict(_ url: URL) {
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }

    /// False when the Keychain can't be read right now (as opposed to having no key yet).
    private static var keychainAvailable: Bool {
        let status = Keychain.copy(query(returnData: false), accessible: kSecAttrAccessibleAfterFirstUnlock).status
        return status == errSecSuccess || status == errSecItemNotFound
    }

    private static func key(create: Bool) -> SymmetricKey? {
        let (status, data) = Keychain.copy(query(returnData: true), accessible: kSecAttrAccessibleAfterFirstUnlock)
        if status == errSecItemNotFound, let adopted = legacyKey() {
            // A key this app saved before it had an account of its own: keep the files it can still read.
            store(adopted)
            return adopted
        }
        if status == errSecSuccess, let data, data.count == 32 { return SymmetricKey(data: data) }
        // Nothing usable under our account: make a new key, so saving works instead of failing quietly for good.
        // (Anything already saved is only readable with the key that is gone.)
        guard create, status == errSecSuccess || status == errSecItemNotFound else { return nil }
        let key = SymmetricKey(size: .bits256)
        return store(key) ? key : nil
    }

    /// The key in the old account, if it holds raw 32 bytes. A base64 value there is the desktop app's, not ours.
    private static func legacyKey() -> SymmetricKey? {
        guard let data = Keychain.copy(legacyQuery(), accessible: kSecAttrAccessibleAfterFirstUnlock).data,
              data.count == 32 else { return nil }
        return SymmetricKey(data: data)
    }

    /// Saves the key device-only, like the files it opens: neither is part of backups.
    ///
    /// Nothing is deleted before the new key is in place: an entry emptied by a write that could not land is the
    /// storage key gone, which asks no question — it makes every chat, memory and picture unreadable.
    @discardableResult
    private static func store(_ key: SymmetricKey) -> Bool {
        var attributes = query(returnData: false)
        attributes.removeValue(forKey: kSecMatchLimit as String)
        attributes[kSecValueData as String] = key.withUnsafeBytes { Data($0) }
        attributes[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        if Keychain.update(attributes) == errSecSuccess { return true }
        // A key that could not be written leaves the entry as it was, so the files it opens stay readable.
        return Keychain.add(attributes) == errSecSuccess
    }

    private static func query(returnData: Bool) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: keychainService,
            kSecAttrAccount as String: keyAccount,
            kSecReturnData as String: returnData,
            kSecMatchLimit as String: kSecMatchLimitOne
        ]
    }

    private static func legacyQuery() -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: keychainService,
            kSecAttrAccount as String: legacyKeyAccount,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne
        ]
    }
}

/// Where the app keeps its files. On iOS that is the app's own Application Support folder; the Mac app isn't
/// sandboxed, so it uses a folder of its own inside ~/Library/Application Support (before 3.0 its files sat in
/// that shared folder itself, next to other apps' and macOS's folders, and are moved once).
enum AppFolder {
    static let url: URL = {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
#if os(macOS)
        let folder = support.appendingPathComponent(Bundle.main.bundleIdentifier ?? "de.fz-juelich.blablador", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        moveOldFiles(from: support, to: folder)
        excludeFromBackup(folder)
        return folder
#else
        try? FileManager.default.createDirectory(at: support, withIntermediateDirectories: true)
        excludeFromBackup(support)
        return support
#endif
    }()

    /// Files stay out of device and iCloud backups: the key is device-only, so a restored copy couldn't be read anyway.
    static func excludeFromBackup(_ url: URL) {
        var url = url
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
    }

#if os(macOS)
    private static func moveOldFiles(from support: URL, to folder: URL) {
        let manager = FileManager.default
        for name in ["conversations.json", "memories.json", "decisions.json", "instructions.json", "Images", "Audio", "Videos", "Voices"] {
            let old = support.appendingPathComponent(name), new = folder.appendingPathComponent(name)
            if manager.fileExists(atPath: old.path), !manager.fileExists(atPath: new.path) {
                try? manager.moveItem(at: old, to: new)
            }
        }
        // "Knowledge" there belongs to macOS; only Blablador's index and its per-base folders (UUID names) move.
        let oldKnowledge = support.appendingPathComponent("Knowledge"), newKnowledge = folder.appendingPathComponent("Knowledge")
        guard !manager.fileExists(atPath: newKnowledge.path),
              let items = try? manager.contentsOfDirectory(atPath: oldKnowledge.path),
              items.contains("bases.json") else { return }
        try? manager.createDirectory(at: newKnowledge, withIntermediateDirectories: true)
        for item in items where item == "bases.json" || UUID(uuidString: item) != nil {
            try? manager.moveItem(at: oldKnowledge.appendingPathComponent(item), to: newKnowledge.appendingPathComponent(item))
        }
    }
#endif
}
