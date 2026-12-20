package com.leonida.app

import android.annotation.SuppressLint
import android.app.Activity
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorMatrixColorFilter
import android.graphics.Paint
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Size
import android.view.ViewGroup
import android.webkit.WebView
import androidx.annotation.OptIn
import androidx.camera.core.CameraSelector
import androidx.camera.core.CameraState
import androidx.camera.core.ExperimentalGetImage
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import com.google.android.gms.tasks.Tasks
import com.google.mlkit.vision.barcode.BarcodeScanner
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.ZoomSuggestionOptions
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/** Reads the QR code in a picture, also one that's light on dark. Not on the main thread. */
fun readPicture(activity: Activity, uri: Uri, found: (String) -> Unit, failed: (String) -> Unit) {
  val options = BarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
  try {
    val picture = load(activity, uri) ?: return failed("Leonida couldn't open this picture")
    val reader = BarcodeScanning.getClient(options)
    try {
      for (flip in listOf(false, true)) {
        val codes = Tasks.await(reader.process(InputImage.fromBitmap(if (flip) inverted(picture) else picture, 0)))
        codes.firstNotNullOfOrNull { it.rawValue?.takeIf(String::isNotBlank) }?.let { return found(it) }
      }
    } finally {
      reader.close()
    }
    failed("There's no QR code in this picture")
  } catch (_: Exception) {
    failed("Leonida couldn't open this picture")
  } catch (_: OutOfMemoryError) {
    failed("Leonida couldn't open this picture")
  }
}

/** The picture, at most about 4000 pixels a side, so a huge photo fits in memory. */
private fun load(activity: Activity, uri: Uri): Bitmap? {
  val files = activity.contentResolver
  val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
  files.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, size) }
  val how = BitmapFactory.Options()
  while (maxOf(size.outWidth, size.outHeight) / how.inSampleSize.coerceAtLeast(1) > 4000) how.inSampleSize = how.inSampleSize.coerceAtLeast(1) * 2
  val raw = files.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, how) } ?: return null
  // On white, so a code on a transparent picture doesn't end up black on black.
  return Bitmap.createBitmap(raw.width, raw.height, Bitmap.Config.ARGB_8888).also {
    Canvas(it).apply { drawColor(Color.WHITE) }.drawBitmap(raw, 0f, 0f, null)
  }
}

private fun inverted(from: Bitmap): Bitmap {
  val to = Bitmap.createBitmap(from.width, from.height, Bitmap.Config.ARGB_8888)
  val flip = floatArrayOf(-1f, 0f, 0f, 0f, 255f, 0f, -1f, 0f, 0f, 255f, 0f, 0f, -1f, 0f, 255f, 0f, 0f, 0f, 1f, 0f)
  Canvas(to).drawBitmap(from, 0f, 0f, Paint().apply { colorFilter = ColorMatrixColorFilter(flip) })
  return to
}

/**
 * Looks for one QR code with the camera, which shows behind the page. It
 * zooms in on a code that's far away or small, and also reads light codes on
 * a dark background, like the one Leonida Panel shows. Everything here runs
 * on the main thread, except reading the pictures.
 */
