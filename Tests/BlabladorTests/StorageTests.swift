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
        SecItemDelete([kSecClass as String: kSecClassGenericPassword,
                       kSecAttrService as String: "de.fz-juelich.blablador.tests"] as CFDictionary)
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

    private func deleteItems() {
        SecItemDelete([kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service] as CFDictionary)
    }

    private func put(_ data: Data, account: String) {
        SecItemAdd([kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
                    kSecAttrAccount as String: account, kSecValueData as String: data] as CFDictionary, nil)
    }

    private func get(_ account: String) -> Data? {
        var item: CFTypeRef?
        let status = SecItemCopyMatching([kSecClass as String: kSecClassGenericPassword,
                                          kSecAttrService as String: service, kSecAttrAccount as String: account,
                                          kSecReturnData as String: true,
                                          kSecMatchLimit as String: kSecMatchLimitOne] as CFDictionary, &item)
        return status == errSecSuccess ? item as? Data : nil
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
