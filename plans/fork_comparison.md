# キーボード進め方 C（フォーク）候補の比較 — 2026-11-06 調査メモ

MVP計画案（`mvp_plan_draft.md`）では C の候補として「Sumire / FUTO Keyboard 等」と
名前だけ挙がっていたため、ライセンス・日本語変換・ネットワーク前提を実測・検索で確認した。
結論は **FUTO はフォーク候補から外す、Sumire が C の本命**。FlorisBoard は英語レイアウトの土台にはなるが日本語変換がない。

## 比較表

| 候補 | ライセンス | 日本語変換 | ネットワーク前提 | 現状 |
|---|---|---|---|---|
| **Sumire**（KazumaProject/JapaneseKeyboard） | MIT | あり。mozcエンジン基盤（LOUDSトライ木辞書＋N-gram言語モデル）の大規模辞書によるかな漢字変換、ローマ字QWERTY＋フリック入力あり | 完全オフライン。`AndroidManifest.xml` に `INTERNET` 権限なし | 現役。最新リリース v1.7.140（2026-11-01）、Play 更新 2026-10-04、F-Droid にあり |
| **FUTO Keyboard**（futo-org/android-keyboard、LatinIMEフォーク） | FUTO Source First License 1.1（ソース公開だが OSI のオープンソースではない。非商用のみ変更可、無償配布のみ、支払い機能の除去不可。PR には CLA が必要） | なし（英語中心） | 完全オフライン。マニフェストにインターネット権限なし | v0.1.30（2026-08-04）。レイアウトは別リポジトリ futo-org/futo-keyboard-layouts（Apache-2.0） |
| **FlorisBoard** | Apache-2.0 | なし | オフライン志向 | ベータ。現行版には単語サジェスト・スペルチェックがまだ無い |

出典（2026-11-06 検索）:
- Sumire: https://f-droid.org/id/packages/com.kazumaproject.markdownhelperkeyboard/ （MIT、完全オフライン、QWERTY・フリック）
- Sumire の構造: https://deepwiki.com/KazumaProject/JapaneseKeyboard/5.5-symbol-and-emoji-input （`INTERNET` 権限なし、かな漢字エンジン、QWERTYKeyboardView 等）
- FUTO のライセンスと制限: https://privacygear.nl/en/reviews/futo-keyboard-review/ （Source First、非商用のみ、支払い機能を除去不可）
- FUTO の由来とレイアウト分離: https://deepwiki.com/futo-org/android-keyboard （LatinIME フォーク、レイアウトは別リポジトリで Apache-2.0）
- FlorisBoard の現状: https://www.makeuseof.com/i-replaced-my-android-keyboard-with-this-open-source-one-and-it-stuck/ （Apache-2.0、ベータでサジェスト未実装）

## 選択を変えるポイント

1. **FUTO を外す理由はライセンスと設計の両方。** 非商用限定・無償配布限定・支払い機能の維持義務があり、個人利用の範囲でもフォークの自由度が低い。さらに日本語変換がそもそも無く、Suggest のためのネットワーク追加は「オフラインが売り」の設計と真っ向から衝突する。得られるものは LatinIME ベースのモダンな UI だけで、欲しいもの（日本語変換・Suggest・記号面）は全部自作になる。
2. **Sumire が C の本命になる理由。** MIT で自由に改変でき、MVP で一番難しい日本語側（ローマ字→かな漢字変換、QWERTY 入力）をすでに持っている。フォークすれば、Google CGI transliterate API は必須ではなくフォールバック／任意の追加になる。残る作業は、英語 Suggest バーの追加、統一記号面への差し替え、INTERNET 権限の追加と明示トグル、の 3 点に絞れる。
3. **ただし Sumire も「オフライン至上主義」との衝突はある。** Suggest を入れるには `INTERNET` 権限を追加し、入力を Google へ送ることを明示するオプトインが必須になる。元の Sumire とは別ブランチ／別アプリとして扱い、オフライン変換を既定・Suggest を任意にする設計にしないと、フォーク元の価値を壊す。
4. **FlorisBoard は第 2 の土台。** Apache-2.0 でレイアウトの柔軟性が高いが、日本語変換もサジェストも無いため、C として選ぶと A（自作）に近い作業量になる。記号面のレイアウト機構だけ参考にする位置づけが合う。

