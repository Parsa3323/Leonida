package com.leonida.app

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.drawable.Icon
import android.net.VpnService
import android.os.Build
import android.os.Bundle

/**
 * What holding Leonida's icon offers: the saved servers, which connect with a
 * tap without opening Leonida, and Disconnect while connected. With no
 * servers yet, the ways to add one.
 *
 * Samsung's routines, which Bixby can start, offer the same list. Connect and
 * Disconnect are always at the end of it for them, past what the icon's menu
 * has room for.
 */
object Shortcuts {
  /** Phones show four or five of them. */
  private const val MOST = 5
  private var shown = ""

  /** Brings them up to date, away from the main thread. */
  fun refresh(context: Context) {
    if (Build.VERSION.SDK_INT < 25) return
    val app = context.applicationContext
    Thread {
      try { update(app) } catch (_: Throwable) {
        // They stay as they were, like while Android limits changes.
      }
    }.start()
  }

  private class Item(val id: String, val label: String, val icon: Int, val intent: Intent)

  @Synchronized
  private fun update(context: Context) {
    if (Build.VERSION.SDK_INT < 25) return
    val manager = context.getSystemService(ShortcutManager::class.java) ?: return
    val dir = LeonidaVpn.quickDir(context) ?: context.applicationInfo.dataDir
    val saved = org.json.JSONArray(Native.servers(dir))
    val servers = (0 until saved.length()).map { saved.getJSONObject(it) }.filter { it.has("id") }

    val items = mutableListOf<Item>()
    val always = mutableListOf<Item>()
    if (servers.isEmpty()) {
      items += Item("add", "Add server", R.drawable.ic_add, page(context, "com.leonida.app.ADD"))
      items += Item("scan", "Scan QR code", R.drawable.ic_scan, page(context, "com.leonida.app.SCAN"))
      items += Item("paste", "Paste a link", R.drawable.ic_paste, page(context, "com.leonida.app.PASTE"))
    } else {
      always += Item("connect", context.getString(R.string.shortcut_connect), R.drawable.ic_power,
        Intent(context, Go::class.java).setAction(Go.CONNECT))
      val disconnect = Item("disconnect", context.getString(R.string.shortcut_disconnect), R.drawable.ic_power_off,
        Intent(context, Go::class.java).setAction(Go.DISCONNECT))
      if (LeonidaVpn.isOn()) items += disconnect else always += disconnect
      // The one used last comes first, then the order in the app.
      val last = LeonidaVpn.lastSaved(context, "profile")
      for (s in servers.sortedBy { it.optString("id") != last }) items += server(context, s)
    }
    val most = minOf(MOST, manager.maxShortcutCountPerActivity - always.size)
    val show = items.take(most) + always
    val now = show.joinToString("\n") { "${it.id} ${it.label} ${it.icon}" }

    // One kept on the home screen stops working once its server is gone.
    val ids = servers.map { SERVER + it.optString("id") }.toSet()
    val (kept, gone) = manager.pinnedShortcuts.filter { it.id.startsWith(SERVER) }.partition { it.id in ids }
    gone.filter { it.isEnabled }.map { it.id }.let { if (it.isNotEmpty()) manager.disableShortcuts(it, "This server isn't in Leonida anymore") }
    kept.filter { !it.isEnabled }.map { it.id }.let { if (it.isNotEmpty()) manager.enableShortcuts(it) }

    if (now == shown) return
    val done = manager.setDynamicShortcuts(show.mapIndexed { i, item ->
      ShortcutInfo.Builder(context, item.id)
        .setShortLabel(item.label)
        .setLongLabel(item.label)
        .setIcon(picture(context, item.icon))
        .setIntent(item.intent)
        .setRank(i)
        .build()
    })
    if (done) shown = now
  }

  private const val SERVER = "server:"

  private fun server(context: Context, s: org.json.JSONObject): Item {
    val id = s.optString("id")
    val country = s.optString("country").replace('-', '_')
    val flag = if (country.isEmpty() || country == "null") 0 else context.resources.getIdentifier("flag_$country", "drawable", context.packageName)
    val name = s.optString("name").ifBlank { s.optString("protocol") }.ifBlank { "Server" }
    // OpenVPN may ask for a login, so Leonida itself connects those.
    val intent = if (s.optString("protocol") == "OpenVPN") page(context, "com.leonida.app.CONNECT").putExtra("id", id)
    else Intent(context, Go::class.java).setAction(Go.CONNECT).putExtra("id", id)
    return Item(SERVER + id, name, if (flag != 0) flag else R.drawable.ic_globe, intent)
  }

  private fun page(context: Context, action: String) = Intent(context, MainActivity::class.java).setAction(action)

  /** A sign or a flag in the middle of Leonida's light background. */
  private fun picture(context: Context, id: Int): Icon {
    val dp = context.resources.displayMetrics.density
    val size = (108 * dp).toInt()
    val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = context.getColor(R.color.ic_launcher_background) }
    val adaptive = Build.VERSION.SDK_INT >= 26
    if (adaptive) canvas.drawPaint(paint) else canvas.drawCircle(size / 2f, size / 2f, size / 2f, paint)
    val drawable = context.getDrawable(id) ?: return Icon.createWithBitmap(bitmap)
    // Older phones show the whole picture, newer ones its middle.
    val wide = ((if (adaptive) 38 else 54) * dp).toInt()
    val tall = wide * drawable.intrinsicHeight / drawable.intrinsicWidth
    drawable.setBounds((size - wide) / 2, (size - tall) / 2, (size + wide) / 2, (size + tall) / 2)
    drawable.draw(canvas)
    return if (adaptive) Icon.createWithAdaptiveBitmap(bitmap) else Icon.createWithBitmap(bitmap)
  }
}

/** Nothing of its own: a shortcut opens it to connect or disconnect, and it's gone again. */
class Go : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    // Without a server, the one picked or used last.
    val id = intent?.getStringExtra("id") ?: if (LeonidaVpn.isOn()) null else Outside.picked(this).ifEmpty { null }
    when (intent?.action) {
      DISCONNECT -> if (LeonidaVpn.isOn()) startService(Intent(this, LeonidaVpn::class.java).setAction(LeonidaVpn.DISCONNECT))
      // The server in use already: it stays connected.
      CONNECT -> if (id != null && !LeonidaVpn.isUsing(this, id)) {
        getSharedPreferences("quick", Context.MODE_PRIVATE).edit().putString("picked", id).apply()
        if (VpnService.prepare(this) == null) {
          val quick = Intent(this, LeonidaVpn::class.java).setAction(LeonidaVpn.QUICK).putExtra("id", id)
          if (Build.VERSION.SDK_INT >= 26) startForegroundService(quick) else startService(quick)
        } else {
          // Android's question to allow the VPN first.
          startActivity(Intent(this, Consent::class.java).putExtra("id", id))
        }
      }
    }
    finish()
  }

  companion object {
    const val CONNECT = "com.leonida.app.GO"
    const val DISCONNECT = "com.leonida.app.STOP"
  }
}
