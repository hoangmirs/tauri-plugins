package dev.hoangmirs.keep

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ReferrerTest {
  @Test
  fun theRefValueIsReadAmongOtherFields() {
    assertEquals("AB12CD34", Referrer.ref("utm_source=site&ref=AB12CD34&utm_medium=link"))
  }

  @Test
  fun aReferrerEncodedOnceMoreIsRead() {
    assertEquals("AB12CD34", Referrer.ref("ref%3DAB12CD34%26utm_source%3Dsite"))
  }

  @Test
  fun aReferrerWithNoRefGivesNull() {
    assertNull(Referrer.ref("utm_source=google-play&utm_medium=organic"))
    assertNull(Referrer.ref("ref="))
    assertNull(Referrer.ref(""))
    assertNull(Referrer.ref(null))
  }
}
