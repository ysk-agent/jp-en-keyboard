package dev.moriya.ime.android

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView

/** Launcher activity: explains how to enable the IME and opens the
 * system input-method settings. There is no app UI beyond this. */
class MainActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(48, 48, 48, 48)
        }
        layout.addView(TextView(this).apply {
            text = "Personal IME (フリック入力)\n\n" +
                "使い方:\n" +
                "1. 下のボタンから「キーボード管理」を開き、Personal IME を有効にする\n" +
                "2. 入力欄でキーボード切り替えから Personal IME を選ぶ\n\n" +
                "かなを打つと約1秒後に変換され、候補バーから候補を選べます。"
            textSize = 16f
        })
        layout.addView(Button(this).apply {
            text = "入力方法の設定を開く"
            setOnClickListener {
                startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))
            }
        })
        setContentView(layout)
    }
}
