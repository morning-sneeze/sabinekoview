> **キーとマウスの操作について**
> このページには、初期設定の操作を載せています。割り当てを変更したあとの操作は、{>menu-other>menu-input-list}で確認できます。

## 基本の操作 {#basics}

よく使う機能と、初期設定の操作です。どの機能も、メニューから選ぶこともできます。

| 目的 | 操作 |
| --- | --- |
| 画像を開く | {@open} |
| 次の画像を表示する | {@right_file} {@next} |
| 前の画像を表示する | {@left_file} {@prev} |
| 次のフォルダーに移動する | {@next_folder} |
| 前のフォルダーに移動する | {@prev_folder} |
| 拡大する | {@zoom_in} |
| 縮小する | {@zoom_out} |
| 滑らかに拡大、縮小する | {zoom} |
| ウィンドウに合わせる | {@fit_to_window} |
| 元のサイズで表示する | {@original_size} |
| 全画面表示を切り替える | {@fullscreen} |
| サムネイルの一覧を表示する | {@thumb_grid} |
| メニューを表示する | {@popup_root} |
| 終了する | {@exit} |

> **全画面表示のとき**
> 全画面表示で終了の操作をすると、全画面表示を解除するのではなく、{app} が終了します。ウィンドウに戻すには、もう一度{>menu-view-fullscreen}の操作をしてください。

設定や印刷などの画面にある「？」をクリックすると、このページの該当する箇所が開きます。

## 画像を開く {#open}

次のいずれかの方法で開きます。

