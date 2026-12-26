package com.leonida.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Which server an assistant gets for what someone said. */
class SavedTest {
  private val saved = listOf(
    Saved("o", "Berlin office", "DE", "OpenVPN"),
    Saved("a", "Frankfurt 1", "DE", "VLESS"),
    Saved("b", "Frankfurt 2", "DE", "VLESS"),
    Saved("n", "New-York", "US", "VMess"),
    Saved("t", "تهران", "IR", "Trojan"),
    Saved("x", "Home", null, "WireGuard"),
  )
  private val pings = mapOf("a" to 80, "b" to 40, "n" to -1)
  private fun find(asked: String, current: String = "") = Saved.find(saved, asked, current) { pings[it] ?: 0 }?.id

  @Test fun byName() {
    assertEquals("n", find("new york"))
    assertEquals("a", find("FRANKFURT 1"))
    assertEquals("t", find("تهران"))
    assertEquals("o", find("berlin"))
  }

  @Test fun byCountryTheFastest() {
    assertEquals("b", find("Germany"))
    assertEquals("n", find("us"))
    assertEquals("n", find("United States"))
  }

  @Test fun staysOnTheOneInUse() {
    assertEquals("a", find("Germany", current = "a"))
    assertEquals("a", find("frankfurt", current = "a"))
  }

  @Test fun namesWithoutSigns() {
    assertEquals("Netherlands¹", Saved.name("🇳🇱 Netherlands¹ ⚡"))
    assertEquals("Sweden x2", Saved.name("🇸🇪 | Sweden x2"))
    assertEquals("تهران", Saved.name("تهران"))
  }

  @Test fun nothingElseMatches() {
    assertNull(find("Japan"))
    assertNull(find("!"))
  }
}
