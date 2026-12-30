package com.leonida.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * A panel's question whether to install its critical update, for the accounts
 * the panel asks. It stays until somebody answers it, here or elsewhere.
 *
 * Only Leonida itself can press its buttons, and on a locked phone Android
 * asks to unlock it first. The answer goes to the panel with the account's own
 * sign-in, and the panel checks each time whether it counts.
 */
object PanelAsk {
    private const val ID = 7
    private const val JOB = 7
    private const val CHANNEL = "panel"
    const val YES = "com.leonida.app.PANEL_YES"
    const val NO = "com.leonida.app.PANEL_NO"
    /** It was swiped away, which isn't an answer. */
    const val BACK = "com.leonida.app.PANEL_BACK"

    private fun kept(context: Context) = context.getSharedPreferences("panel", Context.MODE_PRIVATE)
    private fun list(text: String?) = try { JSONArray(text ?: "[]") } catch (_: Exception) { JSONArray() }
    private fun JSONArray.all() = (0 until length()).map { getJSONObject(it) }

    /** What Leonida knows now. Says whether the phone shows it. */
    @Synchronized
    fun take(context: Context, accounts: String, asks: String, dir: String): Boolean {
        val before = kept(context).getString("asks", null)
        kept(context).edit().putString("accounts", accounts).putString("asks", asks).putString("dir", dir).apply()
        schedule(context, list(accounts).length() > 0)
        return show(context, list(before), list(asks))
    }

    /** Android starts this every quarter of an hour or so, once there's internet. */
    private fun schedule(context: Context, on: Boolean) {
        val jobs = context.getSystemService(JobScheduler::class.java)
        if (!on) return jobs.cancel(JOB)
        if (jobs.allPendingJobs.any { it.id == JOB }) return
        jobs.schedule(
            JobInfo.Builder(JOB, ComponentName(context, PanelWatch::class.java))
                .setPeriodic(15 * 60_000L)
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .build()
        )
    }

    private fun call(context: Context, account: JSONObject, body: JSONObject?): Pair<Int, JSONObject> {
        val sub = account.getString("sub")
        val url = URL(account.getString("url") + "/api/client/notice")
        // Rust only hands over private addresses. Never send a sign-in to another.
        if (url.protocol != "https" && url.host !in listOf("localhost", "127.0.0.1", "[::1]")) return 0 to JSONObject()
        val secrets = JSONObject(File(kept(context).getString("dir", "")!!, "secrets.json").readText())
        val token = secrets.optString("Leonida/panel:$sub")
        if (token.isEmpty()) return 401 to JSONObject()
        val c = url.openConnection() as HttpURLConnection
        try {
            c.connectTimeout = 15_000
            c.readTimeout = 15_000
            c.instanceFollowRedirects = false
            c.setRequestProperty("authorization", "Bearer $token")
            if (body != null) {
                c.requestMethod = "POST"
                c.doOutput = true
                c.setRequestProperty("content-type", "application/json")
                c.outputStream.use { it.write(body.toString().toByteArray()) }
            }
            val code = c.responseCode
            val text = if (code == 200) c.inputStream.bufferedReader().use { it.readText() } else "{}"
            return code to JSONObject(text)
        } finally {
            c.disconnect()
        }
    }

    /** Looks for questions while Leonida is closed. */
    fun look(context: Context) {
        val accounts = list(kept(context).getString("accounts", null))
        val before = list(kept(context).getString("asks", null))
        val now = JSONArray()
        for (a in accounts.all()) {
            val sub = a.getString("sub")
            val old = before.all().firstOrNull { it.getString("sub") == sub }
            try {
                val (code, r) = call(context, a, null)
                val ask = r.optJSONObject("ask")
                if (code != 200) {
                    if (code != 401 && code != 403) old?.let { now.put(it) }
                    continue
                }
                if (ask == null) continue
                val id = ask.getString("id")
                val version = ask.getString("version")
                if (!Regex("[0-9a-f]{32}").matches(id) || !Regex("[0-9.]{1,24}").matches(version)) continue
                val name = ask.optString("panel").filter { !it.isISOControl() && it !in '\u2028'..'\u202e' }.take(40).trim()
                now.put(JSONObject().put("sub", sub).put("id", id).put("version", version).put("panel", name))
            } catch (_: Exception) {
                old?.let { now.put(it) }
            }
        }
        synchronized(this) {
            kept(context).edit().putString("asks", now.toString()).apply()
            if (!show(context, before, now)) return
        }
        for (n in now.all().filter { n -> before.all().none { it.getString("id") == n.getString("id") } }) {
            val a = accounts.all().first { it.getString("sub") == n.getString("sub") }
            try { call(context, a, JSONObject().put("id", n.getString("id")).put("shown", true)) } catch (_: Exception) {}
        }
    }

