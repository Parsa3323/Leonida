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
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.TrafficStats
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

/**
 * The VPN itself. It sends every app's traffic into a tunnel that xray or
 * OpenVPN reads, except Leonida's own, so they reach the server directly.
 */
class LeonidaVpn : VpnService() {
    private var tunnel: ParcelFileDescriptor? = null
    /**
     * A tunnel that leads nowhere, open whenever the real one isn't while
     * connections without the VPN are blocked. Changed only under `lock`.
     */
    private var held: ParcelFileDescriptor? = null
    private var name = ""
    private var since = 0L
    private val ticker = Handler(Looper.getMainLooper())
    private var lastRx = 0L
    private var lastTx = 0L
    private var lastAt = 0L
    private var lastDown = ""
    private var lastUp = ""
    private var shownSharing = ""
    /** The last update of the notification was left out. */
    private var skipped = false
    private var lastStart = 0
    private val lock = Any()
    private var relayed = false
    /** What xray has in place of the tunnel, while apps can change without connecting again. */
    private var given: ParcelFileDescriptor? = null
    /** Set from when it starts connecting until it ends. */
    private var front = false
    private var sharing = ""
    private var sharedAt = 0L
    /** The battery in words while Leonida saves it, or "". */
    private var saving = ""
    private val power = object : android.content.BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = when (intent.action) {
            // Nobody sees the notification now, and each update would wake the phone.
            Intent.ACTION_SCREEN_OFF -> ticker.removeCallbacks(ticking)
            Intent.ACTION_SCREEN_ON -> follow()
            else -> battery()
        }
    }
    private val ticking = Runnable { tick() }
    /** Goes up each time it disconnects, so a connection still starting knows to stop. */
    @Volatile private var gen = 0

    override fun onCreate() {
        super.onCreate()
        running = this
        waiting?.complete(this)
        registerReceiver(power, android.content.IntentFilter(Intent.ACTION_BATTERY_CHANGED).apply {
            addAction(android.os.PowerManager.ACTION_POWER_SAVE_MODE_CHANGED)
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_SCREEN_ON)
        })
        try {
            getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(networks)
        } catch (_: RuntimeException) {}
    }

    private val changes = android.os.Handler(android.os.Looper.getMainLooper())
    /** The network the phone uses, under the VPN. */
    private var network: Network? = null
    private val networks = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(now: Network) {
            val what = getSystemService(ConnectivityManager::class.java).getNetworkCapabilities(now)
            if (what?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true) return
            changes.post {
                val other = network != null && network != now
                network = now
                if (!other) return@post
                // A moment later, as it can change twice in a row.
                changes.removeCallbacksAndMessages(null)
                changes.postDelayed({ renew(false) }, 400)
            }
        }
    }

    /**
     * Reaches the server again, on the tunnel that's open. After the phone
     * went from one network to another, what was open on the old one hangs for
     * minutes without an error. Also for when nothing comes back anymore.
     */
    fun renew(stuck: Boolean) {
        if (tunnel == null || Outside.connecting) return
        if (OpenVpn.isOn()) {
            Thread { OpenVpn.renew(stuck) }.start()
            return
        }
        val old = quickPid
        if (old <= 0) {
            onRenew?.invoke()
            return
        }
        // The widget's own xray, which the app doesn't know.
        val my = gen
        Thread {
            synchronized(lock) {
                if (gen != my || quickPid != old) return@Thread
                Process.killProcess(old)
                Native.way(true)
            }
            // Its ports are free again once it's gone.
            Thread.sleep(300)
            val works = synchronized(lock) {
                val fd = tunnel?.fd
                if (gen != my || quickPid != old || fd == null) return@Thread
                quickPid = startXray(fd, quickDir(this) ?: applicationInfo.dataDir)
                quickPid > 0
            }
            if (!works) {
                shut(hold = true)
                onStopped?.invoke("The connection to the server stopped unexpectedly")
            }
        }.start()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        lastStart = startId
        if (intent?.action == QUICK && Critical.blocks(this) && !isOn()) {
            // Android wants to see it run once, and then it's over.
            problem = Critical.BLOCKED
            Outside.connecting = false
            toFront()
            shut()
            Outside.changed(this)
            return START_NOT_STICKY
        }
        if (intent?.action == QUICK) {
            // The server tapped in the servers widget, or the one picked there.
            val id = intent.getStringExtra("id")
                ?: getSharedPreferences("quick", Context.MODE_PRIVATE).getString("picked", null) ?: ""
            // A tap while it's still connecting waits for that. The tile says
            // it's connecting before it gets here, so that alone isn't enough:
            // only a service that's at work already is.
            if (Outside.connecting && front) return START_NOT_STICKY
            if (isOn()) {
                // The button, or the server in use picked again: disconnect.
                if (intent.getStringExtra("id") == null || isUsing(this, id)) {
                    shut()
                    onStopped?.invoke("")
                    return START_NOT_STICKY
                }
                // A critical update carries this one until it's downloaded, and allows no other.
                if (Critical.blocks(this)) return START_NOT_STICKY
                // Another server: this one ends, and that one starts.
                shut(stop = false, hold = true)
                onStopped?.invoke("")
            }
            quick(id)
            return START_NOT_STICKY
        }
        if (intent?.action == DISCONNECT) {
            // From the notification: Leonida's Rust side stops xray too.
            shut()
            onStopped?.invoke("")
            return START_NOT_STICKY
        }
        if (intent?.action == BACK) {
            // The notification was swiped or cleared away: it stays for as
            // long as the VPN is on.
            if (tunnel != null || held != null || Outside.connecting) {
                getSystemService(NotificationManager::class.java).notify(ID, live(lastDown, lastUp))
            } else stopSelf(startId)
            return START_NOT_STICKY
        }
        name = intent?.getStringExtra("name") ?: ""
        since = System.currentTimeMillis()
        Trail.clear()
        // Connecting from the app: the tile and widgets say so until it's up.
        if (tunnel == null) {
            Outside.connecting = true
            Outside.changed(this)
        }
        lastRx = TrafficStats.getUidRxBytes(Process.myUid())
        lastTx = TrafficStats.getUidTxBytes(Process.myUid())
        lastAt = android.os.SystemClock.elapsedRealtime()
        toFront()
        ticker.removeCallbacksAndMessages(null)
        ticker.postDelayed(ticking, 1000)
        return START_NOT_STICKY
    }

    /**
     * The connection's notification. It only says it's connected, and to
     * what. Expanded, it has how long, how fast things move each way, and the
     * Disconnect button.
     *
     * While other devices share the connection, it's one of Android's live
     * updates instead: open on the lock screen and at the top of the shade,
     * and in the status bar.
     */
    private fun live(down: String, upload: String): Notification {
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
        val back = PendingIntent.getService(
            this, 5, Intent(this, LeonidaVpn::class.java).setAction(BACK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        lastDown = down
        lastUp = upload
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        val up = tunnel != null
        val blocked = !up && held != null && !Outside.connecting
        val live = up && sharing.isNotEmpty() && Build.VERSION.SDK_INT >= 36
        val speeds = if (down.isEmpty()) elapsed() else "${elapsed()}    ↓ $down    ↑ $upload"
        b.setSmallIcon(R.drawable.ic_leonida)
            .setContentTitle(if (blocked) "Internet blocked" else if (!up) "Connecting" else if (live) sharing else "Connected")
            .setContentText(if (blocked) BLOCKED else name)
            .setStyle(Notification.BigTextStyle().bigText(if (blocked) BLOCKED else listOf(name, if (up) speeds else "", if (up && saving.isNotEmpty()) "Saving battery: $saving" else "").filter { it.isNotEmpty() }.joinToString("\n")))
            .setShowWhen(false)
            .setContentIntent(open)
            // Clear all leaves it alone. Android 14 and up still let it be
            // swiped away, so then it comes right back.
            .setOngoing(true)
            .setDeleteIntent(back)
            .setOnlyAlertOnce(true)
            .setCategory(Notification.CATEGORY_SERVICE)
            .addAction(Notification.Action.Builder(null, if (blocked) "Unblock" else "Disconnect", stop).build())
        // Shown at once, where Android may otherwise wait ten seconds.
        if (Build.VERSION.SDK_INT >= 31) b.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        if (live) {
            b.setVisibility(Notification.VISIBILITY_PUBLIC)
            // The extra, as the method for it is missing on the first Android 16.
            b.addExtras(android.os.Bundle().apply { putBoolean("android.requestPromotedOngoing", true) })
            // The status bar has room for about seven letters.
            b.setShortCriticalText("Sharing")
        }
        return b.build()
    }

    /** Keeps the service running, with its notification, for as long as it's at work. */
    private fun toFront() {
        val notification = live("", "")
        if (Build.VERSION.SDK_INT >= 34) startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        else startForeground(ID, notification)
        front = true
    }

    /** The tunnel opened: the notification says so, and follows the speed from here. */
    private fun opened() {
        Stuck.hide(this)
        ticker.removeCallbacksAndMessages(null)
        // Also with Leonida in front, where `tick` leaves it alone.
        getSystemService(NotificationManager::class.java).notify(ID, live("", ""))
        ticker.post(ticking)
        ticker.post(::battery)
        Both.start(this)
        Outside.changed(this)
    }

    /** Who the connection is shared with, for the notification, or "". */
    private fun sharing(): String {
        // How many paired devices use it, then whether the hotspot may.
        val shared = try { Native.sharing() } catch (_: Throwable) { return "" }
        val devices = shared / 2
        return when {
            devices == 1 -> "Sharing with 1 device"
            devices > 1 -> "Sharing with $devices devices"
            shared % 2 == 1 && hotspot() != null -> "Sharing over the hotspot"
            else -> ""
        }
    }

    /** Looks at the battery, and uses less or closes Leonida when it has to. */
    private fun battery() {
        if (tunnel == null) return
        val now = if (Battery.isOn(this)) Battery.read(this) else null
        val plan = now?.let { Battery.plan(it, saving.isNotEmpty()) } ?: Battery.Plan.NORMAL
        // With Android's always-on VPN, closing would cut the internet off or
        // only start it again. While Leonida blocks connections without the
        // VPN, they wouldn't be blocked anymore.
        val always = blocks(this) || Build.VERSION.SDK_INT >= 29 && (isAlwaysOn || isLockdownEnabled)
        if (now != null && Battery.mayClose(this, now) && plan == Battery.Plan.CLOSE && !always) {
            shut()
            onStopped?.invoke("")
            Battery.close(applicationContext, now)
            return
        }
        val before = saving
        saving = if (now == null || plan == Battery.Plan.NORMAL) "" else now.words
        if (saving == before) return
        onSaving?.invoke(saving)
        if (saving.isEmpty() || before.isEmpty()) {
            // At its new pace from here.
            ticker.removeCallbacksAndMessages(null)
            ticker.post(ticking)
        }
    }

    /** How long it's been connected, like 4:05 or 1:02:09. */
    private fun elapsed(): String {
        val t = ((System.currentTimeMillis() - since) / 1000).coerceAtLeast(0)
        val h = t / 3600
        val m = t / 60 % 60
        val sec = t % 60
        return if (h > 0) "%d:%02d:%02d".format(h, m, sec) else "%d:%02d".format(m, sec)
    }

    /** Leonida isn't in front anymore: the notification is right at once. */
    fun seen() = ticker.post { if (tunnel != null) { ticker.removeCallbacks(ticking); tick() } }

    /** The screen came on: the time is right at once, and the speed counts from here. */
    private fun follow() {
        if (tunnel == null) return
        Stuck.again()
        lastRx = TrafficStats.getUidRxBytes(Process.myUid())
        lastTx = TrafficStats.getUidTxBytes(Process.myUid())
        lastAt = android.os.SystemClock.elapsedRealtime()
        getSystemService(NotificationManager::class.java).notify(ID, live("", ""))
        ticker.removeCallbacks(ticking)
        ticker.postDelayed(ticking, 1000)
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
        Trail.note(rx, tx)
        Stuck.note(this, name, rx, tx, now)
        if (now - sharedAt >= 5000) {
            sharedAt = now
            sharing = sharing()
        }
        // Showing it costs more than all the rest here, also in Android itself.
        // Nobody reads it with Leonida in front, and while nothing moves every
        // other time is enough.
        val still = down == lastDown && up == lastUp && sharing == shownSharing
        skipped = MainActivity.inFront || still && !skipped
        if (!skipped) {
            shownSharing = sharing
            getSystemService(NotificationManager::class.java).notify(ID, live(down, up))
        }
        ticker.removeCallbacks(ticking)
        // With the screen off it waits for it to come on, see `power`.
        Battery.pace(this, saving.isNotEmpty())?.let { ticker.postDelayed(ticking, it) }
    }

    private fun speed(bytesPerSec: Double): String = when {
        bytesPerSec >= 1_000_000 -> String.format("%.1f MB/s", bytesPerSec / 1_000_000)
        bytesPerSec >= 1_000 -> String.format("%.0f KB/s", bytesPerSec / 1_000)
        else -> String.format("%.0f B/s", bytesPerSec.coerceAtLeast(0.0))
    }

    private fun establish(name: String, mtu: Int, dns: List<String>, mode: String, apps: List<String>): Int = synchronized(lock) {
        val b = Builder()
            .setSession(name.ifEmpty { "Leonida" })
            .setMtu(mtu)
            .addAddress("172.19.83.2", 30)
            .addRoute("0.0.0.0", 0)
            // No IPv6 address: Android then keeps IPv6 from going anywhere, so
            // nothing leaks, and apps use IPv4 at once. Many servers have no
            // IPv6, and apps that tried it through them would wait for nothing.
            .setBlocking(false)
        // Leonida's own traffic, xray's included, always goes around the
        // tunnel. Apps that aren't installed anymore are skipped.
        only(b, mode, apps)
        for (d in dns) b.addDnsServer(d)
        if (dns.isEmpty()) b.addDnsServer("1.1.1.1")
        if (Build.VERSION.SDK_INT >= 29) b.setMetered(false)
        val pfd = b.establish() ?: throw IllegalStateException("Leonida needs your OK to make a VPN")
        // Closed only now, so apps never go around the VPN in between.
        val old = tunnel
        tunnel = pfd
        old?.close()
        letGo()
        opened()
        pfd.fd
    }

    /**
     * While connections without the VPN are blocked, keeps every app's traffic
     * from going anywhere until the real tunnel opens. Leonida's own still
     * reaches the server.
     */
    private fun hold() = synchronized(lock) {
        if (tunnel != null || held != null || !blocks(this)) return@synchronized
        held = try {
            Builder()
                .setSession("Leonida")
                .addAddress("172.19.83.2", 30)
                .addRoute("0.0.0.0", 0)
                .addAddress("fdfe:4c45:4f4e::2", 126)
                .addRoute("::", 0)
                .addDnsServer("172.19.83.1")
                .addDisallowedApplication(packageName)
                .also { if (Build.VERSION.SDK_INT >= 29) it.setMetered(false) }
                .establish()
        } catch (_: Exception) { null }
        if (held != null) onHeld?.invoke(true)
    }

    /** The real tunnel is open, or the user wants the internet back without it. */
    private fun letGo() {
        val old = held ?: return
        held = null
        old.close()
        onHeld?.invoke(false)
    }

    /** What xray gets for the tunnel that just opened: the tunnel, or with `live` an end that stays when it changes. */
    private fun forXray(fd: Int, live: Boolean): Int {
        unrelay()
        if (!live) return fd
        return try {
            relay().also { given = it }.fd
        } catch (_: Exception) {
            relayed = false
            fd
        }
    }

    /** -1 when xray goes on, and otherwise what it has to start again on. */
    private fun again(name: String, mtu: Int, dns: List<String>, mode: String, apps: List<String>): Int = synchronized(lock) {
        if (tunnel == null) throw IllegalStateException("Leonida isn't connected")
        val tun = establish(name, mtu, dns, mode, apps)
        if (given != null && Native.swap(tun)) return@synchronized -1
        // From now on it can change without this.
        val fd = forXray(tun, true)
        // The app starts xray on the new tunnel, in place of the widget's.
        if (quickPid > 0) {
            Process.killProcess(quickPid)
            quickPid = 0
        }
        fd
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
    fun tun(name: String, t: Tun, mode: String, apps: List<String>): ParcelFileDescriptor = synchronized(lock) {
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
        // A server can ask for only some addresses. The rest would go around the
        // tunnel, so while that's blocked they go in too.
        val all4 = t.routes.any { it.second == 0 } || t.routes.count { it.second == 1 } == 2
        val all6 = t.routes6.any { it.second == 0 }
        if (blocks(this)) {
            if (t.address.isNotEmpty() && t.routes.none { it.second == 0 }) b.addRoute("0.0.0.0", 0)
        }
        // With an IPv6 address but only some of its routes, the rest of IPv6
        // would go around a tunnel that's meant to take everything.
        if (t.address6 != null && !all6 && (all4 || blocks(this))) b.addRoute("::", 0)
        // Without an address of its own Android keeps IPv6 in, but not if the
        // tunnel names an IPv6 server.
        for (d in t.dns) if (t.address6 != null || ':' !in d) try { b.addDnsServer(d) } catch (_: IllegalArgumentException) {}
        for (d in t.domains) b.addSearchDomain(d)
        only(b, mode, apps)
        if (Build.VERSION.SDK_INT >= 29) b.setMetered(false)
        val pfd = b.establish() ?: throw IllegalStateException("Leonida needs your OK to make a VPN")
        val old = tunnel
        tunnel = pfd
        old?.close()
        letGo()
        opened()
        pfd
    }

    /** A descriptor that stands in for the tunnel that's open, so the tunnel can change under what uses it. */
    fun relay(): ParcelFileDescriptor = synchronized(lock) {
        val t = tunnel ?: throw IllegalStateException("The VPN ended")
        relayed = true
        val fd = Native.relay(t.fd)
        if (fd < 0) throw IllegalStateException("Android didn't change the VPN")
        ParcelFileDescriptor.adoptFd(fd)
    }

    /** Other apps in OpenVPN's tunnel, while OpenVPN goes on. */
    fun retun(name: String, t: Tun, mode: String, apps: List<String>) = synchronized(lock) {
        if (tunnel == null || !relayed) throw IllegalStateException("Leonida isn't connected")
        if (!Native.swap(tun(name, t, mode, apps).fd)) throw IllegalStateException("Android didn't change the VPN")
    }

    /** The relay has the tunnel open too, so the VPN only ends with both. */
    private fun unrelay() {
        if (relayed) Native.unrelay()
        relayed = false
        given?.close()
        given = null
    }

    /**
     * From a widget or the tile: connects again to the last server, without
     * the app, from the connection it saved. If that can't be done here, it
     * opens Leonida to connect instead.
     */
    private fun quick(id: String) {
        val dir = quickDir(this) ?: applicationInfo.dataDir
        since = System.currentTimeMillis()
        Trail.clear()
        name = lastSaved(this, "name")
        toFront()
        if (isOn()) return
        if (prepare(this) != null) {
            // Android needs the OK for a VPN again: only its own question shows.
            stopForeground(STOP_FOREGROUND_REMOVE)
            front = false
            stopSelf()
            Outside.connecting = false
            Outside.changed(this)
            askConsent()
            return
        }
        Outside.connecting = true
        hold()
        Outside.changed(this)
        val my = gen
        Thread {
            try {
                System.loadLibrary("leonida_lib")
                // A fresh config each time, from the saved servers and settings.
                val why = prepareQuick(dir, id)
                if (gen != my) return@Thread
                if (why.isNotEmpty()) throw IllegalStateException(why)
                val q = org.json.JSONObject(java.io.File(dir, "quick.json").readText())
                name = q.optString("name")
                val list = { key: String -> q.optJSONArray(key)?.let { a -> (0 until a.length()).map { a.getString(it) } } ?: emptyList() }
                // Disconnected meanwhile: what was started here ends again.
                val fd = synchronized(lock) {
                    if (gen != my) return@Thread
                    forXray(establish(name, q.optInt("mtu", 1500), list("dns"), q.optString("mode", "all"), list("apps")), q.optBoolean("live"))
                }
                val pid = startXray(fd, dir)
                if (pid <= 0) throw IllegalStateException("The connection didn't start")
                synchronized(lock) {
                    if (gen != my) {
                        Process.killProcess(pid)
                        return@Thread
                    }
                    quickPid = pid
                    Outside.connecting = false
                }
                lastRx = TrafficStats.getUidRxBytes(Process.myUid())
                lastTx = TrafficStats.getUidTxBytes(Process.myUid())
                lastAt = android.os.SystemClock.elapsedRealtime()
                ticker.removeCallbacksAndMessages(null)
                ticker.post(ticking)
                Outside.changed(this)
                onQuick?.invoke(dir)
            } catch (e: Throwable) {
                if (gen != my) return@Thread
                Outside.connecting = false
                shut(hold = true)
                Native.way(false)
                val why = e.message ?: "Leonida couldn't connect"
                problem = why
                ticker.post { android.widget.Toast.makeText(applicationContext, why, android.widget.Toast.LENGTH_LONG).show() }
            }
        }.start()
    }

    /** A notification that asks for Android's OK to make a VPN, then connects. */
    private fun askConsent() {
        val manager = getSystemService(NotificationManager::class.java)
        val tap = PendingIntent.getActivity(this, 3, Intent(this, Consent::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        manager.notify(4, b.setSmallIcon(R.drawable.ic_leonida).setContentTitle("Allow Leonida's VPN")
            .setContentText("Tap to let Android connect Leonida").setContentIntent(tap).setAutoCancel(true).build())
    }

    private external fun prepareQuick(dir: String, id: String): String

    private external fun startXray(fd: Int, dir: String): Int

    /**
     * Ends the connection. With `hold`, it wasn't the user who ended it, or
     * another one follows: if connections without the VPN are blocked, they
     * stay blocked from this very moment.
     */
    private fun shut(stop: Boolean = true, hold: Boolean = false) {
        synchronized(lock) {
            val old = tunnel
            tunnel = null
            // Opened before the old one closes, so nothing gets out in between.
            if (hold && old != null) hold()
            if (!hold || !blocks(this)) letGo()
            gen++
            Outside.connecting = false
            // xray started for a widget or the tile ends with the tunnel.
            if (quickPid > 0) {
                Process.killProcess(quickPid)
                quickPid = 0
                Native.way(false)
            }
            Both.stop(this)
            unrelay()
            old?.close()
        }
        Thread { OpenVpn.stop() }.start()
        Stuck.hide(this)
        ticker.removeCallbacksAndMessages(null)
        sharing = ""
        sharedAt = 0
        if (saving.isNotEmpty()) {
            saving = ""
            onSaving?.invoke("")
        }
        if (!stop) return
        if (held != null) {
            // Still at work: the notification says so, with the way out.
            getSystemService(NotificationManager::class.java).notify(ID, live("", ""))
            Outside.changed(this)
            return
        }
        stopForeground(STOP_FOREGROUND_REMOVE)
        front = false
        // Only if nothing asked to connect again since, or that would end too.
        stopSelf(lastStart)
        Outside.changed(this)
    }

    // Another VPN took over, or the user turned Leonida's off in Android's
    // settings.
    override fun onRevoke() {
        shut()
        onStopped?.invoke("Another VPN app took over, so Leonida disconnected")
    }

    override fun onDestroy() {
        try { unregisterReceiver(power) } catch (_: Exception) {}
        try { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(networks) } catch (_: Exception) {}
        changes.removeCallbacksAndMessages(null)
        ticker.removeCallbacksAndMessages(null)
        synchronized(lock) {
            unrelay()
            tunnel?.close()
            tunnel = null
            letGo()
        }
        if (running === this) running = null
        Outside.connecting = false
        super.onDestroy()
        Outside.changed(this)
    }

    companion object {
        private const val CHANNEL = "connection"
        private const val ID = 1
        const val DISCONNECT = "com.leonida.app.DISCONNECT"
        const val BACK = "com.leonida.app.BACK"
        const val QUICK = "com.leonida.app.QUICK"
        private const val PREFS = "quick"
        private const val BLOCKED = "Nothing goes around the VPN. Connect again, or unblock to use the internet without it"

        /** Whether apps may only use the internet through the VPN, from connecting until the user disconnects. */
        fun blocks(context: Context): Boolean =
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("block", false)

        /** Turns that on or off. Off, a block in place ends right away. */
        fun setBlock(context: Context, on: Boolean) {
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("block", on).apply()
            if (on) return
            running?.let { it.ticker.post { if (it.tunnel == null && it.held != null && !Outside.connecting) it.shut() } }
        }

        /** Told when everything is blocked because the VPN isn't on, and when that ends. */
        @Volatile var onHeld: ((Boolean) -> Unit)? = null

        fun isHeld(): Boolean = running?.held != null

        /** xray started for a widget or the tile, until the tunnel ends. */
        @Volatile private var quickPid = 0

        /** Why connecting without the app last failed, for an assistant that asked for it. */
        @Volatile var problem: String? = null

        /** Told when a widget or the tile connected without the app: the saved connection's folder. */
        @Volatile var onQuick: ((String) -> Unit)? = null

        /** The battery saver, on or off: right away while connected. */
        fun setBattery(context: Context, on: Boolean) {
            Battery.set(context, on)
            running?.let { it.ticker.post { it.battery() } }
        }

        /** Told when it starts or stops saving battery: the battery in words, or "". */
        @Volatile var onSaving: ((String) -> Unit)? = null

        /** The phone's own address on its hotspot: a private IPv4 on a hotspot-like interface. */
        fun hotspot(): String? = try {
            val names = listOf("ap", "swlan", "softap")
            java.net.NetworkInterface.getNetworkInterfaces().toList()
                .filter { it.isUp && !it.isLoopback && !it.name.startsWith("tun") && !it.name.startsWith("rmnet") }
                .sortedBy { n -> if (names.any { n.name.startsWith(it) }) 0 else 1 }
                .flatMap { n -> n.inetAddresses.toList().map { n.name to it } }
                .firstOrNull { (name, a) ->
                    a is java.net.Inet4Address && a.isSiteLocalAddress &&
                        (names.any { name.startsWith(it) } || a.hostAddress?.endsWith(".1") == true)
                }?.second?.hostAddress
        } catch (_: Exception) { null }

        /** Where the app saved its last connection. */
        fun remember(context: Context, dir: String) {
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString("dir", dir).apply()
        }

        fun quickDir(context: Context): String? =
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("dir", null)

        /** For the plugin, which has no context at hand when it asks. */
        fun quickDir(): String? = running?.let { quickDir(it) }

        /** Connected by a widget or the tile, not yet taken over by the app. */
        fun isQuick(): Boolean = isOn() && quickPid > 0

        /** A widget or the tile can connect here, without opening the app. */
        /** Android already allowed Leonida's VPN, so connecting needs no question. */
        fun canQuick(context: Context): Boolean = prepare(context) == null

        /** Told when the VPN ends without Leonida asking: why, or "" for the Disconnect button. */
        @Volatile var onStopped: ((String) -> Unit)? = null

        /** Told when nothing comes back, so a Leoray can move to another of its servers. */
        @Volatile var onStuck: (() -> Unit)? = null
        /** The app's xray has to reach the server again. */
        @Volatile var onRenew: (() -> Unit)? = null

        @Volatile var running: LeonidaVpn? = null
            private set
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
            // Here rather than once it starts, so a late start can't block
            // after the user already disconnected.
            service.hold()
            return service
        }

        /** Starts the service if needed and opens the tunnel. Returns its descriptor. */
        fun open(context: Context, name: String, mtu: Int, dns: List<String>, mode: String, apps: List<String>, live: Boolean): Int =
            service(context, name).let { synchronized(it.lock) { it.forXray(it.establish(name, mtu, dns, mode, apps), live) } }

        /** Opens the tunnel again with other apps in it, without ending the VPN. -1 when xray noticed nothing. */
        fun reopen(name: String, mtu: Int, dns: List<String>, mode: String, apps: List<String>): Int =
            (running ?: throw IllegalStateException("Leonida isn't connected")).again(name, mtu, dns, mode, apps)

        /** `hold`: the user didn't ask for it, or another connection follows. */
        fun close(hold: Boolean = false) {
            running?.shut(hold = hold)
        }

        /** Whether the VPN is up, for the widgets and the tile. */
        fun isOn(): Boolean = running?.tunnel != null

        /** Whether nothing gets through. Once it ended, there's nothing to say. */
        fun silent(on: Boolean) {
            running?.let { if (!on) Stuck.hide(it) else if (it.tunnel != null) Stuck.show(it, it.name) }
        }

        /** Whether it's connected through this server now. OpenVPN's isn't saved, so it never matches. */
        fun isUsing(context: Context, id: String): Boolean =
            isOn() && !OpenVpn.isOn() && lastSaved(context, "profile") == id

        /** When it connected, in milliseconds since 1970. */
        fun since(): Long = running?.since ?: System.currentTimeMillis()

        /** The server last connected to, for the widgets while not connected. */
        fun lastServer(context: Context): String = lastSaved(context, "name")

        /** Something about the last connection, like its protocol. */
        fun lastSaved(context: Context, key: String): String = try {
            quickDir(context)?.let { org.json.JSONObject(java.io.File(it, "quick.json").readText()).optString(key) } ?: ""
        } catch (_: Exception) { "" }

        /** The server it's connected through, or "". */
        fun server(): String = running?.name ?: ""
    }
}
