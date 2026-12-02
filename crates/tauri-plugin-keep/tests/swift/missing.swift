import CloudKit

// Run by tests/swift.rs with ios/Sources/Cloud.swift. Exits non-zero on the
// first case that `Cloud.missing` gets wrong.

@main
struct Missing {
  static func main() {
    let id = CKRecord.ID(recordName: "kept")
    let unknown = CKError(.unknownItem)
    let wrapped = CKError(.partialFailure, userInfo: [CKPartialErrorsByItemIDKey: [id: unknown]])
    let wrappedOther = CKError(
      .partialFailure, userInfo: [CKPartialErrorsByItemIDKey: [id: CKError(.networkFailure)]])

    let cases: [(String, Error, Bool)] = [
      ("a missing record", unknown, true),
      ("a missing record inside a partial failure", wrapped, true),
      ("a network failure inside a partial failure", wrappedOther, false),
      ("a network failure", CKError(.networkFailure), false),
      ("an error that is not CloudKit's", NSError(domain: "x", code: 1), false),
    ]

    var failed = false
    for (what, error, expected) in cases where Cloud.missing(error) != expected {
      print("Cloud.missing is wrong for \(what): expected \(expected)")
      failed = true
    }
    exit(failed ? 1 : 0)
  }
}
