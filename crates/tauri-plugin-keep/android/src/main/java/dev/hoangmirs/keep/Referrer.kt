package dev.hoangmirs.keep

import java.net.URLDecoder

object Referrer {
  /** The `ref` value of a Play install referrer such as `ref=AB12CD34&utm_source=x`,
   *  or null when it has none. Play may send the referrer encoded once more. */
  fun ref(referrer: String?): String? {
    if (referrer.isNullOrBlank()) return null
    val text = if ('=' in referrer) referrer else decode(referrer)
    for (pair in text.split('&')) {
      val at = pair.indexOf('=')
      if (at <= 0) continue
      if (decode(pair.substring(0, at)) != "ref") continue
      return decode(pair.substring(at + 1)).trim().ifEmpty { null }
    }
    return null
  }

  private fun decode(s: String): String = runCatching { URLDecoder.decode(s, "UTF-8") }.getOrDefault(s)
}
