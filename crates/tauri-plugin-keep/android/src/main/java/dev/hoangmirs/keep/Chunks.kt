package dev.hoangmirs.keep

import java.io.ByteArrayOutputStream
import java.util.zip.CRC32
import java.util.zip.Deflater
import java.util.zip.Inflater

/** One value as Block Store entries. Block Store takes at most `maxEntry`
 *  bytes an entry, key included, so a value is deflated and split: entry
 *  `key` holds `"<count>:<crc32 hex>"`, and `key.0`, `key.1`, … the chunks.
 *  The header comes last in a write, but a write that stops in the middle
 *  can still leave chunks of two values: the CRC makes that read as nothing. */
object Chunks {
  class TooLarge : Exception("too large")

  /** The header and every chunk name a value of `key` can use. */
  fun keysOf(key: String, maxEntries: Int): List<String> = listOf(key) + (0 until maxEntries - 1).map { "$key.$it" }

  /** The entries of `value`, the header included.
   *  @throws TooLarge when they need more than `maxEntries` entries. */
  fun pack(key: String, value: String, maxEntry: Int, maxEntries: Int): Map<String, ByteArray> {
    val packed = deflate(value.toByteArray(Charsets.UTF_8))
    val entries = LinkedHashMap<String, ByteArray>()
    var at = 0
    var i = 0
    while (at < packed.size) {
      val name = "$key.$i"
      val room = maxEntry - name.toByteArray().size
      val end = minOf(packed.size, at + room)
      entries[name] = packed.copyOfRange(at, end)
      at = end
      i++
      if (i + 1 > maxEntries) throw TooLarge()
    }
    entries[key] = "$i:${crcOf(packed)}".toByteArray()
    return entries
  }

  /** The value, or null when the header or a chunk is missing or does not match. */
  fun unpack(key: String, entries: Map<String, ByteArray>): String? {
    val header = entries[key]?.toString(Charsets.UTF_8) ?: return null
    val count = header.substringBefore(':').toIntOrNull() ?: return null
    val out = ByteArrayOutputStream()
    for (i in 0 until count) out.write(entries["$key.$i"] ?: return null)
    val packed = out.toByteArray()
    if (crcOf(packed) != header.substringAfter(':')) return null
    return runCatching { inflate(packed).toString(Charsets.UTF_8) }.getOrNull()
  }

  private fun crcOf(bytes: ByteArray): String = CRC32().apply { update(bytes) }.value.toString(16)

  private fun deflate(bytes: ByteArray): ByteArray {
    val deflater = Deflater(Deflater.BEST_COMPRESSION)
    deflater.setInput(bytes)
    deflater.finish()
    val out = ByteArrayOutputStream()
    val buf = ByteArray(4096)
    while (!deflater.finished()) out.write(buf, 0, deflater.deflate(buf))
    deflater.end()
    return out.toByteArray()
  }

  private fun inflate(bytes: ByteArray): ByteArray {
    val inflater = Inflater()
    inflater.setInput(bytes)
    val out = ByteArrayOutputStream()
    val buf = ByteArray(4096)
    while (!inflater.finished()) {
      val n = inflater.inflate(buf)
      if (n == 0 && (inflater.needsInput() || inflater.needsDictionary())) error("cut short")
      out.write(buf, 0, n)
    }
    inflater.end()
    return out.toByteArray()
  }
}
