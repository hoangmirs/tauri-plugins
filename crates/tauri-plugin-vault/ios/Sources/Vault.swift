import Foundation
import Security

// The Keychain work for both platforms: `VaultPlugin.swift` calls it on iOS,
// and `macos/Bridge.swift` on the Mac. Nothing here imports Tauri, so the
// Mac's build compiles this file as it is.

struct KeyArgs: Decodable {
  let key: String
}

struct SaveArgs: Decodable {
  let key: String
  let text: String
}

struct SignArgs: Decodable {
  let msg: String
}

struct VerifyArgs: Decodable {
  let msg: String
  let sig: String
}

struct Loaded: Encodable {
  let text: String?
  let unreadable: Bool?
}

struct Signed: Encodable {
  let sig: String
}

struct Verified: Encodable {
  let ok: Bool
}

/// Answers `{"level": null}` when there is no key, the same answer Android
/// gives. The encoder Swift writes for an optional would leave the field out.
struct KeyLevel: Encodable {
  let level: String?

  enum CodingKeys: String, CodingKey {
    case level
  }

  func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    try container.encode(level, forKey: .level)
  }
}

struct VaultError: Error {
  let message: String
}

/// A value is one Keychain item a key. A device key signs the values: a Secure
/// Enclave key when the device has one, else a software key in the Keychain.
/// Both stay on this device and are never synchronized.
///
/// A key that is there and refuses to sign gets a successor, under the next
/// number. The newest key signs. Every key still checks the values it signed.
final class Vault {
  private let bundleId = Bundle.main.bundleIdentifier ?? "app"
  private var service: String { bundleId + ".vault" }

  /// A device that used up this many keys makes no more.
  private let keysMax = 4

  /// The first key has the tag every earlier version gave it.
  private func keyTag(_ number: Int) -> Data {
    Data((bundleId + ".vault.key" + (number == 1 ? "" : ".\(number)")).utf8)
  }
  private let accessible = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
  private let algorithm = SecKeyAlgorithm.ecdsaSignatureMessageX962SHA256

  // Two calls at once would each find no key and make two keys under one tag.
  private let makeKeyLock = NSLock()

  /// The Mac's own keychain is a file the user can open and change. The data
  /// protection keychain is the iPhone's kind: only this app reaches its items,
  /// and Keychain Access never shows a key there. iOS has no other kind.
  private func scoped(_ query: [String: Any]) -> [String: Any] {
    #if os(macOS)
      return query.merging([kSecUseDataProtectionKeychain as String: true]) { _, new in new }
    #else
      return query
    #endif
  }

  private func valueQuery(_ key: String) -> [String: Any] {
    scoped([
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: key,
      kSecAttrSynchronizable as String: kCFBooleanFalse as Any,
    ])
  }

  private func keyQuery(_ number: Int) -> [String: Any] {
    scoped([
      kSecClass as String: kSecClassKey,
      kSecAttrApplicationTag as String: keyTag(number),
      kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
      kSecAttrKeyClass as String: kSecAttrKeyClassPrivate,
    ])
  }

  private enum Held {
    case none
    /// Something is under the tag that is no key for this algorithm.
    case unusable
    case key(SecKey)
  }

  private func held(_ number: Int) throws -> Held {
    var ask = keyQuery(number)
    ask[kSecReturnRef as String] = true
    ask[kSecMatchLimit as String] = kSecMatchLimitOne
    var found: CFTypeRef?
    let status = SecItemCopyMatching(ask as CFDictionary, &found)
    if status == errSecItemNotFound {
      return .none
    }
    guard status == errSecSuccess else {
      throw VaultError(message: "The Keychain refused the key read (\(status))")
    }
    if let found, CFGetTypeID(found) == SecKeyGetTypeID() {
      let key = unsafeDowncast(found, to: SecKey.self)
      if SecKeyIsAlgorithmSupported(key, .sign, algorithm), SecKeyCopyPublicKey(key) != nil {
        return .key(key)
      }
    }
    return .unusable
  }

