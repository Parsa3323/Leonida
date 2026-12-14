package com.leonida.app

import android.app.Activity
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
