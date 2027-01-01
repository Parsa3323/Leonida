package com.leonida.app

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.Uri
import android.provider.Settings
import androidx.core.content.FileProvider
import app.tauri.plugin.Channel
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
    /** OpenVPN's apps can change while it's connected. */
    var live: Boolean = false
}

@InvokeArg
class PageArgs {
    var url: String = ""
}

@InvokeArg
class NearArgs {
    var what: String = "state"
}

@InvokeArg
class SaveArgs {
    lateinit var name: String
    lateinit var data: String
}

@InvokeArg
class WatchArgs {
    lateinit var handler: Channel
}

@InvokeArg
class PickArgs {
    var id: String = ""
}

@InvokeArg
class BatteryArgs {
    var on: Boolean = true
}

@InvokeArg
class BlockArgs {
    var on: Boolean = false
    /** Set when connecting to it: blocks from now on. */
    var name: String? = null
}

@InvokeArg
class StopArgs {
    var hold: Boolean = false
}

@InvokeArg
class SilentArgs {
    var on: Boolean = false
}

@InvokeArg
class NotifyArgs {
    var title: String = ""
    var body: String = ""
}

@InvokeArg
class AsksArgs {
    var accounts: String = "[]"
    var asks: String = "[]"
    var dir: String = ""
}

@InvokeArg
class UpdateArgs {
    var url: String = ""
    var version: String = ""
    var critical: Boolean = false
    var delta: String = ""
    var signature: String = ""
    var level: Int = 0
}

@InvokeArg
class InstallArgs {
    var path: String = ""
}

@InvokeArg
class RememberArgs {
    var dir: String = ""
}

@InvokeArg
class FeelArgs {
    var kind: String = "tick"
}

@InvokeArg
class LeoArgs {
    var what: String = ""
    var name: String = ""
    var text: String = ""
}

