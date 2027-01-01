package com.leonida.app

import java.io.ByteArrayOutputStream
import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPublicKeySpec
import java.util.zip.Deflater
import java.util.zip.Inflater
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * What two phones say to each other in LeoShare, without the NFC around it.
 * They swap one-time keys first, so what goes over is encrypted, and a radio
 * that listens in gets nothing it can read.
 */
object LeoWire {
    val AID = byteArrayOf(0xF0.toByte(), 0x4C, 0x45, 0x4F, 0x53, 0x48, 0x41, 0x52, 0x45)
    /** A few long OpenVPN profiles' worth, packed. More would take too long to hold still for. */
    const val MOST = 64 * 1024
    private const val PART = 240
    private const val VERSION: Byte = 1
    private val OK = byteArrayOf(0x90.toByte(), 0)
    private val NO = byteArrayOf(0x6A, 0x82.toByte())

    class Got(val name: String, val text: String)

    /** The phone that shares. Good for one phone: once it has everything, this is over. */
    class Sender(name: String, text: String) {
        private val keys = newKeys()
        private val packed = pack(name, text)
        private var sealed = ByteArray(0)
        @Volatile var done = false
            private set
        /** How much of it is over, from 0 to 1. */
        @Volatile var at = 0f
            private set

        init {
            if (packed.size > MOST) throw IllegalArgumentException("too long")
        }

        fun answer(ask: ByteArray): ByteArray {
            if (done || ask.size < 4) return NO
            if (isSelect(ask)) {
                sealed = ByteArray(0)
                at = 0f
                return byteArrayOf(VERSION) + point(keys) + OK
            }
            if (ask[0] != 0x80.toByte()) return NO
            return when (ask[1].toInt()) {
                0x10 -> {
                    if (ask.size < 5 + 65) return NO
                    val theirs = ask.copyOfRange(5, 5 + 65)
                    sealed = seal(key(keys, theirs, point(keys), theirs), packed)
                    byteArrayOf((sealed.size shr 16).toByte(), (sealed.size shr 8).toByte(), sealed.size.toByte()) + OK
                }
                0x20 -> {
                    val from = (((ask[2].toInt() and 0xFF) shl 8) or (ask[3].toInt() and 0xFF)) * PART
                    if (from >= sealed.size) return NO
                    val to = minOf(from + PART, sealed.size)
                    at = to.toFloat() / sealed.size
                    sealed.copyOfRange(from, to) + OK
                }
                0x30 -> {
                    if (sealed.isEmpty() || at < 1f) return NO
                    done = true
                    OK
                }
                else -> NO
            }
        }
    }

    /**
     * The phone that takes it. `say` sends one message and returns the answer.
     * Null when the other side isn't a phone with something to share.
     */
    fun receive(say: (ByteArray) -> ByteArray, near: () -> Unit, part: (Float) -> Unit): Got? {
        val hello = said(say(byteArrayOf(0, 0xA4.toByte(), 4, 0, AID.size.toByte()) + AID + 0)) ?: return null
        if (hello.size != 66 || hello[0] != VERSION) return null
        near()
        val keys = newKeys()
        val mine = point(keys)
        val theirs = hello.copyOfRange(1, 66)
        val n = said(say(byteArrayOf(0x80.toByte(), 0x10, 0, 0, 65) + mine + 0)) ?: throw java.io.IOException()
        if (n.size != 3) throw java.io.IOException()
        val size = (n[0].toInt() and 0xFF shl 16) or (n[1].toInt() and 0xFF shl 8) or (n[2].toInt() and 0xFF)
        if (size <= 0 || size > MOST + 64) throw java.io.IOException()
        val all = ByteArrayOutputStream(size)
        var i = 0
        while (all.size() < size) {
            val some = said(say(byteArrayOf(0x80.toByte(), 0x20, (i shr 8).toByte(), i.toByte(), 0))) ?: throw java.io.IOException()
            if (some.isEmpty()) throw java.io.IOException()
            all.write(some)
            part(minOf(1f, all.size().toFloat() / size))
            i++
        }
        // Opened before saying it arrived, so the other phone never says
        // "Shared" about something that can't be read.
        val got = unpack(open(key(keys, theirs, theirs, mine), all.toByteArray()))
        said(say(byteArrayOf(0x80.toByte(), 0x30, 0, 0))) ?: throw java.io.IOException()
        return got
    }

