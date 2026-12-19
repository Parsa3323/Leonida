package com.leonida.app

import android.app.Activity
import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.os.Bundle

/**
 * Nothing of its own: it only shows Android's question to allow a VPN, for
 * the widgets and the tile, and then connects. Leonida itself doesn't open.
 */
class Consent : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val ask = VpnService.prepare(this)
    if (ask == null) connect() else @Suppress("DEPRECATION") startActivityForResult(ask, 1)
  }

  @Deprecated("Deprecated in Java")
  override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
    @Suppress("DEPRECATION")
    super.onActivityResult(requestCode, resultCode, data)
    if (resultCode == RESULT_OK) connect() else finish()
  }

  private fun connect() {
    val quick = Intent(this, LeonidaVpn::class.java).setAction(LeonidaVpn.QUICK)
    intent?.getStringExtra("id")?.let { quick.putExtra("id", it) }
    if (Build.VERSION.SDK_INT >= 26) startForegroundService(quick) else startService(quick)
    finish()
  }
}
