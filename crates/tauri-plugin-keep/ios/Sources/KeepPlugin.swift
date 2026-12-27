import DeviceCheck
import Foundation
import Security
import Tauri
import WebKit

struct KeyArgs: Decodable {
  let key: String
}

struct SetArgs: Decodable {
  let key: String
  let value: String
}

struct Kept: Encodable {
  let value: String?
}

struct CheckArgs: Decodable {
  /// `sha256(challenge)`, base64, from the Rust side.
  let hash: String
  /// Makes a new key even when one is kept, so the answer has its attestation.
  let fresh: Bool?
}

struct Attested: Encodable {
  let kind = "attest"
  let keyId: String
  /// Only in the first answer of a key. A nil one is left out, never null.
  let attestation: String?
  let assertion: String
}

struct Unavailable: Encodable {
  let kind = "unavailable"
}

/// One Keychain item a key, this device only and never synchronized, so it
/// stays when the app is deleted and never leaves the phone.
class KeepPlugin: Plugin {
  private let service = (Bundle.main.bundleIdentifier ?? "app") + ".keep"
  private var accountWatch: NSObjectProtocol?

  public override func load(webview: WKWebView) {
    guard #available(iOS 15.0, *) else { return }
    accountWatch = Cloud.watch { [weak self] in
      self?.trigger("cloudChange", data: ["reason": "account"])
    }
  }

  private func query(_ key: String) -> [String: Any] {
    [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: key,
      kSecAttrSynchronizable as String: kCFBooleanFalse as Any,
    ]
  }

  @objc public func get(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(KeyArgs.self) else {
      invoke.reject("get needs a key")
      return
    }
    var ask = query(args.key)
    ask[kSecReturnData as String] = true
    ask[kSecMatchLimit as String] = kSecMatchLimitOne
    var found: CFTypeRef?
    let status = SecItemCopyMatching(ask as CFDictionary, &found)
    if status == errSecItemNotFound {
      invoke.resolve(Kept(value: nil))
    } else if status == errSecSuccess, let data = found as? Data {
      invoke.resolve(Kept(value: String(data: data, encoding: .utf8)))
    } else {
      invoke.reject("The Keychain refused the read (\(status))")
    }
  }

  @objc public func set(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(SetArgs.self) else {
      invoke.reject("set needs a key and a value")
      return
    }
    let data = Data(args.value.utf8)
    let fields: [String: Any] = [
      kSecValueData as String: data,
      kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
    ]
    var status = SecItemUpdate(query(args.key) as CFDictionary, fields as CFDictionary)
    if status == errSecItemNotFound {
      let add = query(args.key).merging(fields) { _, new in new }
      status = SecItemAdd(add as CFDictionary, nil)
    }
    if status == errSecSuccess {
      invoke.resolve()
    } else {
      invoke.reject("The Keychain refused the write (\(status))")
    }
  }

  @objc public func remove(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(KeyArgs.self) else {
      invoke.reject("remove needs a key")
      return
    }
    let status = SecItemDelete(query(args.key) as CFDictionary)
    if status == errSecSuccess || status == errSecItemNotFound {
      invoke.resolve()
    } else {
      invoke.reject("The Keychain refused the removal (\(status))")
    }
  }
  // MARK: The device mark

  /// Under services of their own, so `get` can never read them.
  private let markService = (Bundle.main.bundleIdentifier ?? "app") + ".keep-mark"
  private let attestService = (Bundle.main.bundleIdentifier ?? "app") + ".keep-attest"
  /// Two first calls at once make one mark, not two different ones.
  private let first = NSLock()

  private func item(_ service: String, _ account: String) -> [String: Any] {
    [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: account,
      kSecAttrSynchronizable as String: kCFBooleanFalse as Any,
    ]
  }

  /// The text kept in an item, nil when there is none, and the status.
  private func read(_ service: String, _ account: String) -> (OSStatus, String?) {
    var ask = item(service, account)
    ask[kSecReturnData as String] = true
    ask[kSecMatchLimit as String] = kSecMatchLimitOne
    var found: CFTypeRef?
    let status = SecItemCopyMatching(ask as CFDictionary, &found)
    guard status == errSecSuccess, let data = found as? Data else { return (status, nil) }
    return (status, String(data: data, encoding: .utf8))
  }

