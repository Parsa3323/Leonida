package com.leonida.app

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.widget.RemoteViews

/**
 * Leonida outside the app: the home screen widgets and the quick settings
 * tile. Each shows whether the VPN is on, and connects or disconnects.
 * Both happen right there, and Leonida never opens: connecting goes to
 * the last server, with the saved settings. Only Android's own question to
 * allow a VPN may show, the first time.
 */
object Outside {
  /** Set while a widget or the tile is connecting, for the spinner. */
  @Volatile var connecting = false
  @Volatile private var shown: String? = null
  /** The server the servers widget marks, and whether the others are greyed out. */
  @Volatile private var marked: String? = null

  /**
   * Brings every widget and the tile up to date. Called when the VPN starts
   * or stops. Only what changed is sent, so the button animates.
   */
  @Synchronized
  fun changed(context: Context) {
    val app = context.applicationContext
    Critical.settled(app)
    // The tile, if the control center is open right now, changes at once.
    android.os.Handler(android.os.Looper.getMainLooper()).post { LeonidaTile.live?.show() }
    // The same state again is left alone, so the button doesn't redo its animation.
    val on = LeonidaVpn.isOn()
    val now = "${on}${connecting && !on}${LeonidaVpn.server()}${LeonidaVpn.canQuick(app)}${Critical.blocks(app)}"
    val list = mark(app, on)
    if (now == shown) {
      if (list) refill(app)
      return
    }
    shown = now
    Shortcuts.refresh(app)
    val manager = AppWidgetManager.getInstance(app)
    for ((provider, layout) in listOf(WideWidget::class.java to R.layout.widget_wide, MediumWidget::class.java to R.layout.widget_medium, SmallWidget::class.java to R.layout.widget_small, ServersWidget::class.java to R.layout.widget_servers)) {
      val ids = manager.getAppWidgetIds(ComponentName(app, provider))
      if (ids.isNotEmpty()) manager.partiallyUpdateAppWidget(ids, state(app, layout, RemoteViews(app.packageName, layout)))
    }
    if (list && Build.VERSION.SDK_INT < 31) refill(app)
    try {
      TileService.requestListeningState(app, ComponentName(app, LeonidaTile::class.java))
    } catch (_: Exception) {
      // Not on every phone, and the tile catches up when it's next shown.
    }
  }

  /**
   * Shows another server as picked in the widgets that name it. Returns whether the
   * servers widget's list has to follow.
   */
  private fun mark(app: Context, on: Boolean): Boolean {
    val now = "$on ${current(app)}"
    if (now == marked) return false
    marked = now
    val manager = AppWidgetManager.getInstance(app)
    if (!on) for ((provider, layout) in listOf(WideWidget::class.java to R.layout.widget_wide, MediumWidget::class.java to R.layout.widget_medium, ServersWidget::class.java to R.layout.widget_servers)) {
      val ids = manager.getAppWidgetIds(ComponentName(app, provider))
      if (ids.isNotEmpty()) manager.partiallyUpdateAppWidget(ids, RemoteViews(app.packageName, layout).also { server(app, it, layout) })
    }
    return true
  }

  /** The servers widget's list alone, as it is now. */
  private fun refill(app: Context) {
    val manager = AppWidgetManager.getInstance(app)
    val ids = manager.getAppWidgetIds(ComponentName(app, ServersWidget::class.java))
    if (ids.isEmpty()) return
    if (Build.VERSION.SDK_INT >= 31) manager.partiallyUpdateAppWidget(ids, RemoteViews(app.packageName, R.layout.widget_servers).also { fill(app, it) })
    else @Suppress("DEPRECATION") manager.notifyAppWidgetViewDataChanged(ids, R.id.widget_list)
  }

