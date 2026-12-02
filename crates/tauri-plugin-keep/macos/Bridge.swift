import Foundation

// The Mac side of the cloud commands, over the C ABI. `src/cloud_mac.rs` is
// the only caller. `build.rs` compiles this file with `ios/Sources/Cloud.swift`.

public typealias Done = @convention(c) (UnsafeMutableRawPointer?, Bool, UnsafePointer<CChar>) -> Void
public typealias Changed = @convention(c) () -> Void

/// The Rust side frees its waiting future when `done` runs, so each call must
/// end in exactly one `ok` or `fail`. A second answer would free it twice.
final class Reply: @unchecked Sendable {
  private let ctx: UnsafeMutableRawPointer?
  private let done: Done

  init(_ ctx: UnsafeMutableRawPointer?, _ done: Done) {
    self.ctx = ctx
    self.done = done
  }

  func ok<T: Encodable>(_ value: T) {
    let text = (try? JSONEncoder().encode(value)).map { String(decoding: $0, as: UTF8.self) }
    answer(true, text ?? "{}")
  }

  func fail(_ message: String) {
    answer(false, message)
  }

  private func answer(_ ok: Bool, _ text: String) {
    text.withCString { done(ctx, ok, $0) }
  }
}

func parse<T: Decodable>(_ type: T.Type, _ args: String) -> T? {
  try? JSONDecoder().decode(type, from: Data(args.utf8))
}

/// Holds the observer so it lives as long as the app.
var accountWatch: NSObjectProtocol?

@_cdecl("tauri_plugin_keep_cloud_watch")
public func watch(_ changed: Changed) {
  accountWatch = Cloud.watch { changed() }
}

@_cdecl("tauri_plugin_keep_cloud_call")
public func call(
  _ method: UnsafePointer<CChar>, _ args: UnsafePointer<CChar>,
  _ ctx: UnsafeMutableRawPointer?, _ done: Done
) {
  // Both strings belong to the caller only until this function returns.
  let method = String(cString: method)
  let args = String(cString: args)
  let reply = Reply(ctx, done)
  Task {
    do {
      switch method {
      case "cloudStatus":
        reply.ok(await Cloud.status())
      case "cloudGet":
        guard let a = parse(CloudNameArgs.self, args) else {
          return reply.fail("cloud_get needs a name")
        }
        reply.ok(try await Cloud.get(a.name))
      case "cloudSet":
        guard let a = parse(CloudSetArgs.self, args) else {
          return reply.fail("cloud_set needs a name and a value")
        }
        reply.ok(try await Cloud.set(a.name, a.value, a.tag))
      default:
        reply.fail("No command \(method)")
      }
    } catch {
      reply.fail((error as? CloudFailure)?.reason ?? error.localizedDescription)
    }
  }
}