    /** Sends the answer, and says how it went where the question was. */
    fun answer(context: Context, sub: String, id: String, update: Boolean) {
        val asks = list(kept(context).getString("asks", null)).all()
        val ask = asks.firstOrNull { it.getString("sub") == sub && it.getString("id") == id }
        val account = list(kept(context).getString("accounts", null)).all().firstOrNull { it.getString("sub") == sub }
        if (ask == null || account == null) return manager(context).cancel(sub, ID)
        val code = try {
            call(context, account, JSONObject().put("id", id).put("update", update)).first
        } catch (_: Exception) {
            0
        }
        if (code != 200 && code != 409) {
            manager(context).notify(sub, ID, question(context, ask, "Your answer didn't reach the panel. Try again"))
            return
        }
        kept(context).edit().putString("asks", JSONArray(asks.filter { it !== ask }).toString()).apply()
        if (code == 200 && !update) return manager(context).cancel(sub, ID)
        val b = builder(context)
            .setContentTitle(if (code == 409) "Already answered" else "Updating ${ask.getString("panel")}")
            .setContentText(if (code == 409) "Someone else answered for ${ask.getString("panel")}" else "The panel restarts by itself")
            .setAutoCancel(true)
        if (Build.VERSION.SDK_INT >= 26) b.setTimeoutAfter(60_000)
        manager(context).notify(sub, ID, b.build())
    }

    fun back(context: Context, sub: String) {
        list(kept(context).getString("asks", null)).all().firstOrNull { it.getString("sub") == sub }
            ?.let { manager(context).notify(sub, ID, question(context, it, null)) }
    }

    private fun show(context: Context, before: JSONArray, now: JSONArray): Boolean {
        val m = manager(context)
        for (b in before.all()) if (now.all().none { it.getString("sub") == b.getString("sub") }) m.cancel(b.getString("sub"), ID)
        if (now.length() == 0) return false
        channel(m)
        val up = m.activeNotifications.filter { it.id == ID }.map { it.tag }
        for (n in now.all()) {
            val same = before.all().any { it.getString("id") == n.getString("id") }
            if (!same || n.getString("sub") !in up) m.notify(n.getString("sub"), ID, question(context, n, null))
        }
        return m.areNotificationsEnabled() &&
            (Build.VERSION.SDK_INT < 26 || m.getNotificationChannel(CHANNEL)?.importance != NotificationManager.IMPORTANCE_NONE)
    }

    private fun manager(context: Context) = context.getSystemService(NotificationManager::class.java)

    private fun channel(m: NotificationManager) {
        if (Build.VERSION.SDK_INT < 26) return
        m.createNotificationChannel(
            NotificationChannel(CHANNEL, "Panel updates", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "When a panel asks you whether to install a critical update"
            }
        )
    }

    private fun builder(context: Context): Notification.Builder {
        val open = PendingIntent.getActivity(
            context, ID, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, CHANNEL) else Notification.Builder(context)
        return b.setSmallIcon(R.drawable.ic_leonida).setContentIntent(open).setVisibility(Notification.VISIBILITY_PRIVATE)
    }

    private fun question(context: Context, ask: JSONObject, problem: String?): Notification {
        val sub = ask.getString("sub")
        val press = { what: String ->
            // The address tells two questions apart, so neither gets the other's answer.
            val i = Intent(context, PanelAnswer::class.java).setAction(what)
                .setData(Uri.fromParts("leonida-panel", sub, ask.getString("id")))
            PendingIntent.getBroadcast(context, ID, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }
        val button = { what: String, name: String ->
            val a = Notification.Action.Builder(null, name, press(what))
            if (Build.VERSION.SDK_INT >= 31) a.setAuthenticationRequired(true)
            a.build()
        }
        val words = problem ?: "Version ${ask.getString("version")} fixes something important. Update the panel now?"
        val b = builder(context)
            .setContentTitle("Critical update for ${ask.getString("panel")}")
            .setContentText(words)
            .setStyle(Notification.BigTextStyle().bigText(words))
            .setOngoing(true)
            .setDeleteIntent(press(BACK))
            .setOnlyAlertOnce(problem != null)
            .setCategory(Notification.CATEGORY_REMINDER)
            .addAction(button(YES, "Update"))
            .addAction(button(NO, "Not now"))
        if (Build.VERSION.SDK_INT >= 36) {
            b.addExtras(android.os.Bundle().apply { putBoolean("android.requestPromotedOngoing", true) })
            b.setShortCriticalText("Update?")
        }
        return b.build()
    }
}

/** Off the main thread, for as long as Android gives it. */
class PanelAnswer : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val sub = intent.data?.schemeSpecificPart ?: return
        val id = intent.data?.fragment ?: return
        val app = context.applicationContext
        if (intent.action == PanelAsk.BACK) return PanelAsk.back(app, sub)
        if (intent.action != PanelAsk.YES && intent.action != PanelAsk.NO) return
        val done = goAsync()
        Thread {
            try { PanelAsk.answer(app, sub, id, intent.action == PanelAsk.YES) } finally { done.finish() }
        }.start()
    }
}

class PanelWatch : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        Thread {
            try { PanelAsk.look(applicationContext) } catch (_: Exception) {}
            jobFinished(params, false)
        }.start()
        return true
    }

    override fun onStopJob(params: JobParameters) = true
}
