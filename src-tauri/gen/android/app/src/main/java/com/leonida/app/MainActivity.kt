package com.leonida.app

import android.os.Bundle
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    // The page draws under the status and navigation bars and keeps clear of
    // them itself. The keyboard is different: the page shrinks above it, so
    // a dialog being typed into moves up instead of being covered.
    val content = findViewById<android.view.View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val keyboard = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
      view.setPadding(0, 0, 0, keyboard)
      insets
    }
    // The splash screen stays until the page has its first real frame, so
    // the blank web view behind it is never seen. A few seconds at most.
    val since = System.currentTimeMillis()
    content.viewTreeObserver.addOnPreDrawListener(object : android.view.ViewTreeObserver.OnPreDrawListener {
      override fun onPreDraw(): Boolean {
        if (!ready && System.currentTimeMillis() - since < 3000) {
          content.postDelayed({ content.invalidate() }, 50)
          return false
        }
        content.viewTreeObserver.removeOnPreDrawListener(this)
        return true
      }
    })
  }

  companion object {
    @Volatile var ready = false
  }

  // Back closes what's open in the page first. With nothing open, Leonida
  // goes to the background rather than closing, so a connection stays up.
  override fun onWebViewCreate(webView: WebView) {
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
