package com.leonida.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL

/**
 * Downloads an update on its own, in a notification, so it carries on after
 * Leonida is closed. It can be paused for as long as you like, also from the
 * notification, and goes on from where it stopped. What it's doing is kept
 * in the app's preferences, so Leonida finds it again when it opens.
 */
class UpdateDownload : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            // send() wrote down what to download, before Android started this.
            START -> {
                if (state(this).state != DOWNLOADING) return quit()
                begin()
            }
            // Also from the notification's Resume, which can't write it down first.
            RESUME -> {
                settle(this)
                val st = state(this)
                if (st.version.isEmpty() || st.state == DONE) return quit()
                save(this, st.version, st.url, DOWNLOADING, st.total)
                begin()
            }
            PAUSE -> {
                val st = state(this)
                if (st.state == DOWNLOADING) save(this, st.version, st.url, PAUSED, st.total)
                run.incrementAndGet()
                worker?.interrupt()
                worker = null
                show(this)
                stopForeground(STOP_FOREGROUND_DETACH)
                return stop()
            }
            else -> return stop()
        }
        return START_NOT_STICKY
    }

    /** Started to run in front, with nothing to do: Android still wants it shown once. */
    private fun quit(): Int {
        if (worker != null) return START_NOT_STICKY
        val n = notification(this)
        if (Build.VERSION.SDK_INT >= 34) startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        else startForeground(ID, n)
        stopForeground(if (state(this).state.isEmpty()) STOP_FOREGROUND_REMOVE else STOP_FOREGROUND_DETACH)
        stopSelf()
        return START_NOT_STICKY
    }

    private fun stop(): Int {
        if (worker == null) stopSelf()
        return START_NOT_STICKY
    }

    private fun begin() {
        val n = notification(this)
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(ID, n)
        }
        if (worker?.isAlive == true) return
        work(this) {
            stopForeground(STOP_FOREGROUND_DETACH)
            stopSelf()
        }
    }

    data class State(val version: String, val url: String, val state: String, val total: Long, val critical: Boolean)

    companion object {
        const val START = "com.leonida.app.update.START"
        const val PAUSE = "com.leonida.app.update.PAUSE"
        const val RESUME = "com.leonida.app.update.RESUME"
        const val DOWNLOADING = "downloading"
        const val PAUSED = "paused"
        const val DONE = "done"
        const val FAILED = "failed"
        const val ID = 4
        private val run = java.util.concurrent.atomic.AtomicInteger()
        private const val CHANNEL = "update"
        @Volatile private var worker: Thread? = null

        /** Downloads on a thread of its own, and says how it ended. Then `after`. */
        private fun work(c: Context, after: () -> Unit) {
            val mine = run.incrementAndGet()
            worker = Thread {
                download(c, mine)
                if (worker === Thread.currentThread()) {
                    worker = null
                    show(c)
                    after()
                    Critical.settled(c)
                }
            }.also { it.start() }
        }

        /** Only the newest run writes: one left over from before a pause stops at its next read. */
        private fun download(c: Context, mine: Int) {
            fun mine() = run.get() == mine && state(c).state == DOWNLOADING
            val st = state(c)
            val part = part(c, st.version)
            var shown = -1
            var shownAt = 0L
            try {
                var have = if (part.exists()) part.length() else 0L
                val conn = (URL(st.url).openConnection() as HttpURLConnection).apply {
                    connectTimeout = 20_000
                    readTimeout = 60_000
                    instanceFollowRedirects = true
                    setRequestProperty("User-Agent", "Leonida")
                    if (have > 0) setRequestProperty("Range", "bytes=$have-")
                }
                val code = conn.responseCode
                if (code == 416 && st.total > 0 && have >= st.total) {
                    conn.disconnect()
                } else {
                    if (code !in 200..299) throw Exception("HTTP $code")
                    // A server that ignores the range sends it all again.
                    if (code == 200) have = 0
                    val total = if (code == 206) have + conn.contentLengthLong else conn.contentLengthLong
                    if (total > 0) save(c, st.version, st.url, DOWNLOADING, total)
                    conn.inputStream.use { input ->
                        FileOutputStream(part, have > 0).use { out ->
                            val buf = ByteArray(64 * 1024)
                            while (true) {
                                if (!mine()) return
                                val n = input.read(buf)
                                if (n < 0) break
                                out.write(buf, 0, n)
                                have += n
                                val pct = if (total > 0) (have * 100 / total).toInt() else -1
                                // What's skipped shows with a later one, and the end always does.
                                val now = android.os.SystemClock.elapsedRealtime()
                                if (pct != shown && now - shownAt >= 3000) {
                                    val pace = Battery.pace(c)
                                    if (pace != null && now - shownAt >= pace) {
                                        shown = pct
                                        shownAt = now
                                        show(c)
                                    }
                                }
                            }
                        }
                    }
                }
                if (!mine()) return
                val done = file(c, st.version)
                done.delete()
                if (st.url == prefs(c).getString("delta", "")) {
                    // Together with the Leonida that's installed, it makes the new one.
                    val signature = prefs(c).getString("signature", "") ?: ""
                    val made = try {
                        Native.patch(c.applicationInfo.sourceDir, part.path, signature, done.path, File(c.cacheDir, "installed.tmp").path)
                    } catch (_: Throwable) { false }
                    part.delete()
                    if (!mine()) return
                    if (!made) {
                        // The whole one, then.
                        val whole = prefs(c).getString("whole", "") ?: ""
                        prefs(c).edit().putString("whole_only", st.version).commit()
                        save(c, st.version, whole, DOWNLOADING, 0)
                        return download(c, mine)
                    }
                } else if (!part.renameTo(done)) throw Exception("Couldn't keep the download")
                save(c, st.version, st.url, DONE, state(c).total)
            } catch (e: Exception) {
                if (!mine()) return
                save(c, st.version, st.url, FAILED, state(c).total)
            }
        }

        fun prefs(c: Context) = c.getSharedPreferences("update", Context.MODE_PRIVATE)
        fun file(c: Context, v: String) = File(c.cacheDir, "Leonida-$v.apk")
        private fun part(c: Context, v: String) = File(c.cacheDir, "Leonida-$v.apk.part")

        fun state(c: Context): State {
            val p = prefs(c)
            return State(p.getString("version", "") ?: "", p.getString("url", "") ?: "", p.getString("state", "") ?: "", p.getLong("total", 0), p.getBoolean("critical", false))
        }

        /** Also notes this process, so a download cut off by a restart shows as paused. */
        private fun save(c: Context, version: String, url: String, state: String, total: Long) {
            prefs(c).edit().putString("version", version).putString("url", url).putString("state", state)
                .putLong("total", total).putInt("pid", android.os.Process.myPid()).commit()
        }

        /** A download from before the phone or Leonida restarted waits as if paused. */
        fun settle(c: Context) {
            val st = state(c)
            if (st.state == DOWNLOADING && prefs(c).getInt("pid", 0) != android.os.Process.myPid()) {
                save(c, st.version, st.url, PAUSED, st.total)
            }
        }

        /** 0 to 1, or -1 when the size isn't known yet. */
        fun progress(c: Context): Float {
            val st = state(c)
            if (st.state == DONE) return 1f
            if (st.total <= 0) return -1f
            return (part(c, st.version).length().toFloat() / st.total).coerceIn(0f, 1f)
        }

        /** Forget a finished or broken download, like after it installed. */
        fun clear(c: Context) {
            val st = state(c)
            if (st.version.isNotEmpty()) {
                file(c, st.version).delete()
                part(c, st.version).delete()
            }
            prefs(c).edit().clear().commit()
            c.getSystemService(NotificationManager::class.java).cancel(ID)
        }

        /** Start downloading [version] from [url]. A critical one goes on and installs by itself. */
        fun start(c: Context, version: String, whole: String, critical: Boolean, delta: String, signature: String) {
            val st = state(c)
            // Only what changed, unless that didn't work out before.
            val url = if (delta.isEmpty() || prefs(c).getString("whole_only", "") == version) whole else delta
            if (st.url != url && st.state != DONE) part(c, version).delete()
            // Another version than the one started before starts over.
            if (st.version.isNotEmpty() && st.version != version) {
                file(c, st.version).delete()
                part(c, st.version).delete()
            }
            val edit = prefs(c).edit().putBoolean("critical", critical)
                .putString("whole", whole).putString("delta", delta).putString("signature", signature)
            if (st.version != version) edit.remove("tries")
            edit.commit()
            // The same one, already here: it only has to be installed.
            if (critical && st.version == version && st.state == DONE && file(c, version).exists()) return Critical.settled(c)
            save(c, version, url, DOWNLOADING, if (st.version == version && st.url == url) st.total else 0)
            send(c, START)
        }

        /** Go on with a paused or failed download. */
        fun resume(c: Context) {
            settle(c)
            val st = state(c)
            if (st.version.isEmpty() || st.state == DONE) return
            // Written now, so Leonida shows it going on straight away.
            save(c, st.version, st.url, DOWNLOADING, st.total)
            send(c, RESUME)
        }

        fun send(c: Context, action: String) {
            val i = Intent(c, UpdateDownload::class.java).setAction(action)
            if (action == PAUSE) c.startService(i)
            else try {
                if (Build.VERSION.SDK_INT >= 26) c.startForegroundService(i) else c.startService(i)
            } catch (e: IllegalStateException) {
                // Android doesn't let an app that isn't on the screen start
                // one. A critical download goes on without, kept alive by the
                // VPN; any other waits for a tap.
                val st = state(c)
                if (!st.critical) save(c, st.version, st.url, PAUSED, st.total)
                else if (worker?.isAlive != true) work(c.applicationContext) {}
            }
        }

        private fun notification(c: Context): Notification {
            Critical.notification(c)?.let { return it }
            val manager = c.getSystemService(NotificationManager::class.java)
            if (Build.VERSION.SDK_INT >= 26) {
                manager.createNotificationChannel(
                    NotificationChannel(CHANNEL, "Updates", NotificationManager.IMPORTANCE_LOW).apply {
                        description = "While an update downloads, and when it's ready"
                        setShowBadge(false)
                    }
                )
            }
            val st = state(c)
            val p = progress(c)
            val pct = if (p < 0) 0 else (p * 100).toInt()
            val open = PendingIntent.getActivity(
                c, 4, Intent(c, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
            )
            fun action(label: String, what: String, code: Int): Notification.Action {
                val i = Intent(c, UpdateDownload::class.java).setAction(what)
                val pi = if (what == PAUSE || Build.VERSION.SDK_INT < 26) {
                    PendingIntent.getService(c, code, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
                } else {
                    PendingIntent.getForegroundService(c, code, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
                }
                return Notification.Action.Builder(null, label, pi).build()
            }
            val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(c, CHANNEL) else Notification.Builder(c)
            b.setSmallIcon(R.drawable.ic_leonida).setContentIntent(open).setOnlyAlertOnce(true).setShowWhen(false)
            when (st.state) {
                DOWNLOADING -> b.setContentTitle(if (st.critical) "Critical update: Leonida ${st.version}" else "Downloading Leonida ${st.version}")
                    .setContentText(if (p < 0) "Starting" else if (st.critical) "Downloading, $pct%${Critical.meanwhile(c)}" else "$pct%")
                    .setProgress(100, pct, p < 0)
                    .setOngoing(true)
                    .apply { if (!st.critical) addAction(action("Pause", PAUSE, 41)) }
                PAUSED, FAILED -> if (st.critical) b.setContentTitle("Critical update: Leonida ${st.version}")
                    .setContentText("The download stopped at $pct%. It goes on by itself")
                    .setProgress(100, pct, false)
                    .setOngoing(false)
                else if (st.state == FAILED) b.setContentTitle("Update stopped")
                    .setContentText("$pct%")
                    .setOngoing(false)
                    .addAction(action("Try again", RESUME, 43))
                else b.setContentTitle("Leonida ${st.version} is paused")
                    .setContentText("$pct%")
                    .setProgress(100, pct, false)
                    .setOngoing(false)
                    .addAction(action("Resume", RESUME, 42))
                DONE -> b.setContentTitle("Leonida ${st.version} is ready")
                    .setContentText("Open Leonida and tap Install")
                    .setAutoCancel(true)
                else -> b.setContentTitle("Leonida")
            }
            return b.build()
        }

        fun show(c: Context) {
            if (state(c).state.isEmpty()) return
            c.getSystemService(NotificationManager::class.java).notify(ID, notification(c))
        }
    }
}
