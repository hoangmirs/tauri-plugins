import CloudKit
import Foundation
import MachO

// One text a record name in the private database of the app's first iCloud
// container. The iOS plugin and the Mac bridge (`macos/Bridge.swift`) both
// call this file, so it imports neither Tauri nor UIKit.

// The synthesized `Encodable` drops a nil field, and the Rust side refuses a
// read with no `value` or `tag`, so the answers write `null` themselves.

struct CloudRead: Encodable {
  let value: String?
  let tag: String?

  private enum CodingKeys: String, CodingKey { case value, tag }

  func encode(to encoder: Encoder) throws {
    var c = encoder.container(keyedBy: CodingKeys.self)
    try c.encode(value, forKey: .value)
    try c.encode(tag, forKey: .tag)
  }
}

struct CloudSaved: Encodable {
  let tag: String?

  private enum CodingKeys: String, CodingKey { case tag }

  func encode(to encoder: Encoder) throws {
    var c = encoder.container(keyedBy: CodingKeys.self)
    try c.encode(tag, forKey: .tag)
  }
}

struct CloudStatus: Encodable {
  /// The `CKAccountStatus` case name. The Rust side maps it to in, wait or out.
  let account: String
}

struct CloudNameArgs: Decodable {
  let name: String
}

struct CloudSetArgs: Decodable {
  let name: String
  let value: String
  let tag: String?
}

/// A failure the app can act on. The Rust side and the app read the first word.
struct CloudFailure: Error {
  let reason: String
}

/// The records this process read or wrote last, by name, with their change tags.
/// A save must carry the server's own record: a new `CKRecord` with the same
/// name always fails with `serverRecordChanged`.
@available(iOS 15.0, macOS 12.0, *)
actor CloudRecords {
  private var last: [String: CKRecord] = [:]

  func record(_ name: String) -> CKRecord? { last[name] }

  func keep(_ name: String, _ record: CKRecord?) { last[name] = record }
}

@available(iOS 15.0, macOS 12.0, *)
enum Cloud {
  /// The field that holds the text. Encrypted, so Apple cannot read it either.
  static let field = "text"

  static let records = CloudRecords()

  /// `CKContainer.default()` raises an Objective-C exception, which ends the
  /// process, when the app has no CloudKit entitlement. Every caller asks this
  /// first.
  static var entitled: Bool {
    #if os(macOS)
      guard let task = SecTaskCreateFromSelf(nil) else { return false }
      let services = SecTaskCopyValueForEntitlement(
        task, "com.apple.developer.icloud-services" as CFString, nil)
      return (services as? [String])?.contains("CloudKit") == true
    #elseif targetEnvironment(simulator)
      // A Simulator build keeps its entitlements in the binary's own section,
      // and an unsigned one has none.
      var size: UInt = 0
      guard let header = _dyld_get_image_header(0),
        let bytes = getsectiondata(
          UnsafeRawPointer(header).assumingMemoryBound(to: mach_header_64.self),
          "__TEXT", "__entitlements", &size)
      else { return false }
      let plist = String(decoding: UnsafeBufferPointer(start: bytes, count: Int(size)), as: UTF8.self)
      return plist.contains("com.apple.developer.icloud-services") && plist.contains("CloudKit")
    #else
      // A device has no public way to read the app's own entitlements. A
      // device build is signed, and the app turns the cloud on only in builds
      // that carry the container.
      return true
    #endif
  }

  private static var db: CKDatabase { CKContainer.default().privateCloudDatabase }

  static func status() async -> CloudStatus {
    guard entitled else { return CloudStatus(account: "none") }
    do {
      return CloudStatus(account: name(of: try await CKContainer.default().accountStatus()))
    } catch {
      return CloudStatus(account: "couldNotDetermine")
    }
  }

  static func name(of status: CKAccountStatus) -> String {
    switch status {
    case .available: return "available"
    case .noAccount: return "noAccount"
    case .restricted: return "restricted"
    case .temporarilyUnavailable: return "temporarilyUnavailable"
    case .couldNotDetermine: return "couldNotDetermine"
    @unknown default: return "couldNotDetermine"
    }
  }

  /// The text and its tag, or two nils when the record does not exist yet.
  static func get(_ name: String) async throws -> CloudRead {
    guard entitled else { return CloudRead(value: nil, tag: nil) }
    do {
      let record = try await db.record(for: CKRecord.ID(recordName: name))
      await records.keep(name, record)
      return CloudRead(
        value: record.encryptedValues[field] as? String, tag: record.recordChangeTag)
    } catch let error where missing(error) {
      await records.keep(name, nil)
      return CloudRead(value: nil, tag: nil)
    } catch {
      throw CloudFailure(reason: reason(error))
    }
  }

  /// Saves only over the copy the app read last: a newer copy on the server
  /// fails with `conflict`, and the app reads and merges again.
  static func set(_ name: String, _ value: String, _ tag: String?) async throws -> CloudSaved {
    guard entitled else { return CloudSaved(tag: nil) }
    let known = await records.record(name)
    let record: CKRecord
    if let tag, let known, known.recordChangeTag == tag {
      record = known
    } else {
      // No tag means the app saw no record. A tag the process does not hold
      // (an older read) also makes a new record, which the server refuses if
      // it holds one: the app then reads again.
      record = CKRecord(
        recordType: name == "players" ? "Players" : "Kept",
        recordID: CKRecord.ID(recordName: name))
    }
    record.encryptedValues[field] = value
    do {
      let (saved, _) = try await db.modifyRecords(
        saving: [record], deleting: [], savePolicy: .ifServerRecordUnchanged, atomically: true)
      guard let result = saved[record.recordID] else {
        throw CloudFailure(reason: "cloud: the save gave no answer")
      }
      let stored = try result.get()
      await records.keep(name, stored)
      return CloudSaved(tag: stored.recordChangeTag)
    } catch let failure as CloudFailure {
      throw failure
    } catch {
      throw CloudFailure(reason: reason(error))
    }
  }

  /// True when the server holds no such record. The fetch underneath reports
  /// it inside a partial failure, so both forms count: as an error, it would
  /// keep the first save from ever being written.
  static func missing(_ error: Error) -> Bool {
    guard let ck = error as? CKError else { return false }
    if ck.code == .unknownItem { return true }
    guard ck.code == .partialFailure, let errors = ck.partialErrorsByItemID?.values,
      !errors.isEmpty
    else { return false }
    return errors.allSatisfy { ($0 as? CKError)?.code == .unknownItem }
  }

  /// `conflict`, `too large`, `full`, `offline` or `out`, else `cloud: ` and
  /// Apple's text.
  static func reason(_ error: Error) -> String {
    guard let ck = error as? CKError else { return "cloud: \(error.localizedDescription)" }
    if ck.code == .partialFailure,
      let first = ck.partialErrorsByItemID?.values.first
    {
      return reason(first)
    }
    switch ck.code {
    case .serverRecordChanged: return "conflict"
    case .limitExceeded: return "too large"
    case .quotaExceeded: return "full"
    case .networkUnavailable, .networkFailure, .serviceUnavailable, .requestRateLimited,
      .zoneBusy:
      return "offline"
    case .notAuthenticated: return "out"
    default: return "cloud: \(ck.localizedDescription)"
    }
  }

  /// Calls `changed` when the device's iCloud account changes. Observing the
  /// notification touches no container, so it is safe with no entitlement.
  static func watch(_ changed: @escaping @Sendable () -> Void) -> NSObjectProtocol {
    NotificationCenter.default.addObserver(
      forName: .CKAccountChanged, object: nil, queue: nil
    ) { _ in changed() }
  }
}
