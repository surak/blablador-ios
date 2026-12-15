import XCTest
import CryptoKit
import Security
@testable import BlabladorCore

/// Encrypted storage, with a Keychain entry of its own so the app's key is never touched.
final class StorageTests: XCTestCase {
    private var folder: URL!

    override func setUp() {
        EncryptedStorage.keychainService = "de.fz-juelich.blablador.tests"
        folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: folder)
        Keychain.delete([kSecClass as String: kSecClassGenericPassword,
                         kSecAttrService as String: "de.fz-juelich.blablador.tests"] as [String: Any])
    }

    func testRoundTripIsEncryptedOnDisk() throws {
        let file = folder.appendingPathComponent("chat.json")
        let secret = Data(#"[{"text":"my secret project"}]"#.utf8)
        EncryptedStorage.write(secret, to: file)
        let stored = try Data(contentsOf: file)
        XCTAssertNotEqual(stored, secret)
        XCTAssertNil(String(data: stored, encoding: .utf8)?.range(of: "secret"))
        XCTAssertEqual(EncryptedStorage.read(file), secret)
    }

    func testPlainJSONFromOlderVersionsIsReadAndConverted() throws {
        let file = folder.appendingPathComponent("old.json")
        let plain = Data(#"{"a":1}"#.utf8)
        try plain.write(to: file)
        XCTAssertEqual(EncryptedStorage.read(file), plain)
        XCTAssertNotEqual(try Data(contentsOf: file), plain, "should be rewritten encrypted")
        XCTAssertEqual(EncryptedStorage.read(file), plain)
    }

    func testPlainFileIsRefusedOnceTheMigrationIsDone() throws {
        UserDefaults.standard.set(true, forKey: EncryptedStorage.migrationDoneKey)
        defer { UserDefaults.standard.removeObject(forKey: EncryptedStorage.migrationDoneKey) }
        let file = folder.appendingPathComponent("replaced.json")
        try Data(#"{"replaced":true}"#.utf8).write(to: file)
        XCTAssertNil(EncryptedStorage.read(file), "a plain file must not replace an encrypted one")
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path + ".unreadable"))
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
    }

    func testUnreadableFileIsMovedAsideNotOverwritten() throws {
        let file = folder.appendingPathComponent("broken.json")
        try Data([1, 2, 3, 4, 5]).write(to: file)
        XCTAssertNil(EncryptedStorage.read(file))
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path + ".unreadable"))
    }

    func testMediaDetectionAndDecryptedCopy() throws {
        let png = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D])
        let mp4 = Data([0, 0, 0, 0x18] + Array("ftypmp42".utf8))
        XCTAssertTrue(EncryptedStorage.isMedia(png))
        XCTAssertTrue(EncryptedStorage.isMedia(mp4))
        XCTAssertFalse(EncryptedStorage.isMedia(Data("hello world!".utf8)))

        let file = folder.appendingPathComponent("picture.png")
        EncryptedStorage.write(png, to: file)
        let copy = EncryptedStorage.decryptedCopy(of: file)
        XCTAssertEqual(try Data(contentsOf: copy), png)
        EncryptedStorage.delete(file)
        XCTAssertFalse(FileManager.default.fileExists(atPath: copy.path))
    }
}

/// The key this app saves with is its own: the desktop app keeps a key under the same service and account, encoded
/// differently (base64 instead of raw bytes), and each app overwrote the other's, so nothing could be read back.
final class StorageKeyTests: XCTestCase {
    private let service = "de.fz-juelich.blablador.tests"
    private var folder: URL!

