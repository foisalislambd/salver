package dev.salver.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Handler
import android.os.Looper
import java.io.ByteArrayOutputStream

/**
 * MediaProjection wrapper: screenshots for vision/OCR perception when the
 * UI tree is insufficient (games, canvas apps, images).
 *
 * The user grants capture once per session through the system dialog
 * (MainActivity starts it); the resulting MediaProjection is handed here.
 * Frames are captured on demand — Salver does not record continuously.
 * Screens protected with FLAG_SECURE (banking, DRM) come back black by
 * Android's design; the core falls back to NeedUser there.
 */
class ScreenCapture(private val ctx: Context) {
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var reader: ImageReader? = null

    fun intent(): android.content.Intent =
        ctx.getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent()

    fun onGranted(resultCode: Int, data: android.content.Intent) {
        projection = ctx.getSystemService(MediaProjectionManager::class.java)
            .getMediaProjection(resultCode, data)
    }

    /** Capture one frame as a Bitmap, or null if capture is not granted/ready. */
    fun captureBitmap(width: Int, height: Int, densityDpi: Int): Bitmap? {
        val proj = projection ?: return null
        releaseSurface()
        val r = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2)
        reader = r
        display = proj.createVirtualDisplay(
            "salver-capture", width, height, densityDpi,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, r.surface, null,
            Handler(Looper.getMainLooper())
        )
        // Give the compositor a beat to produce a frame.
        Thread.sleep(250)
        val image = r.acquireLatestImage() ?: return null
        return try {
            val plane = image.planes[0]
            val buffer = plane.buffer
            val pixelStride = plane.pixelStride
            val rowStride = plane.rowStride
            val rowPadding = rowStride - pixelStride * width
            val bmp = Bitmap.createBitmap(width + rowPadding / pixelStride, height, Bitmap.Config.ARGB_8888)
            bmp.copyPixelsFromBuffer(buffer)
            Bitmap.createBitmap(bmp, 0, 0, width, height)
        } finally {
            image.close()
        }
    }

    /** Capture one frame as PNG bytes (the bridge's screenshot channel). */
    fun capturePng(width: Int, height: Int, densityDpi: Int): ByteArray? {
        val bmp = captureBitmap(width, height, densityDpi) ?: return null
        val out = ByteArrayOutputStream()
        bmp.compress(Bitmap.CompressFormat.PNG, 100, out)
        return out.toByteArray()
    }

    /** Capture + on-device OCR in one call (the core's OCR channel). */
    fun captureText(
        width: Int, height: Int, densityDpi: Int,
        onResult: (String) -> Unit, onError: (String) -> Unit,
    ) {
        val bmp = captureBitmap(width, height, densityDpi)
        if (bmp == null) { onError("screen capture not granted or not ready"); return }
        OcrHelper.recognize(bmp, onResult, onError)
    }

    private fun releaseSurface() {
        display?.release(); display = null
        reader?.close(); reader = null
    }

    fun stop() {
        releaseSurface()
        projection?.stop(); projection = null
    }
}
