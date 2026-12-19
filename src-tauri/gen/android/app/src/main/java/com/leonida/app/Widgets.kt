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
    if (now == shown) return
    shown = now
    val manager = AppWidgetManager.getInstance(app)
    for ((provider, layout) in listOf(WideWidget::class.java to R.layout.widget_wide, SmallWidget::class.java to R.layout.widget_small, ServersWidget::class.java to R.layout.widget_servers)) {
      val ids = manager.getAppWidgetIds(ComponentName(app, provider))
      if (ids.isNotEmpty()) manager.partiallyUpdateAppWidget(ids, state(app, layout, RemoteViews(app.packageName, layout)))
    }
    // The servers widget marks the server in use.
    val lists = manager.getAppWidgetIds(ComponentName(app, ServersWidget::class.java))
    @Suppress("DEPRECATION")
    if (lists.isNotEmpty()) manager.notifyAppWidgetViewDataChanged(lists, R.id.widget_list)
    try {
      TileService.requestListeningState(app, ComponentName(app, LeonidaTile::class.java))
    } catch (_: Exception) {
      // Not on every phone, and the tile catches up when it's next shown.
    }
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
    }
    if (layout == R.layout.widget_wide) {
      val base = android.os.SystemClock.elapsedRealtime() - (System.currentTimeMillis() - LeonidaVpn.since())
      v.setChronometer(R.id.widget_more_timer, base, null, on)
      if (!on) v.setTextViewText(R.id.widget_more_timer, "Not connected")
      v.setTextViewText(R.id.widget_more_server, if (on) LeonidaVpn.server().ifEmpty { "Leonida" } else LeonidaVpn.lastServer(context).ifEmpty { "None yet" })
      v.setTextViewText(R.id.widget_more_protocol, protocol(LeonidaVpn.lastSaved(context, "protocol")))
    }
    return v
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

  /** The server picked in the servers widget, or else the last one connected to. */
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
    if (intent.action == PICK) {
      // Picking a server only marks it: the button connects to it.
      val id = intent.getStringExtra("id") ?: return
      context.getSharedPreferences("quick", Context.MODE_PRIVATE).edit().putString("picked", id).apply()
      // Only the list changes: the widget itself isn't touched, so its button
      // doesn't animate. The button reads what was picked when it's tapped.
      val manager = AppWidgetManager.getInstance(context)
      val ids = manager.getAppWidgetIds(ComponentName(context, ServersWidget::class.java))
      @Suppress("DEPRECATION")
      manager.notifyAppWidgetViewDataChanged(ids, R.id.widget_list)
      return
    }
    super.onReceive(context, intent)
  }

  companion object {
    const val PICK = "com.leonida.app.PICK"
  }
}

/** The servers in the servers widget's list. */
class ServersList : android.widget.RemoteViewsService() {
  override fun onGetViewFactory(intent: Intent): RemoteViewsFactory = object : RemoteViewsFactory {
    private var list = org.json.JSONArray()
    private var current = ""

    override fun onCreate() {}
    override fun onDestroy() {}

    override fun onDataSetChanged() {
      val dir = LeonidaVpn.quickDir(applicationContext) ?: applicationInfo.dataDir
      list = try { org.json.JSONArray(Native.servers(dir)) } catch (_: Throwable) { org.json.JSONArray() }
      current = Outside.picked(applicationContext)
    }

    override fun getCount() = list.length()

    override fun getViewAt(position: Int): RemoteViews {
      val s = list.optJSONObject(position) ?: return RemoteViews(packageName, R.layout.widget_server_row)
      if (s.has("head")) {
        return RemoteViews(packageName, R.layout.widget_server_head).apply { setTextViewText(R.id.head, s.optString("head")) }
      }
      val id = s.optString("id")
      val v = RemoteViews(packageName, R.layout.widget_server_row)
      v.setTextViewText(R.id.row_name, s.optString("name"))
      v.setTextViewText(R.id.row_protocol, s.optString("protocol"))
      // The same flags as the app, or its globe for a name without one.
      val country = s.optString("country").replace('-', '_')
      val flag = if (country.isEmpty()) 0 else resources.getIdentifier("flag_$country", "drawable", packageName)
      v.setImageViewResource(R.id.row_flag, if (flag != 0) flag else R.drawable.ic_globe)
      v.setInt(R.id.row, "setBackgroundResource", if (id == current) R.drawable.widget_row_on else 0)
      v.setOnClickFillInIntent(R.id.row, Intent().putExtra("id", id))
      return v
    }

    override fun getLoadingView(): RemoteViews? = null
    override fun getViewTypeCount() = 2
    override fun getItemId(position: Int) = position.toLong()
    override fun hasStableIds() = false
  }
}

/** Leonida's Rust side, for the parts of the widgets that read the saved servers. */
object Native {
  init { System.loadLibrary("leonida_lib") }
  external fun servers(dir: String): String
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
