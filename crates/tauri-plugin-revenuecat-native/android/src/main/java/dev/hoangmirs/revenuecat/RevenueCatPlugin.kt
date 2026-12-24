package dev.hoangmirs.revenuecat

import android.app.Activity
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.revenuecat.purchases.hybridcommon.ErrorContainer
import com.revenuecat.purchases.hybridcommon.ui.invalidateCheckpointPresentations
import java.util.concurrent.atomic.AtomicBoolean

@InvokeArg
internal class ListenArgs {
  lateinit var handler: Channel
}

/** The answer to one call: the first one counts. */
internal class Reply(private val invoke: Invoke) {
  private val answered = AtomicBoolean()

  fun ok(value: Any? = null) = answer(jsObject("ok" to value))

  fun fail(code: String, message: String?, info: Map<String, Any?>? = null) = answer(
    jsObject("error" to mapOf("code" to code, "message" to (message ?: code), "info" to info)),
  )

  fun fail(error: ErrorContainer?) =
    if (error == null) {
      fail("NO_ANSWER", "The SDK gave no result and no error")
    } else {
      fail(error.code.toString(), error.message, error.info)
    }

  /** Runs [block], then answers with nothing. */
  fun after(block: () -> Unit) {
    block()
    ok()
  }

  /** Answers what [block] throws: an exception on the main thread closes the app. */
  @Suppress("TooGenericExceptionCaught")
  fun catching(block: () -> Unit) {
    try {
      block()
    } catch (e: CallError) {
      fail(e.code, e.message)
    } catch (e: Exception) {
      fail("CALL_FAILED", e.message ?: e.javaClass.simpleName)
    }
  }

  private fun answer(envelope: JSObject) {
    if (answered.compareAndSet(false, true)) invoke.resolve(envelope)
  }
}

@TauriPlugin
class RevenueCatPlugin(private val activity: Activity) : Plugin(activity) {
  @Volatile
  private var handler: Channel? = null

  /** Holds the Customer Center's own invoke while `startActivityForResult` needs one. */
  private var opening: Invoke? = null

  private val screens = Screens(activity, ::emit) { intent ->
    startActivityForResult(checkNotNull(opening), intent, "customerCenterClosed")
  }
  private val calls = Calls(activity, ::emit, screens)

  private fun emit(event: String, data: Map<String, Any?>) {
    handler?.send(jsObject("event" to event, "data" to data))
  }

  @Command
  fun listen(invoke: Invoke) {
    handler = invoke.parseArgs(ListenArgs::class.java).handler
    invoke.resolve(JSObject())
  }

  @Command
  fun call(invoke: Invoke) {
    val message = Args(invoke.getArgs().toMap())
    val method = message.text("method") ?: ""
    if (method == "presentCustomerCenter") opening = invoke
    val reply = Reply(invoke)
    reply.catching { calls.run(method, Args(message.map("args") ?: emptyMap()), reply) }
  }

  @ActivityCallback
  @Suppress("UNUSED_PARAMETER")
  fun customerCenterClosed(invoke: Invoke, result: ActivityResult) = screens.customerCenterClosed()

  /** Nothing answers a checkpoint's questions once the page is gone. */
  override fun onDestroy(activity: AppCompatActivity) = invalidateCheckpointPresentations()
}