  /**
   * Puts the servers into the widget itself. Newer Android versions send a
   * list from a service empty first, and with an older state of the rest of
   * the widget, which flickers. Android takes about 1 MB for a widget, so a
   * very long list is cut there, as Android would.
   */
  @androidx.annotation.RequiresApi(31)
  private fun fill(context: Context, v: RemoteViews) {
    val rows = ServerRows(context).apply { load() }
    fun items(n: Int) = RemoteViews.RemoteCollectionItems.Builder().setHasStableIds(true).setViewTypeCount(3)
      .apply { for (i in 0 until n) addItem(rows.id(i), rows.at(i)) }.build()
    var n = rows.count()
    while (n > 50) {
      val parcel = android.os.Parcel.obtain()
      val size = try { RemoteViews(context.packageName, R.layout.widget_servers).apply { setRemoteAdapter(R.id.widget_list, items(n)) }.writeToParcel(parcel, 0); parcel.dataSize() } finally { parcel.recycle() }
      if (size < 600_000) break
      n = minOf(n - 1, (n * 550_000L / size).toInt()).coerceAtLeast(50)
    }
    v.setRemoteAdapter(R.id.widget_list, items(n))
  }

  /** The server in use, or the one the button connects to: its flag and name, and in the wide widget what else there is to know. */
  private fun server(context: Context, v: RemoteViews, layout: Int) {
    val on = LeonidaVpn.isOn()
    val id = current(context)
    val name = if (on) LeonidaVpn.server() else ""
    var from = ""
    var s: org.json.JSONObject? = null
    try {
      val list = org.json.JSONArray(Native.servers(LeonidaVpn.quickDir(context) ?: context.applicationInfo.dataDir))
      for (i in 0 until list.length()) {
        val row = list.getJSONObject(i)
        if (row.has("head")) { from = row.optString("head"); continue }
        // OpenVPN's connection is only known by its name.
        if (if (on && OpenVpn.isOn()) row.optString("name") == name else row.optString("id") == id) { s = row; break }
      }
    } catch (_: Throwable) {}
    v.setTextViewText(R.id.widget_title, name.ifEmpty { s?.optString("name") ?: LeonidaVpn.lastServer(context) }.ifEmpty { "No server yet" })
    v.setImageViewResource(R.id.widget_flag, if (s == null) R.drawable.ic_leonida else flag(context, s.optString("country")))
    if (layout != R.layout.widget_wide) return
    val ms = pings(context).optInt(s?.optString("id") ?: "", Int.MIN_VALUE)
    v.setTextViewText(R.id.widget_more_latency, ping(ms).ifEmpty { "Not tested" })
    v.setTextColor(R.id.widget_more_latency, if (ms == Int.MIN_VALUE) 0xFFEDEDED.toInt() else color(ms))
    v.setTextViewText(R.id.widget_more_protocol, if (on && OpenVpn.isOn()) "OpenVPN" else s?.optString("protocol")?.ifEmpty { null } ?: protocol(LeonidaVpn.lastSaved(context, "protocol")))
    v.setTextViewText(R.id.widget_more_from, if (s == null) "Unknown" else from.ifEmpty { "Local" })
  }

  /** The same flags as the app, or its globe for a name without one. */
  fun flag(context: Context, country: String): Int {
    val code = country.replace('-', '_')
    val flag = if (code.isEmpty()) 0 else context.resources.getIdentifier("flag_$code", "drawable", context.packageName)
    return if (flag != 0) flag else R.drawable.ic_globe
  }

  /** A server's time to answer in words, or "" before a test, and its color, as in the app. */
  fun ping(ms: Int): String = when { ms == Int.MIN_VALUE -> ""; ms < 0 -> "Timeout"; else -> "$ms ms" }
  fun color(ms: Int): Int = when { ms < 0 -> 0xFFE5484D; ms < 300 -> 0xFF4CC38A; else -> 0xFFA1A1A6 }.toInt()

  fun views(context: Context, layout: Int): RemoteViews = state(context, layout, RemoteViews(context.packageName, layout))