  private func deleteKey(_ number: Int) throws {
    let deleted = SecItemDelete(keyQuery(number) as CFDictionary)
    guard deleted == errSecSuccess || deleted == errSecItemNotFound else {
      throw VaultError(message: "The Keychain refused to delete an unusable key (\(deleted))")
    }
  }

  /// What the device holds under each number, the newest first. A number
  /// that holds nothing is left out.
  private func heldKeys() throws -> [(number: Int, held: Held)] {
    var all: [(number: Int, held: Held)] = []
    for number in stride(from: keysMax, through: 1, by: -1) {
      let found = try held(number)
      if case .none = found { continue }
      all.append((number: number, held: found))
    }
    return all
  }

  /// Every key, the newest first. The newest signs, and each still checks the
  /// values it signed.
  private func allKeys() throws -> [SecKey] {
    let all = try heldKeys()
    guard let newest = all.first else {
      return []
    }
    guard case .key = newest.held else {
      // A key that cannot sign counts as no key, so the next read makes a new
      // one. Rejecting would leave the app in a mirror session on every start.
      // The older keys go with it: with one of them left, the values the
      // newest signed would read as tampered, not as restored. The newest
      // goes last, so a delete that fails leaves it for the next call.
      for (number, _) in all.reversed() {
        try deleteKey(number)
      }
      return []
    }
    return all.compactMap { entry in
      if case .key(let key) = entry.held { return key }
      return nil
    }
  }

  /// The key that signs: the newest.
  private func findKey() throws -> SecKey? {
    try allKeys().first
  }

  private func level(of key: SecKey) -> String {
    let attributes = SecKeyCopyAttributes(key) as? [String: Any]
    let tokenId = attributes?[kSecAttrTokenID as String] as? String
    return tokenId == (kSecAttrTokenIDSecureEnclave as String) ? "enclave" : "software"
  }

  private func createKey(_ number: Int, inEnclave: Bool) -> SecKey? {
    var privateAttributes: [String: Any] = [
      kSecAttrIsPermanent as String: true,
      kSecAttrApplicationTag as String: keyTag(number),
    ]
    var attributes: [String: Any] = [
      kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
      kSecAttrKeySizeInBits as String: 256,
    ]
    if inEnclave {
      guard
        let access = SecAccessControlCreateWithFlags(nil, accessible, .privateKeyUsage, nil)
      else {
        return nil
      }
      privateAttributes[kSecAttrAccessControl as String] = access
      attributes[kSecAttrTokenID as String] = kSecAttrTokenIDSecureEnclave
    } else {
      privateAttributes[kSecAttrAccessible as String] = accessible
    }
    attributes[kSecPrivateKeyAttrs as String] = privateAttributes
    var error: Unmanaged<CFError>?
    let key = SecKeyCreateRandomKey(scoped(attributes) as CFDictionary, &error)
    error?.release()
    return key
  }

  func load(_ key: String) throws -> Loaded {
    var ask = valueQuery(key)
    ask[kSecReturnData as String] = true
    ask[kSecMatchLimit as String] = kSecMatchLimitOne
    var found: CFTypeRef?
    let status = SecItemCopyMatching(ask as CFDictionary, &found)
    if status == errSecItemNotFound {
      return Loaded(text: nil, unreadable: nil)
    }
    guard status == errSecSuccess, let data = found as? Data else {
      throw VaultError(message: "The Keychain refused the read (\(status))")
    }
    if let text = String(data: data, encoding: .utf8) {
      return Loaded(text: text, unreadable: nil)
    }
    return Loaded(text: nil, unreadable: true)
  }

