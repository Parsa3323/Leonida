package com.leonida.app

import android.graphics.RenderEffect
import android.graphics.RuntimeShader
import android.os.Build
import android.view.Choreographer
import android.webkit.WebView
import androidx.annotation.RequiresApi
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * LeoShare's wave: light gathers at the top edge and draws what's there to
 * it, then a wave of clear glass runs down and bends the page as it really
 * is. The page moves its cards at the same times, which are in LeoShare.tsx.
 */
@RequiresApi(33)
object LeoWave : Choreographer.FrameCallback {
    private const val SHADER = """
uniform shader page;
uniform float2 size;
uniform float den, pull, glow, r, amp, wide, t;
float lens(float x) { return -x * exp(-x * x) * 2.33; }
float3 sq(float3 v) { return v * v; }
half4 main(float2 c) {
  float2 p = c / den;
  float2 d = p - float2(size.x / den * 0.5, -30.0);
  float L = length(d);
  float2 n = d / max(L, 0.001);
  float a = atan(d.x, d.y);
  float R = r + (6.0 * cos(a * 3.0 + 0.6 * sin(t * 2.0)) + 3.0 * cos(a * 5.0)) * clamp(r / 420.0, 0.0, 1.0);
  float x = (L - R) / wide, x2 = (L - R + wide * 1.9) / (wide * 0.75), x3 = (L - R + wide * 3.4) / (wide * 0.65);
  float bend = amp * (lens(x) - 0.42 * lens(x2) + 0.16 * lens(x3));
  bend += pull * 58.0 * exp(-L / 210.0) * smoothstep(0.0, 150.0, L);
  float2 k = n * float2(1.0 - 0.25 * pull * exp(-L / 200.0), 1.0) * bend * den;
  float2 most = size - 1.0;
  float3 col = float3(
    page.eval(clamp(c + k * 0.93, float2(0.5), most)).r,
    page.eval(clamp(c + k, float2(0.5), most)).g,
    page.eval(clamp(c + k * 1.07, float2(0.5), most)).b);
  float on = clamp(amp / 24.0, 0.0, 1.0);
  float toward = 0.6 + 0.4 * cos(a * 1.5);
  col *= 1.0 - 0.20 * exp(-(x + 0.9) * (x + 0.9) / 0.25) * on;
  float3 e = float3(x - 1.011, x - 1.0, x - 0.989);
  float lead = x2 - 1.0;
  float3 tail = exp(-sq(min(e, float3(0.0))) / 0.5625) * exp(-sq(max(e, float3(0.0))) / 0.01);
  float3 edge = exp(-sq(e) / 0.003);
  float tail2 = exp(-min(lead, 0.0) * min(lead, 0.0) / 0.49) * exp(-max(lead, 0.0) * max(lead, 0.0) / 0.0256);
  col += on * toward * (0.115 * tail + 0.17 * edge + 0.045 * tail2);
  float l = length((p - float2(size.x / den * 0.5, 0.0)) * float2(0.55, 1.0));
  float g = glow * (0.46 * exp(-l * l / 1500.0) + 0.30 * exp(-l / 60.0) + 0.12 * exp(-l / 230.0));
  col = 1.0 - (1.0 - clamp(col, 0.0, 1.0)) * (1.0 - clamp(g, 0.0, 1.0) * float3(1.0, 0.985, 0.965));
  col += (fract(sin(dot(c, float2(12.9898, 78.233))) * 43758.5453) - 0.5) / 255.0;
  return half4(half3(clamp(col, 0.0, 1.0)), 1.0);
}"""

    private var page: WebView? = null
    private var shader: RuntimeShader? = null
    private var kind = ""
    private var since = 0L
    private var began = 0L
    // Where the last part left off, so the next goes on from there.
    private var pull = 0f
    private var glow = 0f
    private var pull0 = 0f
    private var glow0 = 0f

    fun able() = Build.VERSION.SDK_INT >= 33

