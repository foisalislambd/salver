package dev.salver.app

import android.graphics.Bitmap
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.latin.TextRecognizerOptions

/**
 * On-device OCR (ML Kit, bundled model — nothing leaves the phone).
 * Feeds the core's OCR perception channel: the recognized text is merged
 * into ScreenState.ocr_text by the agent loop for canvas/image screens
 * where the UI tree has nothing to say.
 */
object OcrHelper {
    private val recognizer by lazy {
        TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS)
    }

    /** Async: ML Kit delivers on its own threads; result via [onResult]. */
    fun recognize(bitmap: Bitmap, onResult: (String) -> Unit, onError: (String) -> Unit) {
        recognizer.process(InputImage.fromBitmap(bitmap, 0))
            .addOnSuccessListener {
                bitmap.recycle()
                onResult(it.text)
            }
            .addOnFailureListener {
                bitmap.recycle()
                onError(it.message ?: "ocr failed")
            }
    }
}
