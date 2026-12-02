import Foundation

// Run by tests/swift.rs with ios/Sources/Cloud.swift. Prints each cloud answer
// as the plugin sends it, one JSON object a line, for the Rust checks to read.

@main
struct Read {
  static func main() throws {
    let encoder = JSONEncoder()
    let answers: [Encodable] = [
      CloudRead(value: nil, tag: nil),
      CloudRead(value: nil, tag: "t1"),
      CloudRead(value: "{}", tag: "t1"),
      CloudSaved(tag: nil),
    ]
    for answer in answers {
      print(String(decoding: try encoder.encode(answer), as: UTF8.self))
    }
  }
}
