import Foundation

// The Mac side of each call, over the C ABI. `src/macos.rs` is the only caller.

public typealias Done = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>) -> Void
public typealias Arrived = @convention(c) (UnsafePointer<CChar>) -> Void

private func text(_ object: [String: Any]) -> String {
  guard let data = try? JSONSerialization.data(withJSONObject: object) else { return "{}" }
  return String(decoding: data, as: UTF8.self)
}

@_cdecl("tauri_plugin_revenuecat_listen")
public func listen(_ arrived: Arrived) {
  Calls.shared.emit = { event, data in
    text(["event": event, "data": data]).withCString { arrived($0) }
  }
}

@_cdecl("tauri_plugin_revenuecat_call")
public func call(
  _ method: UnsafePointer<CChar>, _ args: UnsafePointer<CChar>,
  _ ctx: UnsafeMutableRawPointer?, _ done: Done
) {
  // Both strings belong to the caller only until this function returns.
  let method = String(cString: method)
  let args = Args(json: String(cString: args))
  // Rust frees its waiting future in `done`. `Reply` calls it exactly once.
  Calls.shared.run(method, args, Reply { text($0).withCString { done(ctx, $0) } })
}
