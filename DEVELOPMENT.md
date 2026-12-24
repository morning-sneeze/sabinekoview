# 開発の手順

SabiNekoView のソースコードを変更、ビルドする人向けの説明です。使用方法は [README.md](README.md) と[ヘルプ](https://morning-sneeze.github.io/sabinekoview/)にあります。

## ビルドとテスト

```sh
cargo build --release   # target/release/ に実行ファイルを作成
cargo test              # テスト
```

- Rust は、`Cargo.toml` の `rust-version` 以降の版が必要です。
- Linux でのビルドに、追加のライブラリは必要ありません。Vulkan（または OpenGL ES）のドライバーと、X11 または Wayland のライブラリは、実行時に読み込みます。同梱はしません。Ubuntu と Linux Mint では、通常は最初から入っています（`libvulkan1`、`mesa-vulkan-drivers`、`libxkbcommon-x11-0` など）。
- Windows では、`scripts/build-windows.cmd` をダブルクリックすると、最新のコードを取得してビルドします。実行ファイルに Windows のユーザー名が残らないようにする指定も含みます。
- 起動に失敗した場合は、実行ファイルと同じフォルダーの `sabinekoview-error.log` に理由が記録されます。

プルリクエストを作成すると、GitHub Actions（`.github/workflows/ci.yml`）が Windows と Linux でビルドとテストを行います。文書（`.md`）だけの変更では動作しません。

提出する前に、次のコマンドでも確認できます。

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
scripts/check-no-c.sh          # C/C++ をビルドしていないこと（ビルドの後に実行）
scripts/check-user-paths.sh    # 実行ファイルに個人のフォルダー名が残っていないこと
cargo deny check               # ライセンス、脆弱性、使用しないクレート
```

## 方針

- **純 Rust**：C/C++ のライブラリは同梱もビルドもしません。`scripts/check-no-c.sh` と `cargo deny` で毎回確認します。例外は次の 2 つです。
  - Windows 版の実行ファイルには、起動に必要な Microsoft Visual C++ ランタイムの一部が含まれます（`build.rs` で静的にリンク）。「Visual C++ 再頒布可能パッケージ」のインストールを不要にするためです。
  - `wayland-backend` は `cc` クレートに依存しますが、C をビルドする機能（`log`）は無効にしています。
- **ライセンス**：MIT です。依存するクレートも、MIT などの緩いライセンスのものだけを使用します（`deny.toml`）。
- **GUI**：winit、wgpu、egui を、eframe を通して使用します。配色はどの OS でも同じです。
- **フォント**：同梱せず、OS のフォントを読み込みます（日本語、中国語、韓国語、その他の順につなぎます）。設定の `font_file` でフォントファイルも指定できます。

## ファイルの場所

| 内容 | 場所 |
| --- | --- |
| アプリ名、URL、設定ファイルの名前 | `src/app_info.rs`。アプリ名はこの 1 か所にまとめています。 |
| 画面の文字 | `locales/ja.ftl` と `locales/en.ftl`（Fluent）。コードには直接書きません。 |
| 色 | `src/theme.rs`。文字と印の見やすさ（WCAG 2.2 の AA）をテストで確認します。 |
| ヘルプの文章 | `help/ja.md` と `help/en.md` |
| ヘルプのページ（生成されるファイル） | `docs/` |
| リリースノート | `release-notes/（バージョン）.md` |

設定ファイル `sabinekoview.toml` がなく、以前の名前の `sabiview.toml` がある場合は、その内容を引き継ぎます。

## ヘルプの更新

`docs/` の HTML は、`help/` の文章から作成します。文章を変更した場合と、キーやマウスの初期設定、機能の名前を変更した場合は、次のコマンドで作り直します。作り直していない場合は、テストが失敗します。

```sh
UPDATE_HELP=1 cargo test pages_are_up_to_date
```

画面の名前やキーは直接書かず、次の形で書きます。作成するときに、実際の名前やキーに置き換わります。詳しくは `src/help.rs` の `labels` にあります。

| 書き方 | 置き換わる内容 |
| --- | --- |
| `{>menu-file>menu-file-open}` | メニューの道順 |
| `{=menu-file-open}` | 画面の項目の名前 |
| `{@open}` | 初期設定のキーやマウスの操作 |

`docs/` は、main に入ると GitHub Pages で公開されます。実行ファイルにも含まれます。

## 依存するクレートの変更

依存を変更した場合は、ライセンスの一覧を作り直します（[cargo-about](https://github.com/EmbarkStudios/cargo-about) を使用）。

```sh
cargo about generate about.hbs -o THIRD-PARTY-LICENSES.md
```

一覧に決まって入れる文章は `about.hbs`、許可するライセンスは `about.toml` と `deny.toml` にあります。

## 配布と公開

配布するファイルは `scripts/package.sh` で作成します。含めるのは、実行ファイル、`LICENSE`、`THIRD-PARTY-LICENSES.md` の 3 つだけです。実行ファイルを配布する場合は、必ずこの 2 つの文書を添えてください。プルリクエストの GitHub Actions でも同じ手順で作成し、実行結果の「Artifacts」に置きます。

1. `Cargo.toml` の `version` を変更し、`release-notes/（バージョン）.md` に説明を書いて、main に入れます。
2. GitHub の Actions の画面で「Release draft」を選び、「Run workflow」をクリックします。自動では動作しません。
3. Releases の画面に作成された下書きの、文章とファイルを確認します。
4. 下書きの「Publish release」をクリックします。このときにタグが付き、公開されます。

Linux 版は、古い環境でも動作するように Ubuntu 22.04 でビルドします（glibc 2.35 以降）。
