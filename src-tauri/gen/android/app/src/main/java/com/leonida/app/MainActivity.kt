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
    if (android.os.Build.VERSION.SDK_INT >= 31) {
      splashScreen.setOnExitAnimationListener { handOver(it) }
      // Only the first time does an intro put the helmet's opening in.
      splashScreen.setSplashScreenTheme(if (BuildConfig.INTRO_ALWAYS) R.style.Theme_leonida else R.style.Theme_leonida_Opened)
    }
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

  /**
   * The intro goes on from the splash screen's helmet. Every maker draws that
   * at a size of its own, so it's measured on the screen itself, and it only
   * goes once the page shows the same one.
   */
  @androidx.annotation.RequiresApi(31)
  private fun handOver(splash: android.window.SplashScreenView) {
    val web = web ?: return splash.remove()
    var gone = false
    val go = Runnable {
      if (!gone) splash.remove()
      gone = true
    }
    // Whatever happens to the page, the splash screen never stays.
    splash.postDelayed(go, 700)
    // The intro was only there the first time, so there's nothing to ask.
    val prefs = getSharedPreferences("opening", MODE_PRIVATE)
    if (!BuildConfig.INTRO_ALWAYS && prefs.getBoolean("done", false)) {
      splash.animate().alpha(0f).setDuration(60).withEndAction(go)
      return
    }
    prefs.edit().putBoolean("done", true).apply()
    web.evaluateJavascript("!!window.leonidaSplash") { intro ->
      if (gone) return@evaluateJavascript
      if (intro == "true") match(splash, web, go) else splash.animate().alpha(0f).setDuration(140).withEndAction(go)
    }
  }

  /** Tells the intro where the splash screen's helmet is, and lets it go once the same one is on the page. */
  @androidx.annotation.RequiresApi(31)
  private fun match(splash: android.window.SplashScreenView, web: WebView, go: Runnable) {
    val shot = android.graphics.Bitmap.createBitmap(splash.width.coerceAtLeast(1), splash.height.coerceAtLeast(1), android.graphics.Bitmap.Config.ARGB_8888)
    android.view.PixelCopy.request(window, shot, { result ->
      val helmet = if (result == android.view.PixelCopy.SUCCESS) helmetIn(shot) else null
      shot.recycle()
      val px = resources.displayMetrics.density
      val at = helmet?.let { "{ left: ${it.left / px}, top: ${it.top / px}, width: ${it.width() / px} }" } ?: "null"
      web.evaluateJavascript("window.leonidaSplash && leonidaSplash($at)") {
        web.postVisualStateCallback(1, object : WebView.VisualStateCallback() {
          // Ready to draw, so it's on the screen a frame later.
          override fun onComplete(id: Long) {
            splash.postDelayed(go, 34)
          }
        })
      }
    }, android.os.Handler(mainLooper))
  }

  /** The bounds of the light shape in the middle of the splash screen. */
  private fun helmetIn(shot: android.graphics.Bitmap): android.graphics.Rect? {
    val side = minOf(shot.width, shot.height) * 9 / 10
    val x0 = (shot.width - side) / 2
    val y0 = (shot.height - side) / 2
    val row = IntArray(side)
    val found = android.graphics.Rect()
    for (y in y0 until y0 + side) {
      shot.getPixels(row, 0, side, x0, y, side, 1)
      val first = row.indexOfFirst { android.graphics.Color.green(it) > 125 }
      if (first < 0) continue
      val last = row.indexOfLast { android.graphics.Color.green(it) > 125 }
      found.union(android.graphics.Rect(x0 + first, y, x0 + last + 1, y + 1))
    }
    return found.takeIf { it.right > it.left && it.width() < side - 2 }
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

  // Servers may have been added or removed, and the icon's menu only shows
  // once Leonida is out of the way.
  override fun onStop() {
    super.onStop()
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
