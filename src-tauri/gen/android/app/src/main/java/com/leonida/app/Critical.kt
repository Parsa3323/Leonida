package com.leonida.app

import android.app.ActivityManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.os.Handler
import android.os.Looper

/**
 * Installs an update that can't wait, by itself: as soon as it's downloaded
 * and the VPN is off. That's also when Leonida opens again. Android 12 and
 * newer let an app update itself without a question, once it may install
 * apps at all. Where Android does ask, it takes one tap.
 */
object Critical {
    const val WAITING = "waiting"
    const val INSTALLING = "installing"
    /** Android has to be told first that Leonida may install apps. */
    const val ALLOW = "allow"
    /** Android asks before it installs this one. */
    const val TAP = "tap"
    const val FAILED = "failed"
    const val RESULT = "com.leonida.app.update.RESULT"
    private const val CHANNEL = "critical"
    /** The VPN has to be off this long, so changing servers doesn't count. */
    private const val CALM = 3000L
    /** An install that leaves the old version is tried this often by itself. */
    private const val TRIES = 2

    @Volatile private var stage = ""
    /** Handed to Android, which hasn't answered yet. */
    @Volatile private var busy = false
    /** Android's own question, while it waits for an answer. */
    @Volatile private var question: Intent? = null
    /** Told when the stage changes, for the page. */
    @Volatile var onStage: (() -> Unit)? = null
    private val main = Handler(Looper.getMainLooper())

    /** One is downloaded, and newer than this Leonida. */
    private fun ready(c: Context): Boolean {
        val st = UpdateDownload.state(c)
        return st.critical && st.state == UpdateDownload.DONE && UpdateDownload.file(c, st.version).exists()
    }

    fun stage(c: Context): String = if (ready(c)) stage else ""

    private fun set(c: Context, to: String) {
        if (stage == to) return
        stage = to
        // On another channel, so one that needs a tap is seen.
        if (loud(to)) c.getSystemService(NotificationManager::class.java).cancel(UpdateDownload.ID)
        UpdateDownload.show(c)
        onStage?.invoke()
    }

    private fun loud(s: String) = s == ALLOW || s == TAP || s == FAILED

    /** The VPN went on or off, the download is done, or Leonida opened: see if it's time. */
    fun settled(context: Context) {
        val c = context.applicationContext
        if (!ready(c)) return
        main.post {
            main.removeCallbacksAndMessages(null)
            when {
                busy -> {}
                LeonidaVpn.running != null -> set(c, WAITING)
                // Up to the person now, unless they allowed it since.
                stage == TAP || stage == FAILED || (stage == ALLOW && !allowed(c)) -> {}
                else -> {
                    set(c, INSTALLING)
                    main.postDelayed({ if (LeonidaVpn.running == null) install(c) else set(c, WAITING) }, CALM)
                }
            }
        }
    }

