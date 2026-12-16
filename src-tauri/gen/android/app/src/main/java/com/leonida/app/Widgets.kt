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
 * Disconnecting happens right there. Connecting opens Leonida, which
 * connects to the server picked in it.
 */
object Outside {
  /** Brings every widget and the tile up to date. Called when the VPN starts or stops. */
  fun changed(context: Context) {
    val app = context.applicationContext
    val manager = AppWidgetManager.getInstance(app)
    for ((provider, layout) in listOf(WideWidget::class.java to R.layout.widget_wide, SmallWidget::class.java to R.layout.widget_small)) {
      val ids = manager.getAppWidgetIds(ComponentName(app, provider))
      if (ids.isNotEmpty()) manager.updateAppWidget(ids, views(app, layout))
    }
    try {
      TileService.requestListeningState(app, ComponentName(app, LeonidaTile::class.java))
    } catch (_: Exception) {
      // Not on every phone, and the tile catches up when it's next shown.
    }
  }

  fun views(context: Context, layout: Int): RemoteViews {
    val on = LeonidaVpn.isOn()
    val v = RemoteViews(context.packageName, layout)
    v.setInt(R.id.widget_button, "setBackgroundResource", if (on) R.drawable.widget_on else R.drawable.widget_off)
    v.setImageViewResource(R.id.widget_button, if (on) R.drawable.ic_power_off else R.drawable.ic_power)
    v.setInt(R.id.widget_button, "setColorFilter", if (on) 0xFF0E0E0F.toInt() else 0xFFEDEDED.toInt())
    v.setContentDescription(R.id.widget_button, context.getString(if (on) R.string.shortcut_disconnect else R.string.shortcut_connect))
    v.setOnClickPendingIntent(R.id.widget_button, toggle(context, on))
    v.setOnClickPendingIntent(R.id.widget_root, open(context, null))
    if (layout == R.layout.widget_wide) {
      v.setTextViewText(R.id.widget_title, context.getString(if (on) R.string.widget_on else R.string.widget_off))
      v.setTextViewText(R.id.widget_detail, if (on) LeonidaVpn.server().ifEmpty { "Leonida" } else context.getString(R.string.widget_tap_to_connect))
    }
    return v
  }

  /** Opens Leonida, with a shortcut for its page to act on. */
  fun open(context: Context, action: String?): PendingIntent {
    val intent = Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (action != null) intent.action = action
    return PendingIntent.getActivity(context, if (action == null) 10 else 11, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
  }

  /** Disconnects where it is, or opens Leonida to connect. */
  fun toggle(context: Context, on: Boolean): PendingIntent =
    if (on) {
      PendingIntent.getService(context, 12, Intent(context, LeonidaVpn::class.java).setAction(LeonidaVpn.DISCONNECT), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    } else {
      open(context, "com.leonida.app.CONNECT")
    }
}

/** The wide widget: connected or not, the server, and a button. */
class WideWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    manager.updateAppWidget(ids, Outside.views(context, R.layout.widget_wide))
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
    val tile = qsTile ?: return
    val on = LeonidaVpn.isOn()
    tile.state = if (on) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
    tile.label = getString(R.string.app_name)
    tile.icon = Icon.createWithResource(this, R.drawable.ic_leonida)
    if (Build.VERSION.SDK_INT >= 29) tile.subtitle = if (on) LeonidaVpn.server().ifEmpty { getString(R.string.widget_on) } else getString(R.string.tile_off)
    tile.updateTile()
  }

  override fun onClick() {
    super.onClick()
    if (LeonidaVpn.isOn()) {
      startService(Intent(this, LeonidaVpn::class.java).setAction(LeonidaVpn.DISCONNECT))
      return
    }
    val connect = Outside.open(this, "com.leonida.app.CONNECT")
    if (Build.VERSION.SDK_INT >= 34) {
      startActivityAndCollapse(connect)
    } else {
      @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
      startActivityAndCollapse(Intent(this, MainActivity::class.java).setAction("com.leonida.app.CONNECT").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
  }
}