    private fun isSelect(a: ByteArray) =
        a.size >= 5 + AID.size && a[0] == 0.toByte() && a[1] == 0xA4.toByte() && a[2] == 4.toByte() &&
            a[4].toInt() == AID.size && a.copyOfRange(5, 5 + AID.size).contentEquals(AID)

    /** An answer without its two bytes of "fine", or null if it isn't. */
    private fun said(a: ByteArray): ByteArray? =
        if (a.size >= 2 && a[a.size - 2] == OK[0] && a[a.size - 1] == OK[1]) a.copyOf(a.size - 2) else null

    private fun newKeys(): KeyPair = KeyPairGenerator.getInstance("EC").run {
        initialize(ECGenParameterSpec("secp256r1"))
        generateKeyPair()
    }

    private fun fixed(n: BigInteger): ByteArray {
        val b = n.toByteArray()
        return ByteArray(maxOf(0, 32 - b.size)) + b.copyOfRange(maxOf(0, b.size - 32), b.size)
    }

    private fun point(k: KeyPair): ByteArray {
        val w = (k.public as ECPublicKey).w
        return byteArrayOf(4) + fixed(w.affineX) + fixed(w.affineY)
    }

    private fun key(mine: KeyPair, theirs: ByteArray, sender: ByteArray, taker: ByteArray): SecretKeySpec {
        if (theirs[0] != 4.toByte()) throw java.security.InvalidKeyException()
        val spec = (mine.public as ECPublicKey).params
        val p = (spec.curve.field as java.security.spec.ECFieldFp).p
        val x = BigInteger(1, theirs.copyOfRange(1, 33))
        val y = BigInteger(1, theirs.copyOfRange(33, 65))
        // Only a point on the curve: others can give a key away.
        val on = y.multiply(y).mod(p) == x.pow(3).add(spec.curve.a.multiply(x)).add(spec.curve.b).mod(p)
        if (x >= p || y >= p || !on) throw java.security.InvalidKeyException()
        val other = KeyFactory.getInstance("EC").generatePublic(ECPublicKeySpec(ECPoint(x, y), spec))
        val shared = KeyAgreement.getInstance("ECDH").run {
            init(mine.private)
            doPhase(other, true)
            generateSecret()
        }
        val hash = MessageDigest.getInstance("SHA-256")
        hash.update("LeoShare 1".toByteArray())
        for (part in listOf(shared, sender, taker)) hash.update(part)
        return SecretKeySpec(hash.digest(), "AES")
    }

    private fun seal(key: SecretKeySpec, plain: ByteArray): ByteArray {
        val nonce = ByteArray(12).also { SecureRandom().nextBytes(it) }
        return nonce + Cipher.getInstance("AES/GCM/NoPadding").run {
            init(Cipher.ENCRYPT_MODE, key, GCMParameterSpec(128, nonce))
            doFinal(plain)
        }
    }

    private fun open(key: SecretKeySpec, sealed: ByteArray): ByteArray {
        if (sealed.size < 28) throw java.io.IOException()
        return Cipher.getInstance("AES/GCM/NoPadding").run {
            init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, sealed.copyOf(12)))
            doFinal(sealed, 12, sealed.size - 12)
        }
    }

    /** The name's length in two bytes, the name, then the text, made small. */
    private fun pack(name: String, text: String): ByteArray {
        val n = name.take(120).toByteArray()
        val all = byteArrayOf((n.size shr 8).toByte(), n.size.toByte()) + n + text.toByteArray()
        val d = Deflater(9)
        d.setInput(all)
        d.finish()
        val out = ByteArrayOutputStream()
        val b = ByteArray(4096)
        while (!d.finished()) out.write(b, 0, d.deflate(b))
        d.end()
        return out.toByteArray()
    }

    private fun unpack(packed: ByteArray): Got {
        val i = Inflater()
        i.setInput(packed)
        val out = ByteArrayOutputStream()
        val b = ByteArray(4096)
        while (!i.finished()) {
            val n = i.inflate(b)
            // Nothing real unpacks to this much.
            if (n == 0 || out.size() + n > 1024 * 1024) throw java.io.IOException()
            out.write(b, 0, n)
        }
        i.end()
        val all = out.toByteArray()
        if (all.size < 2) throw java.io.IOException()
        val n = ((all[0].toInt() and 0xFF) shl 8) or (all[1].toInt() and 0xFF)
        if (all.size < 2 + n) throw java.io.IOException()
        return Got(String(all, 2, n, Charsets.UTF_8), String(all, 2 + n, all.size - 2 - n, Charsets.UTF_8))
    }
}