/** Opens and closes Android's VPN for the Rust side, which runs xray on it. */
@TauriPlugin
class VpnPlugin(private val first: Activity) : Plugin(first) {
    /**
     * The window that's open now. While the VPN keeps Leonida running, closing
     * and opening it makes a new one, but this plugin stays the same.
     */
    private val activity: Activity get() = MainActivity.now?.get() ?: first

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
        val content = activity.findViewById<android.view.View>(android.R.id.content)
        val go = Runnable {
            MainActivity.ready = true
            content.invalidate()
        }
        content.post {
            // The web view paints a moment after the page says it's ready,
            // and tells when. In case it doesn't, a moment is enough.
            MainActivity.now?.get()?.whenPainted(go)
            content.postDelayed(go, 250)
        }
        invoke.resolve()
    }

    /** The shortcut Leonida was opened with, once. */
    @Command
    fun shortcut(invoke: Invoke) {
        val what = MainActivity.shortcut
        MainActivity.shortcut = null
        invoke.resolve(JSObject().put("what", what ?: ""))
    }

    /** The apps that can use the internet, with small icons, for the tunnel's app picker. */
    @Command
    fun apps(invoke: Invoke) {
        Thread {
            val pm = activity.packageManager
            val list = app.tauri.plugin.JSArray()
            val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
            // Names and icons come out of each app's own files, so several at once.
            val pool = java.util.concurrent.Executors.newFixedThreadPool(
                Runtime.getRuntime().availableProcessors().coerceIn(2, 6)
            )
            try {
                pm.queryIntentActivities(launcher, 0)
                    .map { it.activityInfo.applicationInfo }
                    .distinctBy { it.packageName }
                    .filter { it.packageName != activity.packageName }
                    .map { info ->
                        pool.submit(java.util.concurrent.Callable {
                            if (pm.checkPermission(Manifest.permission.INTERNET, info.packageName) != PackageManager.PERMISSION_GRANTED) null
                            else Triple(info.packageName, pm.getApplicationLabel(info).toString(), icon(pm, info))
                        })
                    }
                    .mapNotNull { try { it.get() } catch (e: Exception) { null } }
                    .sortedBy { it.second.lowercase() }
                    .forEach { (id, label, icon) ->
                        list.put(JSObject().put("id", id).put("name", label).put("icon", icon))
                    }
            } finally {
                pool.shutdown()
            }
            invoke.resolve(JSObject().put("apps", list))
        }.start()
    }

    private fun icon(pm: PackageManager, info: android.content.pm.ApplicationInfo): String? = try {
        // Sharp at the size the list shows it.
        val bmp = AppIcon.square(pm, info, 96)
        val out = java.io.ByteArrayOutputStream()
        // Much smaller than a PNG, so the list arrives sooner.
        if (Build.VERSION.SDK_INT >= 30) bmp.compress(android.graphics.Bitmap.CompressFormat.WEBP_LOSSY, 85, out)
        else bmp.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, out)
        android.util.Base64.encodeToString(out.toByteArray(), android.util.Base64.NO_WRAP)
    } catch (e: Exception) { null }

    /** Whether a VPN is on, Leonida's or another, and whether the internet is mobile data. */
    @Command
    fun network(invoke: Invoke) {
        val all = activity.getSystemService(ConnectivityManager::class.java)
        fun on(network: Network?, kind: Int) = all.getNetworkCapabilities(network)?.hasTransport(kind) == true
        @Suppress("DEPRECATION")
        val vpn = all.allNetworks.any { on(it, NetworkCapabilities.TRANSPORT_VPN) }
        val mobile = on(all.activeNetwork, NetworkCapabilities.TRANSPORT_CELLULAR)
        invoke.resolve(JSObject().put("vpn", vpn).put("mobile", mobile))
    }

    /** The VPN's interface, and how many packets went into it and came out. None are counted before Android 12. */
    @Command
    fun tun(invoke: Invoke) {
        val all = activity.getSystemService(ConnectivityManager::class.java)
        @Suppress("DEPRECATION")
        val vpn = all.allNetworks.firstOrNull { all.getNetworkCapabilities(it)?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true }
        val name = vpn?.let { all.getLinkProperties(it)?.interfaceName } ?: return invoke.reject("No VPN")
        val counts = android.os.Build.VERSION.SDK_INT >= 31
        val sent = if (counts) android.net.TrafficStats.getTxPackets(name) else 0
        val got = if (counts) android.net.TrafficStats.getRxPackets(name) else 0
        invoke.resolve(JSObject().put("name", name).put("sent", sent).put("got", got))
    }

    /** The phone's own address on its hotspot: a private IPv4 on a hotspot-like interface. */
    @Command
    fun hotspot(invoke: Invoke) {
        invoke.resolve(JSObject().put("address", LeonidaVpn.hotspot()))
    }

    /** Rust hears here when the VPN ends without it asking. */
    @Command
    fun watch(invoke: Invoke) {
        val handler = invoke.parseArgs(WatchArgs::class.java).handler
        LeonidaVpn.onStopped = { why -> handler.send(JSObject().put("why", why)) }
        LeonidaVpn.onQuick = { dir -> handler.send(JSObject().put("quick", dir)) }
        LeonidaVpn.onSaving = { words -> handler.send(JSObject().put("saving", words)) }
        LeonidaVpn.onStuck = { handler.send(JSObject().put("stuck", true)) }
        Critical.onStage = { handler.send(JSObject().put("critical", true)) }
        LeonidaVpn.onRenew = { handler.send(JSObject().put("renew", true)) }
        LeonidaVpn.onHeld = { on -> handler.send(JSObject().put("held", on)) }
        invoke.resolve()
        if (LeonidaVpn.isHeld()) handler.send(JSObject().put("held", true))
        // Already connected from a widget or the tile before the app opened.
        LeonidaVpn.quickDir()?.let { if (LeonidaVpn.isQuick()) handler.send(JSObject().put("quick", it)) }
    }

    /** Where the last connection is saved, for the widgets and the tile. */
    @Command
    fun remember(invoke: Invoke) {
        LeonidaVpn.remember(activity.applicationContext, invoke.parseArgs(RememberArgs::class.java).dir)
        Outside.changed(activity.applicationContext)
        invoke.resolve()
    }

    private var webView: android.webkit.WebView? = null
    private var scanner: Scanner? = null

    override fun load(webView: android.webkit.WebView) {
        super.load(webView)
        this.webView = webView
    }

    /** Waits for the camera to see a QR code. The page shows the frame and asks for the permission. */
    @Command
    fun scan(invoke: Invoke) {
        activity.runOnUiThread {
            scanner?.cancel()
            val page = webView ?: return@runOnUiThread invoke.reject("Leonida couldn't open the camera")
            val s = Scanner(activity, page, { invoke.resolve(JSObject().put("what", it)) }, { invoke.reject(it) })
            scanner = s
            try { s.start() } catch (_: Exception) { s.cancel() }
        }
    }

    /** A QR code in a picture from the gallery. Nothing picked is an empty answer. */
    @Command
    fun scanImage(invoke: Invoke) {
        val gallery = Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType("image/*")
        // Android 13's own picker needs no permission and shows only pictures.
        val pick = if (Build.VERSION.SDK_INT >= 33) Intent(android.provider.MediaStore.ACTION_PICK_IMAGES).setType("image/*") else gallery
        try {
            startActivityForResult(invoke, pick, "picked")
        } catch (_: android.content.ActivityNotFoundException) {
            try {
                startActivityForResult(invoke, gallery, "picked")
            } catch (_: android.content.ActivityNotFoundException) {
                invoke.reject("There's no gallery to pick from")
            }
        }
    }

    @ActivityCallback
    fun picked(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data?.takeIf { result.resultCode == Activity.RESULT_OK }
            ?: return invoke.resolve(JSObject().put("what", ""))
        Thread { readPicture(activity, uri, { invoke.resolve(JSObject().put("what", it)) }, { invoke.reject(it) }) }.start()
    }

    @Command
    fun scanStop(invoke: Invoke) {
        activity.runOnUiThread {
            scanner?.cancel()
            scanner = null
            invoke.resolve()
        }
    }

    /** The file opened with Leonida from another app, once. */
    @Command
    fun openedFile(invoke: Invoke) {
        val uri = MainActivity.file ?: return invoke.reject("There's no file to open")
        MainActivity.file = null
        Thread {
            try {
                val files = activity.contentResolver
                val name = files.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)
                    ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: uri.lastPathSegment ?: ""
                // Profiles are small. Anything bigger is some other file.
                val most = 8 * 1024 * 1024
                val bytes = java.io.ByteArrayOutputStream()
                (files.openInputStream(uri) ?: throw java.io.IOException()).use { from ->
                    val part = ByteArray(16 * 1024)
                    while (bytes.size() <= most) {
                        val n = from.read(part)
                        if (n < 0) break
                        bytes.write(part, 0, n)
                    }
                }
                if (bytes.size() > most) return@Thread invoke.reject("This file isn't a VPN profile")
                val all = bytes.toByteArray()
                val answer = JSObject().put("name", name)
                // One with a password isn't text, and starts with this.
                if (String(all, 0, minOf(8, all.size), Charsets.ISO_8859_1) == "LEONIDA\u0000") {
                    answer.put("text", "").put("data", android.util.Base64.encodeToString(all, android.util.Base64.NO_WRAP))
                } else {
                    answer.put("text", bytes.toString("UTF-8"))
                }
                invoke.resolve(answer)
            } catch (_: Exception) {
                invoke.reject("Leonida couldn't read this file")
            }
        }.start()
    }

    /** Saves a file to Downloads. Other apps see it only once it's whole. */
    @Command
    fun saveFile(invoke: Invoke) {
        val args = invoke.parseArgs(SaveArgs::class.java)
        if (Build.VERSION.SDK_INT < 29) return invoke.reject("Saving a file needs Android 10 or later")
        Thread {
            val files = activity.contentResolver
            var at: android.net.Uri? = null
            try {
                val about = android.content.ContentValues().apply {
                    put(android.provider.MediaStore.MediaColumns.DISPLAY_NAME, args.name)
                    put(android.provider.MediaStore.MediaColumns.MIME_TYPE, "application/octet-stream")
                    put(android.provider.MediaStore.MediaColumns.IS_PENDING, 1)
                }
                at = files.insert(android.provider.MediaStore.Downloads.EXTERNAL_CONTENT_URI, about) ?: throw java.io.IOException()
                (files.openOutputStream(at) ?: throw java.io.IOException()).use { it.write(android.util.Base64.decode(args.data, android.util.Base64.DEFAULT)) }
                val done = android.content.ContentValues().apply { put(android.provider.MediaStore.MediaColumns.IS_PENDING, 0) }
                if (files.update(at, done, null, null) != 1) throw java.io.IOException()
                val name = files.query(at, arrayOf(android.provider.MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)
                    ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: args.name
                invoke.resolve(JSObject().put("what", name))
            } catch (_: Exception) {
                at?.let { runCatching { files.delete(it, null, null) } }
                invoke.reject("The file couldn't be saved")
            }
        }.start()
    }

    /** The server picked in the app, for the widgets and the tile. */
    @Command
    fun pick(invoke: Invoke) {
        val id = invoke.parseArgs(PickArgs::class.java).id
        val context = activity.applicationContext
        invoke.resolve()
        Thread { Outside.pick(context, id) }.start()
    }

    /** The server picked in the servers widget, or in the app before. */
    @Command
    fun picked(invoke: Invoke) {
        invoke.resolve(JSObject().put("what", Outside.picked(activity.applicationContext)))
    }

    /** The battery saver, on or off. */
    @Command
    fun battery(invoke: Invoke) {
        LeonidaVpn.setBattery(activity.applicationContext, invoke.parseArgs(BatteryArgs::class.java).on)
        invoke.resolve()
    }

    /** Opens a page in the browser, or in the app that's for it. */
    @Command
    fun page(invoke: Invoke) {
        try {
            activity.startActivity(
                Intent(Intent.ACTION_VIEW, Uri.parse(invoke.parseArgs(PageArgs::class.java).url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
            invoke.resolve()
        } catch (e: android.content.ActivityNotFoundException) {
            invoke.reject("No app on this phone can open it")
        }
    }

    /** Bytes Leonida has received and sent since the phone started, for the speed on the connection page. */
    @Command
    fun traffic(invoke: Invoke) {
        val uid = android.os.Process.myUid()
        val down = android.net.TrafficStats.getUidRxBytes(uid)
        val up = android.net.TrafficStats.getUidTxBytes(uid)
        Trail.note(down, up)
        invoke.resolve(JSObject().put("down", down).put("up", up))
    }

    /** The same over the last two minutes, from before the page was there. */
    @Command
    fun trail(invoke: Invoke) {
        // Up to this moment, so the newest lines aren't missing.
        Trail.note()
        val all = app.tauri.plugin.JSArray()
        for ((ago, down, up) in Trail.read()) all.put(JSObject().put("ago", ago).put("down", down).put("up", up))
        invoke.resolve(JSObject().put("notes", all))
    }

    /** Whether apps may use the internet without the VPN, and with a name, connecting to it starts now. */
    @Command
    fun block(invoke: Invoke) {
        val args = invoke.parseArgs(BlockArgs::class.java)
        val context = activity.applicationContext
        LeonidaVpn.setBlock(context, args.on)
        val name = args.name
        // Without Android's OK for a VPN yet, it asks a moment later.
        if (!args.on || name == null || VpnService.prepare(activity) != null) return invoke.resolve()
        Thread {
            try { LeonidaVpn.service(context, name) } catch (_: Exception) {}
            invoke.resolve()
        }.start()
    }

    /** Whether nothing gets through right after connecting, as a page loaded through the server tells. */
    @Command
    fun silent(invoke: Invoke) {
        LeonidaVpn.silent(invoke.parseArgs(SilentArgs::class.java).on)
        invoke.resolve()
    }

    /** A notification that the connection ended, which opens Leonida. */
    @Command
    fun panelAsks(invoke: Invoke) {
        val args = invoke.parseArgs(AsksArgs::class.java)
        val shown = PanelAsk.take(activity.applicationContext, args.accounts, args.asks, args.dir)
        invoke.resolve(JSObject().put("shown", shown))
    }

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
        if (!args.critical) askToNotify()
        UpdateDownload.start(activity.applicationContext, args.version, args.url, args.critical, args.delta, args.signature)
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
        out.put("critical", st.critical)
        out.put("stage", Critical.stage(activity))
        invoke.resolve(out)
    }

    /** How critical the update is, for the widgets and the VPN itself. */
    @Command
    fun updateLevel(invoke: Invoke) {
        val args = invoke.parseArgs(UpdateArgs::class.java)
        Critical.setLevel(activity.applicationContext, args.level, args.version)
        invoke.resolve()
    }

    /** A critical update waits for the person: this is their tap. */
    @Command
    fun updateNow(invoke: Invoke) {
        activity.runOnUiThread {
            try {
                Critical.now(activity)
                invoke.resolve()
            } catch (_: Exception) {
                invoke.reject("Android couldn't start the update. Try again")
            }
        }
    }

    /** Forget the download, like once it's installed or out of date. */
    @Command
    fun updateClear(invoke: Invoke) {
        UpdateDownload.clear(activity)
        invoke.resolve()
    }

    /**
     * Opens a downloaded update in Android's own install screen, which
     * asks, installs it and offers to open the new version.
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
        try {
            // Android's own install screen, the same as opening the APK
            // from Downloads.
            val uri = androidx.core.content.FileProvider.getUriForFile(
                activity, activity.packageName + ".fileprovider", java.io.File(path)
            )
            activity.startActivity(
                Intent(Intent.ACTION_VIEW)
                    .setDataAndType(uri, "application/vnd.android.package-archive")
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            )
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("Android couldn't start the update. Try again")
        }
    }

    /** From Android 17 on, other devices on the Wi-Fi can't be reached, and can't reach Leonida, until the person allows it. */
    private fun mayNear() = Build.VERSION.SDK_INT < 37 || activity.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED

    /** Phones drop broadcasts to save battery. While pairing, they're heard. */
    private val hears by lazy {
        (activity.applicationContext.getSystemService(Context.WIFI_SERVICE) as android.net.wifi.WifiManager).createMulticastLock("leonida-pairing").apply { setReferenceCounted(false) }
    }

    @Command
    fun near(invoke: Invoke) {
        when (invoke.parseArgs(NearArgs::class.java).what) {
            "ask" -> if (!mayNear()) {
                val ask = androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions()
                return startActivityForResult(invoke, ask.createIntent(activity, arrayOf(Manifest.permission.ACCESS_LOCAL_NETWORK)), "nearAnswered")
            }
            "hold" -> try { hears.acquire() } catch (_: RuntimeException) {}
            "drop" -> if (hears.isHeld) hears.release()
            "settings" -> activity.startActivity(Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.fromParts("package", activity.packageName, null)))
        }
        nearAnswered(invoke, null)
    }

    @ActivityCallback
    fun nearAnswered(invoke: Invoke, @Suppress("UNUSED_PARAMETER") result: ActivityResult?) {
        invoke.resolve(JSObject().put("state", if (mayNear()) "on" else "off"))
    }

    private fun askToNotify() {
        if (Build.VERSION.SDK_INT >= 33 &&
            activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 41)
        }
    }

    /** Other apps in the tunnel, while the VPN stays up. */
    @Command
    fun reopen(invoke: Invoke) {
        val args = invoke.parseArgs(StartArgs::class.java)
        Thread {
            try {
                invoke.resolve(JSObject().put("fd", LeonidaVpn.reopen(args.name, args.mtu, args.dns.toList(), args.mode, args.apps.toList())))
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Android didn't change the VPN")
            }
        }.start()
    }

    /** The same for OpenVPN, which keeps running. */
    @Command
    fun change(invoke: Invoke) {
        val args = invoke.parseArgs(StartArgs::class.java)
        Thread {
            try {
                OpenVpn.change(args.mode, args.apps.toList())
                invoke.resolve(JSObject().put("fd", -1))
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Android didn't change the VPN")
            }
        }.start()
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
                            args.dns.toList(), args.mode, args.apps.toList(), args.timeout, args.live)
                    )
                    -1
                } else {
                    LeonidaVpn.open(activity.applicationContext, args.name, args.mtu, args.dns.toList(), args.mode, args.apps.toList(), args.live)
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

    /** LeoShare: whether NFC is here and on, its settings, and what's being shared. */
    @Command
    fun leo(invoke: Invoke) {
        val args = invoke.parseArgs(LeoArgs::class.java)
        try {
            when (args.what) {
                "offer" -> LeoShare.offer(args.name, args.text)
                "stop" -> LeoShare.stop()
                "settings" -> activity.startActivity(Intent(android.provider.Settings.ACTION_NFC_SETTINGS))
                // The picture comes to the page on its own.
                "shot" -> activity.runOnUiThread { MainActivity.now?.get()?.shot() }
                "fast", "calm" -> activity.runOnUiThread { MainActivity.now?.get()?.fast(args.what == "fast") }
            }
            invoke.resolve(JSObject().put("state", LeoShare.state(activity)))
        } catch (_: IllegalArgumentException) {
            invoke.reject("This profile is too long for LeoShare")
        } catch (_: Exception) {
            invoke.reject("NFC didn't start")
        }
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
        // Only asks how long the way here takes.
        if (kind == "none") return
        val v = vibrator
        if (!v.hasVibrator()) return
        if (kind == "leo-stop") return v.cancel()
        // Only test versions ask for it: how smooth it was.
        if (kind.startsWith("leo-note-")) {
            android.util.Log.i("LeoShare", kind.substring(9))
            return
        }
        val click = VibrationEffect.Composition.PRIMITIVE_CLICK
        val tick = VibrationEffect.Composition.PRIMITIVE_TICK
        val rich = Build.VERSION.SDK_INT >= 30 && v.areAllPrimitivesSupported(click, tick)
        if (!rich) {
            // Phones without crisp haptics get plain vibrations instead, and
            // only where they mean something: none for tapping a button, a
            // tiny one for steps like changing tabs, a longer one where the
            // slider commits and a shorter one once connected.
            when (kind) {
                "tap" -> {}
                "thud" -> buzz(longArrayOf(100))
                "success" -> buzz(longArrayOf(60))
                // Two short ones: a tick for every swing would blur together.
                "shake" -> buzz(longArrayOf(35, 90, 35))
                "leo-near", "leo-sent", "leo-land" -> buzz(longArrayOf(25))
                "leo-out" -> buzz(longArrayOf(0, 560, 80, 730, 25))
                "leo-in" -> buzz(longArrayOf(0, 250, 70, 640, 35))
                // Just the wave being let go.
                else -> if (kind.startsWith("leo-out-")) buzz(longArrayOf(0, 620, 80))
                    else if (kind.startsWith("leo-in-")) buzz(longArrayOf(0, 250, 70))
                    else if (!kind.startsWith("leo-")) buzz(longArrayOf(15))
            }
            return
        }
        // A switch: one unbroken low vibration while the knob slides, and a
        // tap as it lands. Off is a touch lighter.
        if (kind == "on" || kind == "off") {
            val k = if (kind == "on") 1f else 0.8f
            if (v.hasAmplitudeControl()) {
                val timings = longArrayOf(60, 8)
                val amps = intArrayOf(8, 115).map { (it * k).toInt() }.toIntArray()
                v.vibrate(VibrationEffect.createWaveform(timings, amps, -1))
            } else {
                v.vibrate(VibrationEffect.startComposition().addPrimitive(tick, 0.6f * k).compose())
            }
            return
        }
        val thud = if (v.areAllPrimitivesSupported(VibrationEffect.Composition.PRIMITIVE_THUD))
            VibrationEffect.Composition.PRIMITIVE_THUD else click
        val comp = VibrationEffect.startComposition()
        // LeoShare. Out: it swells while the card flies up, lands as the wave
        // is let go, and thins out with it. In: a short swell, and the wave.
        // The times are leo-glass.ts's, in ms. With a number after it, that's
        // how much later than asked for it's felt, and the page asks for what
        // follows by itself. Without one it all plays from here.
        if (kind.startsWith("leo-out") || kind.startsWith("leo-in")) {
            val out = kind.startsWith("leo-out")
            val late = kind.substringAfterLast("-").toIntOrNull()
            val lead = late?.coerceIn(0, 200) ?: 45
            val rise = if (out) VibrationEffect.Composition.PRIMITIVE_SLOW_RISE else VibrationEffect.Composition.PRIMITIVE_QUICK_RISE
            // A thud swells before it hits, and the swell before it is over by then.
            val swell = if (thud == click) 0 else 20
            var now = 0
            fun at(ms: Int, what: Int, strength: Float, early: Int = lead) {
                val length = if (Build.VERSION.SDK_INT >= 31) v.getPrimitiveDurations(what)[0].coerceAtLeast(0) else if (what == rise) { if (out) 500 else 150 } else 12
                val wait = (ms - early - now).coerceAtLeast(0)
                comp.addPrimitive(what, strength, wait)
                now += wait + length
            }
            val top = if (out) 680 else 300
            if (v.areAllPrimitivesSupported(rise)) at(if (out) 90 else 60, rise, 0.6f)
            else for (i in 0..5) at(top - 60 * (6 - i), tick, 0.2f + i * 0.1f)
            at(top, thud, 1f, lead + swell)
            val wave = if (out) listOf(130 to 0.6f, 230 to 0.48f, 340 to 0.36f, 460 to 0.26f, 590 to 0.17f, 730 to 0.1f) else listOf(120 to 0.6f, 210 to 0.45f, 320 to 0.32f, 450 to 0.2f)
            for ((ms, strength) in wave) at(top + ms, tick, strength)
            if (late == null) {
                if (out) at(1400, click, 0.55f) else {
                    at(960, click, 0.8f)
                    at(1130, tick, 0.35f)
                }
            }
            v.vibrate(comp.compose())
            return
        }
        when (kind) {
            // The light appears, and gathers.
            "leo-light" -> {
                val grow = VibrationEffect.Composition.PRIMITIVE_SLOW_RISE
                if (!v.areAllPrimitivesSupported(grow)) return
                comp.addPrimitive(grow, 1f)
            }
            "leo-sent" -> comp.addPrimitive(click, 0.55f)
            // The card lands, and settles.
            "leo-land" -> comp.addPrimitive(click, 0.8f).addPrimitive(tick, 0.35f, 150)
            "leo-near" -> comp.addPrimitive(click, 0.7f).addPrimitive(tick, 0.4f, 60)
            "tick", "tap" -> comp.addPrimitive(tick, 0.6f)
            "step" -> comp.addPrimitive(click, 0.6f)
            "press" -> comp.addPrimitive(click, 0.35f)
            "thud" -> comp.addPrimitive(thud, 1f)
            // Connecting or disconnecting failed: a tick at the far end of
            // every swing of the screen, as strong as the swing is wide. The
            // times are the keyframes of `refused` in styles.css, in ms.
            "shake" -> {
                val length = if (Build.VERSION.SDK_INT >= 31) v.getPrimitiveDurations(click)[0].coerceAtLeast(0) else 12
                var now = 0
                for ((at, strength) in listOf(40 to 1f, 105 to 0.85f, 170 to 0.7f, 235 to 0.55f, 300 to 0.4f, 365 to 0.3f)) {
                    val wait = (at - now).coerceAtLeast(0)
                    comp.addPrimitive(click, strength, wait)
                    now += wait + length
                }
            }
            "success" -> comp.addPrimitive(click, 0.5f).addPrimitive(click, 1f, 70)
            else -> comp.addPrimitive(thud, 1f).addPrimitive(click, 0.8f, 60).addPrimitive(click, 0.8f, 60)
        }
        v.vibrate(comp.compose())
    }

    /** A plain vibration: on, off, on... in milliseconds. At half strength, where the phone can. */
    @Suppress("DEPRECATION")
    private fun buzz(pattern: LongArray) {
        val timings = longArrayOf(0) + pattern
        if (Build.VERSION.SDK_INT >= 26 && vibrator.hasAmplitudeControl())
            vibrator.vibrate(VibrationEffect.createWaveform(timings, IntArray(timings.size) { if (it % 2 == 1) 128 else 0 }, -1))
        else if (Build.VERSION.SDK_INT >= 26) vibrator.vibrate(VibrationEffect.createWaveform(timings, -1))
        else vibrator.vibrate(timings, -1)
    }

    @Command
    fun stop(invoke: Invoke) {
        LeonidaVpn.close(invoke.parseArgs(StopArgs::class.java).hold)
        invoke.resolve()
    }
}
