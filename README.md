# SabiNekoView

MassiGra 0.45 の操作方法を参考にした画像ビューアーです。Rust で書いています。
Windows と Linux で動作します。フォルダーや書庫（zip など）の中の画像を次々に表示でき、簡単な編集もできます。無料で使用できます。

SabiNekoView は、画像ビューアー MassiGra の操作方法を参考にして、独自に開発したソフトウェアです。MassiGra の作者とは関係がなく、提携や承認も受けていません。SabiNekoView に関する問い合わせを、MassiGra の作者に送らないでください。

**ダウンロード：[Releases](https://github.com/morning-sneeze/sabinekoview/releases)**　｜　[ヘルプ](https://morning-sneeze.github.io/sabinekoview/)　｜　[English](#english)

## 動作環境

| OS | 条件 |
| --- | --- |
| Windows | Windows 10 / 11（64bit の Intel / AMD の CPU）。DirectX 12 を使用します。 |
| Linux | 64bit（x86_64）で、glibc 2.35 以降のもの。Ubuntu 22.04、Linux Mint 21、Debian 12、Fedora 36 と、それぞれの以降の版が該当します。Vulkan または OpenGL ES のドライバーを使用します。 |

Linux 版の動作を実機で確認しているのは、Linux Mint（X11）です。

## インストールと起動

インストーラーはありません。設定は実行ファイルと同じフォルダーに保存されるため、書き込みのできるフォルダーに置いてください（Windows の `Program Files` は避けてください）。

### Windows

1. [Releases](https://github.com/morning-sneeze/sabinekoview/releases) から `sabinekoview-（バージョン）-windows-x86_64.zip` をダウンロードします。
2. zip を右クリックして「すべて展開」を選びます。
3. 展開したフォルダーの `sabinekoview.exe` をダブルクリックします。

### Linux

`sabinekoview-（バージョン）-linux-x86_64.tar.gz` をダウンロードし、展開して起動します。

```sh
tar -xzf sabinekoview-*-linux-x86_64.tar.gz
./sabinekoview/sabinekoview
```

### 「WindowsによってPCが保護されました」と表示された場合

実行ファイルに電子署名を付けていないため、初めて起動するときに、Microsoft Defender SmartScreen の警告が表示されることがあります。警告は、署名がなく、ダウンロードされた回数も少ないファイルに表示されるもので、ウイルスが見つかったという意味ではありません。

1. ダウンロード元が、このリポジトリの Releases であることを確認します。
2. 必要に応じて、下の方法でファイルの SHA-256 を確認します。
3. 警告の画面で「詳細情報」をクリックし、「実行」をクリックします。

Windows 11 の「スマート アプリ コントロール」がオンの場合は、署名のないアプリがブロックされ、起動できないことがあります。この機能には、アプリを個別に許可する方法がありません（[Microsoft の説明](https://support.microsoft.com/ja-jp/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions)）。SabiNekoView のためにオフにすることは、おすすめしません。

### ダウンロードしたファイルの確認（SHA-256）

ファイルが公開したものと同じかどうかを確認できます。次のコマンドの結果を、Releases にある `SHA256SUMS.txt` の値と比べてください。大文字と小文字の違いは無視してかまいません。

```powershell
# Windows（PowerShell）。ダウンロードしたフォルダーで実行します。
Get-FileHash .\sabinekoview-*-windows-x86_64.zip
```

```sh
# Linux。SHA256SUMS.txt も同じフォルダーにダウンロードして実行します。
sha256sum -c --ignore-missing SHA256SUMS.txt
```

### 新しいバージョンへの更新

SabiNekoView を終了し、新しいバージョンのファイルを、今のフォルダーに上書きします。設定としおりは、そのまま使用できます。

### アンインストール

1. 関連付けをしている場合は、「その他 > 関連付け」で画像と書庫の「すべて外す」をクリックします。
2. 壁紙を設定している場合は、「その他 > 壁紙にする > 設定した壁紙を外す」を選びます。
3. SabiNekoView を終了し、フォルダーを削除します。

設定ファイル（`sabinekoview.toml`）としおり（`sabinekoview-bookmarks.toml`）も、同じフォルダーにあります。必要な場合は、削除する前に別の場所にコピーしてください。

## できること

- ウィンドウを開き、画像を1枚表示する（BMP / GIF / JPEG / PNG / WebP / JPEG XL / SVG）
- 書庫（zip・7z・tar・tar.gz・tar.bz2・tar.xz）の中の画像を、展開せずに、1つのフォルダーのように表示する。拡張子でなく中身で見分ける。中のフォルダーごとにまとめて並べ、Shift_JIS などで書かれた古い zip のファイル名も読む。パスワード付きと RAR、書庫の中の書庫には対応しない
- 書庫の中のファイルは、コピーで取り出せる（名前の変更、移動、削除はできない）
- アニメーション（GIF / WebP / APNG / JPEG XL）を再生する。遅延0〜10msのフレームは100msとみなす。メニューで止めると最初のフレームだけを表示。別の画像から戻ってきたときは先頭から再生し、メニューで「続きから」にも変えられる
- 前後のファイルを別スレッドで先読みし、すぐに切り替える
- 拡大縮小エンジン：Simple / Linear / Integra / Mitchell / Catmull-Rom / Lanczos3 / Magic Kernel Sharp。ウィンドウ表示と全画面表示で、縮小・拡大の方式を別々に選べる。リニア光での計算も選べる
- SVG（縮めた .svgz も）は、表示する大きさが変わるたびに描き直すので、拡大しても線や文字がぼやけない。文字には OS のフォントを使う。安全のため、SVG が指しているほかのファイルやインターネットの画像は読まない（動く SVG は止まった絵になる）
- 色の管理：埋め込みの ICC プロファイル（JPEG・PNG・WebP・JPEG XL）、PNG の cICP / sRGB / gAMA・cHRM（今のブラウザーと同じ優先順）を sRGB に直して表示する。CMYK の JPEG にも対応
- 透明な部分は市松模様の上に表示する
- Exif の向きに従って回転する
- 表示オプション：ウィンドウを画像に合わせる / 画像をウィンドウに合わせる / 大きい画像だけウィンドウに合わせる / そのままのサイズ
- フィットオプション（収める・幅・高さ・幅か高さ）、回転オプション（左・右・縦長だけ・横長だけ・180°）、画像を中央に表示（外すと左上）
- 拡大縮小（ズームステップ・倍率の指定・ズーム固定）、左ドラッグでスクロール
- 同じフォルダー内の前後・最初・最後のファイルへ移る、決まった数だけスキップする
- ファイルの並び順：名前（自然順。Windows ではエクスプローラーと同じ規則）・更新日時・ファイルサイズ・拡張子・ランダム、逆順
- 前後の画像フォルダー（画像の無いものは飛ばす。書庫も1つのフォルダーとして、フォルダーの後にたどる）、同じ階層の前後のフォルダー、親フォルダーへ移る。順番を指定してジャンプする
- 最近開いたファイルの履歴（直接開いたものと、ほかの場所へ移る前や終わるときに見ていたもの。20個まで。読み込めなかったものは入れない）。設定すれば、起動時に前回終わったときのファイルを開く
- しおり：見ているファイル（書庫の中のページも）の場所を覚えておき、一覧から戻る。名前を付けられる。ファイルが無くなったものは、一覧で分かる。実行ファイルと同じフォルダーの `sabinekoview-bookmarks.toml` に保存する
- エクスプローラーから開いたときは、そのウィンドウの並び順で前後に移る（Windows）
- 多重起動せずに、動いているウィンドウで開く（設定で多重起動もできる）
- フォルダーを見張り、ファイルが増えたり、消えたり、名前が変わったりしたら一覧に反映する
- 表示中のファイルの名前の変更、移動、コピー、削除（ごみ箱へ、または直接）。移動とコピーの行き先は10個まで登録できる
- ファイル名やフォルダー名、パスをクリップボードに入れる
- 他のアプリで開く（9個まで登録できる。`"app.exe" /option "($f)"` のようにオプションも付けられる。書庫の中を見ているときに、書庫と中のファイルのどちらのパスを渡すかも選べる）
- クリップボードの画像を、新しいウィンドウで開く
- もう1つ起動する（空のウィンドウ、現在のファイル、今見えている画像をクリップボード経由で送る）
- サムネイル：フォルダーの画像を縮小して、画面いっぱいの一覧か、画面の下に並べて表示する（大きさは3段階）
- 画像の情報：大きさや形式と、撮影の情報（Exif：日時、機種、レンズ、露出、ISO、焦点距離、GPS など）を画像の右に出す
- 画像を編集する：左右への回転、上下・左右の反転。元に戻す・やり直しは、はじめは20回・1 GB まで（設定で変えられる）。保存しないで離れるときは確認する
- 範囲を選んで、切り出し、切り取り、コピー、貼り付けをする（透明度を保つ）。範囲の単位を決めたり、数値で指定したりもできる。新しい画像を作る、クリップボードの画像を開く
- 大きさを変える：拡大縮小（方式、明るさを正しく計算、縮小したあとのシャープ、解像度だけの変更）、画像サイズ（余白を付ける・切り取る）、角度を決めた回転
- 色を変える：自動コントラスト、自動レベル調整、レベル調整（ヒストグラム、赤・緑・青の個別）、明るさ・コントラスト・ガンマ、色合い・鮮やかさ、ネガポジ反転、グレイスケール。シャープとぼかし。画像を見ながら決められ、範囲を選んでいればその中だけに行う
- 保存する：BMP / GIF / JPEG / PNG / WebP（ロスレス）。画質、色の細かさ、圧縮レベル、透明な部分の扱いなどを形式ごとに選べる。埋め込みの色の情報（ICC）を残し、撮影の情報（Exif）とコメントを引き継ぐ。上書きは、別の名前に書き終えてから置き換えるので、途中で失敗しても元のファイルが残る
- 全画面表示
- 自動スライド（一定時間ごとに次へ。全画面、ランダム、くり返し、次のフォルダーも表示）
- ホバースクロール（ボタンを押さずに、カーソルの位置に合わせてスクロール）
- タッチ画面のジェスチャー：左右のスワイプで前後のファイル、2本指で拡大縮小とスクロール、長押しでメニュー
- 漫画モード：今の画像と次の画像をつなげて、見開きで表示する（右から左・左から右、最初の1枚と横長の画像は1枚で）
- キーとマウスの割り当てを自由に変えられる（「その他 > キーとマウスの設定」）
- 設定の検索：設定の画面の左上の欄（Ctrl+F）に言葉を入れると、キーとマウスの設定も含めて、合う項目が並ぶ。選ぶとその項目のページを開く
- 設定の書き出しと読み込み：設定の画面の「書き出しと読み込み」で、しおりと一緒にファイルに保存したり、読み込んだりする。読み込んだしおりは、今のしおりに足す。読み込む前の設定に戻せる
- 右クリックメニュー
- 配色は「OSの設定に合わせる」「ライト」「ダーク」「SabiNeko」から選べる（「その他 > 配色」）
- 表示言語は日本語と英語（OSの設定に従うか、メニューで選ぶ）
- 関連付け：「その他 > 関連付け」で、チェックを付けた形式を OS に登録し、外すと解除する（管理者権限は不要）。実行ファイルを移したら、同じ画面で直す
  - Windows：既定のアプリにするのは Windows の設定で行う
  - Linux：使う人のフォルダーに `.desktop` ファイルを置く（アプリのメニューにも出る）。同じ画面で既定のアプリにもできる
- 壁紙：「その他 > 壁紙にする」で、表示中の画像を壁紙にする（中央、並べる、画面いっぱいなど。Linux では、置き方をデスクトップが決めることがある）。設定した壁紙を外して、背景の色だけにもできる
- 印刷：「ファイル > 印刷」（Ctrl+P）で、見本を見ながら、余白、大きさ（余白の内側いっぱい、DPI 値のとおり、指定した大きさ）、位置を決めて印刷する。Linux では xdg-desktop-portal の印刷の画面を使い、無い環境では PDF にして開く
- ヘルプ：「その他 > ヘルプ」（F1 キー）で、使い方をブラウザーに出す（インターネットには接続しない）。今のキーとマウスの割り当ては「その他 > キーとマウスの一覧」で見られる。設定や印刷などの画面の「？」を押すと、その画面の説明が開く
- 設定は実行ファイルと同じフォルダーの `sabinekoview.toml` に保存する（ポータブル運用）。前の名前の `sabiview.toml` しか無いときは、それを読んで引き継ぐ

## 開き方

- 実行ファイルに画像ファイル（またはフォルダー、書庫）を渡す：`sabinekoview 画像.png`。書庫の中のファイルは `sabinekoview 本.zip/1/01.png` のように指定できる
- ウィンドウに画像ファイルや書庫をドロップする
- 「ファイル > 開く」（O キー）で選ぶ。OS の標準の画面が出る（Linux では xdg-desktop-portal が要る。Linux Mint などでは最初から入っている）

### 起動オプション

| オプション | 働き |
| --- | --- |
| `/slide` | 開いてすぐに自動スライドを始める（`sabinekoview /slide フォルダー` のように使う） |
| `/getclip` | クリップボードの画像を、新しいウィンドウで開く |
| `/blank` | 何も開かずに起動する（前回のファイルを開く設定でも） |
| `/newwnd` | 多重起動しない設定でも、別のウィンドウで開く |
| `/user=名前` | 別の設定で起動する。設定としおりは、実行ファイルと同じフォルダーの `user/名前/` に保存する |

## 操作（標準の割り当て。MassiGra 0.45 の既定に合わせてある）

| 操作 | キー・マウス |
| --- | --- |
| 次のファイル | Space / → / テンキーの0 / ホイール下 |
| 前のファイル | BackSpace / ← / テンキーの. / ホイール上 |
| 最初 / 最後のファイル | Ctrl+Home / Ctrl+End |
| 前へ / 次へスキップ | Ctrl+PageUp / Ctrl+PageDown |
| 漫画モード | Ctrl+G（右から左に読むときは、← と → が逆になる） |
| 前 / 次の画像フォルダー | ↑ / ↓ |
| 同じ階層の前 / 次のフォルダー、親フォルダー | Ctrl+↑ / Ctrl+↓、Ctrl+BackSpace |
| ジャンプ | J |
| 自動スライド / ダイアログを出さずに開始・停止 | A / Shift+A |
| ホバースクロール | Ctrl+H |
| ランダムなファイルへ | Ctrl+M |
| 開く | O |
| しおりを付ける / しおりの一覧 | B / Shift+B |
| 名前を変更 / 移動 / コピー | F2 / F7 / F8 |
| 削除 / 直接削除（ごみ箱に入れない） | Delete / Shift+Delete |
| 登録アプリ1〜9で開く / 他のアプリで開くメニュー | Ctrl+1〜Ctrl+9 / X |
| クリップボードへ：ファイル名 / フルパス | Ctrl+N / Ctrl+Shift+N |
| クリップボードへ：フォルダー名 / フォルダーのパス | Alt+N / Alt+Shift+N |
| 再読み込み / ファイルリストを更新 | Shift+R / F5 |
| ズームイン / ズームアウト | + / ; / - / Ctrl+ホイール / X1 ドラッグ / タッチパッドのピンチ |
| ズーム（倍率を指定） / ズーム固定 | Shift+Z / Shift+L |
| 元のサイズで表示 / ウィンドウに合わせる | G / F（X2 クリックで交互に） |
| スクロール | 左ドラッグ / Shift+矢印（少し） / PageUp・PageDown（半画面） / Home・End（端へ）。Shift を押すと横方向 / 左を押しながらホイール（縦） / 右を押しながらホイール（横） |
| 位置を指定してスクロール | テンキーの1〜9（NumLock がオンのとき） |
| サムネイルの一覧 / 画面の下に並べる | T / Shift+T（一覧では矢印などで選び、Enter で開く。Esc で閉じる） |
| 画像の情報 | I |
| 全画面表示 | Enter / 左ダブルクリック |
| 最小化 | M |
| キャプション / メニューバー / ステータスバー | Ctrl+Shift+C / Ctrl+Shift+M / Ctrl+Shift+S |
| メニュー | 右クリック / アプリケーションキー / Shift+F10 |
| 印刷 | Ctrl+P |
| 上書き保存 / 名前を付けて保存 | Ctrl+S / S |
| 元に戻す / やり直し | Ctrl+Z / Ctrl+Y |
| 選択モード | Ctrl+Space |
| 切り取り / コピー / 貼り付け | Ctrl+X / Ctrl+C / Ctrl+V |
| 画像を閉じる | D |
| 拡大縮小 | Ctrl+R |
| レベル調整 / 明るさ調整 | Ctrl+L / Ctrl+B |
| 左に回転 / 右に回転 | L / R |
| 上下反転 / 左右反転 | V / H |
| 壁紙にするメニュー | W |
| ヘルプ | F1 |
| 終了 | Esc / 中クリック |

Wayland では、テンキーを普通の数字キーと見分けられないため、テンキー専用の割り当ては使えません（Windows と X11 では使えます）。

## ビルド

```sh
cargo build --release
```

Linux で動かすには、実行時に Vulkan（または OpenGL ES）のドライバーと、X11 または Wayland のライブラリが要ります
（ビルド時には要りません。どれも実行時に読み込むだけで、同梱はしません）。
Ubuntu / Linux Mint では、ふつうは最初から入っています（`libvulkan1`、`mesa-vulkan-drivers`、`libxkbcommon-x11-0` など）。

Windows 版は Visual C++ 再頒布可能パッケージが無くても起動します（`build.rs` で VC ランタイムを静的にリンクしています）。
起動に失敗したときは、実行ファイルと同じフォルダーの `sabinekoview-error.log` に理由が書かれます。

### 配布するファイルと公開の手順

配布するファイルは `scripts/package.sh` で作ります。PR ごとの CI でも、公開するときと同じ手順で作り、実行結果の「Artifacts」に置きます。

1. `Cargo.toml` の `version` を上げ、`release-notes/（バージョン）.md` に説明を書き、main に入れる
2. GitHub の Actions の画面で「Release draft」を選び、「Run workflow」を押す（自動では動きません）
3. Releases の画面にできた下書きの、文章とファイルを確かめる
4. 下書きの「Publish release」を押す。このときに初めてタグが付き、公開される

## 方針

- 純Rust：C/C++ のライブラリは同梱もビルドもしない。`scripts/check-no-c.sh` と `cargo deny` で毎回確かめる
- ライセンスは MIT。依存も緩いライセンスのものだけを使う（`deny.toml`）
- GUI は winit + wgpu + egui（eframe 経由）。配色はどのOSでも同じ。色は `src/theme.rs` にまとめてあり、文字と印の見やすさ（WCAG 2.2 の AA）をテストで確かめる
- アプリ名は `src/app_info.rs` の1か所にまとめてある
- 画面の文字は `locales/*.ftl`（Fluent）に置き、コードには直接書かない
- ヘルプの文章は `help/ja.md` と `help/en.md` にある。直したら（キーの既定を変えたときも）`UPDATE_HELP=1 cargo test pages_are_up_to_date` で `docs/` の HTML を作り直す。画面に出る名前は `{>menu-file>menu-file-open}`、最初の割り当ては `{@open}` のように書くと、本当の名前やキーに置き換わる（書き方は `src/help.rs` の `labels`）。`docs/` は GitHub Pages でそのまま公開でき、実行ファイルにも入る
- フォントは同梱せず、OSのフォントを読む（日本語→中国語→韓国語→その他の順につなぐ）。設定の `font_file` でフォントファイルも指定できる

## English

SabiNekoView is an image viewer for Windows and Linux. Its controls are modeled on those of MassiGra 0.45. It is independently developed software and is not affiliated with, associated with, or endorsed by the author of MassiGra. The user interface is available in Japanese and English.

- Download: [Releases](https://github.com/morning-sneeze/sabinekoview/releases) / Help: [English](https://morning-sneeze.github.io/sabinekoview/en.html)
- Windows 10 / 11 (64-bit, Intel or AMD), or 64-bit (x86_64) Linux with glibc 2.35 or later
- No installer. Extract the archive into a folder that you can write to, and run `sabinekoview`. The settings are saved in the same folder.
- The Windows version is not code-signed, so “Windows protected your PC” may appear. Make sure that you downloaded the file from the Releases page of this repository, and then click “More info” and “Run anyway”. If Smart App Control is on, Windows 11 may block the program.
- To uninstall, clear the file associations in the app (“Other > File associations”), remove the wallpaper if you set one with the app, and delete the folder.

## ライセンス

MIT（[LICENSE](LICENSE)）

使用している部品の著作権とライセンスは [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md) にあります。
実行ファイルを配るときは、この2つのファイルを必ず添えてください。
依存を変えたら `cargo about generate about.hbs -o THIRD-PARTY-LICENSES.md` で作り直します。
