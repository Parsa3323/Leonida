package com.leonida.app

import android.net.TrafficStats
import android.os.Process
import android.os.SystemClock

/**
 * What the connection carried over the last two minutes, for the lines around
 * the helmet: they go on where they were when Leonida opens again. It's only
 * noted when something reads the speed anyway, so it costs no battery.
 */
object Trail {
    private const val KEEP = 130_000L
    private const val APART = 900L

    /** When, by the clock that never jumps, then the bytes received and sent. */
    private val notes = ArrayDeque<LongArray>()

    @Synchronized
    fun note(down: Long = TrafficStats.getUidRxBytes(Process.myUid()), up: Long = TrafficStats.getUidTxBytes(Process.myUid())) {
        val now = SystemClock.elapsedRealtime()
        if (notes.isNotEmpty() && now - notes.last()[0] < APART) return
        notes.addLast(longArrayOf(now, down, up))
        while (notes.size > 1 && now - notes.first()[0] > KEEP) notes.removeFirst()
    }

    /** How long ago each was, in ms, and both kinds of bytes. */
    @Synchronized
    fun read(): List<LongArray> {
        val now = SystemClock.elapsedRealtime()
        return notes.map { longArrayOf(now - it[0], it[1], it[2]) }
    }

    @Synchronized
    fun clear() = notes.clear()
}
