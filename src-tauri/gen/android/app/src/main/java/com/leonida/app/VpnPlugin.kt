package com.leonida.app

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import androidx.core.content.FileProvider
import app.tauri.plugin.Channel
import java.io.File
import android.content.Intent
import android.content.Context
import android.net.VpnService
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class StartArgs {
    var name: String = ""
    var mtu: Int = 1500
    var dns: Array<String> = arrayOf()
    var mode: String = "all"
    var apps: Array<String> = arrayOf()
    /** An OpenVPN profile to run, instead of a tunnel for xray. */
    var openvpn: String = ""
    var username: String = ""
    var password: String = ""
    var keyPassword: String = ""
    var timeout: Int = 60
}

@InvokeArg
class WatchArgs {
    lateinit var handler: Channel
}

@InvokeArg
class NotifyArgs {
    var title: String = ""
    var body: String = ""
}

@InvokeArg
class UpdateArgs {
    var url: String = ""
    var version: String = ""
}

@InvokeArg
class InstallArgs {
    var path: String = ""
}

@InvokeArg
class FeelArgs {
    var kind: String = "tick"
}

/** Opens and closes Android's VPN for the Rust side, which runs xray on it. */
@TauriPlugin
class VpnPlugin(private val activity: Activity) : Plugin(activity) {
    @Command
    fun start(invoke: Invoke) {
        // Android asks the user once before an app may make a VPN.
        val ask = VpnService.prepare(activity)
        if (ask != null) {
            startActivityForResult(invoke, ask, "allowed")
            return
        }
        open(invoke)
    }

    @ActivityCallback
    fun allowed(invoke: Invoke, result: ActivityResult) {
        if (result.resultCode == Activity.RESULT_OK) {
            open(invoke)
        } else {
            invoke.reject("Leonida needs your OK to make a VPN")
        }
    }

    /** The page has drawn: the splash screen can go. */
    @Command
    fun ready(invoke: Invoke) {
        // The web view paints a moment after the page says it's ready.
        val content = activity.findViewById<android.view.View>(android.R.id.content)
        content.postDelayed({
            MainActivity.ready = true
            content.invalidate()
        }, 250)
        invoke.resolve()
    }

    /** The apps that can use the internet, with small icons, for the tunnel's app picker. */
    @Command
    fun apps(invoke: Invoke) {
        Thread {
            val pm = activity.packageManager
            val list = app.tauri.plugin.JSArray()
            val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
            pm.queryIntentActivities(launcher, 0)
                .map { it.activityInfo.applicationInfo }
                .distinctBy { it.packageName }
                .filter { it.packageName != activity.packageName }
                .filter {
                    try {
                        pm.getPackageInfo(it.packageName, PackageManager.GET_PERMISSIONS)
                            .requestedPermissions?.contains(Manifest.permission.INTERNET) == true
                    } catch (e: Exception) { false }
                }
                .map { it to pm.getApplicationLabel(it).toString() }
                .sortedBy { it.second.lowercase() }
                .forEach { (info, label) ->
                    list.put(JSObject().put("id", info.packageName).put("name", label).put("icon", icon(pm, info)))
                }
            invoke.resolve(JSObject().put("apps", list))
        }.start()
    }

