package com.leonida.app

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build

/**
 * Wi-Fi and mobile data up at the same time, for as long as a connection uses
 * both. Android turns mobile data off on Wi-Fi unless an app asks for it.
 */
object Both {
    private val asked = mutableListOf<ConnectivityManager.NetworkCallback>()

    @Synchronized
    fun start(context: Context) {
        stop(context)
        if (!try { Native.both() } catch (_: Throwable) { false }) return
        val manager = context.getSystemService(ConnectivityManager::class.java)
        val request = { NetworkRequest.Builder().addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) }
        val home = request().addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET).build()
        val mobile = request().addTransportType(NetworkCapabilities.TRANSPORT_CELLULAR).apply {
            // Abroad it can cost a lot.
            if (Build.VERSION.SDK_INT >= 28) addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_ROAMING)
        }.build()
        try {
            Handles(0).let { asked += it; manager.registerNetworkCallback(home, it) }
            Handles(1).let { asked += it; manager.requestNetwork(mobile, it) }
        } catch (_: RuntimeException) {
            // Everything goes over the network the phone uses, as usual.
            stop(context)
        }
    }

    @Synchronized
    fun stop(context: Context) {
        val manager = context.getSystemService(ConnectivityManager::class.java)
        for (one in asked) try { manager.unregisterNetworkCallback(one) } catch (_: RuntimeException) {}
        if (asked.isNotEmpty()) for (which in 0..1) Native.network(which, 0)
        asked.clear()
    }

    private class Handles(private val which: Int) : ConnectivityManager.NetworkCallback() {
        private var now: Network? = null

        override fun onAvailable(network: Network) = synchronized(Both) {
            // One from before a stop has nothing to say anymore.
            if (this !in asked) return@synchronized
            now = network
            Native.network(which, network.networkHandle)
        }

        override fun onLost(network: Network) = synchronized(Both) {
            if (this !in asked || now != network) return@synchronized
            now = null
            Native.network(which, 0)
        }
    }
}