  private func add(_ service: String, _ account: String, _ value: String) -> OSStatus {
    var fields = item(service, account)
    fields[kSecValueData as String] = Data(value.utf8)
    fields[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
    return SecItemAdd(fields as CFDictionary, nil)
  }

  /// 16 random bytes, hex, made at the first call and kept after a
  /// reinstall. Nil while the Keychain is locked, before the first unlock
  /// after a restart: the app asks again later.
  @objc public func markRaw(_ invoke: Invoke) {
    first.lock()
    defer { first.unlock() }
    let (status, kept) = read(markService, "mark")
    if let kept {
      invoke.resolve(Kept(value: kept))
      return
    }
    guard status == errSecItemNotFound else {
      invoke.resolve(Kept(value: nil))
      return
    }
    var bytes = [UInt8](repeating: 0, count: 16)
    guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else {
      invoke.resolve(Kept(value: nil))
      return
    }
    let raw = bytes.map { String(format: "%02x", $0) }.joined()
    let added = add(markService, "mark", raw)
    if added == errSecSuccess {
      invoke.resolve(Kept(value: raw))
    } else if added == errSecDuplicateItem {
      invoke.resolve(Kept(value: read(markService, "mark").1))
    } else {
      invoke.resolve(Kept(value: nil))
    }
  }

  // MARK: DeviceCheck and App Attest

  /// A DeviceCheck token, base64, or nil where DeviceCheck is not supported,
  /// such as in the Simulator.
  @objc public func deviceCheckToken(_ invoke: Invoke) {
    guard DCDevice.current.isSupported else {
      invoke.resolve(Kept(value: nil))
      return
    }
    DCDevice.current.generateToken { token, error in
      if let token {
        invoke.resolve(Kept(value: token.base64EncodedString()))
      } else {
        invoke.reject("DeviceCheck gave no token (\(error?.localizedDescription ?? "no reason"))")
      }
    }
  }

  /// `unavailable` only where App Attest is not supported. Every other
  /// failure rejects, because a failure may pass on the next try.
  @objc public func deviceCheck(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(CheckArgs.self),
      let hash = Data(base64Encoded: args.hash)
    else {
      invoke.reject("deviceCheck needs a hash")
      return
    }
    let service = DCAppAttestService.shared
    guard service.isSupported else {
      invoke.resolve(Unavailable())
      return
    }
    guard args.fresh != true, let keyId = read(attestService, "key").1 else {
      attestNewKey(service, hash, invoke)
      return
    }
    service.generateAssertion(keyId, clientDataHash: hash) { assertion, error in
      if let assertion {
        invoke.resolve(
          Attested(keyId: keyId, attestation: nil, assertion: assertion.base64EncodedString()))
      } else if (error as? DCError)?.code == .invalidKey {
        // A restore or a reinstall can drop the key: make a new one.
        SecItemDelete(self.item(self.attestService, "key") as CFDictionary)
        self.attestNewKey(service, hash, invoke)
      } else {
        invoke.reject("App Attest gave no assertion (\(error?.localizedDescription ?? "no reason"))")
      }
    }
  }

  /// Makes a key, attests it and signs the same hash with it. The key is
  /// kept only once all three steps passed.
  private func attestNewKey(_ service: DCAppAttestService, _ hash: Data, _ invoke: Invoke) {
    service.generateKey { keyId, error in
      guard let keyId else {
        invoke.reject("App Attest made no key (\(error?.localizedDescription ?? "no reason"))")
        return
      }
      service.attestKey(keyId, clientDataHash: hash) { attestation, error in
        guard let attestation else {
          invoke.reject("App Attest gave no attestation (\(error?.localizedDescription ?? "no reason"))")
          return
        }
        service.generateAssertion(keyId, clientDataHash: hash) { assertion, error in
          guard let assertion else {
            invoke.reject("App Attest gave no assertion (\(error?.localizedDescription ?? "no reason"))")
            return
          }
          SecItemDelete(self.item(self.attestService, "key") as CFDictionary)
          _ = self.add(self.attestService, "key", keyId)
          invoke.resolve(
            Attested(
              keyId: keyId,
              attestation: attestation.base64EncodedString(),
              assertion: assertion.base64EncodedString()))
        }
      }
    }
  }
}

// MARK: The cloud copy

extension KeepPlugin {
  // The cloud's async calls begin at iOS 15. Below it there is no cloud.

  @objc public func cloudStatus(_ invoke: Invoke) {
    guard #available(iOS 15.0, *) else { return invoke.resolve(CloudStatus(account: "none")) }
    Task { invoke.resolve(await Cloud.status()) }
  }

  @objc public func cloudGet(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(CloudNameArgs.self) else {
      invoke.reject("cloud_get needs a name")
      return
    }
    guard #available(iOS 15.0, *) else { return invoke.resolve(CloudRead(value: nil, tag: nil)) }
    Task {
      do {
        invoke.resolve(try await Cloud.get(args.name))
      } catch {
        invoke.reject((error as? CloudFailure)?.reason ?? error.localizedDescription)
      }
    }
  }

  @objc public func cloudSet(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(CloudSetArgs.self) else {
      invoke.reject("cloud_set needs a name and a value")
      return
    }
    guard #available(iOS 15.0, *) else { return invoke.resolve(CloudSaved(tag: nil)) }
    Task {
      do {
        invoke.resolve(try await Cloud.set(args.name, args.value, args.tag))
      } catch {
        invoke.reject((error as? CloudFailure)?.reason ?? error.localizedDescription)
      }
    }
  }
}

@_cdecl("init_plugin_keep")
func initPlugin() -> Plugin {
  return KeepPlugin()
}