    private fun icon(pm: PackageManager, info: android.content.pm.ApplicationInfo): String? = try {
        val d = pm.getApplicationIcon(info)
        val bmp = android.graphics.Bitmap.createBitmap(48, 48, android.graphics.Bitmap.Config.ARGB_8888)
        val c = android.graphics.Canvas(bmp)
        d.setBounds(0, 0, 48, 48)
        d.draw(c)
        val out = java.io.ByteArrayOutputStream()
        bmp.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, out)
        android.util.Base64.encodeToString(out.toByteArray(), android.util.Base64.NO_WRAP)
    } catch (e: Exception) { null }

    /** The phone's own address on its hotspot: a private IPv4 on a hotspot-like interface. */
    @Command
    fun hotspot(invoke: Invoke) {
        val found = try {
            java.net.NetworkInterface.getNetworkInterfaces().toList()
                .filter { it.isUp && !it.isLoopback && !it.name.startsWith("tun") && !it.name.startsWith("rmnet") }
                .sortedBy { n -> if (listOf("ap", "swlan", "softap").any { n.name.startsWith(it) }) 0 else 1 }
                .flatMap { n -> n.inetAddresses.toList().map { n.name to it } }
                .firstOrNull { (name, a) ->
                    a is java.net.Inet4Address && a.isSiteLocalAddress &&
                        (listOf("ap", "swlan", "softap").any { name.startsWith(it) } || a.hostAddress?.endsWith(".1") == true)
                }?.second?.hostAddress
        } catch (e: Exception) { null }
        invoke.resolve(JSObject().put("address", found))
    }

    /** Rust hears here when the VPN ends without it asking. */
    @Command
    fun watch(invoke: Invoke) {
        val handler = invoke.parseArgs(WatchArgs::class.java).handler
        LeonidaVpn.onStopped = { why -> handler.send(JSObject().put("why", why)) }
        invoke.resolve()
    }

    /** A notification that the connection ended, which opens Leonida. */
    @Command
    fun notify(invoke: Invoke) {
        val args = invoke.parseArgs(NotifyArgs::class.java)
        val manager = activity.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(
                NotificationChannel("alerts", "Disconnects", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "When the connection ends on its own"
                }
            )
        }
        val open = PendingIntent.getActivity(
            activity, 2, Intent(activity, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(activity, "alerts") else Notification.Builder(activity)
        manager.notify(
            2,
            b.setSmallIcon(R.drawable.ic_leonida)
                .setContentTitle(args.title)
                .setContentText(args.body)
                .setStyle(Notification.BigTextStyle().bigText(args.body))
                .setContentIntent(open)
                .setAutoCancel(true)
                .build()
        )
        invoke.resolve()
    }

    /** Start downloading an update, in its own notification. */
    @Command
    fun updateStart(invoke: Invoke) {
        val args = invoke.parseArgs(UpdateArgs::class.java)
        askToNotify()
        UpdateDownload.start(activity, args.version, args.url)
        invoke.resolve()
    }

    /** Pause the update's download, for as long as it takes to resume it. */
    @Command
    fun updatePause(invoke: Invoke) {
        UpdateDownload.send(activity, UpdateDownload.PAUSE)
        invoke.resolve()
    }

    @Command
    fun updateResume(invoke: Invoke) {
        askToNotify()
        UpdateDownload.resume(activity)
        invoke.resolve()
    }

    /** Where the update's download is, also one started before Leonida last closed. */
    @Command
    fun updateStatus(invoke: Invoke) {
        UpdateDownload.settle(activity)
        val st = UpdateDownload.state(activity)
        val out = JSObject()
        out.put("version", st.version)
        out.put("state", st.state)
        out.put("progress", UpdateDownload.progress(activity).toDouble())
        out.put("path", if (st.state == UpdateDownload.DONE) UpdateDownload.file(activity, st.version).absolutePath else "")
        invoke.resolve(out)
    }

    /** Forget the download, like once it's installed or out of date. */
    @Command
    fun updateClear(invoke: Invoke) {
        UpdateDownload.clear(activity)
        invoke.resolve()
    }

    /**
     * Hands a downloaded update to Android's package installer. Android
     * asks once, then closes Leonida, shows its own Updating screen and
     * opens the new version.
     */
    @Command
    fun install(invoke: Invoke) {
        val path = invoke.parseArgs(InstallArgs::class.java).path
        if (Build.VERSION.SDK_INT >= 26 && !activity.packageManager.canRequestPackageInstalls()) {
            // Android lets each app install others only once allowed to.
            activity.startActivity(
                Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + activity.packageName))
            )
            invoke.reject("Allow Leonida to install apps, then tap Install again")
            return
        }
        Thread {
            try {
                val installer = activity.packageManager.packageInstaller
                val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
                params.setAppPackageName(activity.packageName)
                if (Build.VERSION.SDK_INT >= 31) {
                    params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
                }
                if (Build.VERSION.SDK_INT >= 33) {
                    params.setPackageSource(PackageInstaller.PACKAGE_SOURCE_DOWNLOADED_FILE)
                }
                val file = File(path)
                val id = installer.createSession(params)
                installer.openSession(id).use { session ->
                    file.inputStream().use { input ->
                        session.openWrite("leonida.apk", 0, file.length()).use { out ->
                            input.copyTo(out)
                            session.fsync(out)
                        }
                    }
                    val done = PendingIntent.getBroadcast(
                        activity, id,
                        Intent(activity, UpdateReceiver::class.java),
                        PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                    )
                    session.commit(done.intentSender)
                }
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject("Android couldn't start the update. Try again")
            }
        }.start()
    }

    private fun askToNotify() {
        if (Build.VERSION.SDK_INT >= 33 &&
            activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 41)
        }
    }

    private fun open(invoke: Invoke) {
        val args = invoke.parseArgs(StartArgs::class.java)
        // The service starts on the main thread, so wait for it elsewhere.
        Thread {
            try {
                val fd = if (args.openvpn.isNotEmpty()) {
                    OpenVpn.start(
                        activity.applicationContext,
                        OpenVpn.Args(args.openvpn, args.name, args.username, args.password, args.keyPassword,
                            args.dns.toList(), args.mode, args.apps.toList(), args.timeout)
                    )
                    -1
                } else {
                    LeonidaVpn.open(activity.applicationContext, args.name, args.mtu, args.dns.toList(), args.mode, args.apps.toList())
                }
                invoke.resolve(JSObject().put("fd", fd))
                // The speed and disconnects show as notifications, which
                // Android asks about once.
                activity.runOnUiThread { askToNotify() }
            } catch (e: OpenVpn.NeedsLogin) {
                // The Rust side asks for the login and tries again.
                invoke.reject(e.message, if (e.key) "key" else "login")
            } catch (e: Exception) {
                invoke.reject(e.message ?: "The VPN didn't start")
            }
        }.start()
    }

    private val vibrator: Vibrator by lazy {
        if (Build.VERSION.SDK_INT >= 31) {
            (activity.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as VibratorManager).defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            activity.getSystemService(Context.VIBRATOR_SERVICE) as Vibrator
        }
    }

    /**
     * Haptics from the phone's own motor primitives: short, crisp clicks and
     * thuds rather than a buzz. Older phones get the closest built-in effect.
     */
    @Command
    fun feel(invoke: Invoke) {
        val kind = invoke.parseArgs(FeelArgs::class.java).kind
        invoke.resolve()
        val v = vibrator
        if (!v.hasVibrator()) return
        if (Build.VERSION.SDK_INT >= 30) {
            val thud = if (v.areAllPrimitivesSupported(VibrationEffect.Composition.PRIMITIVE_THUD))
                VibrationEffect.Composition.PRIMITIVE_THUD else VibrationEffect.Composition.PRIMITIVE_CLICK
            val click = VibrationEffect.Composition.PRIMITIVE_CLICK
            val tick = VibrationEffect.Composition.PRIMITIVE_TICK
            if (v.areAllPrimitivesSupported(click, tick)) {
                val comp = VibrationEffect.startComposition()
                when (kind) {
                    "tick" -> comp.addPrimitive(tick, 0.6f)
                    "press" -> comp.addPrimitive(click, 0.35f)
                    "thud" -> comp.addPrimitive(thud, 1f)
                    "success" -> comp.addPrimitive(click, 0.5f).addPrimitive(click, 1f, 70)
                    else -> comp.addPrimitive(thud, 1f).addPrimitive(click, 0.8f, 60).addPrimitive(click, 0.8f, 60)
                }
                v.vibrate(comp.compose())
                return
            }
        }
        if (Build.VERSION.SDK_INT >= 29) {
            v.vibrate(VibrationEffect.createPredefined(when (kind) {
                "tick" -> VibrationEffect.EFFECT_TICK
                "press" -> VibrationEffect.EFFECT_CLICK
                "success" -> VibrationEffect.EFFECT_DOUBLE_CLICK
                else -> VibrationEffect.EFFECT_HEAVY_CLICK
            }))
        }
    }

    @Command
    fun stop(invoke: Invoke) {
        LeonidaVpn.close()
        invoke.resolve()
    }
}
