# SabiNekoView

MassiGra 0.45 の操作方法を参考にした画像ビューアーです。
Windows と Linux で動作します。フォルダーや書庫（zip など）の中の画像を次々に表示でき、簡単な編集もできます。無料で使用できます。

SabiNekoView は、画像ビューアー MassiGra の操作方法を参考にして、独自に開発したソフトウェアです。MassiGra の作者とは関係がなく、提携や承認も受けていません。SabiNekoView に関する問い合わせを、MassiGra の作者に送らないでください。

**ダウンロード：[Releases](https://github.com/morning-sneeze/sabinekoview/releases)**　｜　[ヘルプ](https://morning-sneeze.github.io/sabinekoview/)　｜　[English](#english)

## 動作環境

| OS | 条件 |
| --- | --- |
| Windows | Windows 11（64bit の Intel / AMD の CPU）。DirectX 12 を使用します。 |
| Linux | 64bit（x86_64）で、glibc 2.35 以降のもの。Ubuntu 22.04、Linux Mint 21、Debian 12、Fedora 36 と、それぞれの以降の版が該当します。Vulkan または OpenGL ES のドライバーを使用します。 |

Windows 10 は対応の対象外です。動作は確認していません。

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

| 分類 | 内容 |
| --- | --- |
| 画像の形式 | BMP、GIF、JPEG、PNG、APNG、WebP、JPEG XL、SVG。アニメーションも再生します。 |
| 書庫 | zip、7z、tar（tar.gz、tar.bz2、tar.xz）の中の画像を、展開せずに表示します。 |
| 画像の切り替え | 前後の画像やフォルダーへの移動、並べ替え、サムネイル、自動スライド、しおり、最近開いたファイル |
| 表示 | 拡大、縮小、回転、全画面表示、見開きで表示する漫画モード、撮影情報（Exif）の表示。埋め込みのカラープロファイル（ICC）にも対応します。 |
| ファイルの操作 | 名前の変更、移動、コピー、削除、他のアプリで開く |
| 編集 | 切り抜き、サイズの変更、回転、反転、明るさや色の調整、シャープ、ぼかし。元に戻す操作もできます。 |
| 保存 | BMP、GIF、JPEG、PNG、WebP（ロスレス） |
| OS との連携 | 印刷、壁紙の設定、ファイルの関連付け |
| 設定 | キーとマウスの割り当て、4 種類の配色、日本語と英語の表示、設定の検索、書き出し、読み込み |

AVIF、HEIC、RAR、パスワード付きの書庫、書庫の中の書庫には対応していません。Windows 版と Linux 版で異なる点は、[ヘルプの一覧](https://morning-sneeze.github.io/sabinekoview/ja.html#os-differences)にあります。

## 基本の操作

キーとマウスの初期設定は、MassiGra 0.45 に合わせています。割り当ては「その他 > キーとマウスの設定」で変更できます。

| 目的 | 操作 |
| --- | --- |
| 画像を開く | ウィンドウにファイルかフォルダーをドロップする、または O |
| 次の画像、前の画像 | ホイール、→ と ←、Space と BackSpace |
| 次のフォルダー、前のフォルダー | ↓ と ↑ |
| 拡大、縮小 | Ctrl キーを押しながらホイール |
| ウィンドウに合わせる、元のサイズ | F、G |
| 全画面表示 | Enter、左ダブルクリック |
| メニュー | 右クリック |
| ヘルプ | F1 |
| 終了 | Esc |

ほかの操作は、ヘルプの[初期設定のキー](https://morning-sneeze.github.io/sabinekoview/ja.html#default-keys)と[マウス操作](https://morning-sneeze.github.io/sabinekoview/ja.html#default-mouse)に、コマンドラインで指定できるオプションは[起動オプション](https://morning-sneeze.github.io/sabinekoview/ja.html#launch)にあります。

## このソフトについて

- Rust で書いています。C/C++ のライブラリは使用していません。ただし、Windows 版の実行ファイルには、起動に必要な Microsoft Visual C++ ランタイムの一部が含まれます。
- フォントは同梱せず、OS のフォントを使用します。
- ライセンスは MIT です。

ビルドの方法など、開発の手順は [DEVELOPMENT.md](DEVELOPMENT.md) にあります。

## ライセンス

[MIT ライセンス](LICENSE)です。使用しているソフトウェアの著作権とライセンスは、[THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md) にあります。

## English

SabiNekoView is an image viewer for Windows and Linux. Its controls are modeled on those of MassiGra 0.45. It is independently developed software and is not affiliated with, associated with, or endorsed by the author of MassiGra. The user interface is available in Japanese and English.

- Download: [Releases](https://github.com/morning-sneeze/sabinekoview/releases) / Help: [English](https://morning-sneeze.github.io/sabinekoview/en.html)
- Windows 11 (64-bit, Intel or AMD), or 64-bit (x86_64) Linux with glibc 2.35 or later. Windows 10 is not supported and has not been tested.
- No installer. Extract the archive into a folder that you can write to, and run `sabinekoview`. The settings are saved in the same folder.
- The Windows version is not code-signed, so “Windows protected your PC” may appear. Make sure that you downloaded the file from the Releases page of this repository, and then click “More info” and “Run anyway”. If Smart App Control is on, Windows 11 may block the program.
- To uninstall, clear the file associations in the app (“Other > File associations”), remove the wallpaper if you set one with the app, and delete the folder.
