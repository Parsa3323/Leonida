package com.leonida.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build

/**
 * Says so when the VPN is on but nothing gets through. While it runs, what
 * Leonida sends and gets is compared: things keep going out, and nothing at
 * all comes back. That costs nothing, as the speed is read anyway.
 */
object Stuck {
    private const val ID = 6
    /** This long without an answer, and it's stuck. */
    private const val WAIT = 15_000L
    /** This long without an answer, and it reaches the server again first. */
    private const val RENEW = 9_000L
    /** Not more often than this. */
    private const val REST = 60_000L
    /** Nothing sent for this long, and nobody's waiting for an answer. WireGuard's sign of life goes every 25 seconds. */
    private const val PAUSE = 12_500L

    private var rx = -1L
    private var tx = 0L
    private var since = 0L
    private var lastSent = 0L
    private var sent = 0L
    private var times = 0
    private var renewed = -REST
    /** It's this that found it, so it's also this that sees it end. */
    private var mine = false

    @Synchronized
    fun note(context: Context, name: String, nowRx: Long, nowTx: Long, now: Long) {
        val got = if (rx < 0) 1 else nowRx - rx
        val out = if (rx < 0) 0 else nowTx - tx
        rx = nowRx
        tx = nowTx
        if (got > 0) {
            fresh()
            if (mine) hide(context)
            return
        }
        if (out <= 0) {
            if (now - lastSent > PAUSE) fresh()
            return
        }
        if (times == 0) since = now
        times++
        sent += out
        lastSent = now
        if (now - since >= RENEW && now - renewed >= REST && times >= 3 && sent >= 600) {
            renewed = now
            LeonidaVpn.running?.renew(true)
        }
        if (!mine && now - since >= WAIT && times >= 3 && sent >= 600) {
            show(context, name)
            mine = true
            LeonidaVpn.onStuck?.invoke()
        }
    }

    private fun fresh() {
        times = 0
        sent = 0
    }

    /** What moves is counted from here again, like after the screen was off. */
    @Synchronized
    fun again() {
        rx = -1
        fresh()
    }

    /** The connection ended, or works. */
    @Synchronized
    fun hide(context: Context) {
        mine = false
        again()
        context.getSystemService(NotificationManager::class.java).cancel(ID)
    }

    fun show(context: Context, name: String) {
        val manager = context.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(
                NotificationChannel("stuck", "Nothing gets through", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "When you're connected but the server doesn't answer"
                }
            )
        }
        val open = PendingIntent.getActivity(
            context, 6, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val words = "You're connected${if (name.isEmpty()) "" else " to $name"}, but nothing comes back. The server may be down, or your internet may be off."
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, "stuck") else Notification.Builder(context)
        manager.notify(
            ID,
            b.setSmallIcon(R.drawable.ic_leonida)
                .setContentTitle("Nothing gets through")
                .setContentText(words)
                .setStyle(Notification.BigTextStyle().bigText(words))
                .setContentIntent(open)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .build()
        )
    }
}
