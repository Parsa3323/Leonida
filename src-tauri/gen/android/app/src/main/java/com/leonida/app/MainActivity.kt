package com.leonida.app

import android.os.Bundle
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun attachBaseContext(base: android.content.Context) {
    // The web view takes a moment to load. That starts here, next to the rest
    // of the start, instead of after it.
    Thread {
      try { android.webkit.WebSettings.getDefaultUserAgent(base.applicationContext ?: base) } catch (_: Throwable) {}
    }.start()
    super.attachBaseContext(base)
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    // Leonida is always dark, so its bars are too, also on a light phone.
    val dark = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
    enableEdgeToEdge(dark, dark)
    now = java.lang.ref.WeakReference(this)
    super.onCreate(savedInstanceState)
    if (savedInstanceState == null) takeShortcut(intent)
    // The page draws under the status and navigation bars and keeps clear of
    // them itself. The keyboard is different: the page shrinks above it, so
    // a dialog being typed into moves up instead of being covered.
    val content = findViewById<android.view.View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val keyboard = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
      view.setPadding(0, 0, 0, keyboard)
      if (keyboard == 0) return@setOnApplyWindowInsetsListener insets
      // The page already ends above the keyboard. Newer web views make room
      // for it themselves too, so they aren't told about it.
      val none = androidx.core.graphics.Insets.NONE
      val bars = WindowInsetsCompat.Type.navigationBars()
      WindowInsetsCompat.Builder(insets).setInsets(WindowInsetsCompat.Type.ime(), none).setInsets(bars, none).build()
    }
    ready = false
    // The splash screen stays until the page has its first real frame, so
    // the blank web view behind it is never seen. A few seconds at most.
    val since = System.currentTimeMillis()
    content.viewTreeObserver.addOnPreDrawListener(object : android.view.ViewTreeObserver.OnPreDrawListener {
      override fun onPreDraw(): Boolean {
        if (!ready && System.currentTimeMillis() - since < 3000) {
          content.postDelayed({ content.invalidate() }, 16)
          return false
        }
        content.viewTreeObserver.removeOnPreDrawListener(this)
        return true
      }
    })
  }

  private var web: WebView? = null

  /** Tells the page whether the phone's power saving mode is on, which turns the helmet yellow. */
  private fun saver() {
    val on = getSystemService(android.os.PowerManager::class.java).isPowerSaveMode
    web?.evaluateJavascript("document.documentElement.classList.toggle('saver', $on)", null)
  }

  private val modeChanged = object : android.content.BroadcastReceiver() {
    override fun onReceive(context: android.content.Context, intent: android.content.Intent) = saver()
  }

  override fun onStart() {
    super.onStart()
    registerReceiver(modeChanged, android.content.IntentFilter(android.os.PowerManager.ACTION_POWER_SAVE_MODE_CHANGED))
    // It may have changed while Leonida was away.
    saver()
    // Opening Leonida is a good time for a critical update, before connecting.
    Critical.settled(this)
  }

  override fun onResume() {
    super.onResume()
    // Once it's drawn, so Leonida doesn't open any slower.
    window.decorView.postDelayed({ if (front) LeoShare.resumed(this) }, 400)
    front = true
  }

  override fun onPause() {
    super.onPause()
    front = false
    LeoShare.paused(this)
  }

  private var front = false

  /** LeoShare's news, for the page. */
  fun say(news: org.json.JSONObject) {
    web?.evaluateJavascript("window.leoShare && window.leoShare(JSON.parse(${org.json.JSONObject.quote(news.toString())}))", null)
  }

  /** Keeps the screen at its highest rate, such as 120 Hz, or lets the phone choose again. */
  fun fast(on: Boolean) {
    @Suppress("DEPRECATION")
    val screen = if (android.os.Build.VERSION.SDK_INT >= 30) display else windowManager.defaultDisplay
    val now = screen?.mode ?: return
    // Only ones of the same size: another would make the screen blink.
    val best = screen.supportedModes.filter { it.physicalWidth == now.physicalWidth && it.physicalHeight == now.physicalHeight }.maxByOrNull { it.refreshRate } ?: return
    window.attributes = window.attributes.apply { preferredDisplayModeId = if (on) best.modeId else 0 }
    if (android.os.Build.VERSION.SDK_INT >= 35) web?.requestedFrameRate = if (on) best.refreshRate else android.view.View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT
  }

  /**
   * A picture of the page as it is, for LeoShare's wave to bend. It stays in
   * the page. An empty one where the phone can't take it.
   */
  fun shot() {
    val view = web ?: return
    fun tell(data: String) = view.evaluateJavascript("window.leoShot && window.leoShot('$data')", null)
    if (android.os.Build.VERSION.SDK_INT < 26 || view.width == 0) return tell("")
    val k = minOf(1f, 1080f / view.width)
    val bitmap = android.graphics.Bitmap.createBitmap((view.width * k).toInt(), (view.height * k).toInt(), android.graphics.Bitmap.Config.ARGB_8888)
    val at = IntArray(2).also { view.getLocationInWindow(it) }
    val area = android.graphics.Rect(at[0], at[1], at[0] + view.width, at[1] + view.height)
    try {
      android.view.PixelCopy.request(window, area, bitmap, { result ->
        if (result != android.view.PixelCopy.SUCCESS) return@request tell("")
        Thread {
          val bytes = java.io.ByteArrayOutputStream(400_000)
          bitmap.compress(android.graphics.Bitmap.CompressFormat.JPEG, 92, bytes)
          bitmap.recycle()
          val data = android.util.Base64.encodeToString(bytes.toByteArray(), android.util.Base64.NO_WRAP)
          runOnUiThread { tell(data) }
        }.start()
      }, android.os.Handler(mainLooper))
    } catch (_: IllegalArgumentException) {
      tell("")
    }
  }

  /** Once what's on the page now can be drawn. */
  fun whenPainted(go: Runnable) {
    saver()
    web?.postVisualStateCallback(2, object : WebView.VisualStateCallback() {
      override fun onComplete(id: Long) = go.run()
    })
  }

  override fun onNewIntent(intent: android.content.Intent) {
    super.onNewIntent(intent)
    takeShortcut(intent)
  }

  /** Lets a window that's waiting for this one get its page. */
  private external fun closed()

  override fun onDestroy() {
    super.onDestroy()
    // The page is cleaned up right after this, on this same thread.
    if (!isChangingConfigurations) android.os.Handler(mainLooper).postDelayed({ closed() }, 50)
  }

  override fun onWindowFocusChanged(has: Boolean) {
    super.onWindowFocusChanged(has)
    inFront = has
    // NFC may have been turned on from the quick panel.
    if (has && front) LeoShare.resumed(this)
    if (!has) LeonidaVpn.running?.seen()
  }

  // Servers may have been added or removed, and the icon's menu only shows
  // once Leonida is out of the way.
  override fun onStop() {
    super.onStop()
    inFront = false
    unregisterReceiver(modeChanged)
    Shortcuts.refresh(this)
  }

  // A shortcut from holding Leonida's icon, for the page to act on.
  private fun takeShortcut(intent: android.content.Intent?) {
    shortcut = when (intent?.action) {
      "com.leonida.app.CONNECT" -> intent.getStringExtra("id")?.let { "connect:$it" } ?: "connect"
      "com.leonida.app.ADD" -> "add"
      "com.leonida.app.SCAN" -> "scan"
      "com.leonida.app.PASTE" -> "paste"
      // A file opened with Leonida. Coming back to it from recent apps
      // repeats the intent, which mustn't add the file again.
      android.content.Intent.ACTION_VIEW -> {
        if (intent.flags and android.content.Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        file = intent.data?.takeIf { it.scheme == "content" } ?: return
        "file"
      }
      else -> return
    }
    if (intent?.getBooleanExtra(BEHIND, false) == true) stepAside()
  }

  /**
   * From a widget or the tile: Leonida connects, then gets out of the way,
   * back to wherever the person was. If it doesn't connect within a while,
   * it stays open to show why.
   */
  private fun stepAside() {
    val content = findViewById<android.view.View>(android.R.id.content) ?: return
    val until = System.currentTimeMillis() + 20000
    val check = object : Runnable {
      override fun run() {
        if (LeonidaVpn.isOn()) moveTaskToBack(true)
        else if (System.currentTimeMillis() < until) content.postDelayed(this, 250)
      }
    }
    content.postDelayed(check, 250)
  }

  companion object {
    @Volatile var ready = false
    /** Leonida is what's seen, with nothing like the notifications over it. */
    @Volatile var inFront = false
    /** The window that's open, or was last. */
    @Volatile var now: java.lang.ref.WeakReference<MainActivity>? = null
    /** The shortcut Leonida was opened with, until the page takes it. */
    @Volatile var shortcut: String? = null
    /** The file opened with Leonida, until the page takes it. */
    @Volatile var file: android.net.Uri? = null
    /** Set by the widgets and the tile: go back once connected. */
    const val BEHIND = "behind"
  }

  // Back closes what's open in the page first. With nothing open, Leonida
  // goes to the background rather than closing, so a connection stays up.
  override fun onWebViewCreate(webView: WebView) {
    web = webView
    // An app, not a web page: no pinching, no zooming out, and no web
    // scroll bar along the edge.
    webView.isVerticalScrollBarEnabled = false
    webView.isHorizontalScrollBarEnabled = false
    webView.settings.apply {
      setSupportZoom(false)
      builtInZoomControls = false
      displayZoomControls = false
      useWideViewPort = false
      loadWithOverviewMode = false
    }
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        webView.evaluateJavascript("window.leonidaBack ? window.leonidaBack() : false") { handled ->
          if (handled != "true") moveTaskToBack(true)
        }
      }
    })
  }
}
