package dev.moriya.ime.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.view.MotionEvent
import android.view.View
import kotlin.math.abs

/**
 * One flick key. Tap emits the center kana; a flick left/up/right/
 * down emits that direction's kana (the conventional layout: center
 * = a-vowel, left = i, up = u, right = e, down = o). A null slot
 * emits nothing. While touching, the key shows the kana that would
 * be emitted, so the user sees the flick target.
 */
class FlickKeyView(
    context: Context,
    private val center: String,
    private val left: String? = null,
    private val up: String? = null,
    private val right: String? = null,
    private val down: String? = null,
    private val onKana: (String) -> Unit,
) : View(context) {

    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.rgb(60, 63, 68) }
    private val activePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.rgb(90, 120, 180) }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        textAlign = Paint.Align.CENTER
    }

    private var downX = 0f
    private var downY = 0f
    private var currentLabel: String = center
    private var touching = false

    private fun thresholdPx(): Float = 24f * resources.displayMetrics.density

    private fun labelFor(dx: Float, dy: Float): String {
        if (abs(dx) < thresholdPx() && abs(dy) < thresholdPx()) return center
        return if (abs(dx) > abs(dy)) {
            if (dx < 0) left ?: center else right ?: center
        } else {
            if (dy < 0) up ?: center else down ?: center
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.action) {
            MotionEvent.ACTION_DOWN -> {
                downX = event.x
                downY = event.y
                touching = true
                currentLabel = center
                invalidate()
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                currentLabel = labelFor(event.x - downX, event.y - downY)
                invalidate()
                return true
            }
            MotionEvent.ACTION_UP -> {
                val label = labelFor(event.x - downX, event.y - downY)
                touching = false
                currentLabel = center
                invalidate()
                // Only emit when the resolved slot actually has a kana:
                // labelFor falls back to center for empty slots, so check
                // the raw direction against the slot table here.
                val dx = event.x - downX
                val dy = event.y - downY
                val slot: String? = when {
                    abs(dx) < thresholdPx() && abs(dy) < thresholdPx() -> center
                    abs(dx) > abs(dy) -> if (dx < 0) left else right
                    else -> if (dy < 0) up else down
                }
                if (slot != null) onKana(slot)
                performClick()
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                touching = false
                currentLabel = center
                invalidate()
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val r = 8f * resources.displayMetrics.density
        canvas.drawRoundRect(2f, 2f, width - 2f, height - 2f, r, r, if (touching) activePaint else bgPaint)
        textPaint.textSize = height * 0.38f
        val y = height / 2f - (textPaint.descent() + textPaint.ascent()) / 2f
        canvas.drawText(currentLabel, width / 2f, y, textPaint)
    }
}