## 進め方への反映（A / B / C の再評価）

- **A（Android IME を薄く自作）**: 依然として推奨。ただし日本語変換は transliterate API 依存になるため、落ちたときの代替（端末内 Mozc）が必須という計画案の指摘は変わらない。
- **B（Web 試作で感触だけ先に検証）**: 変わらず。Suggest／変換／記号配置の感触を Android 実装なしで確かめられる。
- **C（フォーク）**: 候補を **Sumire 一本に絞る**。FUTO は外す。Sumire フォークなら日本語変換は既製品で、作業は Suggest＋記号面に集中できる。ただしコードベース全体（IME サービス、辞書、学習、設定画面）を引き受ける点は計画案の注意どおり。

## 選ぶ前に 5 分でできること

ユーザーの手持ちは Android（moto g05）なので、作る前に Sumire を Play / F-Droid から
入れてローマ字 QWERTY の打鍵感と記号面を試すのが一番早い。気に入った部分はフォーク／自作の
どちらでも流用でき、合わない部分（記号配置など）がこのプロジェクトで直す場所になる。

## 検証済み（2026-11-06 19:55 JST、GitHub REST API で確認）

前版の「未確認」は解消しました。`gh` が通らなかったため、公開の GitHub REST API（認証なし）で直接確認しました。

- リポジトリ: https://github.com/KazumaProject/JapaneseKeyboard — 説明「スミレ - 完全オフラインの日本語キーボードアプリ」、MIT ライセンス、Kotlin が主言語（約14.2MB。ほかに HTML 約8.0MB、Java、C++、C など）。
- 規模: GitHub API の `size` は 1,135,608 KB（約1.1GB）。クローンは重い見込みで、浅いクローン（`--depth 1`）の検討が要ります。モジュール構成は `app` / `core` / `custom_keyboard` / `qwerty_keyboard` / `tenkey` / `gojuon_keyboard` / `symbol_keyboard` / `morse_keyboard` / `flexbox` / `zenz` など多数。`.gitmodules` に `zenz/src/main/cpp/llama.cpp`（azooKey/llama.cpp）のサブモジュールあり。
- 活発さ: ★368、フォーク41、オープン issue 38。最新コミットは 2026-11-01T18:50Z（Release 1.7.140 のマージ）、`pushed_at` は 2026-11-06T04:24Z。最新リリースは v1.7.140（2026-11-01 公開）、前版 v1.7.139（2026-10-27）。既定ブランチは `dev`（`main` ではない）。
- ビルド手順（README の開発者向け節より）: Android Studio Rabbit 1（2026.2.1）以上、Gradle Plugin 9.4.1、Gradle 9.6.0、Android SDK API 37、Gradle JDK は JetBrains Runtime 25。`git clone https://github.com/KazumaProject/JapaneseKeyboard.git` → `./gradlew installDebug`。ツールチェーンがかなり新しいため、手元の Android Studio の版数確認が先決です。
- 配布バリアント: `fullStandard`（zenz＋gemma 同梱、applicationId `com.kazumaproject.markdownhelperkeyboard`）、`liteStandard`、`liteFdroid`（後2者は zenz・gemma なし）。Suggest フォークの土台は `lite` 系が自然で、ビルド時に Hugging Face から GGUF モデルを落とす `zenz` の手間を避けられます。
- 訂正: 日本語変換は「辞書ベースのグラフ探索」という前版の表現より、README によれば mozc エンジン基盤（LOUDSトライ木辞書＋N-gram言語モデル、大規模辞書）です。変換の実力は前版の想定より上で、フォークで得られるものは大きい一方、引き受けるコードも相応に大きい点は変わりません。

## 未確認（残り）

- 1.1GB の内訳（履歴か辞書・モデル等の大容量ファイルか）は未切り分け。フォーク前に `git clone --depth 1` で実測するのが確実です。
- 手元の Android Studio が Rabbit 1（2026.2.1）以上かどうかは未確認。満たない場合はビルド前の更新が必要です。
