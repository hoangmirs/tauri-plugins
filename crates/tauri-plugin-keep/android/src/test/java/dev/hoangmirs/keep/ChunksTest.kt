package dev.hoangmirs.keep

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Base64
import kotlin.random.Random

class ChunksTest {
  private fun wallet(bytes: Int): String {
    val sb = StringBuilder("{\"v\":1,\"values\":{")
    var i = 0
    while (sb.length < bytes) {
      sb.append("\"rachoi.key$i\":\"{\\\"stars\\\":${i * 7},\\\"log\\\":[{\\\"n\\\":5,\\\"source\\\":\\\"round\\\"}]}\",")
      i++
    }
    return sb.append("\"end\":\"1\"}}").toString()
  }

  @Test
  fun aValueComesBackWhole() {
    val text = wallet(40_000)
    assertEquals(text, Chunks.unpack("k", Chunks.pack("k", text, 1024, 16)))
  }

  @Test
  fun aShortValueComesBackWhole() {
    assertEquals("{}", Chunks.unpack("k", Chunks.pack("k", "{}", 1024, 16)))
  }

  @Test
  fun everyEntryFitsWithItsKey() {
    for ((name, bytes) in Chunks.pack("rachoi.kept", wallet(40_000), 1024, 16)) {
      assertTrue(name.toByteArray().size + bytes.size <= 1024)
    }
  }

  @Test
  fun aMissingChunkReadsAsNothing() {
    val entries = Chunks.pack("k", wallet(40_000), 1024, 16).toMutableMap()
    entries.remove("k.0")
    assertNull(Chunks.unpack("k", entries))
  }

  @Test
  fun aChangedChunkReadsAsNothing() {
    val entries = Chunks.pack("k", wallet(40_000), 1024, 16).toMutableMap()
    val first = entries.getValue("k.0").copyOf()
    first[first.size / 2] = (first[first.size / 2] + 1).toByte()
    entries["k.0"] = first
    assertNull(Chunks.unpack("k", entries))
  }

  @Test
  fun noHeaderReadsAsNothing() {
    assertNull(Chunks.unpack("k", emptyMap()))
  }

  @Test(expected = Chunks.TooLarge::class)
  fun tooMuchIsRefused() {
    val noise = Base64.getEncoder().encodeToString(Random(1).nextBytes(48 * 1024))
    Chunks.pack("k", noise, 1024, 16)
  }

  @Test
  fun keysOfNamesTheHeaderAndEveryChunk() {
    assertEquals(listOf("k") + (0 until 15).map { "k.$it" }, Chunks.keysOf("k", 16))
  }
}
