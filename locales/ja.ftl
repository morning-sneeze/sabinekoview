# SabiView 日本語
# { $app } にはアプリ名が入る。

menu-file = ファイル
menu-file-exit = 終了
menu-view = 表示
menu-view-fit-window = 画像をウィンドウに合わせる
menu-view-fit-large-only = 大きい画像だけウィンドウに合わせる
menu-view-original = そのままのサイズ
menu-view-zoom-in = ズームイン
menu-view-zoom-out = ズームアウト
menu-view-toggle-original-fit = 元のサイズ ⇔ ウィンドウに合わせる
menu-view-fullscreen = 全画面表示
menu-view-interpolate-out = 縮小時に補間する
menu-method = 拡大縮小の方式
menu-method-window-shrink = ウィンドウ表示：縮小方法
menu-method-window-enlarge = ウィンドウ表示：拡大方法
menu-method-fullscreen-shrink = 全画面表示：縮小方法
menu-method-fullscreen-enlarge = 全画面表示：拡大方法
menu-method-linear-light = リニア光で計算する（重い）
menu-view-menu-bar = メニューバー
menu-view-status-bar = ステータスバー
menu-view-interpolate = 拡大時に補間する
menu-list = リスト
menu-list-prev = 前のファイル
menu-list-next = 次のファイル
menu-list-first = 最初のファイル
menu-list-last = 最後のファイル
menu-other = その他
menu-other-language = 表示言語
language-auto = OSの設定に従う
menu-other-about = バージョン情報

empty-hint = 画像ファイルをここにドロップしてください
loading = 読み込み中…
error-load = 読み込めませんでした：{ $file }（{ $reason }）
error-not-image = 画像として読めるファイルがありません：{ $path }
warn-settings-readonly = 設定を保存できません。実行ファイルのフォルダに書き込めないためです：{ $dir }
warn-settings-broken = 設定ファイルが読めないので既定値で起動しました：{ $reason }
warn-settings-save = 設定を保存できませんでした：{ $reason }
warn-truncated = 画像の一部が欠けています（ファイルが途中で切れています）
menu-view-animate = アニメーション画像をアニメーション表示
menu-view-anim-keep-time = 遅れるときはフレームを飛ばして時間を合わせる
menu-view-anim-keep-time-tip = オフ：読むのが間に合わないときは、そのフレームを待ちます（全フレームを表示）。
    オン：間に合わないフレームは飛ばし、再生の時間を合わせます。
status-frame = フレーム { $frame } / { $count }
status-zoom = { $percent }%
about-text = { $app } { $version }
anim-stats = 1枚あたり：読み込み { $decode } ms ／ 表示の準備 { $prepare } ms ／ 指定の間隔 { $delay } ms
anim-stats-none = まだ測っていません
anim-stats-cached = 1周目を覚えたので、2周目からは読み込まずに再生しています
anim-stats-decode-bound = 読み込み（重ね合わせ）が間に合っていません。フレームを飛ばしても速くはなりません
anim-stats-prepare-bound = 表示の準備で遅れています。「フレームを飛ばして時間を合わせる」で時間どおりにできます
anim-stats-ok = 間に合っています