  private fun state(context: Context, layout: Int, v: RemoteViews): RemoteViews {
    val on = LeonidaVpn.isOn()
    if (on) connecting = false
    // Android sends the whole widget again whenever the list changes: a face that stays the same doesn't fade again. Disabled is its connected look.
    v.setBoolean(R.id.widget_face, "setEnabled", !on)
    v.setViewVisibility(R.id.widget_button_wait, if (connecting) android.view.View.VISIBLE else android.view.View.INVISIBLE)
    v.setContentDescription(R.id.widget_button, context.getString(if (on) R.string.shortcut_disconnect else R.string.shortcut_connect))
    // Until a critical update is installed it can't connect, so the button is greyed out.
    val blocked = !on && Critical.blocks(context)
    v.setInt(R.id.widget_face, "setImageAlpha", if (blocked) 102 else 255)
    v.setOnClickPendingIntent(R.id.widget_hit, if (blocked) nothing(context) else toggle(context, on))
    // The circle, and a margin around it, connects; the rest of the widget opens Leonida.
    v.setOnClickPendingIntent(R.id.widget_root, open(context, null))
    if (layout != R.layout.widget_small) {
      // How long it's been connected, counted by the launcher itself.
      val base = android.os.SystemClock.elapsedRealtime() - (System.currentTimeMillis() - LeonidaVpn.since())
      v.setViewVisibility(R.id.widget_timer, if (on) android.view.View.VISIBLE else android.view.View.GONE)
      v.setChronometer(R.id.widget_timer, base, null, on)
      v.setTextViewText(R.id.widget_detail, if (blocked) "Update needed" else if (connecting && !on) "Connecting" else context.getString(if (on) R.string.widget_on else R.string.widget_off))
      server(context, v, layout)
    }
    if (layout == R.layout.widget_servers) {
      if (Build.VERSION.SDK_INT >= 31) fill(context, v)
      else @Suppress("DEPRECATION") v.setRemoteAdapter(R.id.widget_list, Intent(context, ServersList::class.java))
      v.setEmptyView(R.id.widget_list, R.id.widget_empty)
      v.setPendingIntentTemplate(R.id.widget_list, pick(context))
      ping(context, v)
    }
    return v
  }