class Scanner(
  private val activity: Activity,
  private val webView: WebView,
  private val found: (String) -> Unit,
  private val failed: (String) -> Unit,
) {
  private val main = Handler(Looper.getMainLooper())
  private val reading: ExecutorService = Executors.newSingleThreadExecutor()
  private var view: PreviewView? = null
  private var provider: ProcessCameraProvider? = null
  private var analysis: ImageAnalysis? = null
  private var reader: BarcodeScanner? = null
  private var ended = false
  private var frame = 0
  private var misses = 0
  private var flipped = ByteArray(0)

  fun start() {
    val view = PreviewView(activity)
    view.implementationMode = PreviewView.ImplementationMode.COMPATIBLE
    val fill = ViewGroup.LayoutParams.MATCH_PARENT
    (webView.parent as ViewGroup).addView(view, 0, ViewGroup.LayoutParams(fill, fill))
    this.view = view
    webView.setBackgroundColor(Color.TRANSPARENT)
    val coming = ProcessCameraProvider.getInstance(activity)
    coming.addListener({
      // Cancelled before the camera was ready: it's never turned on.
      if (!ended) try { open(coming.get(), view) } catch (_: Exception) { fail("Leonida couldn't open the camera") }
    }, ContextCompat.getMainExecutor(activity))
  }

  private fun open(provider: ProcessCameraProvider, view: PreviewView) {
    this.provider = provider
    val preview = Preview.Builder().build()
    preview.setSurfaceProvider(view.surfaceProvider)
    // Links make dense codes, which need more than the usual 640 by 480.
    val sharp = ResolutionSelector.Builder()
      .setResolutionStrategy(ResolutionStrategy(Size(1920, 1080), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER))
      .build()
    val analysis = ImageAnalysis.Builder()
      .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
      .setResolutionSelector(sharp)
      .build()
    val back = CameraSelector.DEFAULT_BACK_CAMERA
    val which = if (provider.hasCamera(back)) back else CameraSelector.DEFAULT_FRONT_CAMERA
    provider.unbindAll()
    val camera = provider.bindToLifecycle(activity as LifecycleOwner, which, preview, analysis)
    this.analysis = analysis
    camera.cameraInfo.cameraState.observe(activity as LifecycleOwner) { state ->
      if (state.error?.type == CameraState.ErrorType.CRITICAL) fail("Leonida couldn't open the camera")
    }
    val options = BarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE)
    camera.cameraInfo.zoomState.value?.maxZoomRatio?.let { most ->
      options.setZoomSuggestionOptions(
        ZoomSuggestionOptions.Builder { zoom ->
          main.post { if (!ended) camera.cameraControl.setZoomRatio(zoom) }
          true
        }.setMaxSupportedZoomRatio(minOf(most, 5f)).build()
      )
    }
    val reader = BarcodeScanning.getClient(options.build())
    this.reader = reader
    analysis.setAnalyzer(reading) { image -> read(reader, image) }
  }

  @SuppressLint("UnsafeOptInUsageError")
  @OptIn(ExperimentalGetImage::class)
  private fun read(reader: BarcodeScanner, image: ImageProxy) {
    try {
      val picture = image.image
      if (picture == null) {
        image.close()
        return
      }
      val turn = image.imageInfo.rotationDegrees
      // The reader only knows dark codes on light, so every other picture is
      // given to it inverted.
      val input = if (frame++ % 2 == 0) InputImage.fromMediaImage(picture, turn)
      else InputImage.fromByteArray(inverted(image), image.width, image.height, turn, InputImage.IMAGE_FORMAT_NV21)
      reader.process(input)
        .addOnSuccessListener { codes ->
          misses = 0
          codes.firstNotNullOfOrNull { it.rawValue?.takeIf(String::isNotBlank) }?.let(::finish)
        }
        .addOnFailureListener { if (++misses == 60) fail("The QR scanner didn't start. Try again") }
        // Without this the camera sends no more pictures.
        .addOnCompleteListener { image.close() }
    } catch (_: Exception) {
      image.close()
    }
  }

  /** The picture's brightness the other way around, without its colors. */
  private fun inverted(image: ImageProxy): ByteArray {
    val w = image.width
    val h = image.height
    if (flipped.size != w * h * 3 / 2) flipped = ByteArray(w * h * 3 / 2) { 127 }
    val plane = image.planes[0]
    val from = plane.buffer.duplicate()
    for (y in 0 until h) {
      from.position(y * plane.rowStride)
      from.get(flipped, y * w, w)
    }
    for (i in 0 until w * h) flipped[i] = flipped[i].toInt().inv().toByte()
    return flipped
  }

  private fun finish(text: String) {
    if (ended) return
    close()
    found(text)
  }

  private fun fail(why: String) {
    if (ended) return
    close()
    failed(why)
  }

  fun cancel() = fail("cancelled")

  private fun close() {
    ended = true
    analysis?.clearAnalyzer()
    provider?.unbindAll()
    view?.let { (it.parent as? ViewGroup)?.removeView(it) }
    view = null
    reading.shutdown()
    reader?.close()
    webView.setBackgroundColor(Color.parseColor("#0E0E0F"))
  }
}