    override func setUp() {
        EncryptedStorage.keychainService = service
        deleteItems()
        folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: folder)
        deleteItems()
    }

    // Seeding goes through `Keychain`, the way the storage reads it: this test binary has no app group, so the
    // keychain here is in memory (and the login keychain is not touched), and raw SecItem calls would miss it.
    private func query(_ account: String? = nil, returnsData: Bool = false) -> [String: Any] {
        var query: [String: Any] = [kSecClass as String: kSecClassGenericPassword,
                                    kSecAttrService as String: service]
        if let account { query[kSecAttrAccount as String] = account }
        if returnsData { query[kSecReturnData as String] = true }
        return query
    }

    private func deleteItems() {
        Keychain.delete(query())
    }

    private func put(_ data: Data, account: String) {
        var attributes = query(account)
        attributes[kSecValueData as String] = data
        Keychain.add(attributes)
    }

    private func get(_ account: String) -> Data? {
        Keychain.copy(query(account, returnsData: true), accessible: kSecAttrAccessibleAfterFirstUnlock).data
    }

    /// A key of the desktop app's shape (base64 text, 44 bytes) used to make every save fail silently.
    func testAKeyInTheWrongShapeIsReplacedAndSavingWorks() throws {
        put(Data("EX0XALFaU6XgBL00lwy0KBd07KUoNLO9mHQNSEu22Tk=".utf8), account: "appStorageKey")
        let file = folder.appendingPathComponent("conversations.json")
        EncryptedStorage.write(Data("[]".utf8), to: file)
        XCTAssertEqual(EncryptedStorage.read(file), Data("[]".utf8), "writing failed quietly")
        XCTAssertEqual(get("appStorageKey")?.count, 32)
    }

    /// Files saved by this app before it had an account of its own stay readable.
    func testAKeyUnderTheOldAccountIsTakenOver() throws {
        let key = Data((0..<32).map { UInt8($0) })
        put(key, account: "storageKey")
        let secret = Data(#"[{"title":"a chat"}]"#.utf8)
        let sealed = try XCTUnwrap(try AES.GCM.seal(secret, using: SymmetricKey(data: key)).combined)
        let file = folder.appendingPathComponent("conversations.json")
        try sealed.write(to: file)

        XCTAssertEqual(EncryptedStorage.read(file), secret)
        XCTAssertEqual(get("appStorageKey"), key, "the old key was not adopted")
    }

    /// The desktop app's base64 key belongs to the desktop app and is not mistaken for ours.
    func testTheDesktopAppsKeyIsNotTakenOver() throws {
        put(Data("EX0XALFaU6XgBL00lwy0KBd07KUoNLO9mHQNSEu22Tk=".utf8), account: "storageKey")
        let file = folder.appendingPathComponent("conversations.json")
        EncryptedStorage.write(Data("[]".utf8), to: file)
        XCTAssertEqual(EncryptedStorage.read(file), Data("[]".utf8))
        XCTAssertEqual(get("appStorageKey")?.count, 32)
        XCTAssertNotEqual(get("appStorageKey"), get("storageKey"))
    }
}

/// A process without the app group — this test binary — cannot reach the data protection keychain, and the file-based
/// one mints an ACL bound to xctest's ad-hoc signature on every write, so every read asked for the login password:
/// the prompt that came up again and again while testing. Such a process keeps its entries in memory instead.
final class KeychainFallbackTests: XCTestCase {
    private let service = "de.fz-juelich.blablador.tests"

    override func setUp() {
        EncryptedStorage.keychainService = service
    }

    /// The decision must rest on what the process is, not on a keychain error it happened to get: swallowing a
    /// missing-entitlement error is what turned a temporary keychain failure into "no API key, no chats" in the app
    /// (3.15.2), and no amount of care in the tests would have caught it, since they always ran in a test process.
    func testOnlyATestProcessUsesTheMemoryKeychain() {
        XCTAssertTrue(Keychain.isTestProcess, "this is a test process and must keep its key in memory")
        // The one thing the app must never do is treat the memory store as its keychain.
        XCTAssertEqual(Keychain.defaultUseKeychain, !Keychain.isTestProcess,
                       "a process that is not running tests starts on the real keychain")
    }

    /// Whatever the keychain answers, the app keeps trying the real one: a missing entitlement (or any other
    /// failure) must not turn into "this process has no keychain", which is what hid the whole app's data.
    func testAKeychainErrorDoesNotDisableTheKeychain() {
        let was = Keychain.useKeychain
        defer { Keychain.useKeychain = was }
        Keychain.useKeychain = false
        XCTAssertFalse(Keychain.useKeychain)
        Keychain.useKeychain = true
        defer { Keychain.useKeychain = Keychain.defaultUseKeychain }
        // A successful round trip through the real path leaves the app in the real path, whatever earlier calls did.
        let before = Keychain.useKeychain
        _ = KeychainHelper.read("StorageTestsProbeKey")
        XCTAssertEqual(Keychain.useKeychain, before, "a read must not switch the app off the keychain")
        XCTAssertTrue(Keychain.useKeychain, "this process was put back on the real keychain")
    }

    func testAProcessWithoutTheKeychainKeepsItsKeyInMemory() {
        // Read, write and delete as the storage does, with the keychain out of reach, and nothing may be created
        // in the login keychain (which would ask for the password) or fail.
        let entry = [kSecClass as String: kSecClassGenericPassword,
                     kSecAttrService as String: service,
                     kSecAttrAccount as String: "appStorageKey"] as CFDictionary
        SecItemDelete(entry)
        Keychain.useKeychain = false
        defer { Keychain.useKeychain = Keychain.defaultUseKeychain }

        let attributes = [kSecClass as String: kSecClassGenericPassword,
                          kSecAttrService as String: service,
                          kSecAttrAccount as String: "appStorageKey",
                          kSecValueData as String: Data("a key".utf8)] as [String: Any]
        XCTAssertEqual(Keychain.add(attributes), errSecSuccess, "saving has to work without the keychain")

        let read = Keychain.copy([kSecClass as String: kSecClassGenericPassword,
                                  kSecAttrService as String: service,
                                  kSecAttrAccount as String: "appStorageKey",
                                  kSecReturnData as String: true] as [String: Any],
                                 accessible: kSecAttrAccessibleAfterFirstUnlock)
        XCTAssertEqual(read.status, errSecSuccess)
        XCTAssertEqual(read.data, Data("a key".utf8))

        Keychain.delete([kSecClass as String: kSecClassGenericPassword,
                         kSecAttrService as String: service,
                         kSecAttrAccount as String: "appStorageKey"] as [String: Any])
        XCTAssertEqual(Keychain.copy([kSecClass as String: kSecClassGenericPassword,
                                      kSecAttrService as String: service,
                                      kSecAttrAccount as String: "appStorageKey"] as [String: Any],
                                     accessible: kSecAttrAccessibleAfterFirstUnlock).status, errSecItemNotFound)

        // And the login keychain was left alone: the item is not there for another process either.
        XCTAssertEqual(SecItemCopyMatching(entry, nil), errSecItemNotFound)
    }

