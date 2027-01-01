package com.leonida.app

import org.junit.Assert.*
import org.junit.Test

class LeoWireTest {
    @Test
    fun whatIsSharedArrives() {
        val long = (1..3000).joinToString("\n") { "route 10.$it.0.0 ${it * 7919 % 9973}" }
        for (text in listOf("vless://id@example.com:443#Test", long)) {
            val sender = LeoWire.Sender("🇩🇪 Frankfurt", text)
            val parts = mutableListOf<Float>()
            var near = 0
            val wire = mutableListOf<ByteArray>()
            val got = LeoWire.receive({ ask -> sender.answer(ask).also { wire.add(it); assertTrue(it.size <= 255) } }, { near++ }, { parts.add(it) })!!
            assertEquals("🇩🇪 Frankfurt", got.name)
            assertEquals(text, got.text)
            assertEquals(1, near)
            assertEquals(1f, parts.last())
            assertTrue(sender.done)
            // Nobody listening in can read it, and it's only given once.
            assertFalse(wire.any { String(it, Charsets.ISO_8859_1).contains("example.com") })
            assertNull(LeoWire.receive(sender::answer, {}, {}))
        }
    }

    @Test
    fun phonesPulledApartStartOver() {
        val sender = LeoWire.Sender("A", (1..900).joinToString { "x$it" })
        var n = 0
        assertThrows(java.io.IOException::class.java) {
            LeoWire.receive({ if (++n > 4) throw java.io.IOException() else sender.answer(it) }, {}, {})
        }
        assertFalse(sender.done)
        assertEquals("A", LeoWire.receive(sender::answer, {}, {})!!.name)
    }

    @Test
    fun changedOnTheWayIsRefused() {
        val sender = LeoWire.Sender("A", "vless://x")
        assertThrows(Exception::class.java) {
            LeoWire.receive({ ask -> sender.answer(ask).also { if (ask[1] == 0x20.toByte()) it[20] = (it[20] + 1).toByte() } }, {}, {})
        }
        assertFalse(sender.done)
    }

    @Test
    fun aBankCardIsLeftAlone() {
        var near = false
        assertNull(LeoWire.receive({ byteArrayOf(0x6A, 0x82.toByte()) }, { near = true }, {}))
        assertFalse(near)
    }

    @Test
    fun tooMuchIsRefused() {
        val r = java.util.Random(1)
        val text = buildString { repeat(200_000) { append((33 + r.nextInt(90)).toChar()) } }
        assertThrows(IllegalArgumentException::class.java) { LeoWire.Sender("A", text) }
    }
}
