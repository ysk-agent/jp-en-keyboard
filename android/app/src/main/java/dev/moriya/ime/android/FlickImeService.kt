package dev.moriya.ime.android

import android.inputmethodservice.InputMethodService
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.KeyEvent
import android.view.View
import android.widget.Button
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import uniffi.ime_ffi.ConverterKind
import uniffi.ime_ffi.DeciderKind
import uniffi.ime_ffi.EngineConfig
import uniffi.ime_ffi.EngineEvents
import uniffi.ime_ffi.ImeEngine
import uniffi.ime_ffi.Op
import java.io.File

/**
 * Android flick-input IME shell (v0.0.1 skeleton).
 *
 * Thin shell over the shared Rust core via UniFFI: flick keys feed
 * PushKana ops, the core's idle trigger converts through the TSV
 * dictionary converter, and a decider (Gemini Decision 1 when a key
 * was embedded at build time, otherwise the converter's own ranking)
 * picks the candidate. The candidate bar renders onCandidates;
 * tapping a chip sends SelectCandidate. All conversion logic lives
 * in the core; this class only moves text and views.
 */
class FlickImeService : InputMethodService(), EngineEvents {

    private var engine: ImeEngine? = null
    private val mainHandler = Handler(Looper.getMainLooper())

    private var candidateBar: LinearLayout? = null
    private var currentDisplay: String = ""

    // Mirror of the kana fed to the core (the core does not expose
    // its composition), used for the dakuten/small transform key and
    // to decide whether backspace should go to the core or the editor.
    private val kanaMirror = StringBuilder()

    override fun onCreate() {
        super.onCreate()
        val dictFile = copyDictAsset()
        val key = EmbeddedKey.geminiKey()
        val config = EngineConfig(
            idleMs = 1000uL,
            converter = ConverterKind.DICT,
            mozcBridgeCommand = null,
            dictPath = dictFile?.absolutePath,
            decider = if (key.isNotEmpty()) DeciderKind.GEMINI else DeciderKind.FIRST,
            geminiApiKey = key.ifEmpty { null },
            confidenceThreshold = 0.5,
        )
        engine = ImeEngine(config, this)
        Log.i(TAG, "engine created, dict=${dictFile?.absolutePath}, cloud=${key.isNotEmpty()}")
    }

    override fun onDestroy() {
        engine?.shutdown()
        engine = null
        super.onDestroy()
    }

    override fun onStartInput(attribute: android.view.inputmethod.EditorInfo?, restarting: Boolean) {
        super.onStartInput(attribute, restarting)
        // A new field/editor starts with a clean composition.
        engine?.handleOp(Op.Cancel)
        kanaMirror.setLength(0)
        currentDisplay = ""
    }

    private fun copyDictAsset(): File? {
        return try {
            val out = File(filesDir, "dict.tsv")
            // Copy once; the bundled dictionary only changes with the
            // app version, and a fresh install starts with no file.
            if (!out.exists() || out.length() == 0L) {
                assets.open("dict.tsv").use { input ->
                    out.outputStream().use { output -> input.copyTo(output) }
                }
            }
            out
        } catch (e: Exception) {
            Log.e(TAG, "dict copy failed", e)
            null
        }
    }

    // -----------------------------------------------------------------
    // Input view
    // -----------------------------------------------------------------

    override fun onCreateInputView(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(0xFF202124.toInt())
        }

