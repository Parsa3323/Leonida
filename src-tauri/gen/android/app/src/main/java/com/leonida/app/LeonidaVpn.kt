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
import android.os.ParcelFileDescriptor
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

/**
 * The VPN itself. It sends every app's traffic into a tunnel that xray reads,
 * except Leonida's own, so xray reaches the server directly.
 */
class LeonidaVpn : VpnService() {
    private var tunnel: ParcelFileDescriptor? = null

    override fun onCreate() {
        super.onCreate()
        running = this
        waiting?.complete(this)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        showNotification(intent?.getStringExtra("name") ?: "")
        return START_NOT_STICKY
    }

    private fun showNotification(name: String) {
        val manager = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(
                NotificationChannel(CHANNEL, "Connection", NotificationManager.IMPORTANCE_LOW)
            )
        }
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        val notification = builder
            .setSmallIcon(R.drawable.ic_vpn)
            .setContentTitle("Connected")
            .setContentText(if (name.isEmpty()) "Leonida" else name)
            .setContentIntent(open)
            .setOngoing(true)
            .build()
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(1, notification)
        }
    }

    private fun establish(name: String, mtu: Int, dns: List<String>): Int {
        tunnel?.close()
        val b = Builder()
            .setSession(name.ifEmpty { "Leonida" })
            .setMtu(mtu)
            .addAddress("172.19.83.2", 30)
            .addRoute("0.0.0.0", 0)
            .addAddress("fdfe:4c45:4f4e::2", 126)
            .addRoute("::", 0)
            .addDisallowedApplication(packageName)
            .setBlocking(false)
        for (d in dns) b.addDnsServer(d)
        if (dns.isEmpty()) b.addDnsServer("1.1.1.1")
        if (Build.VERSION.SDK_INT >= 29) b.setMetered(false)
        val pfd = b.establish() ?: throw IllegalStateException("Leonida needs your OK to make a VPN")
        tunnel = pfd
        return pfd.fd
    }

    private fun shut() {
        tunnel?.close()
        tunnel = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onRevoke() {
        shut()
    }

    override fun onDestroy() {
        tunnel?.close()
        tunnel = null
        if (running === this) running = null
        super.onDestroy()
    }

    companion object {
        private const val CHANNEL = "connection"

        @Volatile private var running: LeonidaVpn? = null
        @Volatile private var waiting: CompletableFuture<LeonidaVpn>? = null

        /** Starts the service if needed and opens the tunnel. Returns its descriptor. */
        fun open(context: Context, name: String, mtu: Int, dns: List<String>): Int {
            val future = CompletableFuture<LeonidaVpn>()
            running?.let { future.complete(it) }
            waiting = future
            val intent = Intent(context, LeonidaVpn::class.java).putExtra("name", name)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(intent) else context.startService(intent)
            val service = future.get(5, TimeUnit.SECONDS)
            waiting = null
            return service.establish(name, mtu, dns)
        }

        fun close() {
            running?.shut()
        }
    }
}
