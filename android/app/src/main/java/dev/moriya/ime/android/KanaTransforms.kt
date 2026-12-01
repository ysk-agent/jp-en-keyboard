package dev.moriya.ime.android

/**
 * Dakuten / handakuten / small-kana cycling for the flick keyboard's
 * "小゛゜" key. Maps a kana to the next form in its cycle:
 * か→が→か, は→ば→ぱ→は, つ→っ→づ→つ, あ→ぁ→あ, う→ぅ→ゔ→う, ...
 * The core has no transform op in v0.0.1, so the shell implements the
 * cycle by replacing the last composed kana (backspace + push).
 */
object KanaTransforms {
    private val NEXT: Map<Char, Char> = buildMap {
        fun cycle(s: String) {
            for (i in s.indices) {
                put(s[i], s[(i + 1) % s.length])
            }
        }
        cycle("かが")
        cycle("きぎ")
        cycle("くぐ")
        cycle("けげ")
        cycle("こご")
        cycle("さざ")
        cycle("しじ")
        cycle("すず")
        cycle("せぜ")
        cycle("そぞ")
        cycle("ただ")
        cycle("ちぢ")
        cycle("つっづ")
        cycle("てで")
        cycle("とど")
        cycle("はばぱ")
        cycle("ひびぴ")
        cycle("ふぶぷ")
        cycle("へべぺ")
        cycle("ほぼぽ")
        cycle("あぁ")
        cycle("いぃ")
        cycle("うぅゔ")
        cycle("えぇ")
        cycle("おぉ")
        cycle("やゃ")
        cycle("ゆゅ")
        cycle("よょ")
        cycle("わゎ")
    }

    /** Next form of [ch] in its cycle, or null when not transformable. */
    fun next(ch: Char): Char? = NEXT[ch]
}
