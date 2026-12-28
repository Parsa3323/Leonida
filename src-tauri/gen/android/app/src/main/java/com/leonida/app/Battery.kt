package com.leonida.app

import android.app.ActivityManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import kotlin.math.abs

/**
 * Looks after the battery while connected. From its level and how long
 * Android says it will last, it decides whether Leonida should use less, or
 * disconnect and close before the phone runs out.
 */
object Battery {
    enum class Plan { NORMAL, SAVE, CLOSE }

    /** The battery now: percent, whether it's charging, and minutes left if known. */
    class Now(val level: Int, val charging: Boolean, val left: Long?, val saver: Boolean) {
        /** Like "18%, about 1 h 20 min left". */
        val words: String
            get() = if (left == null) "$level%" else "$level%, about ${time(left)} left"

        private fun time(min: Long): String = when {
            min < 60 -> "${min.coerceAtLeast(1)} min"
            min % 60 == 0L -> "${min / 60} h"
            else -> "${min / 60} h ${min % 60} min"
        }
    }

    private const val PREFS = "quick"

    fun isOn(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("battery", true)

    fun set(context: Context, on: Boolean) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("battery", on).apply()

    fun read(context: Context): Now? {
        val i = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED)) ?: return null
        val scale = i.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
        val level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
        if (level < 0 || scale <= 0) return null
        val charging = i.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0
        val power = context.getSystemService(PowerManager::class.java)
        return Now(level * 100 / scale, charging, if (charging) null else left(context, power), power.isPowerSaveMode)
    }

    /**
     * How long a notification that keeps changing waits between updates, in
     * ms: twice as long in low power mode or while Leonida saves battery. Null
     * while the screen is off, as nobody sees it. Each update keeps the phone's
     * processor awake for about a quarter of a second.
     */
    fun pace(context: Context, saving: Boolean = false): Long? {
        val power = context.getSystemService(PowerManager::class.java)
        return if (!power.isInteractive) null else if (saving || power.isPowerSaveMode) 6000 else 3000
    }

    /** Minutes left: Android's own estimate, which knows how the phone is used, or else from what it draws now. */
    private fun left(context: Context, power: PowerManager): Long? {
        if (Build.VERSION.SDK_INT >= 31) {
            try { power.batteryDischargePrediction?.let { return it.toMinutes() } } catch (_: Exception) {}
        }
        val battery = context.getSystemService(BatteryManager::class.java)
        val charge = battery.getLongProperty(BatteryManager.BATTERY_PROPERTY_CHARGE_COUNTER)
        val draw = abs(battery.getLongProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW).toDouble())
        if (charge <= 0 || draw < 1) return null
        // Some phones count in other units, which gives times that can't be.
        return (charge / draw * 60).toLong().takeIf { it in 1..6000 }
    }

    /** What to do. `saving` is whether it already saves, so it doesn't go back and forth. */
    fun plan(now: Now, saving: Boolean): Plan {
        val left = now.left ?: Long.MAX_VALUE
        val more = if (saving) 5 else 0
        return when {
            // The phone's own power saving mode asks for it, also while it charges.
            now.charging -> if (now.saver) Plan.SAVE else Plan.NORMAL
            now.level <= 3 || (now.level <= 10 && left <= 15) -> Plan.CLOSE
            now.saver || now.level <= 15 + more -> Plan.SAVE
            now.level <= 40 + more && left <= 90 + more * 6 -> Plan.SAVE
            else -> Plan.NORMAL
        }
    }

    /**
     * Whether it may close Leonida. Once it did, connecting again is the
     * user's call, so it leaves that connection alone until the battery is up.
     */
    fun mayClose(context: Context, now: Now): Boolean {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (now.charging || now.level > 20) {
            if (prefs.contains("closed")) prefs.edit().remove("closed").apply()
            return false
        }
        return !prefs.getBoolean("closed", false)
    }

    /** After the VPN ended: says why, and closes the app's window. */
    fun close(context: Context, now: Now) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("closed", true).apply()
        val manager = context.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(
                NotificationChannel("battery", "Battery", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "When Leonida closes because the battery is nearly empty"
                }
            )
        }
        val open = PendingIntent.getActivity(
            context, 6, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val text = "Battery at ${now.words}. Your apps now use the internet without the VPN. Tap to open Leonida"
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, "battery") else Notification.Builder(context)
        manager.notify(
            6,
            b.setSmallIcon(R.drawable.ic_leonida)
                .setContentTitle("Leonida disconnected to save battery")
                .setContentText(text)
                .setStyle(Notification.BigTextStyle().bigText(text))
                .setContentIntent(open)
                .setAutoCancel(true)
                .build()
        )
        // A moment for the Rust side to clean up first.
        Handler(Looper.getMainLooper()).postDelayed({
            try {
                context.getSystemService(ActivityManager::class.java).appTasks.forEach { it.finishAndRemoveTask() }
            } catch (_: Exception) {}
        }, 1500)
    }
}