    /** The person asked for it: goes on from where it waits for them. */
    fun now(context: Context) {
        val c = context.applicationContext
        if (!allowed(c)) {
            // Coming back from there goes on by itself.
            context.startActivity(
                Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, android.net.Uri.parse("package:" + c.packageName))
            )
            return
        }
        val ask = question
        question = null
        if (stage == TAP && ask != null) return context.startActivity(ask)
        UpdateDownload.prefs(c).edit().remove("tries").apply()
        stage = ""
        settled(c)
    }

    private fun allowed(c: Context) = Build.VERSION.SDK_INT < 26 || c.packageManager.canRequestPackageInstalls()

    private fun install(c: Context) {
        if (!allowed(c)) return set(c, ALLOW)
        val prefs = UpdateDownload.prefs(c)
        val tries = prefs.getInt("tries", 0)
        if (tries >= TRIES) return set(c, FAILED)
        prefs.edit().putInt("tries", tries + 1).commit()
        val apk = UpdateDownload.file(c, UpdateDownload.state(c).version)
        busy = true
        Thread {
            try {
                val installer = c.packageManager.packageInstaller
                // Left from an earlier try.
                for (s in installer.mySessions) try { installer.abandonSession(s.sessionId) } catch (_: Exception) {}
                val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
                params.setAppPackageName(c.packageName)
                params.setSize(apk.length())
                if (Build.VERSION.SDK_INT >= 31) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
                installer.openSession(installer.createSession(params)).use { session ->
                    session.openWrite("leonida", 0, apk.length()).use { out ->
                        apk.inputStream().use { it.copyTo(out, 256 * 1024) }
                        session.fsync(out)
                    }
                    // The VPN came on while it was copied: not under it.
                    if (LeonidaVpn.running != null) {
                        session.abandon()
                        prefs.edit().putInt("tries", tries).commit()
                        busy = false
                        return@Thread settled(c)
                    }
                    // Android writes the result into it.
                    val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                    session.commit(PendingIntent.getBroadcast(c, 51, Intent(c, Installed::class.java).setAction(RESULT), flags).intentSender)
                }
            } catch (_: Exception) {
                busy = false
                set(c, FAILED)
            }
        }.start()
    }

    /** What Android says about the install. On success this Leonida is already gone. */
    fun result(c: Context, intent: Intent) {
        busy = false
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_SUCCESS -> {}
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return set(c, FAILED)
                question = ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                set(c, TAP)
                if (onScreen()) try { c.startActivity(question) } catch (_: Exception) {}
            }
            PackageInstaller.STATUS_FAILURE_ABORTED -> {
                // They said no for now, so it's one tap away.
                question = null
                UpdateDownload.prefs(c).edit().remove("tries").apply()
                set(c, TAP)
            }
            else -> set(c, FAILED)
        }
    }

    private fun onScreen(): Boolean {
        val me = ActivityManager.RunningAppProcessInfo()
        ActivityManager.getMyMemoryState(me)
        return me.importance == ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
    }

    /** The new Leonida starts here, once it replaced the old one. */
    fun replaced(c: Context) {
        val st = UpdateDownload.state(c)
        if (!st.critical) return
        val v = c.packageManager.getPackageInfo(c.packageName, 0).versionName ?: ""
        UpdateDownload.clear(c)
        val n = builder(c, true).setContentTitle("Leonida is up to date")
            .setContentText("Critical update $v is installed. Tap to open Leonida")
            .setContentIntent(open(c)).setAutoCancel(true).build()
        c.getSystemService(NotificationManager::class.java).notify(5, n)
    }

    private fun open(c: Context) = PendingIntent.getActivity(
        c, 4, Intent(c, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    )

    private fun builder(c: Context, loud: Boolean): Notification.Builder {
        @Suppress("DEPRECATION")
        if (Build.VERSION.SDK_INT < 26) return Notification.Builder(c).setSmallIcon(R.drawable.ic_leonida)
        val manager = c.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, "Critical updates", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "When one needs your tap, and when it's installed"
                setShowBadge(false)
            }
        )
        manager.createNotificationChannel(
            NotificationChannel("update", "Updates", NotificationManager.IMPORTANCE_LOW).apply {
                description = "While an update downloads, and when it's ready"
                setShowBadge(false)
            }
        )
        return Notification.Builder(c, if (loud) CHANNEL else "update").setSmallIcon(R.drawable.ic_leonida)
    }

    /** The download's notification, once a critical one is downloaded. */
    fun notification(c: Context): Notification? {
        if (!ready(c)) return null
        val now = stage
        val text = when (now) {
            INSTALLING -> "Installing. Leonida closes for a moment"
            ALLOW -> "Tap and let Leonida install it"
            TAP -> "Tap and choose Update"
            FAILED -> "It didn't install. Tap to try again"
            else -> "It installs once you turn off the VPN"
        }
        return builder(c, loud(now)).setContentTitle("Critical update: Leonida ${UpdateDownload.state(c).version}")
            .setContentText(text).setContentIntent(open(c)).setOnlyAlertOnce(true).setShowWhen(false)
            .apply { if (now == INSTALLING) setProgress(0, 0, true) }.build()
    }
}

/** Hears from Android how the install went, and that a new Leonida is in place. */
class Installed : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Critical.RESULT -> Critical.result(context.applicationContext, intent)
            Intent.ACTION_MY_PACKAGE_REPLACED -> Critical.replaced(context.applicationContext)
        }
    }
}