        val bar = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        candidateBar = bar
        val scroll = HorizontalScrollView(this).apply {
            addView(bar)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(46)
            )
        }
        root.addView(scroll)

        val keypad = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(keypad)

        fun kanaKey(center: String, l: String?, u: String?, r: String?, d: String?) =
            FlickKeyView(this, center, l, u, r, d) { kana -> pushKana(kana) }

        fun row(vararg keys: View) {
            val rowLayout = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
            for (k in keys) {
                k.layoutParams = LinearLayout.LayoutParams(0, dp(56), 1f)
                rowLayout.addView(k)
            }
            keypad.addView(rowLayout)
        }

        // Conventional flick layout: center=a, left=i, up=u, right=e, down=o.
        row(
            kanaKey("あ", "い", "う", "え", "お"),
            kanaKey("か", "き", "く", "け", "こ"),
            kanaKey("さ", "し", "す", "せ", "そ"),
        )
        row(
            kanaKey("た", "ち", "つ", "て", "と"),
            kanaKey("な", "に", "ぬ", "ね", "の"),
            kanaKey("は", "ひ", "ふ", "へ", "ほ"),
        )
        row(
            kanaKey("ま", "み", "む", "め", "も"),
            kanaKey("や", null, "ゆ", null, "よ"),
            kanaKey("ら", "り", "る", "れ", "ろ"),
        )
        row(
            kanaKey("わ", "を", "ん", "ー", null),
            actionButton("小゛゜") { transformLastKana() },
            deleteButton(),
        )
        row(
            actionButton("、") { pushKana("、") },
            actionButton("。") { pushKana("。") },
            actionButton("改行") { onEnterKey() },
        )
        return root
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private fun actionButton(label: String, action: () -> Unit): Button {
        return Button(this).apply {
            text = label
            setOnClickListener { action() }
        }
    }

    private fun deleteButton(): Button {
        val button = Button(this).apply { text = "削除" }
        val repeater = object : Runnable {
            override fun run() {
                onBackspace()
                mainHandler.postDelayed(this, 60)
            }
        }
        button.setOnTouchListener { v, event ->
            when (event.action) {
                android.view.MotionEvent.ACTION_DOWN -> {
                    onBackspace()
                    mainHandler.postDelayed(repeater, 400)
                    true
                }
                android.view.MotionEvent.ACTION_UP,
                android.view.MotionEvent.ACTION_CANCEL -> {
                    mainHandler.removeCallbacks(repeater)
                    v.performClick()
                    true
                }
                else -> false
            }
        }
        return button
    }

    // -----------------------------------------------------------------
    // Shell actions -> core ops
    // -----------------------------------------------------------------

    private fun pushKana(kana: String) {
        kanaMirror.append(kana)
        engine?.handleOp(Op.PushKana(kana))
    }

    private fun onBackspace() {
        if (kanaMirror.isNotEmpty()) {
            kanaMirror.deleteCharAt(kanaMirror.length - 1)
            engine?.handleOp(Op.Backspace)
        } else {
            currentInputConnection?.deleteSurroundingText(1, 0)
        }
    }

    private fun transformLastKana() {
        if (kanaMirror.isEmpty()) return
        val last = kanaMirror[kanaMirror.length - 1]
        val next = KanaTransforms.next(last) ?: return
        kanaMirror.setCharAt(kanaMirror.length - 1, next)
        engine?.handleOp(Op.Backspace)
        engine?.handleOp(Op.PushKana(next.toString()))
    }

    private fun onEnterKey() {
        if (currentDisplay.isNotEmpty()) {
            engine?.handleOp(Op.Commit)
            kanaMirror.setLength(0)
        } else {
            val ic = currentInputConnection ?: return
            ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER))
            ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER))
        }
    }

    // -----------------------------------------------------------------
    // EngineEvents (arrive on the Rust worker thread -> marshal to main)
    // -----------------------------------------------------------------

    override fun onDisplay(display: String, decided: Boolean, confidence: Double?) {
        mainHandler.post {
            currentDisplay = display
            val ic = currentInputConnection ?: return@post
            if (display.isEmpty()) {
                ic.finishComposingText()
            } else {
                ic.setComposingText(display, 1)
            }
        }
    }

    override fun onCandidates(candidates: List<String>, chosen: UInt) {
        mainHandler.post {
            val bar = candidateBar ?: return@post
            bar.removeAllViews()
            candidates.forEachIndexed { index, candidate ->
                val chip = TextView(this).apply {
                    text = candidate
                    textSize = 16f
                    setPadding(dp(12), dp(6), dp(12), dp(6))
                    setTextColor(
                        if (index == chosen.toInt()) 0xFFFFFFFF.toInt() else 0xFFBDC1C6.toInt()
                    )
                    if (index == chosen.toInt()) {
                        setBackgroundColor(0xFF5A78B4.toInt())
                    }
                    setOnClickListener {
                        engine?.handleOp(Op.SelectCandidate(index.toUInt()))
                    }
                }
                bar.addView(chip)
            }
        }
    }

    override fun onCommit(text: String) {
        mainHandler.post {
            currentInputConnection?.commitText(text, 1)
        }
    }

    override fun onDeciderError(message: String) {
        Log.w(TAG, "decider error: $message")
    }

    companion object {
        private const val TAG = "FlickImeService"
    }
}