  /**
   * The servers widget's ping button. Like in the app, it's greyed out while it's testing and while connected, as
   * the tunnel would answer instead of the servers.
   */
  private fun ping(context: Context, v: RemoteViews) {
    v.setInt(R.id.widget_ping, "setImageAlpha", if (LeonidaVpn.isOn() || connecting || busy || Critical.quarantined(context)) 102 else 255)
    v.setOnClickPendingIntent(R.id.widget_ping, PendingIntent.getBroadcast(context, 21, Intent(context, ServersWidget::class.java).setAction(ServersWidget.TEST),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
  }

  private fun nothing(context: Context) = PendingIntent.getBroadcast(context, 22, Intent(context, Installed::class.java).setAction(Critical.NOTHING),
    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

  /** Whether the servers widget is testing the servers. */
  @Volatile var busy = false
    private set

  /** Tests the servers for the servers widget. Blocks. */
  fun test(context: Context) {
    if (Critical.quarantined(context)) return
    synchronized(this) {
      if (busy || LeonidaVpn.isOn()) return
      busy = true
    }
    val app = context.applicationContext
    try {
      redraw(app)
      val found = Native.pings(LeonidaVpn.quickDir(app) ?: app.applicationInfo.dataDir)
      // Connecting meanwhile makes the times wrong.
      if (!LeonidaVpn.isOn()) app.getSharedPreferences("quick", Context.MODE_PRIVATE).edit()
        .putString("pings", found).putLong("pings_at", System.currentTimeMillis()).apply()
    } catch (_: Throwable) {
      // The list stays as it was.
    } finally {
      busy = false
      redraw(app)
    }
  }

  /** The last times measured, however old, to sort by. */
  fun lastPings(context: Context): org.json.JSONObject =
    try { org.json.JSONObject(context.getSharedPreferences("quick", Context.MODE_PRIVATE).getString("pings", null) ?: "{}") } catch (_: Exception) { org.json.JSONObject() }

  /** The last times measured, for ten minutes. */
  fun pings(context: Context): org.json.JSONObject {
    val saved = context.getSharedPreferences("quick", Context.MODE_PRIVATE)
    val fresh = System.currentTimeMillis() - saved.getLong("pings_at", 0) in 0..600_000
    return try { org.json.JSONObject(if (fresh) saved.getString("pings", null) ?: "{}" else "{}") } catch (_: Exception) { org.json.JSONObject() }
  }

  /** The servers widget's list and ping button, without its power button, which would animate. */
  @Synchronized
  private fun redraw(app: Context) {
    val manager = AppWidgetManager.getInstance(app)
    val ids = manager.getAppWidgetIds(ComponentName(app, ServersWidget::class.java))
    val wide = manager.getAppWidgetIds(ComponentName(app, WideWidget::class.java))
    if (wide.isNotEmpty() && !busy) manager.partiallyUpdateAppWidget(wide, RemoteViews(app.packageName, R.layout.widget_wide).also { server(app, it, R.layout.widget_wide) })
    if (ids.isEmpty()) return
    manager.partiallyUpdateAppWidget(ids, RemoteViews(app.packageName, R.layout.widget_servers).also {
      ping(app, it)
      if (Build.VERSION.SDK_INT >= 31) fill(app, it)
    })
    if (Build.VERSION.SDK_INT < 31) refill(app)
  }

  /** The wide widget, its details shown when it's tall enough for them. */
  fun full(context: Context, manager: AppWidgetManager, id: Int) {
    val v = views(context, R.layout.widget_wide)
    val tall = manager.getAppWidgetOptions(id).getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 0) >= 120
    v.setViewVisibility(R.id.widget_more, if (tall) android.view.View.VISIBLE else android.view.View.GONE)
    manager.updateAppWidget(id, v)
  }

  fun protocol(p: String) = when (p) { "" -> "Unknown"; "ss" -> "Shadowsocks"; "wireguard" -> "WireGuard"; "openvpn" -> "OpenVPN"; else -> p.uppercase() }

  /** What tapping a server in the servers widget does: picks it, with its id filled in. */
  private fun pick(context: Context): PendingIntent =
    PendingIntent.getBroadcast(context, 16, Intent(context, ServersWidget::class.java).setAction(ServersWidget.PICK),
      PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

  /** Picks the server to connect to next, here and in the app. */
  fun pick(context: Context, id: String) {
    context.getSharedPreferences("quick", Context.MODE_PRIVATE).edit().putString("picked", id).apply()
    changed(context)
  }

  /** The server in use, or the one picked while not connected. */
  fun current(context: Context): String =
    if (LeonidaVpn.isOn() && !OpenVpn.isOn()) LeonidaVpn.lastSaved(context, "profile") else picked(context)

  /** The server picked in the app or in the servers widget, or else the last one connected to. */
  fun picked(context: Context): String =
    context.getSharedPreferences("quick", Context.MODE_PRIVATE).getString("picked", null)
      ?: LeonidaVpn.lastSaved(context, "profile")

  /** Opens Leonida, with a shortcut for its page to act on. */
  fun open(context: Context, action: String?): PendingIntent {
    val intent = Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (action != null) intent.action = action
    // Connecting from outside: Leonida steps back once it's connected.
    if (action == "com.leonida.app.CONNECT") intent.putExtra(MainActivity.BEHIND, true)
    return PendingIntent.getActivity(context, if (action == null) 10 else 11, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
  }

  /** Disconnects, or connects to the server `id` (the last one if empty), right where it is. */
  fun toggle(context: Context, on: Boolean, id: String = ""): PendingIntent =
    if (on) {
      PendingIntent.getService(context, 12, Intent(context, LeonidaVpn::class.java).setAction(LeonidaVpn.DISCONNECT), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    } else if (LeonidaVpn.canQuick(context)) {
      val quick = Intent(context, LeonidaVpn::class.java).setAction(LeonidaVpn.QUICK).apply { if (id.isNotEmpty()) putExtra("id", id) }
      if (Build.VERSION.SDK_INT >= 26) PendingIntent.getForegroundService(context, if (id.isEmpty()) 13 else 19, quick, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
      else PendingIntent.getService(context, if (id.isEmpty()) 13 else 19, quick, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    } else {
      // Only Android's question to allow the VPN, then it connects.
      PendingIntent.getActivity(context, if (id.isEmpty()) 14 else 20, Intent(context, Consent::class.java).apply { if (id.isNotEmpty()) putExtra("id", id) }.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }
}

/** The wide widget: connected or not, the server, and a button. */
class WideWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    for (id in ids) Outside.full(context, manager, id)
  }

  override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: android.os.Bundle) {
    Outside.full(context, manager, id)
  }
}

/** The middle widget: the server, its state and the button, on a square. */
class MediumWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    manager.updateAppWidget(ids, Outside.views(context, R.layout.widget_medium))
  }
}

/** The servers widget: the connection, and the saved servers to pick from. */
class ServersWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    manager.updateAppWidget(ids, Outside.views(context, R.layout.widget_servers))
  }

  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action == TEST) {
      val done = goAsync()
      Thread { try { Outside.test(context) } finally { done.finish() } }.start()
      return
    }
    if (intent.action == PICK) {
      // Picking a server only marks it: the button connects to it. As in the
      // app, it can't change while connected.
      val id = intent.getStringExtra("id") ?: return
      if (!LeonidaVpn.isOn()) Outside.pick(context, id)
      return
    }
    super.onReceive(context, intent)
  }

  companion object {
    const val PICK = "com.leonida.app.PICK"
    const val TEST = "com.leonida.app.TEST"
  }
}

