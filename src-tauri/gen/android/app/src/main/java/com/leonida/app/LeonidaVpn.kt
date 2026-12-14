package com.leonida.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.VpnService
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.Process
import android.net.TrafficStats
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

/**
 * The VPN itself. It sends every app's traffic into a tunnel that xray reads,
 * except Leonida's own, so xray reaches the server directly.
 */
class LeonidaVpn : VpnService() {
    private var tunnel: ParcelFileDescriptor? = null
    private var name = ""
    private var since = 0L
    private val ticker = Handler(Looper.getMainLooper())
    private var lastRx = 0L
    private var lastTx = 0L
    private var lastAt = 0L

    override fun onCreate() {
        super.onCreate()
        running = this
        waiting?.complete(this)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == DISCONNECT) {
            // From the notification: Leonida's Rust side stops xray too.
            shut()
            onStopped?.invoke("")
            return START_NOT_STICKY
        }
        name = intent?.getStringExtra("name") ?: ""
        since = System.currentTimeMillis()
        lastRx = TrafficStats.getUidRxBytes(Process.myUid())
        lastTx = TrafficStats.getUidTxBytes(Process.myUid())
        lastAt = android.os.SystemClock.elapsedRealtime()
        val notification = live("", "")
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(ID, notification)
        }
        ticker.removeCallbacksAndMessages(null)
        ticker.postDelayed(::tick, 1000)
        return START_NOT_STICKY
    }

    /**
     * The connection's notification, kept up to date while connected: the
     * server, how long, and how fast things move each way. Phones that show
     * live updates in the status bar and on the lock screen show it there.
     */
    private fun live(down: String, up: String): Notification {
        val manager = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(
                NotificationChannel(CHANNEL, "Connection", NotificationManager.IMPORTANCE_LOW).apply {
                    description = "While you're connected, with the speed"
                    setShowBadge(false)
                }
            )
        }
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, LeonidaVpn::class.java).setAction(DISCONNECT),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        b.setSmallIcon(R.drawable.ic_vpn)
            .setContentTitle(name.ifEmpty { "Connected" })
            .setContentText(if (down.isEmpty()) "Connected" else "↓ $down   ↑ $up")
            .setWhen(since)
            .setShowWhen(true)
            .setUsesChronometer(true)
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(Notification.CATEGORY_SERVICE)
            .addAction(Notification.Action.Builder(null, "Disconnect", stop).build())
        if (Build.VERSION.SDK_INT >= 36) {
            b.setRequestPromotedOngoing(true)
            if (down.isNotEmpty()) b.setShortCriticalText("↓ $down")
        }
        return b.build()
    }

    private fun tick() {
        if (tunnel == null) return
        val now = android.os.SystemClock.elapsedRealtime()
        val rx = TrafficStats.getUidRxBytes(Process.myUid())
        val tx = TrafficStats.getUidTxBytes(Process.myUid())
        val secs = ((now - lastAt) / 1000.0).coerceAtLeast(0.5)
        val down = speed((rx - lastRx) / secs)
        val up = speed((tx - lastTx) / secs)
        lastRx = rx; lastTx = tx; lastAt = now
        getSystemService(NotificationManager::class.java).notify(ID, live(down, up))
        ticker.postDelayed(::tick, 1000)
    }

    private fun speed(bytesPerSec: Double): String = when {
        bytesPerSec >= 1_000_000 -> String.format("%.1f MB/s", bytesPerSec / 1_000_000)
        bytesPerSec >= 1_000 -> String.format("%.0f KB/s", bytesPerSec / 1_000)
        else -> String.format("%.0f B/s", bytesPerSec.coerceAtLeast(0.0))
    }

    private fun establish(name: String, mtu: Int, dns: List<String>, mode: String, apps: List<String>): Int {
        tunnel?.close()
        val b = Builder()
            .setSession(name.ifEmpty { "Leonida" })
            .setMtu(mtu)
            .addAddress("172.19.83.2", 30)
            .addRoute("0.0.0.0", 0)
            .addAddress("fdfe:4c45:4f4e::2", 126)
            .addRoute("::", 0)
            .setBlocking(false)
        // Leonida's own traffic, xray's included, always goes around the
        // tunnel. Apps that aren't installed anymore are skipped.
        val installed = { id: String ->
            try { packageManager.getPackageInfo(id, 0); true } catch (e: Exception) { false }
        }
        if (mode == "only") {
            val picked = apps.filter { it != packageName && installed(it) }
            if (picked.isEmpty()) throw IllegalStateException("None of the apps you picked for the tunnel are on this phone")
            for (id in picked) b.addAllowedApplication(id)
        } else {
            b.addDisallowedApplication(packageName)
            if (mode == "except") for (id in apps) if (id != packageName && installed(id)) b.addDisallowedApplication(id)
        }
        for (d in dns) b.addDnsServer(d)
        if (dns.isEmpty()) b.addDnsServer("1.1.1.1")
        if (Build.VERSION.SDK_INT >= 29) b.setMetered(false)
        val pfd = b.establish() ?: throw IllegalStateException("Leonida needs your OK to make a VPN")
        tunnel = pfd
        return pfd.fd
    }

    private fun shut() {
        ticker.removeCallbacksAndMessages(null)
        tunnel?.close()
        tunnel = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    // Another VPN took over, or the user turned Leonida's off in Android's
    // settings.
    override fun onRevoke() {
        shut()
        onStopped?.invoke("Another VPN app took over, so Leonida disconnected")
    }

    override fun onDestroy() {
        ticker.removeCallbacksAndMessages(null)
        tunnel?.close()
        tunnel = null
        if (running === this) running = null
        super.onDestroy()
    }

    companion object {
        private const val CHANNEL = "connection"
        private const val ID = 1
        const val DISCONNECT = "com.leonida.app.DISCONNECT"

        /** Told when the VPN ends without Leonida asking: why, or "" for the Disconnect button. */
        @Volatile var onStopped: ((String) -> Unit)? = null

        @Volatile private var running: LeonidaVpn? = null
        @Volatile private var waiting: CompletableFuture<LeonidaVpn>? = null

        /** Starts the service if needed and opens the tunnel. Returns its descriptor. */
        fun open(context: Context, name: String, mtu: Int, dns: List<String>, mode: String, apps: List<String>): Int {
            val future = CompletableFuture<LeonidaVpn>()
            running?.let { future.complete(it) }
            waiting = future
            val intent = Intent(context, LeonidaVpn::class.java).putExtra("name", name)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(intent) else context.startService(intent)
            val service = future.get(5, TimeUnit.SECONDS)
            waiting = null
            return service.establish(name, mtu, dns, mode, apps)
        }

        fun close() {
            running?.shut()
        }
    }
}
