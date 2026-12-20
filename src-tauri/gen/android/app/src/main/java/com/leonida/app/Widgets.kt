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
  fun changed(context: Context) {
    val app = context.applicationContext
    // The tile, if the control center is open right now, changes at once.
    android.os.Handler(android.os.Looper.getMainLooper()).post { LeonidaTile.live?.show() }
    // The same state again is left alone, so the button doesn't redo its animation.
    val on = LeonidaVpn.isOn()
    val now = "${on}${connecting && !on}${LeonidaVpn.server()}${LeonidaVpn.canQuick(app)}"
    mark(app, on)
    if (now == shown) return
    shown = now
    Shortcuts.refresh(app)
    val manager = AppWidgetManager.getInstance(app)
    for ((provider, layout) in listOf(WideWidget::class.java to R.layout.widget_wide, SmallWidget::class.java to R.layout.widget_small, ServersWidget::class.java to R.layout.widget_servers)) {
      val ids = manager.getAppWidgetIds(ComponentName(app, provider))
      if (ids.isNotEmpty()) manager.partiallyUpdateAppWidget(ids, state(app, layout, RemoteViews(app.packageName, layout)))
    }
    try {
      TileService.requestListeningState(app, ComponentName(app, LeonidaTile::class.java))
    } catch (_: Exception) {
      // Not on every phone, and the tile catches up when it's next shown.
    }
  }

  /**
   * Shows another server as picked. The widgets themselves aren't drawn
   * again, so their buttons don't animate.
   */
  private fun mark(app: Context, on: Boolean) {
    val now = "$on ${current(app)}"
    if (now == marked) return
    marked = now
    val manager = AppWidgetManager.getInstance(app)
    val lists = manager.getAppWidgetIds(ComponentName(app, ServersWidget::class.java))
    @Suppress("DEPRECATION")
    if (lists.isNotEmpty()) manager.notifyAppWidgetViewDataChanged(lists, R.id.widget_list)
    val wide = manager.getAppWidgetIds(ComponentName(app, WideWidget::class.java))
    if (wide.isNotEmpty() && !on) manager.partiallyUpdateAppWidget(wide, RemoteViews(app.packageName, R.layout.widget_wide).also { next(app, it) })
  }

  /** The wide widget's details while it's not connected: the server its button connects to. */
  private fun next(context: Context, v: RemoteViews) {
    val id = picked(context)
    val s = if (id.isEmpty()) null else try {
      val list = org.json.JSONArray(Native.servers(LeonidaVpn.quickDir(context) ?: context.applicationInfo.dataDir))
      (0 until list.length()).map { list.getJSONObject(it) }.find { it.optString("id") == id }
    } catch (_: Throwable) { null }
    v.setTextViewText(R.id.widget_more_server, (s?.optString("name") ?: LeonidaVpn.lastServer(context)).ifEmpty { "None yet" })
    v.setTextViewText(R.id.widget_more_protocol, s?.optString("protocol") ?: protocol(LeonidaVpn.lastSaved(context, "protocol")))
  }

  fun views(context: Context, layout: Int): RemoteViews = state(context, layout, RemoteViews(context.packageName, layout))

  private fun state(context: Context, layout: Int, v: RemoteViews): RemoteViews {
    val on = LeonidaVpn.isOn()
    if (on) connecting = false
    v.setDisplayedChild(R.id.widget_button, if (on) 1 else if (connecting) 2 else 0)
    v.setContentDescription(R.id.widget_button, context.getString(if (on) R.string.shortcut_disconnect else R.string.shortcut_connect))
    v.setOnClickPendingIntent(R.id.widget_hit, toggle(context, on))
    // The circle, and a margin around it, connects; the rest of the widget opens Leonida.
    v.setOnClickPendingIntent(R.id.widget_root, open(context, null))
    if (layout != R.layout.widget_small) {
      // How long it's been connected, counted by the launcher itself.
      val base = android.os.SystemClock.elapsedRealtime() - (System.currentTimeMillis() - LeonidaVpn.since())
      v.setViewVisibility(R.id.widget_timer, if (on) android.view.View.VISIBLE else android.view.View.GONE)
      v.setChronometer(R.id.widget_timer, base, null, on)
      v.setTextViewText(R.id.widget_title, if (connecting && !on) "Connecting" else context.getString(if (on) R.string.widget_on else R.string.widget_off))
      v.setTextViewText(R.id.widget_detail, if (on) LeonidaVpn.server().ifEmpty { "Leonida" } else if (connecting) "One moment" else context.getString(R.string.widget_tap_to_connect))
    }
    if (layout == R.layout.widget_servers) {
      v.setRemoteAdapter(R.id.widget_list, Intent(context, ServersList::class.java))
      v.setEmptyView(R.id.widget_list, R.id.widget_empty)
      v.setPendingIntentTemplate(R.id.widget_list, pick(context))
      ping(context, v)
    }
    if (layout == R.layout.widget_wide) {
      val base = android.os.SystemClock.elapsedRealtime() - (System.currentTimeMillis() - LeonidaVpn.since())
      v.setChronometer(R.id.widget_more_timer, base, null, on)
      if (!on) v.setTextViewText(R.id.widget_more_timer, "Not connected")
      if (on) {
        v.setTextViewText(R.id.widget_more_server, LeonidaVpn.server().ifEmpty { "Leonida" })
        v.setTextViewText(R.id.widget_more_protocol, if (OpenVpn.isOn()) "OpenVPN" else protocol(LeonidaVpn.lastSaved(context, "protocol")))
      } else next(context, v)
    }
    return v
  }

  /**
   * The servers widget's ping button. Like in the app, it's greyed out while it's testing and while connected, as
   * the tunnel would answer instead of the servers.
   */
  private fun ping(context: Context, v: RemoteViews) {
    v.setInt(R.id.widget_ping, "setImageAlpha", if (LeonidaVpn.isOn() || connecting || busy) 102 else 255)
    v.setOnClickPendingIntent(R.id.widget_ping, PendingIntent.getBroadcast(context, 21, Intent(context, ServersWidget::class.java).setAction(ServersWidget.TEST),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
  }

  /** Whether the servers widget is testing the servers. */
  @Volatile var busy = false
    private set

  /** Tests the servers for the servers widget. Blocks. */
  fun test(context: Context) {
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

  /** The last times measured, for ten minutes. */
  fun pings(context: Context): org.json.JSONObject {
    val saved = context.getSharedPreferences("quick", Context.MODE_PRIVATE)
    val fresh = System.currentTimeMillis() - saved.getLong("pings_at", 0) in 0..600_000
    return try { org.json.JSONObject(if (fresh) saved.getString("pings", null) ?: "{}" else "{}") } catch (_: Exception) { org.json.JSONObject() }
  }

  /** The servers widget's list and ping button, without its power button, which would animate. */
  private fun redraw(app: Context) {
    val manager = AppWidgetManager.getInstance(app)
    val ids = manager.getAppWidgetIds(ComponentName(app, ServersWidget::class.java))
    if (ids.isEmpty()) return
    manager.partiallyUpdateAppWidget(ids, RemoteViews(app.packageName, R.layout.widget_servers).also { ping(app, it) })
    @Suppress("DEPRECATION")
    manager.notifyAppWidgetViewDataChanged(ids, R.id.widget_list)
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

/** The servers in the servers widget's list. */
class ServersList : android.widget.RemoteViewsService() {
  override fun onGetViewFactory(intent: Intent): RemoteViewsFactory = object : RemoteViewsFactory {
    private var list = org.json.JSONArray()
    private var current = ""
    private var on = false
    private var pings = org.json.JSONObject()
    private var testing = false

    override fun onCreate() {}
    override fun onDestroy() {}

    override fun onDataSetChanged() {
      val dir = LeonidaVpn.quickDir(applicationContext) ?: applicationInfo.dataDir
      list = try { org.json.JSONArray(Native.servers(dir)) } catch (_: Throwable) { org.json.JSONArray() }
      current = Outside.current(applicationContext)
      on = LeonidaVpn.isOn()
      pings = Outside.pings(applicationContext)
      testing = Outside.busy && !on
    }

    override fun getCount() = list.length()

    override fun getViewAt(position: Int): RemoteViews {
      val s = list.optJSONObject(position) ?: return RemoteViews(packageName, R.layout.widget_server_row)
      if (s.has("head")) {
        return RemoteViews(packageName, R.layout.widget_server_head).apply { setTextViewText(R.id.head, s.optString("head")) }
      }
      val id = s.optString("id")
      // While connected, only the server in use isn't greyed out.
      val off = on && id != current
      val v = RemoteViews(packageName, if (off) R.layout.widget_server_row_off else R.layout.widget_server_row)
      v.setTextViewText(R.id.row_name, s.optString("name"))
      // Its time to answer, in the app's colors, or its protocol before a test.
      val ms = pings.optInt(id, Int.MIN_VALUE)
      v.setTextViewText(R.id.row_protocol, when { ms == Int.MIN_VALUE -> s.optString("protocol"); ms < 0 -> "Timeout"; else -> "$ms ms" })
      v.setTextColor(R.id.row_protocol, when { ms == Int.MIN_VALUE -> 0xFF85858B; ms < 0 -> 0xFFE5484D; ms < 300 -> 0xFF4CC38A; else -> 0xFFA1A1A6 }.toInt())
      v.setViewVisibility(R.id.row_protocol, if (testing) android.view.View.GONE else android.view.View.VISIBLE)
      v.setViewVisibility(R.id.row_wait, if (testing) android.view.View.VISIBLE else android.view.View.GONE)
      // The same flags as the app, or its globe for a name without one.
      val country = s.optString("country").replace('-', '_')
      val flag = if (country.isEmpty()) 0 else resources.getIdentifier("flag_$country", "drawable", packageName)
      v.setImageViewResource(R.id.row_flag, if (flag != 0) flag else R.drawable.ic_globe)
      v.setInt(R.id.row, "setBackgroundResource", if (id == current) R.drawable.widget_row_on else 0)
      if (!off) v.setOnClickFillInIntent(R.id.row, Intent().putExtra("id", id))
      return v
    }

    override fun getLoadingView(): RemoteViews? = null
    override fun getViewTypeCount() = 3
    override fun getItemId(position: Int) = position.toLong()
    override fun hasStableIds() = false
  }
}

/** Leonida's Rust side, for the parts of the widgets that read the saved servers. */
object Native {
  init { System.loadLibrary("leonida_lib") }
  external fun servers(dir: String): String
  /** Every server's time to answer, in ms by id, with -1 for no answer. */
  external fun pings(dir: String): String
  /** Stands between a tunnel and OpenVPN. The descriptor for OpenVPN, to close after use, or -1. */
  external fun relay(tun: Int): Int
  /** Another tunnel in place of that one. False when OpenVPN ended. */
  external fun swap(tun: Int): Boolean
  external fun unrelay()
  /** Twice the paired devices using the connection, plus one when it's offered on the hotspot. */
  external fun sharing(): Int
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
    tile.state = if (on || connecting) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
    tile.label = getString(R.string.app_name)
    tile.icon = Icon.createWithResource(this, R.drawable.ic_leonida)
    if (Build.VERSION.SDK_INT >= 29) tile.subtitle = when {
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