/** The servers in the servers widget's list, each as a row. */
class ServerRows(private val context: Context) {
  private var list = org.json.JSONArray()
  private var current = ""
  private var on = false
  private var pings = org.json.JSONObject()
  private var testing = false

  fun load() {
    val dir = LeonidaVpn.quickDir(context) ?: context.applicationInfo.dataDir
    list = try { org.json.JSONArray(Native.servers(dir)) } catch (_: Throwable) { org.json.JSONArray() }
    current = Outside.current(context)
    on = LeonidaVpn.isOn()
    pings = Outside.pings(context)
    testing = Outside.busy && !on
    // As in the app: by the last test, however old, and only once a test is
    // over, so rows don't move while it runs.
    val times = Outside.lastPings(context)
    if (times.length() > 0 && try { Native.sorts(dir) } catch (_: Throwable) { false }) {
      val rows = (0 until list.length()).map { list.getJSONObject(it) }
      // Only there while the sorting is set to Intelligent.
      val ranks = try { org.json.JSONObject(java.io.File(dir, "ranks.json").readText()) } catch (_: Exception) { null }
      list = if (ranks != null) org.json.JSONArray(rows.sortedByDescending { ranks.optDouble(it.optString("id"), -1.0) })
      else org.json.JSONArray(rows.sortedBy { rank(times.optInt(it.optString("id"), Int.MIN_VALUE)) })
    }
  }

  /** The fastest first, then the ones not tested, then the ones that didn't answer. */
  private fun rank(ms: Int): Int = if (ms >= 0) ms else if (ms == Int.MIN_VALUE) Int.MAX_VALUE - 1 else Int.MAX_VALUE

  fun count() = list.length()

  /** The same for the same server each time, so its row stays as it is. */
  fun id(position: Int): Long {
    val s = list.optJSONObject(position) ?: return position.toLong()
    val name = if (s.has("head")) "head ${s.optString("head")} $position" else s.optString("id")
    return java.util.UUID.nameUUIDFromBytes(name.toByteArray()).mostSignificantBits
  }

  fun at(position: Int): RemoteViews {
    val s = list.optJSONObject(position) ?: return RemoteViews(context.packageName, R.layout.widget_server_row)
    if (s.has("head")) {
      return RemoteViews(context.packageName, R.layout.widget_server_head).apply { setTextViewText(R.id.head, s.optString("head")) }
    }
    val id = s.optString("id")
    // While connected, only the server in use isn't greyed out.
    val off = on && id != current
    val v = RemoteViews(context.packageName, if (off) R.layout.widget_server_row_off else R.layout.widget_server_row)
    v.setTextViewText(R.id.row_name, s.optString("name"))
    v.setTextViewText(R.id.row_protocol, s.optString("protocol"))
    val ms = pings.optInt(id, Int.MIN_VALUE)
    v.setTextViewText(R.id.row_ping, Outside.ping(ms))
    v.setTextColor(R.id.row_ping, Outside.color(ms))
    v.setViewVisibility(R.id.row_ping, if (testing) android.view.View.GONE else android.view.View.VISIBLE)
    v.setViewVisibility(R.id.row_wait, if (testing) android.view.View.VISIBLE else android.view.View.GONE)
    v.setImageViewResource(R.id.row_flag, Outside.flag(context, s.optString("country")))
    v.setInt(R.id.row, "setBackgroundResource", if (id == current) R.drawable.widget_row_on else 0)
    if (!off) v.setOnClickFillInIntent(R.id.row, Intent().putExtra("id", id))
    return v
  }
}

