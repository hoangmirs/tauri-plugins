import Foundation
import Tauri

class RevenueCatPlugin: Plugin {
  private struct ListenArgs: Decodable {
    let handler: Channel
  }

  @objc public func listen(_ invoke: Invoke) throws {
    let handler = try invoke.parseArgs(ListenArgs.self).handler
    Calls.shared.emit = { event, data in handler.send(["event": event, "data": data]) }
    invoke.resolve()
  }

  @objc public func call(_ invoke: Invoke) {
    let message = Args(json: invoke.getRawArgs())
    let reply = Reply { invoke.resolve($0) }
    Calls.shared.run(message.text("method") ?? "", Args(message.object("args") ?? [:]), reply)
  }
}

@_cdecl("init_plugin_revenuecat_native")
func initPlugin() -> Plugin {
  return RevenueCatPlugin()
}
