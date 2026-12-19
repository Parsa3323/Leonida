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
 * Both happen right there: connecting starts the last connection again,
 * saved by the app. Leonida opens only before its first connection, or
 * when Android still needs the OK to make a VPN.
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
    for ((provider, layout) in listOf(WideWidget::class.java to R.layout.widget_wide, SmallWidget::class.java to R.layout.widget_small)) {
      val ids = manager.getAppWidgetIds(ComponentName(app, provider))
      if (ids.isNotEmpty()) manager.partiallyUpdateAppWidget(ids, state(app, layout, RemoteViews(app.packageName, layout)))
    }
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
    v.setOnClickPendingIntent(R.id.widget_button, toggle(context, on))
    v.setOnClickPendingIntent(R.id.widget_root, open(context, null))
    if (layout == R.layout.widget_wide) {
      // How long it's been connected, counted by the launcher itself.
      val base = android.os.SystemClock.elapsedRealtime() - (System.currentTimeMillis() - LeonidaVpn.since())
      v.setViewVisibility(R.id.widget_timer, if (on) android.view.View.VISIBLE else android.view.View.GONE)
      v.setChronometer(R.id.widget_timer, base, null, on)
      v.setChronometer(R.id.widget_more_timer, base, null, on)
      if (!on) v.setTextViewText(R.id.widget_more_timer, "Not connected")
      v.setTextViewText(R.id.widget_more_server, if (on) LeonidaVpn.server().ifEmpty { "Leonida" } else LeonidaVpn.lastServer(context).ifEmpty { "None yet" })
      if (!on) v.setTextViewText(R.id.widget_more_speed, "Not connected")
      v.setTextViewText(R.id.widget_title, if (connecting && !on) "Connecting" else context.getString(if (on) R.string.widget_on else R.string.widget_off))
      v.setTextViewText(R.id.widget_detail, if (on) LeonidaVpn.server().ifEmpty { "Leonida" } else if (connecting) "One moment" else context.getString(R.string.widget_tap_to_connect))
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

  /** The speed on tall wide widgets, while connected. */
  fun speed(context: Context, down: String, up: String) {
    val app = context.applicationContext
    val manager = AppWidgetManager.getInstance(app)
    val ids = manager.getAppWidgetIds(ComponentName(app, WideWidget::class.java))
    if (ids.isEmpty()) return
    val v = RemoteViews(app.packageName, R.layout.widget_wide)
    v.setTextViewText(R.id.widget_more_speed, "↓ $down   ↑ $up")
    manager.partiallyUpdateAppWidget(ids, v)
  }

  /** Opens Leonida, with a shortcut for its page to act on. */
  fun open(context: Context, action: String?): PendingIntent {
    val intent = Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (action != null) intent.action = action
    // Connecting from outside: Leonida steps back once it's connected.
    if (action == "com.leonida.app.CONNECT") intent.putExtra(MainActivity.BEHIND, true)
    return PendingIntent.getActivity(context, if (action == null) 10 else 11, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
  }

  /** Disconnects or connects where it is. Opens Leonida only when it has to. */
  fun toggle(context: Context, on: Boolean): PendingIntent =
    if (on) {
      PendingIntent.getService(context, 12, Intent(context, LeonidaVpn::class.java).setAction(LeonidaVpn.DISCONNECT), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    } else if (LeonidaVpn.canQuick(context)) {
      // The service connects, or opens Leonida if it has to.
      val quick = Intent(context, LeonidaVpn::class.java).setAction(LeonidaVpn.QUICK)
      if (Build.VERSION.SDK_INT >= 26) PendingIntent.getForegroundService(context, 13, quick, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
      else PendingIntent.getService(context, 13, quick, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    } else {
      open(context, "com.leonida.app.CONNECT")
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
    if (LeonidaVpn.canQuick(this)) {
      try {
        val quick = Intent(this, LeonidaVpn::class.java).setAction(LeonidaVpn.QUICK)
        if (Build.VERSION.SDK_INT >= 26) startForegroundService(quick) else startService(quick)
        Outside.connecting = true
        show()
        return
      } catch (_: Exception) {
        // Not allowed from here on this phone: Leonida opens to connect.
      }
    }
    val connect = Outside.open(this, "com.leonida.app.CONNECT")
    if (Build.VERSION.SDK_INT >= 34) {
      startActivityAndCollapse(connect)
    } else {
      @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
      startActivityAndCollapse(Intent(this, MainActivity::class.java).setAction("com.leonida.app.CONNECT").putExtra(MainActivity.BEHIND, true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
  }

  companion object {
    /** The tile while the control center shows it. */
    @Volatile var live: LeonidaTile? = null
  }
}