/** The servers widget's list before Android 12, which asks for its rows. */
class ServersList : android.widget.RemoteViewsService() {
  override fun onGetViewFactory(intent: Intent): RemoteViewsFactory = object : RemoteViewsFactory {
    private val rows = ServerRows(applicationContext)

    override fun onCreate() {}
    override fun onDestroy() {}
    override fun onDataSetChanged() = rows.load()
    override fun getCount() = rows.count()
    override fun getViewAt(position: Int) = rows.at(position)
    override fun getLoadingView(): RemoteViews? = null
    override fun getViewTypeCount() = 3
    override fun getItemId(position: Int) = rows.id(position)
    override fun hasStableIds() = true
  }
}

/** Leonida's Rust side, for the parts of the widgets that read the saved servers. */
object Native {
  init { System.loadLibrary("leonida_lib") }
  external fun servers(dir: String): String
  /** Every server's time to answer, in ms by id, with -1 for no answer. */
  external fun pings(dir: String): String
  /** Whether Settings says to put the fastest servers first. */
  external fun sorts(dir: String): Boolean
  /** Stands between a tunnel and OpenVPN or xray. The descriptor for that, to close after use, or -1. */
  external fun relay(tun: Int): Int
  /** Another tunnel in place of that one. False when what used it ended. */
  external fun swap(tun: Int): Boolean
  external fun unrelay()
  /** Makes the new APK at `out` of the installed one and a small update. Blocks. */
  external fun patch(old: String, delta: String, signature: String, out: String, temp: String): Boolean
  /** Twice the paired devices using the connection, plus one when it's offered on the hotspot. */
  external fun sharing(): Int
  /** Whether the connection uses Wi-Fi and mobile data together. */
  external fun both(): Boolean
  /** Wi-Fi (0) or mobile data (1) by Android's handle of it, or 0 when it's gone. */
  external fun network(which: Int, handle: Long)
  /** What Leonida runs for the widgets' connection itself: false ends it, true is for another network. */
  external fun way(on: Boolean)
}

/** The small widget: one button. */
class SmallWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    manager.updateAppWidget(ids, Outside.views(context, R.layout.widget_small))
  }
}

/** The quick settings tile: on while connected, and a tap toggles it. */
class LeonidaTile : TileService() {
  override fun onStartListening() {
    super.onStartListening()
    live = this
    show()
  }

  override fun onStopListening() {
    if (live === this) live = null
    super.onStopListening()
  }

  fun show() {
    val tile = qsTile ?: return
    val on = LeonidaVpn.isOn()
    val connecting = Outside.connecting && !on
    val blocked = !on && Critical.blocks(this)
    tile.state = if (blocked) Tile.STATE_UNAVAILABLE else if (on || connecting) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
    tile.label = getString(R.string.app_name)
    tile.icon = Icon.createWithResource(this, R.drawable.ic_leonida)
    if (Build.VERSION.SDK_INT >= 29) tile.subtitle = when {
      blocked -> "Update needed"
      on -> getString(R.string.widget_on)
      connecting -> "Connecting"
      else -> getString(R.string.tile_off)
    }
    tile.updateTile()
  }

  override fun onClick() {
    super.onClick()
    if (LeonidaVpn.isOn()) {
      startService(Intent(this, LeonidaVpn::class.java).setAction(LeonidaVpn.DISCONNECT))
      // Shown as off straight away, not when the panel is next opened.
      qsTile?.apply {
        state = Tile.STATE_INACTIVE
        if (Build.VERSION.SDK_INT >= 29) subtitle = getString(R.string.tile_off)
        updateTile()
      }
      return
    }
    if (Critical.blocks(this)) return show()
    val quick = Intent(this, LeonidaVpn::class.java).setAction(LeonidaVpn.QUICK)
    if (LeonidaVpn.canQuick(this)) {
      try {
        if (Build.VERSION.SDK_INT >= 26) startForegroundService(quick) else startService(quick)
        Outside.connecting = true
        show()
        return
      } catch (_: Exception) {
        // Not allowed from here on this phone: the question below starts it instead.
      }
    }
    val consent = Intent(this, Consent::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (Build.VERSION.SDK_INT >= 34) {
      startActivityAndCollapse(PendingIntent.getActivity(this, 15, consent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
    } else {
      @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
      startActivityAndCollapse(consent)
    }
  }

  companion object {
    /** The tile while the control center shows it. */
    @Volatile var live: LeonidaTile? = null
  }
}
