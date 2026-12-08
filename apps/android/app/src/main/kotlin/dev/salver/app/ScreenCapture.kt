package dev.salver.app

import android.content.Context
import android.content.Intent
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
 * The user grants capture once per session through the system dialog.
 * On Android 14+ the projection is created from [AgentForegroundService]
 * after that service is in the foreground with type mediaProjection, and a
 * callback is registered before any virtual display. Frames are captured
 * on demand — Salver does not record continuously. Screens protected with
 * FLAG_SECURE come back black by Android's design.
 */
class ScreenCapture {
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var reader: ImageReader? = null

    init {
        current = this
    }

    fun intent(ctx: Context): Intent =
        ctx.getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent()

    fun onGranted(ctx: Context, resultCode: Int, data: Intent) {
        AgentForegroundService.startProjection(ctx.applicationContext, resultCode, data)
    }

    fun openProjection(ctx: Context, resultCode: Int, data: Intent) {
        val previous = projection
        projection = null
        previous?.stop()
        try {
            val mgr = ctx.getSystemService(MediaProjectionManager::class.java)
            val proj = mgr.getMediaProjection(resultCode, data) ?: return
            proj.registerCallback(object : MediaProjection.Callback() {
                override fun onStop() {
                    if (projection === proj) {
                        projection = null
                        releaseSurface()
                    }
                }
            }, Handler(Looper.getMainLooper()))
            projection = proj
        } catch (_: RuntimeException) {
            projection = null
        }
    }

    /** Capture one frame as a Bitmap, or null if capture is not granted yet. */
    fun captureBitmap(width: Int, height: Int, densityDpi: Int): Bitmap? {
        if (width <= 0 || height <= 0 || width > 8192 || height > 8192) return null
        val proj = projection ?: return null
        releaseSurface()
        val imageReader = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2)
        reader = imageReader
        try {
        display = proj.createVirtualDisplay(
            "salver-capture", width, height, densityDpi,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, imageReader.surface, null,
            Handler(Looper.getMainLooper())
        )
        Thread.sleep(250)
        val image = imageReader.acquireLatestImage() ?: return null
        return try {
            val plane = image.planes[0]
            val buffer = plane.buffer
            val pixelStride = plane.pixelStride
            val rowStride = plane.rowStride
            val rowPadding = rowStride - pixelStride * width
            val full = Bitmap.createBitmap(width + rowPadding / pixelStride, height, Bitmap.Config.ARGB_8888)
            full.copyPixelsFromBuffer(buffer)
            if (full.width == width) {
                full
            } else {
                val cropped = Bitmap.createBitmap(full, 0, 0, width, height)
                    .copy(Bitmap.Config.ARGB_8888, false)
                full.recycle()
                cropped
            }
        } finally {
            image.close()
        }
        } catch (_: RuntimeException) {
            releaseSurface()
            return null
        }
    }

    /** Capture one frame as PNG bytes (the bridge's screenshot channel). */
    fun capturePng(width: Int, height: Int, densityDpi: Int): ByteArray? {
        val bmp = captureBitmap(width, height, densityDpi) ?: return null
        return try {
            val out = ByteArrayOutputStream()
            bmp.compress(Bitmap.CompressFormat.PNG, 100, out)
            out.toByteArray()
        } finally {
            bmp.recycle()
        }
    }

    /** Capture + on-device OCR in one call (the core's OCR channel). */
    fun captureText(
        width: Int, height: Int, densityDpi: Int,
        onResult: (String) -> Unit, onError: (String) -> Unit,
    ) {
        val bmp = captureBitmap(width, height, densityDpi)
        if (bmp == null) {
            onError("screen capture not granted or not ready")
            return
        }
        OcrHelper.recognize(bmp, onResult, onError)
    }

    private fun releaseSurface() {
        display?.release()
        display = null
        reader?.close()
        reader = null
    }

    fun stop() {
        releaseSurface()
        val proj = projection
        projection = null
        proj?.stop()
    }

    companion object {
        @Volatile private var current: ScreenCapture? = null
        fun active(): ScreenCapture? = current
    }
}