    /// Saving a new key must never leave the app without one: the value goes in before anything is deleted.
    /// Saving used to delete first, so a write that could not land — a keychain momentarily refusing, or an entry
    /// sitting in the file keychain while the write went to the data protection one — emptied the slot, and the app
    /// came up with no key and asked the user to type it again.
    func testSavingAKeyNeverEmptiesTheSlot() {
        let service = "de.fz-juelich.blablador.tests"
        defer { EncryptedStorage.keychainService = "de.fz-juelich.blablador" }
        EncryptedStorage.keychainService = service
        KeychainHelper.save("first-key", for: "apiKey")
        XCTAssertEqual(KeychainHelper.read("apiKey"), "first-key")

        // An update in place, and the entry is there the whole way.
        KeychainHelper.save("second-key", for: "apiKey")
        XCTAssertEqual(KeychainHelper.read("apiKey"), "second-key")

        // A key that differs only in case is a different key.
        KeychainHelper.save("Second-Key", for: "apiKey")
        XCTAssertEqual(KeychainHelper.read("apiKey"), "Second-Key")

        // Only an empty value clears it — the user's own doing, never a failed write.
        KeychainHelper.save("", for: "apiKey")
        XCTAssertNil(KeychainHelper.read("apiKey"))
    }

    /// The storage key changes too (a restore, an adopted legacy key), and the old one must not be traded for none.
    func testAnUpdateInPlaceKeepsTheEntryReadable() {
        let service = "de.fz-juelich.blablador.tests"
        defer { EncryptedStorage.keychainService = "de.fz-juelich.blablador" }
        EncryptedStorage.keychainService = service
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword,
                                    kSecAttrService as String: service,
                                    kSecAttrAccount as String: "probe"]
        var attributes = query
        attributes[kSecValueData as String] = Data("one".utf8)
        XCTAssertEqual(Keychain.add(attributes), errSecSuccess)
        XCTAssertEqual(Keychain.update(attributes), errSecSuccess, "an entry that is there is changed in place")

        var changed = query
        changed[kSecValueData as String] = Data("two".utf8)
        XCTAssertEqual(Keychain.update(changed), errSecSuccess)
        var read = query
        read[kSecReturnData as String] = true
        XCTAssertEqual(Keychain.copy(read, accessible: kSecAttrAccessibleAfterFirstUnlock).data, Data("two".utf8))

        // Updating an account that isn't there says so instead of inventing one.
        var missing = query
        missing[kSecAttrAccount as String] = "nothing-here"
        missing[kSecValueData as String] = Data("x".utf8)
        XCTAssertEqual(Keychain.update(missing), errSecItemNotFound)
        XCTAssertEqual(Keychain.copy(missing, accessible: kSecAttrAccessibleAfterFirstUnlock).data, nil)
        Keychain.delete(query)
    }
}

final class DataFileTests: XCTestCase {
    override func setUp() { EncryptedStorage.keychainService = "de.fz-juelich.blablador.tests" }

    func testCSVIsStoredEncryptedAndDescribed() throws {
        let csv = "year,nodes\n2025,10\n2026,40\n"
        let source = FileManager.default.temporaryDirectory.appendingPathComponent("quota.csv")
        try csv.write(to: source, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: source) }

        let document = try DataFiles.attach(source)
        defer { DataFiles.delete([document.dataFile!]) }
        XCTAssertEqual(document.name, "quota.csv")
        XCTAssertTrue(document.text.contains("/data/quota.csv"))
        XCTAssertTrue(document.text.contains("year,nodes"))
        XCTAssertEqual(DataFiles.data(for: document.dataFile!), Data(csv.utf8))
        XCTAssertTrue(DataFiles.supports(URL(fileURLWithPath: "/x/Book.XLSX")))
        XCTAssertFalse(DataFiles.supports(URL(fileURLWithPath: "/x/app.exe")))
    }
}