    /** "near": the phones met. "out" or "in": the card leaves or comes. "off": they came apart. */
    fun play(web: WebView, what: String) {
        val idle = kind == ""
        if (what == "off" && idle) return
        page = web
        kind = what
        since = 0L
        pull0 = pull
        glow0 = glow
        if (idle) {
            began = 0L
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    /** At once, as the window goes. */
    fun end() {
        if (kind == "") return
        kind = ""
        pull = 0f
        glow = 0f
        Choreographer.getInstance().removeFrameCallback(this)
        page?.setRenderEffect(null)
        page = null
    }

    private fun part(t: Float, a: Float, b: Float) = ((t - a) / (b - a)).coerceIn(0f, 1f)
    private fun soft(x: Float) = x * x * x * (x * (x * 6 - 15) + 10)
    private fun mix(a: Float, b: Float, k: Float) = a + (b - a) * k
    private fun spring(t: Float, hz: Float, z: Float): Float {
        if (t <= 0) return 0f
        val w = hz * 2 * PI.toFloat()
        val d = w * sqrt(1 - z * z)
        return 1 - exp(-z * w * t) * (cos(d * t) + z * w / d * sin(d * t))
    }

    override fun doFrame(nanos: Long) {
        val web = page ?: return
        if (kind == "") return
        if (since == 0L) since = nanos
        if (began == 0L) began = nanos
        val t = (nanos - since) / 1e9f
        var r = -60f
        var amp = 0f
        var wide = 80f
        when (kind) {
            "near" -> {
                val k = soft(part(t, 0f, 0.5f))
                pull = mix(pull0, 0.45f, k)
                glow = mix(glow0, 0.55f + 0.05f * sin(t * 4), k)
                // Whoever was there never said they left.
                if (t > 30) return play(web, "off").also { next() }
            }
            "off" -> {
                val k = soft(part(t, 0f, 0.4f))
                pull = mix(pull0, 0f, k)
                glow = mix(glow0, 0f, k)
                if (k >= 1) return end()
            }
            else -> {
                val out = kind == "out"
                val let = if (out) 0.68f else 0.30f
                val lasts = if (out) 1.35f else 1.4f
                val s = t - let
                if (s < 0) {
                    val k = soft(t / let)
                    pull = mix(pull0, 1f, k)
                    glow = mix(glow0, 0.95f, k)
                } else {
                    pull = 1 - if (out) spring(s, 2.1f, 0.5f) else spring(s, 2f, 0.48f)
                    glow = 0.95f * exp(-s * if (out) 3.2f else 2.5f)
                    val w = part(s, 0f, lasts)
                    val high = web.height / web.resources.displayMetrics.density
                    r = -60 + (high + 330) * (1 - (1 - w).pow(1.35f))
                    val fade = part(w, 0.72f, 1f)
                    val rise = 1 - (1 - part(w, 0f, 0.08f)).pow(3)
                    amp = (if (out) mix(27f, 20f, w) else mix(31f, 22f, w)) * rise * (1 - fade * fade * fade)
                    wide = if (out) mix(76f, 104f, w) else mix(82f, 110f, w)
                    if (s > 2.4f) return end()
                }
            }
        }
        try {
            val s = shader ?: RuntimeShader(SHADER).also { shader = it }
            s.setFloatUniform("size", web.width.toFloat(), web.height.toFloat())
            s.setFloatUniform("den", web.resources.displayMetrics.density)
            s.setFloatUniform("pull", pull)
            s.setFloatUniform("glow", glow)
            s.setFloatUniform("r", r)
            s.setFloatUniform("amp", amp)
            s.setFloatUniform("wide", wide)
            s.setFloatUniform("t", (nanos - began) / 1e9f)
            web.setRenderEffect(RenderEffect.createRuntimeShaderEffect(s, "page"))
        } catch (e: Exception) {
            // It goes on without the wave.
            android.util.Log.e("Leonida", "LeoShare's wave: ${e.message}")
            return end()
        }
        next()
    }

    private fun next() = Choreographer.getInstance().postFrameCallback(this)
}