  func save(_ key: String, _ text: String) throws {
    let fields: [String: Any] = [
      kSecValueData as String: Data(text.utf8),
      kSecAttrAccessible as String: accessible,
    ]
    var status = SecItemUpdate(valueQuery(key) as CFDictionary, fields as CFDictionary)
    if status == errSecItemNotFound {
      let add = valueQuery(key).merging(fields) { _, new in new }
      status = SecItemAdd(add as CFDictionary, nil)
    }
    guard status == errSecSuccess else {
      throw VaultError(message: "The Keychain refused the write (\(status))")
    }
  }

  func keyLevel() throws -> KeyLevel {
    KeyLevel(level: try findKey().map { level(of: $0) })
  }

  func makeKey() throws -> KeyLevel {
    makeKeyLock.lock()
    defer { makeKeyLock.unlock() }
    if let existing = try findKey() {
      return KeyLevel(level: level(of: existing))
    }
    let made = createKey(1, inEnclave: true) ?? createKey(1, inEnclave: false)
    return KeyLevel(level: made.map { level(of: $0) })
  }

  private func signs(_ key: SecKey) -> Bool {
    var error: Unmanaged<CFError>?
    let signature = SecKeyCreateSignature(key, algorithm, Data("vault".utf8) as CFData, &error)
    error?.release()
    return signature != nil
  }

  /// A new key under `number`, kept only when it signs.
  private func createSigningKey(_ number: Int, inEnclave: Bool) throws -> SecKey? {
    guard let key = createKey(number, inEnclave: inEnclave) else {
      return nil
    }
    if signs(key) {
      return key
    }
    try deleteKey(number)
    return nil
  }

  /// The newest key is there and refused to sign. When it signs after all, it
  /// stays: the refusal has passed, or another write made this key a moment
  /// ago. Else this makes its successor and keeps it only when it signs. The
  /// older keys stay, so every value they signed still checks out. The level
  /// is nil when the device holds no key, has used up its keys, or cannot make
  /// one that signs: the newest key then stays the one that signs.
  func renewKey() throws -> KeyLevel {
    makeKeyLock.lock()
    defer { makeKeyLock.unlock() }
    guard let current = try findKey() else {
      return KeyLevel(level: nil)
    }
    if signs(current) {
      return KeyLevel(level: level(of: current))
    }
    guard let newest = try heldKeys().first?.number, newest < keysMax else {
      return KeyLevel(level: nil)
    }
    let next = newest + 1
    let made =
      try createSigningKey(next, inEnclave: true) ?? createSigningKey(next, inEnclave: false)
    return KeyLevel(level: made.map { level(of: $0) })
  }

  func sign(_ msg: String) throws -> Signed {
    guard let message = Data(base64Encoded: msg) else {
      throw VaultError(message: "sign needs a base64 msg")
    }
    guard let key = try findKey() else {
      throw VaultError(message: "sign found no key")
    }
    var error: Unmanaged<CFError>?
    guard let signature = SecKeyCreateSignature(key, algorithm, message as CFData, &error) as Data?
    else {
      let reason = error?.takeRetainedValue().localizedDescription ?? "unknown"
      throw VaultError(message: "The key refused to sign (\(reason))")
    }
    return Signed(sig: signature.base64EncodedString())
  }

  func verify(_ msg: String, _ sig: String) throws -> Verified {
    guard let message = Data(base64Encoded: msg) else {
      throw VaultError(message: "verify needs a base64 msg and sig")
    }
    let keys = try allKeys()
    guard !keys.isEmpty else {
      throw VaultError(message: "verify found no key")
    }
    guard let signature = Data(base64Encoded: sig) else {
      return Verified(ok: false)
    }
    let ok = keys.contains { key in
      guard let publicKey = SecKeyCopyPublicKey(key) else {
        return false
      }
      var error: Unmanaged<CFError>?
      let made = SecKeyVerifySignature(
        publicKey, algorithm, message as CFData, signature as CFData, &error)
      error?.release()
      return made
    }
    return Verified(ok: ok)
  }
}
