package com.leonida.app

import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.AdaptiveIconDrawable
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.os.Build
import kotlin.math.abs
import kotlin.math.max

/**
 * Apps' icons as full squares, without the shape the phone or the app gave
 * them. The list rounds them all the same way.
 */
object AppIcon {
    fun square(pm: PackageManager, info: ApplicationInfo, size: Int): Bitmap {
        val shown = pm.getApplicationIcon(info)
        if (Build.VERSION.SDK_INT < 26) return filled(shown, size)
        if (shown is AdaptiveIconDrawable) return layers(shown, size)
        // Some phones cut it to their own shape already. The app still has the whole one.
        val own = if (info.icon != 0) pm.getDrawable(info.packageName, info.icon, info) else null
        return if (own is AdaptiveIconDrawable) layers(own, size) else filled(own ?: shown, size)
    }

    /** An icon in layers fills its square by itself. Of each layer the middle two thirds are for showing. */
    @androidx.annotation.RequiresApi(26)
    private fun layers(icon: AdaptiveIconDrawable, size: Int): Bitmap {
        val out = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val c = Canvas(out)
        val over = size / 4
        for (layer in listOf(icon.background ?: ColorDrawable(Color.WHITE), icon.foreground)) {
            layer?.setBounds(-over, -over, size + over, size + over)
            layer?.draw(c)
        }
        return out
    }

    /** An older icon has a shape of its own. */
    private fun filled(icon: Drawable, size: Int): Bitmap {
        val from = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        icon.setBounds(0, 0, size, size)
        icon.draw(Canvas(from))
        val out = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val c = Canvas(out)
        val smooth = android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG)
        val box = content(from) ?: return out
        val edge = edge(from, box)
        if (edge != null) {
            // A tile already: its own color goes on into the corners.
            c.drawColor(edge)
            c.drawBitmap(from, box, Rect(0, 0, size, size), smooth)
        } else {
            // A loose shape, on a plate it can be seen on.
            c.drawColor(if (light(from)) Color.rgb(0x2E, 0x2E, 0x32) else Color.WHITE)
            val k = size * 0.72f / max(box.width(), box.height())
            val w = (box.width() * k).toInt()
            val h = (box.height() * k).toInt()
            c.drawBitmap(from, box, Rect((size - w) / 2, (size - h) / 2, (size + w) / 2, (size + h) / 2), smooth)
        }
        return out
    }

    /** What isn't see-through, without a faint shadow around it. */
    private fun content(b: Bitmap): Rect? {
        val r = Rect(b.width, b.height, -1, -1)
        for (y in 0 until b.height) for (x in 0 until b.width) if (Color.alpha(b.getPixel(x, y)) > 200) {
            r.left = minOf(r.left, x)
            r.top = minOf(r.top, y)
            r.right = maxOf(r.right, x + 1)
            r.bottom = maxOf(r.bottom, y + 1)
        }
        return if (r.right > r.left) r else null
    }

    /** The color along a tile's edges, or null when it isn't about square or its sides aren't straight. */
    private fun edge(b: Bitmap, box: Rect): Int? {
        val w = box.width()
        val h = box.height()
        if (abs(w - h) > max(w, h) / 12) return null
        var red = 0
        var green = 0
        var blue = 0
        var n = 0
        // Two in from the edge, past what's blended with nothing.
        for (i in 3..7) for ((x, y) in listOf(
            box.left + w * i / 10 to box.top + 2, box.left + w * i / 10 to box.bottom - 3,
            box.left + 2 to box.top + h * i / 10, box.right - 3 to box.top + h * i / 10,
        )) {
            val p = b.getPixel(x, y)
            if (Color.alpha(p) < 200) return null
            red += Color.red(p)
            green += Color.green(p)
            blue += Color.blue(p)
            n++
        }
        return Color.rgb(red / n, green / n, blue / n)
    }

    private fun light(b: Bitmap): Boolean {
        var sum = 0L
        var n = 0
        for (y in 0 until b.height step 3) for (x in 0 until b.width step 3) {
            val p = b.getPixel(x, y)
            if (Color.alpha(p) < 128) continue
            sum += (Color.red(p) * 3 + Color.green(p) * 6 + Color.blue(p)) / 10
            n++
        }
        return n > 0 && sum / n > 200
    }
}
