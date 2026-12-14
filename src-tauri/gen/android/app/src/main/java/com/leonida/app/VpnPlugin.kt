package com.leonida.app

import android.app.Activity
import android.content.Intent
import android.net.VpnService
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

    private fun open(invoke: Invoke) {
        val args = invoke.parseArgs(StartArgs::class.java)
        // The service starts on the main thread, so wait for it elsewhere.
        Thread {
            try {
                val fd = LeonidaVpn.open(activity.applicationContext, args.name, args.mtu, args.dns.toList())
                invoke.resolve(JSObject().put("fd", fd))
            } catch (e: Exception) {
                invoke.reject(e.message ?: "The VPN didn't start")
            }
        }.start()
    }

    @Command
    fun stop(invoke: Invoke) {
        LeonidaVpn.close()
        invoke.resolve()
    }
}