- 画像ファイル、フォルダー、書庫のいずれかを、ウィンドウにドロップする。
- {>menu-file>menu-file-open}で、画像ファイルか書庫を選ぶ。
- エクスプローラーなどで画像ファイルを右クリックし、{app} を選ぶ。先に[関連付け](#assoc)が必要です。

画像を開くと、同じフォルダーにあるほかの画像も続けて見られます。フォルダー内のファイルが増えたり減ったりすると、自動的に反映されます。

最近開いたファイルは、{>menu-file>menu-file-history}に 20 個まで表示されます。

### 対応している形式 {#formats}

| 種類 | 形式 |
| --- | --- |
| 画像 | BMP、GIF、JPEG、PNG、APNG、WebP、JPEG XL、SVG |
| 書庫 | zip（cbz）、7z（cb7）、tar（cbt）、tar.gz、tar.bz2、tar.xz |

書庫は、展開しなくても 1 つのフォルダーのように開けます。パスワード付きの書庫、RAR、書庫の中にある書庫には対応していません。

### 別のウィンドウで開く {#windows}

{>menu-file>menu-new-window}から選びます。2 枚の画像を見比べるときなどに使います。

| 項目 | 説明 |
| --- | --- |
| {=menu-new-window-blank} | 何も開いていないウィンドウを開きます。 |
| {=menu-new-window-file} | 表示中のファイルを、別のウィンドウでも開きます。 |
| {=menu-new-window-image} | 表示中の画像を、クリップボードにコピーしてから、新しいウィンドウで開きます。編集中の画像も、そのままの状態で渡せます。 |

ほかのアプリでコピーした画像は、{>menu-file>menu-paste-image}で開けます。

### {=assoc-title} {#assoc}

{>menu-other>menu-other-assoc}で、{app} で開けるようにするファイルの形式を選びます。

| 項目 | 説明 |
| --- | --- |
| {=assoc-images}、{=assoc-archives} | オンにした形式は、ファイルの右クリックメニューから {app} で開けるようになります。変更はすぐに反映されます。 |
| {=assoc-fix-exe} | 実行ファイルを別の場所に移動したときに表示されます。クリックすると、現在の場所で登録し直します。 |
| {=assoc-open-settings}（Windows） | Windows の設定を開きます。{app} を既定のアプリに選ぶと、ファイルをダブルクリックして開けるようになります。 |
| {=assoc-set-default}（Linux） | オンにした形式について、{app} を既定のアプリにします。ファイルをダブルクリックして開けるようになります。 |

## 画像を切り替える {#move}

画像やフォルダーの移動は、{>menu-list}メニューにあります。

| 項目 | 説明 |
| --- | --- |
| {=menu-list-prev}、{=menu-list-next} | 前、または次の画像を表示します。 |
| {=menu-list-skip-prev}、{=menu-list-skip-next} | 決まった数だけ飛ばして移動します。数は[設定](#settings-move)で変更できます。 |
| {=menu-list-first}、{=menu-list-last} | フォルダーの最初、または最後の画像を表示します。 |
| {=menu-list-prev-folder}、{=menu-list-next-folder} | 画像のあるフォルダーか書庫に移動します。画像のないフォルダーは飛ばし、必要に応じて上や下の階層にも移動します。 |
| {=menu-list-prev-sibling}、{=menu-list-next-sibling} | 同じ階層にある、隣のフォルダーに移動します。画像のないフォルダーも飛ばしません。 |
| {=menu-list-parent} | 1 つ上の階層のフォルダーに移動します。 |
| {=menu-list-refresh} | フォルダーの内容を読み直します。 |

### {=menu-sort} {#sort}

{>menu-list>menu-sort}で、名前、更新日時、ファイルサイズ、拡張子、ランダムのいずれかを選びます。

| 項目 | 説明 |
| --- | --- |
| {=menu-sort-explorer}（Windows） | 同じフォルダーを開いているエクスプローラーのウィンドウと、同じ順序で並べます。エクスプローラーからファイルを開いたときは、自動的にこの順序になります。 |
| {=menu-sort-reverse} | 選んだ並び順を逆にします。 |
| {=menu-sort-natural} | 名前に含まれる数字を、数値の小さい順に並べます。オフにすると、1.jpg、10.jpg、2.jpg のような順序になります。 |

### {=menu-thumbnails} {#thumbnails}

フォルダー内の画像を縮小して並べ、クリックして選べます。

| 項目 | 説明 |
| --- | --- |
| {=menu-thumb-grid} | ウィンドウ全体に並べます。画像をクリックするか、矢印キーで選んで Enter キーを押すと、その画像を表示します。Esc キーを押すと、元の表示に戻ります。 |
| {=menu-thumb-strip} | 画像の下に 1 列で並べます。 |
| {=thumbs-small}、{=thumbs-medium}、{=thumbs-large} | サムネイルの大きさを選びます。 |

### {=jump-title} {#jump}

{>menu-list>menu-list-jump}で、フォルダー内の何番目の画像を表示するかを指定します。

| 項目 | 説明 |
| --- | --- |
| {=jump-number} | 番号を入力するか、つまみを動かして指定します。 |
| {=jump-preview} | 移動先の画像を縮小して表示します。画像の読み込みに時間がかかるときは、オフにすると操作が軽くなります。 |

### {=slide-title} {#slide}

{>menu-list>menu-list-slide}で、一定の時間ごとに次の画像を表示します。止めるには、{>menu-list>menu-list-slide-stop}を選びます。

| 項目 | 説明 |
| --- | --- |
| {=slide-fullscreen} | 全画面表示で開始します。止めると、元の表示に戻ります。 |
| {=slide-random} | 画像をランダムな順序で表示します。 |
| {=slide-repeat} | 最後の画像まで表示したら、最初の画像に戻って続けます。 |
| {=slide-next-folder} | フォルダーの最後まで表示したら、次の画像フォルダーに移動して続けます。 |
| {=slide-only-below} | 次の画像フォルダーに移動する範囲を、開始したフォルダーと、その下の階層に限ります。 |
| {=slide-seconds} | 1 枚の画像を表示する秒数です。0.1 秒から指定できます。 |

### {=bookmarks-title} {#bookmarks}

{>menu-file>menu-bookmarks>menu-bookmark-add}で、表示中の画像をしおりに登録します。書庫の中の画像も登録できます。登録した画像は、{>menu-file>menu-bookmarks}から開けます。メニューには新しいものから 10 個まで表示され、すべてのしおりは{>menu-bookmark-list}で確認できます。

| 項目 | 説明 |
| --- | --- |
| {=bookmarks-open} | 選んだしおりの画像を開きます。ダブルクリックしても開けます。 |
| {=bookmarks-rename} | しおりの名前を変更します。ファイル名は変わりません。 |
| {=bookmarks-remove} | しおりを一覧から削除します。ファイルは削除されません。 |

## 表示を変更する {#view}

表示の設定は、{>menu-view}メニューにあります。ここで変更しても、画像ファイルは変わりません。

### 表示の大きさ {#fit}

{>menu-view>menu-view-display-option}で、画像を表示する大きさを選びます。

| 項目 | 説明 |
| --- | --- |
| {=menu-view-window-to-image} | 画像の大きさに合わせて、ウィンドウの大きさを変えます。 |
| {=menu-view-fit-window} | 画像がウィンドウに収まるように、拡大または縮小します。 |
| {=menu-view-fit-large-only} | ウィンドウより大きい画像だけを縮小します。初期設定ではこれが選ばれています。 |
| {=menu-view-original} | 拡大も縮小もせずに表示します。 |

{>menu-view>menu-view-fit-option}では、画像全体が収まるようにするか、幅や高さに合わせるかを選びます。

### ズームとスクロール {#zoom}

- 拡大、縮小するには、{>menu-view>menu-view-zoom}から選ぶか、Ctrl キーを押しながらホイールを回します。Windows では、タッチパッドで 2 本の指を広げたり狭めたりする操作も使用できます。
- {>menu-view-zoom-lock}をオンにすると、次の画像も同じ倍率で表示します。
- 画像がウィンドウからはみ出しているときは、画像をドラッグするとスクロールします。
- {>menu-view>menu-view-hover-scroll}をオンにすると、ボタンを押さずに、カーソルを動かすだけでスクロールします。

### {=menu-view-rotate-option} {#rotate-view}

{>menu-view>menu-view-rotate-option}で、画像を回転して表示します。縦長の画像だけ、または横長の画像だけを回転することもできます。画像ファイルの向きを変えるには、[画像を編集する](#edit)をご覧ください。

### {=menu-view-quality} {#quality}

{>menu-view>menu-view-quality}で、拡大や縮小の計算方法を選びます。通常は、初期設定のままで問題ありません。

| 項目 | 説明 |
| --- | --- |
| {=menu-view-interpolate}、{=menu-view-interpolate-out} | 拡大や縮小をしたときに、画像を滑らかに表示します。オフにすると、ピクセルがそのまま見えます。 |
| {=menu-method-window-shrink} など | 縮小と拡大の方式を、ウィンドウ表示と全画面表示で別々に選びます。Lanczos3 は細部まで鮮明に、Linear は柔らかく表示します。Simple は補間をしません。 |
| {=menu-method-linear-light} | 明るさをより正確に計算します。細かい模様のある画像を縮小したときに、暗くなるのを防ぎます。 |

### {=menu-view-manga} {#manga}

{>menu-view>menu-view-manga>menu-view-manga}をオンにすると、2 枚の画像を並べて、本の見開きのように表示します。

| 項目 | 説明 |
| --- | --- |
| {=menu-manga-right-to-left}、{=menu-manga-left-to-right} | 本を読む向きを選びます。右から左に読むときは、左矢印キーで次の画像に進みます。 |
| {=menu-manga-one-back}、{=menu-manga-one-forward} | 1 枚だけ移動します。左右のページの組み合わせがずれているときに使います。 |
| {=menu-manga-single-landscape} | 横長の画像は、並べずに 1 枚で表示します。 |
| {=menu-manga-single-first} | フォルダーの最初の画像を、表紙として 1 枚で表示します。 |

### {=menu-view-animation} {#animation}

GIF、APNG、WebP、JPEG XL のアニメーションを再生します。{>menu-view>menu-view-animation}で、一時停止や、1 フレームずつの表示ができます。

| 項目 | 説明 |
| --- | --- |
| {=menu-view-animate} | オフにすると、最初のフレームだけを表示します。 |
| {=menu-view-anim-keep-time} | 読み込みが間に合わないときに、フレームを飛ばして再生の速さを保ちます。オフにすると、すべてのフレームを表示します。 |
| {=menu-view-anim-from-start}、{=menu-view-anim-resume} | ほかの画像から戻ってきたときに、どこから再生するかを選びます。 |

### {=menu-image-info} {#info}

{>menu-view>menu-image-info}をオンにすると、形式、大きさ、解像度、更新日時などを、画像の右側に表示します。アニメーション、WebP、JPEG XL の場合は、圧縮が可逆か非可逆かも表示します。写真の場合は、カメラやレンズ、露出などの撮影情報（Exif）も表示します。表示された値は、選択してコピーできます。

### バーとウィンドウ {#bars}

{>menu-view>menu-view-bars}で、メニューバー、ツールバー、ステータスバー、スクロールバーの表示を切り替えます。メニューバーを隠しているときも、画像を右クリックすると、同じメニューを表示できます。ステータスバーに表示する項目は、[設定](#settings-status)で選べます。

| 項目 | 説明 |
| --- | --- |
| {=menu-toolbar-auto} | ふだんはバーを隠しておき、カーソルを画像の上端に移動するとツールバーを、下端に移動するとステータスバーを表示します。全画面表示では、いつもこの動作になります。 |
| {=menu-toolbar-min-width} | ウィンドウを画像の大きさに合わせるときに、ツールバーのボタンがすべて見える幅を保ちます。 |

{>menu-view>menu-window}では、ウィンドウを常に手前に表示したり、タイトルバーを隠したりできます。

タイトルバーには、ファイル名と一緒に、次の状態が表示されます。

| 表示 | 状態 |
| --- | --- |
| {=tag-zoom} | 倍率を指定して表示しています。 |
| {=tag-fit} | 画像を、ウィンドウに合わせて拡大または縮小しています。 |
| {=tag-spread} | 2 枚の画像を並べて表示しています。 |
| {=tag-changed} | 保存していない変更があります。 |
| {=tag-slide} | 自動スライドを実行しています。 |
| {=tag-anim} | アニメーションのある画像です。 |
| {=tag-alpha} | 透明な部分のある画像です。 |
| {=tag-archive} | 書庫の中の画像です。 |

### {=menu-other-theme} {#theme}

{>menu-other>menu-other-theme}で、ウィンドウの色を選びます。

| 項目 | 説明 |
| --- | --- |
| {=theme-os} | OS の設定に合わせて、{>theme-light}と{>theme-dark}を切り替えます。OS の設定を確認できないときは、{>theme-dark}になります。 |
| {=theme-light} | 明るい配色です。 |
| {=theme-dark} | 暗い灰色の配色です。初期設定ではこれが選ばれています。 |
| {=theme-sabineko} | サビ猫の黒と茶色をもとにした、暗い配色です。画像を開いていないときは猫が表示され、選んだ項目には肉球の印が付きます。 |

このヘルプの配色は、目次の上の{>menu-other-theme}で選べます。アプリの配色とは別に設定されます。

表示言語は、{>menu-other>menu-other-language}で、日本語と英語から選べます。

## ファイルを操作する {#files}

表示中のファイルの名前の変更、移動、コピー、削除は、{>menu-file}メニューにあります。

| 項目 | 説明 |
| --- | --- |
| {=menu-file-rename} | ファイル名と拡張子を変更します。拡張子を変更しても、画像の形式は変わりません。 |
| {=menu-file-move}、{=menu-file-copy} | 別のフォルダーに移動、またはコピーします。 |
| {=menu-file-delete} | ごみ箱に入れます。 |
| {=menu-file-reload} | ファイルを読み直します。 |

書庫の中のファイルは、コピーして取り出せます。名前の変更、移動、削除はできません。

> **ごみ箱に入れずに削除する**
> {@delete_forever}を押すと、ファイルをごみ箱に入れずに完全に削除します。削除したファイルは元に戻せません。

ファイル名やフォルダーのパスは、{>menu-edit>menu-copy-name}でコピーできます。

### 移動とコピー {#transfer}

| 項目 | 説明 |
| --- | --- |
| {=transfer-folder} | パスを入力するか、{>transfer-browse}をクリックして選びます。フォルダーをドロップして指定することもできます。相対パスは、表示中のファイルがあるフォルダーを基準にします。 |
| {=transfer-same-name} | {>same-name-ask}では、上書きするか、名前を変えて両方残すかを、そのつど選べます。{>same-name-rename}では、確認せずに「写真 (2).jpg」のような空いている番号の名前にします。 |
| {=transfer-use-registered} | よく使うフォルダーを 10 個まで登録し、番号のボタンをクリックして移動やコピーができます。登録したフォルダーへの移動とコピーは、[キー](#keys)にも割り当てられます。 |

### {=menu-open-with} {#apps}

{>menu-file>menu-open-with}で、表示中のファイルを別のアプリで開きます。メニューに表示するアプリは、{>menu-app-settings}で 9 個まで登録できます。

| 項目 | 説明 |
| --- | --- |
| {=apps-name} | メニューに表示する名前です。空にすると、メニューに表示しません。 |
| {=apps-command} | 起動するアプリです。空にすると、OS の関連付けに従って開きます。オプションを付けるには、`"C:\app.exe" /option "($f)"` のように入力します。`($f)` はファイルのパスに、`($d)` はフォルダーのパスに置き換わります。 |
| {=apps-send} | アプリに渡すものを選びます。画像を編集するアプリにはファイルを、ファイルを管理するアプリにはフォルダーを選びます。 |
| {=apps-window}（Windows） | 起動したアプリの、ウィンドウの状態を選びます。 |
| {=apps-verb}（Windows） | 通常は空のままにします。関連付けに従って開くときに `edit` と入力すると、編集用のアプリで開くことがあります。 |
| {=apps-inner-path} | 書庫の中の画像を表示しているときに、書庫のパスに続けて、書庫の中のファイルのパスも渡します。 |
| {=apps-archive-as-folder} | 書庫の中の画像を表示しているときに、書庫のあるフォルダーではなく、書庫のパスを渡します。 |
| {=apps-exit-after} | アプリを起動したあとに、{app} を終了します。 |
| {=apps-separator} | メニューの項目を、線で区切ります。 |
| {=apps-clear} | 一覧で選んでいる項目を空にします。最初から登録されている 8 番と 9 番も空にできます。 |
| {=apps-reset} | すべての項目を最初の状態に戻します。8 番は{>apps-current-file}、9 番は{>apps-current-folder}になり、ほかは空になります。 |

{>apps-clear}と{>apps-reset}は、{>button-ok}か{>button-apply}をクリックするまで、{>button-cancel}で取り消せます。

## 画像を編集する {#edit}

表示中の画像を編集して保存できます。保存するまで、元のファイルは変更されません。

- 編集を取り消すには、{>menu-edit>menu-edit-undo}を選びます。取り消した編集は、{>menu-edit>menu-edit-redo}で再び適用できます。
- 保存していない変更があると、タイトルバーに{=tag-changed}と表示されます。そのまま別の画像に移動しようとすると、保存するかどうかを確認します。変更が 90° の回転と反転だけのときは確認しません。この動作は[設定](#settings-edit)で変更できます。
- アニメーションを編集すると、表示中のフレームだけの静止画になります。

### 画像メニューの機能 {#image-menu}

次の機能は、{>menu-image}メニューから選ぶと、すぐに適用されます。

| 項目 | 説明 |
| --- | --- |
| {=menu-image-turn-left}、{=menu-image-turn-right} | 画像を 90° 回転します。 |
| {=menu-image-flip-vertical}、{=menu-image-flip-horizontal} | 画像を反転します。 |
| {=menu-image-auto-contrast} | 最も暗い部分を黒に、最も明るい部分を白に近づけて、明暗の差をはっきりさせます。 |
| {=menu-image-auto-levels} | 赤、緑、青を別々に調整します。色の偏りも補正されます。 |
| {=menu-image-invert} | 明暗と色を反転します。 |
| {=menu-image-gray} | 白黒の画像にします。 |

色の調整、シャープ、ぼかしは、範囲を選択しているときは、その範囲だけに適用されます。

### 範囲を選択する {#select}

{>menu-edit>menu-edit-select}をオンにして、画像の上をドラッグします。全画面表示では使えません。

- 範囲を移動するには、範囲の内側をドラッグします。
- 大きさを変えるには、範囲の四隅や辺をドラッグします。
- 選択を解除するには、範囲の外側をクリックします。
- 終了するには、もう一度{>menu-edit-select}を選びます。

| 項目 | 説明 |
| --- | --- |
| {=menu-edit-cut} | 選択範囲をクリップボードに移動します。切り取った部分は、透明になります。 |
| {=menu-edit-copy} | 選択範囲をクリップボードにコピーします。範囲を選択していないときは、画像全体をコピーします。 |
| {=menu-edit-paste} | クリップボードの画像を、選択範囲の左上に合わせて貼り付けます。選択範囲からはみ出した部分は貼り付けられません。範囲を選択していないときは、新しい画像として開きます。 |
| {=menu-edit-crop} | 選択範囲だけを残して、周りを取り除きます。 |

{>menu-edit>menu-edit-select-dialog}では、範囲を数値で指定します。

| 項目 | 説明 |
| --- | --- |
| {=select-horizontal}、{=select-vertical} | 範囲の端の位置を、画像の左上を 0 としたピクセル数で指定します。 |
| {=select-size} | 範囲の大きさです。左上の位置は変わりません。 |

{>menu-edit>menu-edit-select-unit}を選ぶと、範囲の位置と大きさが、その倍数になります。{>select-unit-custom}では、位置と大きさの単位を別々に指定できます。

### 新しい画像を作成する {#new}

{>menu-edit>menu-edit-new}で、大きさと背景を指定して、新しい画像を作成します。{>menu-edit>menu-edit-paste-new}では、クリップボードの画像を新しい画像として開きます。どちらも、保存するまでファイルは作成されません。

### {=resize-title} {#resize}

{>menu-image>menu-image-resize}で、画像のピクセル数や解像度を変更します。

| 項目 | 説明 |
| --- | --- |
| {=resize-resample} | オフにすると、ピクセル数は変えずに、解像度（印刷するときの大きさ）だけを変更します。 |
| {=resize-ratio} | 現在の画像を 100% とした大きさです。 |
| {=resize-keep-ratio} | 幅と高さの一方を変更すると、もう一方も自動的に変わります。 |
| {=resize-shrink}、{=resize-enlarge} | 通常は Lanczos3 が適しています。ドット絵を 2 倍、3 倍などに拡大するときは、Simple が適しています。 |
| {=resize-linear} | 細かい模様や夜景を縮小したときに、暗くなるのを防ぎます。 |
| {=resize-sharpen} | 縮小によるわずかなぼけを補正します。 |
| {=resize-dpi} | 1 インチ、または 1 cm あたりのピクセル数です。画像の DPI 値に従って印刷するときの大きさが変わります。 |

### {=canvas-title} {#canvas}

{>menu-image>menu-image-canvas}で、画像の周りに余白を付けたり、周りを切り取ったりします。画像そのものは拡大も縮小もされません。

| 項目 | 説明 |
| --- | --- |
| {=canvas-anchor} | 元の画像を配置する位置です。中央を選ぶと、上下左右に同じ幅の余白が付きます。 |
| {=new-background} | 余白の色です。 |

### {=rotate-title} {#rotate}

{>menu-image>menu-image-rotate}で、画像を指定した角度だけ回転します。正の値は時計回り、負の値は反時計回りです。四隅が切れないように画像が広がり、広がった部分は{>new-background}で指定した色になります。

### {=levels-title} {#levels}

{>menu-image>menu-image-levels}で、画像の明暗の範囲を調整します。グラフは、明るさごとのピクセル数を、暗い値（左）から明るい値（右）の順に表したものです。

| 項目 | 説明 |
| --- | --- |
| {=levels-input} | グラフの下の三角を動かすか、数値で指定します。左の三角より暗い部分は黒に、右の三角より明るい部分は白になります。中央の三角（ガンマ）を左に動かすと、中間の明るさの部分が明るくなります。 |
| {=levels-output} | 最も暗い部分と最も明るい部分の、調整後の値です。左右の値を入れ替えると、明暗が反転します。 |
| {=levels-each} | 赤、緑、青を別々に調整します。写真の色の偏りを直すときに使います。 |
| {=levels-auto} | 画像で使われている明るさの範囲に合わせて、{>levels-input}の値を自動的に設定します。 |

レベル調整、明るさ調整、色合い調整、アンシャープマスク、ガウスぼかしの画面では、次の項目を使って、結果を確認しながら調整できます。

| 項目 | 説明 |
| --- | --- |
| {=adjust-preview} | 調整の結果を画像に表示します。オフにすると、元の画像を表示します。 |
| {=adjust-compare} | {>compare-line}を選ぶと、線の左に変更前、右に変更後の画像を表示します。線はドラッグして動かせます。{>compare-side}を選ぶと、変更前と変更後の画像を、現在の倍率のまま左右に並べます。スクロールとズームは、左右同時に行われます。 |
| 「<<」のボタン | その項目だけを初期値に戻します。すべての項目を戻すには、{>adjust-reset}をクリックします。 |

### {=brightness-title} {#brightness}

{>menu-image>menu-image-brightness}で、明るさ、コントラスト、ガンマを調整します。

| 項目 | 説明 |
| --- | --- |
| {=brightness-brightness} | 指定した値を、すべてのピクセルの値に加えます。-255 から 255 まで指定できます。 |
| {=brightness-contrast} | 明暗の差を変更します。-255 で灰色一色に、255 で白と黒だけになります。 |
| {=brightness-gamma} | 黒と白は変えずに、中間の明るさだけを変更します。 |

### {=hue-title} {#hue}

{>menu-image>menu-image-hue}で、色合い、鮮やかさ、明るさを調整します。

| 項目 | 説明 |
| --- | --- |
| {=hue-unify} | 画像全体を 1 つの色合いにします。セピア色の写真のような効果が得られます。 |
| {=hue-gray} | 鮮やかさを下げたときや、色彩を統一したときの、明るさの計算方法です。通常は{>hue-gray-luma}が適しています。 |

### {=sharpen-title} {#sharpen}

{>menu-image>menu-image-sharpness}メニューの{>menu-image-sharpen-weak}や{>menu-image-sharpen-strong}では、決まった強さで輪郭を強調します。強さを細かく調整するには、{>menu-image-sharpen}を選びます。結果は、画像を 100% で表示すると確認しやすくなります。

| 項目 | 説明 |
| --- | --- |
| {=sharpen-radius} | 強調する輪郭の幅です。 |
| {=sharpen-amount} | 強調する度合いです。大きくしすぎると、輪郭に白や黒の縁が付きます。 |
| {=sharpen-threshold} | 大きくすると、色の変化が大きい部分だけを強調します。写真のざらつきが目立つのを防ぎます。 |

### {=blur-title} {#blur}

{>menu-image>menu-image-sharpness>menu-image-blur}で、画像をぼかします。同じメニューには、決まった強さのぼかしと、{>menu-image-blur-soft}もあります。

| 項目 | 説明 |
| --- | --- |
| {=sharpen-radius} | 大きくすると、ぼかしが強くなります。 |
| {=blur-transparency} | 元の画像を残す割合です。大きくすると、ぼかしが弱くなります。 |

## 画像を保存する {#save}

- {>menu-file>menu-file-save}は、元のファイルを現在の画像で置き換えます。
- {>menu-file>menu-file-save-as}は、形式や画質を選んで、別のファイルとして保存します。

保存できる形式は、BMP、GIF、JPEG、PNG、WebP（ロスレス）です。書庫の中の画像、アニメーション、見開きで表示している画像、JPEG XL、SVG は上書きできないため、別のファイルとして保存します。

| 項目 | 説明 |
| --- | --- |
| {=save-format} | 写真には JPEG、イラストやスクリーンショットには PNG か WebP が適しています。GIF は 256 色までの形式です。 |
| {=save-alpha} | 透明な部分を残すか、指定した色で塗りつぶすかを選びます。JPEG と BMP では、指定した色で塗りつぶされます。 |
| {=save-keep-metadata} | 撮影した日時や場所などの情報を残します。インターネットに公開する画像では、オフにすることをおすすめします。 |
| {=save-keep-time} | 保存したファイルの更新日時を、元のファイルと同じにします。 |

次の項目は、選んだ形式に応じて表示されます。

| 項目 | 説明 |
| --- | --- |
| {=save-jpeg-quality}（JPEG） | 大きくするほど画質が良くなり、ファイルも大きくなります。 |
| {=save-jpeg-subsampling}（JPEG） | 4:4:4 は色の細部まで残します。4:2:0 はファイルが小さくなりますが、赤い文字などの輪郭がぼやけることがあります。 |
| {=save-jpeg-progressive}（JPEG） | 通信速度の遅い環境で、画像が粗い状態から少しずつ鮮明に表示されるようになります。画質は変わりません。 |
| {=save-png-level}、{=save-png-filter}（PNG） | ファイルの大きさと、保存にかかる時間が変わります。画質は変わりません。 |
| {=save-gif-dither}（GIF） | 色を減らすときに細かい点を散らして、色の境目を滑らかに見せます。 |
| {=save-bmp-top-down}（BMP） | 通常はオフのままにします。オンにすると、開けないアプリがあります。 |

## 印刷する {#print}

{>menu-file>menu-print}で、見本を確認しながら印刷します。1 枚の用紙に、1 つの画像を印刷します。

| 項目 | 説明 |
| --- | --- |
| {=print-choose}（Windows） | プリンター、用紙、向きを選びます。選んだ内容は、{app} を終了すると元に戻ります。 |
| {=print-paper}、{=print-orientation}（Linux） | 用紙と向きを選びます。プリンターと部数は、{>print-button-next}をクリックしたあとの画面で選びます。その画面を表示できない環境では、PDF を作成して開きます。 |
| {=print-size-fit} | 余白の内側に収まる、最も大きいサイズで印刷します。 |
| {=print-size-dpi} | 画像ファイルに記録されている解像度に従って印刷します。記録されていないときは、72 dpi とみなします。 |
| {=print-size-fixed} | 幅と高さを指定します。{>print-keep-ratio}をオフにすると、画像の縦横比が変わります。 |
| {=print-rotate} | 用紙と画像の向きが違うときに、画像を 90° 回転します。 |
| {=print-margins} | 用紙の端から空ける幅です。余白にはみ出した部分は印刷されません。 |
| {=print-center} | 画像の位置は、見本の画像をドラッグして変更できます。クリックすると、中央に戻ります。 |

## 壁紙に設定する {#wallpaper}

{>menu-other>menu-wallpaper}で、表示中の画像をデスクトップの壁紙にします。

{>menu-wallpaper-remove}を選ぶと、{app} で設定した壁紙を外して、背景を単色にします。ほかの画像が壁紙になっているときは、壁紙は変わりません。

> **Linux の場合**
> デスクトップ環境によっては、画像の配置を選べないことや、壁紙を外せないことがあります。その場合は、デスクトップの設定で変更してください。詳しくは、[Windows 版と Linux 版の違い](#os-differences)をご覧ください。

## 設定 {#settings}

{>menu-other>menu-other-settings}で開きます。変更した内容は、{>button-ok}か{>button-apply}をクリックすると反映されます。{>button-apply}は、変更があるときだけクリックできます。

項目の場所が分からないときは、左上の{>settings-search}に言葉を入力します。見つかった項目をクリックすると、その項目のあるページが開きます。項目の説明や選択肢の言葉、キーとマウスの設定の項目も見つかります。Ctrl+F キーを押すと、すぐに入力を始められます。

### {=settings-tab-view} {#settings-view}

| 項目 | 説明 |
| --- | --- |
| {=settings-zoom-step} | ズームインやズームアウトを 1 回したときの、倍率の変わり方です。{>settings-zoom-step-table}では、25%、50%、100% のような決まった倍率に順に変わります。{>settings-zoom-step-fixed}では、変化の幅を指定します。 |
| {=settings-fit-max-enlarge} 200% {=settings-fit-max-enlarge-after} | ウィンドウに合わせて表示するときに、小さい画像が大きく拡大されすぎるのを防ぎます。 |
| {=settings-simple-enlarge-from} 400% {=settings-simple-enlarge-from-after} | ドット絵を見るときや、ピクセルを確認するときに使います。 |

### {=settings-tab-background} {#settings-background}

| 項目 | 説明 |
| --- | --- |
| {=settings-checker-tile} | 画像の透明な部分に、市松模様を表示します。オフにすると、{>settings-checker-color1}だけになります。 |
| {=settings-checker-size} | 市松模様の細かさです。 |
| {=settings-checker-color1}、{=settings-checker-color2} | 市松模様の色です。画像と見分けにくいときに変更します。 |

### {=settings-tab-filename} {#settings-filename}

全画面表示のときや、タイトルバーを隠しているときに、画像の上に表示するファイル名の設定です。表示するかどうかは、{>menu-view>menu-window}で選びます。

| 項目 | 説明 |
| --- | --- |
| {=settings-filename-corner} | ファイル名を表示する位置です。 |
| {=settings-filename-size}、{=settings-filename-color} | ファイル名の文字の大きさと色です。 |
| {=settings-filename-background}、{=settings-filename-bg-color} | 文字が画像に重なって読みにくいときに使います。背景は半透明にもできます。 |

### {=settings-tab-status} {#settings-status}

ステータスバーに表示する項目を選びます。ステータスバーを右クリックしたときに表示されるメニューでも選べます。メニューで選んだ場合は、すぐに反映されます。

ステータスバーを表示するかどうかは、{>menu-view>menu-view-bars}で選びます。

| 項目 | 説明 |
| --- | --- |
| {=settings-status-frame} | アニメーションの場合だけ表示します。 |
| {=settings-status-sort} | {>menu-list>menu-sort}で選んだ並び順です。逆順の場合は「（逆順）」を付けて表示します。 |
| {=settings-status-memory} | 表示中の画像が使用するメモリの大きさです。 |
| {=settings-status-load-time} | 画像の読み込みにかかった時間です。 |

警告、処理中の表示、選択範囲の情報は、項目の選択に関係なく、常に表示します。

### {=settings-tab-window} {#settings-window}

| 項目 | 説明 |
| --- | --- |
| {=settings-start-position} | 次に起動したときの、ウィンドウの位置と大きさです。画面の外になるときは、画面内に収まるように調整します。 |
| {=settings-single-instance} | ファイルを開くたびに、ウィンドウが増えるのを防ぎます。オンのままでも、{>menu-file>menu-new-window}で別のウィンドウを開けます。 |
| {=settings-activate-on-handover}、{=settings-activate-on-drop} | オフにすると、ほかのアプリで作業を続けながら、表示する画像だけを切り替えられます。 |

### {=settings-tab-move} {#settings-move}

| 項目 | 説明 |
| --- | --- |
| {=settings-skip-count} | {>menu-list-skip-prev}と{>menu-list-skip-next}で移動するファイルの数です。 |
| {=settings-end} | フォルダーの最初や最後から、さらに移動しようとしたときの動作です。次のフォルダーに移動して、続けて見ることもできます。 |
| {=settings-end-sound} | フォルダーの最初や最後に達したことを、音で知らせます。 |
| {=settings-folder-first} | フォルダーを移動したあとに、最初と最後のどちらの画像を表示するかを、移動のしかたごとに選びます。 |

### {=settings-tab-list} {#settings-list}

| 項目 | 説明 |
| --- | --- |
| {=settings-explorer-order}（Windows） | エクスプローラーで見ていた順序のまま、前後の画像に移動できます。 |
| {=settings-watch} | フォルダー内のファイルが増えたり減ったりしたときに、自動的に読み直します。USB メモリーを取り外せないときは、オフにしてください。 |
| {=settings-gone} | 表示中のファイルが、ほかのアプリで削除されたときなどの動作です。 |
| {=settings-list-include} | 通常は表示されない種類のファイルも、画像の一覧に含めます。 |
| {=settings-open-last-file} | 前回の続きから見るときに使います。 |
| {=settings-save-history} | オフにすると、最近開いたファイルの履歴が、終了したときに残りません。 |
| {=settings-history-folder-moves} | フォルダーを次々に移動したあとも、それまでに見ていたファイルを履歴から開けます。 |

### {=settings-tab-files} {#settings-files}

| 項目 | 説明 |
| --- | --- |
| {=settings-files-delete} | ごみ箱に入れたファイルは、あとから元に戻せます。完全に削除したファイルは、元に戻せません。 |
| {=settings-files-confirm} | 多くのファイルを続けて整理するときは、オフにすると手順が減ります。 |
| {=settings-files-same-name} | 移動とコピーのそれぞれについて、ダイアログで確認する、名前を変えて両方残す、確認せずに上書きする、から選びます。登録したフォルダーへの移動とコピーにも使われます。 |
| {=settings-files-next-after-removal} | 画像を見ながら、続けて整理できます。オフにすると、削除や移動をした画像を表示し続けます。 |
| {=settings-files-sort-after-rename} | オフにすると、一覧を更新するまで、元の順番のままになります。 |

### {=settings-tab-edit} {#settings-edit}

| 項目 | 説明 |
| --- | --- |
| {=settings-save-confirm} | オフにすると、{>menu-file-save}を選んだときに、確認せずに保存します。 |
| {=settings-save-dialog} | 上書き保存するたびに、画質などを選べます。オフにすると、前回と同じ設定で保存します。 |
| {=settings-save-keep-folder} | 名前を付けて保存するときに、前回保存したフォルダーを最初に表示します。オフにすると、表示中の画像のフォルダーを表示します。 |
| {=settings-unsaved-confirm} | オフにすると、保存していない変更は、確認せずに破棄されます。 |
| {=settings-unsaved-ignore-turns} | 変更が回転と反転だけのときは、保存するかどうかを確認しません。 |
| {=settings-cut} | 切り取った部分を、透明にするか、色で塗りつぶすかを選びます。 |
| {=settings-paste-new} | オフにすると、範囲を選択せずに貼り付けたときに、現在の画像の左上に合わせて貼り付けます。 |
| {=settings-undo-steps}、{=settings-undo-memory} | 編集を取り消せる回数です。どちらかの上限を超えると、古い編集から順に取り消せなくなります。 |

### {=settings-tab-manga} {#settings-manga}

| 項目 | 説明 |
| --- | --- |
| {=settings-manga-rotate-first} | [回転オプション](#rotate-view)を使っているときの順序です。オフにすると、2 枚を並べたあとの画像を回転します。 |
| {=settings-manga-heights} | 高さの違う 2 枚を並べる方法です。塗りつぶすと画像の大きさは変わらず、一方に合わせると高さがそろいます。 |
| {=settings-manga-reversed} | ツールバーのボタンと、ジャンプのつまみの向きを、本を読む向きに合わせます。 |

### {=settings-tab-font} {#settings-font}

| 項目 | 説明 |
| --- | --- |
| {=settings-font-family} | メニューや設定の文字に使うフォントです。 |
| {=settings-font-file} | OS にインストールしていないフォントを使うときに、フォントファイルのパスを指定します。{>settings-font-family}より優先されます。 |

### {=settings-tab-transfer} {#settings-transfer}

設定をファイルに保存し、別のパソコンに移したり、バックアップとして使用したりできます。

| 項目 | 説明 |
| --- | --- |
| {=settings-export-button} | 現在の設定をファイルに保存します。キーとマウスの設定、登録したアプリとフォルダーも含まれます。しおりがある場合は、しおりを含めるかどうかを選択します。{>button-apply}をクリックする前の変更は含まれません。 |
| {=settings-import-button} | 現在の設定をすべて、選択したファイルの設定に置き換えます。読み込んだ設定は、{>button-apply}または{>button-ok}をクリックすると反映されます。{>button-cancel}をクリックすると、読み込みは取り消されます。別の場所にある `{id}.toml` も選択できます。ファイルにしおりが含まれる場合は、しおりを読み込むかどうかを選択します。しおりは現在の一覧の末尾に追加されます。同じパスのしおりがすでにある場合は追加されません。 |
| {=settings-restore-button} | 読み込みを取り消し、読み込む前の設定に戻します。設定を読み込んだ後、{>button-apply}または{>button-ok}をクリックするまで使用できます。 |

次の項目は、書き出したファイルに含まれません。読み込んでも変更されません。

- 最近開いたファイル、前回の保存先や移動先のフォルダー
- ウィンドウの位置と大きさ

しおりを含めると、書き出したファイルに画像のファイル名とフォルダーのパスが含まれます。登録したアプリとフォルダー、フォントファイルのパスは、しおりを含めない場合も含まれます。ファイルを共有する場合は注意してください。

登録したアプリ、フォルダー、フォントが、読み込んだパソコンで見つからない場合は、読み込み後に一覧で表示されます。

## キーとマウスの設定 {#input}

{>menu-other>menu-other-input}で開きます。

### {=input-tab-keys} {#keys}

| 項目 | 説明 |
| --- | --- |
| {=input-key-add} | 一覧から機能を選んでクリックし、割り当てるキーを押します。ほかの機能に割り当てられているキーは、選んだ機能に移ります。 |
| キーの名前のボタン | クリックすると、キーの割り当てを外したり、メニューに表示するキーを選んだりできます。 |
| {=input-reset-one}、{=input-reset-all} | 選んだ機能、またはすべての機能を、既定の割り当てに戻します。 |

### {=input-tab-mouse} {#mouse}

| 項目 | 説明 |
| --- | --- |
| {=input-held} | 選んだボタンを押しながら行う操作に、別の機能を割り当てます。 |
| クリック、ホイール | それぞれの操作に割り当てる機能を選びます。 |
| {=input-drag} | ボタンを押しながらマウスを動かしたときの動作を、スクロール、ズーム、ウィンドウの移動から選びます。 |

### {=input-tab-mouse-options} {#mouse-options}

| 項目 | 説明 |
| --- | --- |
| {=input-wheel-scroll}、{=input-drag-scroll} | ホイールやドラッグで、画像をスクロールする量です。 |
| {=input-wheel-sensitivity} | 小さくすると、ホイールを多く回したときだけ反応します。画像が一度に何枚も進むときに調整します。 |
| {=input-drag-zoom}、{=input-drag-zoom-direction} | ドラッグでズームするときの速さと、拡大する向きです。 |
| {=input-drag-zoom-fast} | 大きな画像のズームが重いときに使います。 |
| {=input-drag-slack} | クリックがドラッグとして扱われてしまうときに、大きくします。 |
| {=input-hover-margin} | ホバースクロールで、カーソルがウィンドウの端からこの範囲に入ると、画像の端まで表示します。 |
| {=input-hover-min} | ホバースクロールの動きが遅いときに、大きくします。 |
| {=input-gestures} | オフにすると、画面に触れても、画像の切り替えやズームをしません。 |
| {=input-ignore-activating-click} | ほかのアプリから {app} に切り替えるときのクリックで、画像が切り替わるのを防ぎます。 |

## 初期設定のキー {#default-keys}

割り当ては、{>menu-other>menu-other-input}の{>input-tab-keys}で変更できます。`Num` で始まるものはテンキーで、NumLock がオンのときに使えます。Linux の Wayland では、テンキーの割り当ては使えません。

{keys}

## 初期設定のマウス操作 {#default-mouse}

割り当ては、{>menu-other>menu-other-input}の{>input-tab-mouse}で変更できます。

{mouse}

### タッチ画面 {#touch}

| 操作 | 機能 |
| --- | --- |
| 左右にスワイプする | 前、または次の画像を表示する |
| 2 本の指で操作する | 拡大、縮小、スクロールをする |
| 長押しする | メニューを表示する |

## 起動オプション {#launch}

ショートカットやコマンドラインから起動するときに指定します。ファイルのパスと組み合わせて使えます。

| オプション | 説明 |
| --- | --- |
| `/slide` | 起動と同時に、自動スライドを開始します。 |
| `/getclip` | クリップボードの画像を、新しいウィンドウで開きます。 |
| `/blank` | 何も開かずに起動します。 |
| `/newwnd` | 多重起動しない設定でも、新しいウィンドウで開きます。 |
| `/user=名前` | 名前ごとに別の設定を使います。設定としおりは、実行ファイルと同じフォルダーの `user/名前/` に保存されます。 |

例：`{id} /slide "C:\写真"`

## 設定の保存場所とアンインストール {#saved}

設定は、実行ファイルと同じフォルダーに保存されます。フォルダーごと別の場所に移動すれば、同じ設定のまま使えます。

| ファイル | 内容 |
| --- | --- |
| `{id}.toml` | 設定 |
| `{id}-bookmarks.toml` | しおり |

このフォルダーは、{>menu-other>menu-other-about}の{>about-open-settings-folder}で開けます。

> **関連付けをしている場合**
> 関連付けだけは OS に登録されます。実行ファイルを移動したあとは、{>menu-other>menu-other-assoc}を開き、{>assoc-fix-exe}をクリックしてください。

アンインストールするには、{>menu-other>menu-other-assoc}で画像と書庫の{>assoc-none}をクリックしてから、フォルダーを削除します。

## トラブルシューティング {#trouble}

### 設定が保存されない

実行ファイルのあるフォルダーに書き込めないときは、設定を保存できません。`Program Files` などを避けて、書き込みのできるフォルダーに置いてください。

### 設定を初期状態に戻したい

{app} を終了してから、`{id}.toml` を別の場所に移動するか、削除してください。

### 起動しない

実行ファイルと同じフォルダーに `{id}-error.log` があれば、起動できなかった理由が記録されています。

### メニューバーが表示されない

画像を右クリックして、{>menu-view>menu-view-bars>menu-view-menu-bar}をオンにしてください。

### 画像の順序がエクスプローラーと違う

エクスプローラー以外から開いたときは、{>menu-list>menu-sort}で選んだ順序になります。エクスプローラーと同じ順序にするには、{>menu-list>menu-sort>menu-sort-explorer}を選んでください。

## Windows 版と Linux 版の違い {#os-differences}

Windows と Linux の対応環境と、動作や設定できる内容が異なる主な機能です。

<div class="os">

| 機能 | Windows | Linux |
| --- | --- | --- |
| 対応環境 | Windows 11（64bit）に対応しています。Windows 10 は対応の対象外で、動作は確認していません。 | glibc 2.35 以降の 64bit（x86_64）の環境に対応しています。Ubuntu 22.04、Linux Mint 21、Debian 12 と、それぞれの以降の版などです。 |
| [ファイルの並び順](#sort) | {>menu-sort-explorer}を選択できます。 | {>menu-sort-explorer}は利用できません。 |
| [一覧に含めるファイル](#settings-list) | 隠しファイル、システムファイル、保護されたオペレーティング システム ファイルについて、含めるかどうかを設定できます。 | 隠しファイルだけを設定できます。名前が「.」で始まるものを隠しファイルとして扱います。 |
| [ごみ箱に入れられないファイルの削除](#files) | 確認のうえ、完全に削除できます。 | 理由を表示し、削除しません。 |
| [移動とコピー](#files) | 時間がかかる場合は、進行状況が表示されます。 | 進行状況は表示されません。 |
| [関連付けの単位](#assoc) | 拡張子ごとに設定します。 | ファイルの種類ごとに設定します。同じ種類の拡張子は、まとめて切り替わります。 |
| [既定のアプリの設定](#assoc) | Windows の設定で {app} を選択します。 | {>assoc-set-default}をクリックします。 |
| [他のアプリの起動](#apps) | {>apps-window}と{>apps-verb}を指定できます。 | {>apps-window}と{>apps-verb}は指定できません。 |
| [壁紙の設定](#wallpaper) | 画像の配置を選択できます。 | Cinnamon、MATE と、アプリからの壁紙の設定に対応したデスクトップ環境で利用できます。画像の配置は、デスクトップ環境によっては選択できません。 |
| [壁紙を外す](#wallpaper) | 利用できます。 | Cinnamon と MATE で利用できます。 |
| [印刷](#print) | プリンター、用紙、向き、部数を、印刷の画面で設定します。 | 用紙と向きを印刷の画面で設定し、プリンターと部数を次の画面で設定します。次の画面を表示できない環境では、PDF を作成して開きます。 |
| タイトルバーの色 | アプリの配色と同じ色になります。 | デスクトップ環境の設定に従います。 |
| [タッチパッドのピンチ操作](#zoom) | 拡大、縮小できます。 | 利用できません。Ctrl キーを押しながらホイールを回してください。 |

</div>

> **Linux の Wayland で利用できない機能**
> ファイルのドロップ、テンキーの割り当て、起動時のウィンドウの位置の指定、ウィンドウを常に手前に表示する機能は利用できません。X11 では利用できます。

## このソフトについて {#about}

{app} は、フォルダーや書庫の中の画像を次々に見ていくための画像ビューアーです。Windows 11 と Linux で動作します。

{app} は、画像ビューアー MassiGra の操作方法を参考にして、独自に開発したソフトウェアです。MassiGra の作者とは関係がなく、提携や承認も受けていません。{app} に関する問い合わせを、MassiGra の作者に送らないでください。

{>menu-other>menu-other-about}で、{app} のバージョンとライセンスを確認できます。使用しているソフトウェアのライセンス、Web 版のヘルプ、GitHub のリポジトリへのリンクもあります。リンクは既定のブラウザーで開きます。
