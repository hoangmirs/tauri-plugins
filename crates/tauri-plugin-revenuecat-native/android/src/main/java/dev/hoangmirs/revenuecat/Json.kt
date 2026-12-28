package dev.hoangmirs.revenuecat

import app.tauri.plugin.JSObject
import org.json.JSONArray
import org.json.JSONObject

class CallError(val code: String, message: String) : Exception(message)

internal fun badArgs(message: String) = CallError("BAD_ARGS", message)

internal fun unsupported(message: String) = CallError("UNSUPPORTED_PLATFORM", message)

/** JSON from the maps and lists the SDK gives. */
internal fun toJson(value: Any?): Any = when (value) {
  null -> JSONObject.NULL
  is Map<*, *> -> JSONObject().also { out ->
    value.forEach { (key, item) -> out.put(key.toString(), toJson(item)) }
  }
  is Iterable<*> -> JSONArray().also { out -> value.forEach { out.put(toJson(it)) } }
  is Array<*> -> toJson(value.asList())
  is Double -> if (value.isFinite()) value else JSONObject.NULL
  is Float -> if (value.isFinite()) value.toDouble() else JSONObject.NULL
  is Number, is Boolean, is String, is JSONObject, is JSONArray -> value
  else -> value.toString()
}

internal fun jsObject(vararg pairs: Pair<String, Any?>): JSObject =
  JSObject().also { out -> pairs.forEach { (key, value) -> out.put(key, toJson(value)) } }

private fun fromJson(value: Any?): Any? = when (value) {
  null, JSONObject.NULL -> null
  is JSONObject -> value.toMap()
  is JSONArray -> (0 until value.length()).map { fromJson(value.opt(it)) }
  else -> value
}

internal fun JSONObject.toMap(): Map<String, Any?> =
  keys().asSequence().associateWith { fromJson(opt(it)) }

/** The arguments of one call. */
internal class Args(val all: Map<String, Any?>) {
  fun text(key: String): String? = all[key] as? String

  fun flag(key: String): Boolean? = all[key] as? Boolean

  fun number(key: String): Number? = all[key] as? Number

  fun texts(key: String): List<String> =
    (all[key] as? List<*>)?.map { it as? String ?: throw badArgs("$key must hold strings") }
      ?: throw badArgs("$key must be a list of strings")

  fun ints(key: String): List<Int>? = (all[key] as? List<*>)?.mapNotNull { (it as? Number)?.toInt() }

  fun map(key: String): Map<String, Any?>? =
    (all[key] as? Map<*, *>)?.entries?.associate { (name, value) -> name.toString() to value }

  fun child(key: String): Args = Args(map(key) ?: throw badArgs("$key must be an object"))

  fun need(key: String): String = text(key) ?: throw badArgs("$key must be a string")

  /** The arguments without their nulls, at every depth. */
  val dense: Map<String, Any>
    get() = dense(all)

  private fun dense(map: Map<*, *>): Map<String, Any> = buildMap {
    map.forEach { (key, value) ->
      when (value) {
        null -> Unit
        is Map<*, *> -> put(key.toString(), dense(value))
        else -> put(key.toString(), value)
      }
    }
  }
}
