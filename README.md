# SabiNekoView

MassiGra 0.45 の操作の仕様を受け継ぐ画像ビューアーです。Rust で書いています。
対象は Windows 10/11 と Linux（X11・Wayland）の 64bit です。

> 開発中です。いまは段階1（表示の中核）までできています。

## できること

- ウィンドウを開き、画像を1枚表示する（BMP / GIF / JPEG / PNG / WebP）
- アニメーション（GIF / WebP / APNG）を再生する。遅延0〜10msのフレームは100msとみなす。メニューで止めると最初のフレームだけを表示
- 前後のファイルを別スレッドで先読みし、すぐに切り替える
- 拡大縮小エンジン：Simple / Linear / Integra / Mitchell / Catmull-Rom / Lanczos3 / Magic Kernel Sharp。ウィンドウ表示と全画面表示で、縮小・拡大の方式を別々に選べる。リニア光での計算も選べる
- 色の管理：埋め込みの ICC プロファイル（JPEG・PNG・WebP）、PNG の cICP / sRGB / gAMA・cHRM（今のブラウザーと同じ優先順）を sRGB に直して表示する。CMYK の JPEG にも対応
- 透明な部分は市松模様の上に表示する
- Exif の向きに従って回転する
- 表示オプション：ウィンドウを画像に合わせる / 画像をウィンドウに合わせる / 大きい画像だけウィンドウに合わせる / そのままのサイズ
- フィットオプション（収める・幅・高さ・幅か高さ）、回転オプション（左・右・縦長だけ・横長だけ・180°）、画像を中央に表示（外すと左上）
- 拡大縮小（ズームステップ・倍率の指定・ズーム固定）、左ドラッグでスクロール
- 同じフォルダー内の前後・最初・最後のファイルへ移る（名前の自然順）
- 全画面表示
- 表示言語は日本語と英語（OSの設定に従うか、メニューで選ぶ）
- 関連付け（Windows）：「その他 > 関連付け」で、開ける形式を Windows に登録する（管理者権限は不要）。既定のアプリにするのは Windows の設定で行う。実行ファイルを移したら登録し直す
- 設定は実行ファイルと同じフォルダーの `sabinekoview.toml` に保存する（ポータブル運用）。前の名前の `sabiview.toml` しか無いときは、それを読んで引き継ぐ

## 開き方

- 実行ファイルに画像ファイル（またはフォルダー）を渡す：`sabinekoview 画像.png`
- ウィンドウに画像ファイルをドロップする

（「開く」ダイアログは段階3で入れます）

## 操作（MassiGra 0.45 の既定に合わせる。段階2でキー設定・マウス設定を入れる）

| 操作 | キー・マウス |
| --- | --- |
| 次のファイル | Space / → / ホイール下 |
| 前のファイル | BackSpace / ← / ホイール上 |
| 最初 / 最後のファイル | Ctrl+Home / Ctrl+End |
| ズームイン / ズームアウト | + / ; / - / Ctrl+ホイール / タッチパッドのピンチ |
| ズーム（倍率を指定） / ズーム固定 | Shift+Z / Shift+L |
| 元のサイズで表示 / ウィンドウに合わせる | G / F（X2 クリックで交互に） |
| スクロール | 左ドラッグ / Shift+矢印（少し） / PageUp・PageDown（半画面） / Home・End（端へ）。Shift を押すと横方向 |
| 全画面表示 | Enter / 左ダブルクリック |
| 最小化 | M |
| キャプション / メニューバー / ステータスバー | Ctrl+Shift+C / Ctrl+Shift+M / Ctrl+Shift+S |
| 終了 | Esc / 中クリック |

テンキー専用の割り当て（位置指定スクロール、Num0・Num. で前後）は、テンキーを普通の数字キーと見分ける方法ができてから入れます。

## ビルド

```sh
cargo build --release
```

Linux で動かすには、実行時に Vulkan（または OpenGL ES）のドライバーと、X11 または Wayland のライブラリが要ります
（ビルド時には要りません。どれも実行時に読み込むだけで、同梱はしません）。
Ubuntu / Linux Mint では、ふつうは最初から入っています（`libvulkan1`、`mesa-vulkan-drivers`、`libxkbcommon-x11-0` など）。

CI で作った Linux 版は `sabinekoview-linux-x86_64.tar.gz` です。展開すると実行権限の付いた `sabinekoview` ができます。
起動に失敗したときは、実行ファイルと同じフォルダーの `sabinekoview-error.log` に理由が書かれます。

## 方針

- 純Rust：C/C++ のライブラリは同梱もビルドもしない。`scripts/check-no-c.sh` と `cargo deny` で毎回確かめる
- ライセンスは MIT。依存も緩いライセンスのものだけを使う（`deny.toml`）
- GUI は winit + wgpu + egui（eframe 経由）。ダークテーマはどのOSでも同じ
- アプリ名は `src/app_info.rs` の1か所にまとめてある
- 画面の文字は `locales/*.ftl`（Fluent）に置き、コードには直接書かない
- フォントは同梱せず、OSのフォントを読む（日本語→中国語→韓国語→その他の順につなぐ）。設定の `font_file` でフォントファイルも指定できる

## ライセンス

MIT（[LICENSE](LICENSE)）

使っている部品の著作権とライセンスは [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md) にあります。
実行ファイルを配るときは、この2つのファイルを必ず添えてください。
依存を変えたら `cargo about generate about.hbs -o THIRD-PARTY-LICENSES.md` で作り直します。
