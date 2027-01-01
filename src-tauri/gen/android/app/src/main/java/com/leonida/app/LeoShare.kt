package com.leonida.app

import android.content.ComponentName
import android.nfc.NfcAdapter
import android.nfc.cardemulation.CardEmulation
import android.nfc.cardemulation.HostApduService
import android.nfc.tech.IsoDep
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import org.json.JSONObject

/**
 * LeoShare: a server or subscription goes from one phone to another held
 * against it. The phone with the panel open answers like a card would, and the
 * other one, with Leonida open, reads it. Nothing goes over the internet.
 */
object LeoShare {
    /** What this phone shares now, while its panel is open. */
    @Volatile private var offer: LeoWire.Sender? = null
    /** The window that's in front, which is the only time any of this runs. */
    @Volatile private var front: MainActivity? = null
    private val main = Handler(Looper.getMainLooper())

    /** "none" without NFC that can do this, "off" when it's turned off, or "on". */
    fun state(context: android.content.Context): String {
        val can = context.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_NFC_HOST_CARD_EMULATION)
        val nfc = NfcAdapter.getDefaultAdapter(context)
        return if (!can || nfc == null) "none" else if (nfc.isEnabled) "on" else "off"
    }

    fun offer(name: String, text: String) {
        offer = LeoWire.Sender(name, text)
        main.post { front?.let { listen(it) } }
    }

    fun stop() {
        offer = null
        main.post { front?.let { listen(it) } }
    }

    fun resumed(window: MainActivity) {
        front = window
        listen(window)
    }

    fun paused(window: MainActivity) {
        front = null
        try {
            val nfc = NfcAdapter.getDefaultAdapter(window) ?: return
            nfc.disableReaderMode(window)
            if (Build.VERSION.SDK_INT >= 35) nfc.resetDiscoveryTechnology(window)
            if (state(window) != "none") CardEmulation.getInstance(nfc).unsetPreferredService(window)
        } catch (_: Exception) {
            // NFC went off meanwhile, or the phone's NFC is broken.
        }
    }

    /** Sharing, this phone answers. Otherwise it looks for one that shares. */
    private fun listen(window: MainActivity) {
        try {
            if (state(window) != "on") return
            val nfc = NfcAdapter.getDefaultAdapter(window) ?: return
            val cards = CardEmulation.getInstance(nfc)
            if (offer != null) {
                nfc.disableReaderMode(window)
                cards.setPreferredService(window, ComponentName(window, LeoShareService::class.java))
                // Two phones that both look for the other can miss each other.
                if (Build.VERSION.SDK_INT >= 35) {
                    nfc.setDiscoveryTechnology(window, NfcAdapter.FLAG_READER_DISABLE, NfcAdapter.FLAG_LISTEN_KEEP)
                }
            } else {
                cards.unsetPreferredService(window)
                if (Build.VERSION.SDK_INT >= 35) nfc.resetDiscoveryTechnology(window)
                val how = NfcAdapter.FLAG_READER_NFC_A or NfcAdapter.FLAG_READER_SKIP_NDEF_CHECK or NfcAdapter.FLAG_READER_NO_PLATFORM_SOUNDS
                nfc.enableReaderMode(window, { tag -> IsoDep.get(tag)?.let { read(it) } }, how, Bundle().apply {
                    putInt(NfcAdapter.EXTRA_READER_PRESENCE_CHECK_DELAY, 1000)
                })
            }
        } catch (_: Exception) {
            // As above. The panel says when NFC is off.
        }
    }

    private fun read(tag: IsoDep) {
        var near = false
        try {
            tag.connect()
            tag.timeout = 3000
            val got = LeoWire.receive(tag::transceive, { near = true; tell("near", true) }, { part(it, true) }) ?: return
            tell("got", true) { put("name", got.name).put("text", got.text) }
        } catch (_: Exception) {
            // A card or another app's tag isn't worth a word.
            if (near) tell("lost", true)
        } finally {
            try { tag.close() } catch (_: Exception) {}
        }
    }

    private var said = 0f

    /** Only now and then, as a page can't draw each of hundreds. */
    private fun part(at: Float, coming: Boolean) {
        if (at < said) said = 0f
        if (at - said < 0.08f && at < 1f) return
        said = at
        tell("part", coming) { put("at", at.toDouble()) }
    }

    private fun tell(what: String, coming: Boolean, more: JSONObject.() -> Unit = {}) {
        val news = JSONObject().put("what", what).put("coming", coming).apply(more)
        main.post { front?.say(news) }
    }

    fun answer(ask: ByteArray): ByteArray {
        val mine = offer
        if (mine == null || front == null) return byteArrayOf(0x6A, 0x82.toByte())
        val answer = try { mine.answer(ask) } catch (_: Exception) { byteArrayOf(0x6F, 0) }
        val fine = answer.size >= 2 && answer[answer.size - 2] == 0x90.toByte()
        if (fine && ask[0] == 0.toByte()) tell("near", false)
        else if (fine && mine.done) {
            offer = null
            tell("sent", false)
        } else if (fine && mine.at > 0) part(mine.at, false)
        return answer
    }

    fun gone() {
        if (offer != null) tell("lost", false)
    }
}

/** Android hands this what the other phone asks. */
class LeoShareService : HostApduService() {
    override fun processCommandApdu(ask: ByteArray, extras: Bundle?): ByteArray = LeoShare.answer(ask)
    override fun onDeactivated(reason: Int) = LeoShare.gone()
}
