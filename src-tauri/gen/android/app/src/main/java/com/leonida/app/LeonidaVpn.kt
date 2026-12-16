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
 * The VPN itself. It sends every app's traffic into a tunnel that xray or
 * OpenVPN reads, except Leonida's own, so they reach the server directly.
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
        b.setSmallIcon(R.drawable.ic_leonida)
            .setContentTitle(name.ifEmpty { "Connected" })
            // The time connected leads the text, apart from the name, with the speeds after it.
            .setContentText(if (down.isEmpty()) "Connected  ·  ${elapsed()}" else "${elapsed()}    ↓ $down    ↑ $up")
            .setShowWhen(false)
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

    /** How long it's been connected, like 4:05 or 1:02:09. */
    private fun elapsed(): String {
        val t = ((System.currentTimeMillis() - since) / 1000).coerceAtLeast(0)
        val h = t / 3600
        val m = t / 60 % 60
        val sec = t % 60
        return if (h > 0) "%d:%02d:%02d".format(h, m, sec) else "%d:%02d".format(m, sec)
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
        only(b, mode, apps)
        for (d in dns) b.addDnsServer(d)
        if (dns.isEmpty()) b.addDnsServer("1.1.1.1")
        if (Build.VERSION.SDK_INT >= 29) b.setMetered(false)
        val pfd = b.establish() ?: throw IllegalStateException("Leonida needs your OK to make a VPN")
        tunnel = pfd
        Outside.changed(this)
        return pfd.fd
    }

    /** Which apps the tunnel takes: all but Leonida, only some, or all but some. */
    private fun only(b: Builder, mode: String, apps: List<String>) {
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
    }

    /** What OpenVPN asks the tunnel to be. */
    class Tun {
        var address = ""
        var prefix = 32
        var address6: Pair<String, Int>? = null
        var mtu = 1500
        val routes = mutableListOf<Pair<String, Int>>()
        val routes6 = mutableListOf<Pair<String, Int>>()
        val dns = mutableListOf<String>()
        val domains = mutableListOf<String>()
    }

    /** OpenVPN's tunnel. The descriptor stays open here too, for as long as it's in use. */
    fun tun(name: String, t: Tun, mode: String, apps: List<String>): ParcelFileDescriptor {
        val b = Builder().setSession(name.ifEmpty { "Leonida" }).setMtu(t.mtu).setBlocking(false)
        if (t.address.isNotEmpty()) b.addAddress(t.address, t.prefix)
        t.address6?.let { b.addAddress(it.first, it.second) }
        for ((net, len) in t.routes) {
            try { b.addRoute(net, len) } catch (e: IllegalArgumentException) {
                // A route like 10.8.0.1/24 has host bits set: use its network.
                val bits = net.split(".").map { it.toInt() }.fold(0L) { a, x -> (a shl 8) or x.toLong() }
                val masked = if (len == 0) 0L else bits and (0xFFFFFFFFL shl (32 - len)) and 0xFFFFFFFFL
                b.addRoute((0..3).joinToString(".") { ((masked shr (24 - it * 8)) and 255).toString() }, len)
            }
        }
        for ((net, len) in t.routes6) try { b.addRoute(net, len) } catch (_: IllegalArgumentException) {}
        for (d in t.dns) try { b.addDnsServer(d) } catch (_: IllegalArgumentException) {}
        for (d in t.domains) b.addSearchDomain(d)
        only(b, mode, apps)
        if (Build.VERSION.SDK_INT >= 29) b.setMetered(false)
        val pfd = b.establish() ?: throw IllegalStateException("Leonida needs your OK to make a VPN")
        val old = tunnel
        tunnel = pfd
        old?.close()
        Outside.changed(this)
        return pfd
    }

    private fun shut() {
        Thread { OpenVpn.stop() }.start()
        ticker.removeCallbacksAndMessages(null)
        tunnel?.close()
        tunnel = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
        Outside.changed(this)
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
        Outside.changed(this)
    }

    companion object {
        private const val CHANNEL = "connection"
        private const val ID = 1
        const val DISCONNECT = "com.leonida.app.DISCONNECT"

        /** Told when the VPN ends without Leonida asking: why, or "" for the Disconnect button. */
        @Volatile var onStopped: ((String) -> Unit)? = null

        @Volatile private var running: LeonidaVpn? = null
        @Volatile private var waiting: CompletableFuture<LeonidaVpn>? = null

        /** Starts the service if needed, with its notification. Blocks. */
        fun service(context: Context, name: String): LeonidaVpn {
            val future = CompletableFuture<LeonidaVpn>()
            running?.let { future.complete(it) }
            waiting = future
            val intent = Intent(context, LeonidaVpn::class.java).putExtra("name", name)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(intent) else context.startService(intent)
            val service = future.get(5, TimeUnit.SECONDS)
            waiting = null
            return service
        }

        /** Starts the service if needed and opens the tunnel. Returns its descriptor. */
        fun open(context: Context, name: String, mtu: Int, dns: List<String>, mode: String, apps: List<String>): Int =
            service(context, name).establish(name, mtu, dns, mode, apps)

        fun close() {
            running?.shut()
        }

        /** Whether the VPN is up, for the widgets and the tile. */
        fun isOn(): Boolean = running?.tunnel != null

        /** The server it's connected through, or "". */
        fun server(): String = running?.name ?: ""
    }
}
