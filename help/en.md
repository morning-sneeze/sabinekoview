> **About the keys and mouse actions**
> This page shows the default keys and mouse actions. If you have changed them, see {>menu-other>menu-input-list}.

## Basics {#basics}

These are the features you will use most, with their default keys and mouse actions. You can also choose all of them from the menus.

| To do this | Use |
| --- | --- |
| Open an image | {@open} |
| Show the next image | {@right_file} {@next} |
| Show the previous image | {@left_file} {@prev} |
| Go to the next folder | {@next_folder} |
| Go to the previous folder | {@prev_folder} |
| Zoom in | {@zoom_in} |
| Zoom out | {@zoom_out} |
| Zoom smoothly | {zoom} |
| Fit the image to the window | {@fit_to_window} |
| Show the image at its original size | {@original_size} |
| Turn full screen on or off | {@fullscreen} |
| Show thumbnails | {@thumb_grid} |
| Open the menu | {@popup_root} |
| Exit | {@exit} |

> **In full screen**
> The keys and mouse actions for Exit close {app}. They do not leave full screen. To go back to the window, use {>menu-view-fullscreen} again.

Click the "?" button in a window, such as the settings or the print window, to open the matching section of this page.

## Open images {#open}

Do one of the following:

- Drop an image file, a folder, or an archive on the window.
- Choose {>menu-file>menu-file-open} and select an image file or an archive.
- Right-click an image file in your file manager and choose {app}. This needs a [file association](#assoc).

After you open an image, you can go through the other images in the same folder. The list is updated automatically when files are added or removed.

{>menu-file>menu-file-history} shows up to 20 files that you opened recently.

### Supported formats {#formats}

| Type | Formats |
| --- | --- |
| Images | BMP, GIF, JPEG, PNG, APNG, WebP, JPEG XL, SVG |
| Archives | zip (cbz), 7z (cb7), tar (cbt), tar.gz, tar.bz2, tar.xz |

You can open an archive like a folder, without extracting it. Password-protected archives, RAR, and archives inside archives are not supported.

### Open another window {#windows}

Choose an item from {>menu-file>menu-new-window}. This is useful for comparing two images.

| Item | Description |
| --- | --- |
| {=menu-new-window-blank} | Opens a window with no image. |
| {=menu-new-window-file} | Opens the current file in another window as well. |
| {=menu-new-window-image} | Copies the current image to the clipboard and opens it in a new window. If you are editing the image, it is sent as it is now. |

To open an image that you copied in another app, choose {>menu-file>menu-paste-image}.

### {=assoc-title} {#assoc}

In {>menu-other>menu-other-assoc}, select the file formats that you want to open with {app}.

| Item | Description |
| --- | --- |
| {=assoc-images}, {=assoc-archives} | Selected formats can be opened with {app} from the right-click menu of a file. Changes take effect immediately. |
| {=assoc-fix-exe} | Appears after you move the program to another location. Click it to register the current location. |
| {=assoc-open-settings} (Windows) | Opens Windows Settings. Choose {app} as the default app to open files with a double-click. |
| {=assoc-set-default} (Linux) | Makes {app} the default app for the selected formats, so that a double-click opens them. |

## Move between images {#move}

Use the {>menu-list} menu to move between images and folders.

| Item | Description |
| --- | --- |
| {=menu-list-prev}, {=menu-list-next} | Shows the previous or next image. |
| {=menu-list-skip-prev}, {=menu-list-skip-next} | Moves by a set number of files. You can change the number in the [settings](#settings-move). |
| {=menu-list-first}, {=menu-list-last} | Shows the first or last image in the folder. |
| {=menu-list-prev-folder}, {=menu-list-next-folder} | Moves to a folder or an archive that contains images. Folders without images are skipped, and the search continues in the folders above and below. |
| {=menu-list-prev-sibling}, {=menu-list-next-sibling} | Moves to the neighboring folder at the same level. Folders without images are not skipped. |
| {=menu-list-parent} | Moves to the folder one level up. |
| {=menu-list-refresh} | Reads the contents of the folder again. |

### {=menu-sort} {#sort}

In {>menu-list>menu-sort}, choose to sort by name, date modified, file size, or extension, or choose {>menu-sort-random}.

| Item | Description |
| --- | --- |
| {=menu-sort-explorer} (Windows) | Uses the same order as the Explorer window that shows the folder. When you open a file from Explorer, this order is used automatically. |
| {=menu-sort-reverse} | Reverses the selected order. |
| {=menu-sort-natural} | Sorts the numbers in file names by their value. If this is off, the order is 1.jpg, 10.jpg, 2.jpg. |

### {=menu-thumbnails} {#thumbnails}

Shows small versions of the images in the folder. Click one to open it.

| Item | Description |
| --- | --- |
| {=menu-thumb-grid} | Fills the window with thumbnails. Click an image, or select it with the arrow keys and press Enter. Press Esc to go back. |
| {=menu-thumb-strip} | Shows a row of thumbnails below the image. |
| {=thumbs-small}, {=thumbs-medium}, {=thumbs-large} | Sets the size of the thumbnails. |

### {=jump-title} {#jump}

In {>menu-list>menu-list-jump}, choose the image to show by its position in the folder.

| Item | Description |
| --- | --- |
| {=jump-number} | Enter a number or move the slider. |
| {=jump-preview} | Shows a small version of the image. Turn this off if the images take a long time to load. |

### {=slide-title} {#slide}

{>menu-list>menu-list-slide} shows the next image after a set time. To stop it, choose {>menu-list>menu-list-slide-stop}.

| Item | Description |
| --- | --- |
| {=slide-fullscreen} | Starts in full screen. When the slideshow stops, the window returns to its previous state. |
| {=slide-random} | Shows the images in random order. |
| {=slide-repeat} | Starts again from the first image after the last one. |
| {=slide-next-folder} | Continues with the next image folder after the last image. |
| {=slide-only-below} | Continues only with the folder where the slideshow started and the folders inside it. |
| {=slide-seconds} | Sets how many seconds each image is shown. The minimum is 0.1 seconds. |

### {=bookmarks-title} {#bookmarks}

{>menu-file>menu-bookmarks>menu-bookmark-add} adds a bookmark for the current image. You can also bookmark an image inside an archive. To open a bookmark, choose it from {>menu-file>menu-bookmarks}. The menu shows the 10 newest bookmarks, and {>menu-bookmark-list} shows all of them.

| Item | Description |
| --- | --- |
| {=bookmarks-open} | Opens the image of the selected bookmark. You can also double-click the bookmark. |
| {=bookmarks-rename} | Changes the name of the bookmark. The file name does not change. |
| {=bookmarks-remove} | Removes the bookmark from the list. The file is not deleted. |

## Change the view {#view}

The {>menu-view} menu changes how images are shown. It does not change the image files.

### Display size {#fit}

In {>menu-view>menu-view-display-option}, choose the size at which images are shown.

| Item | Description |
| --- | --- |
| {=menu-view-window-to-image} | Changes the size of the window to match the image. |
| {=menu-view-fit-window} | Enlarges or shrinks the image so that it fits in the window. |
| {=menu-view-fit-large-only} | Shrinks only images that are larger than the window. This is the default. |
| {=menu-view-original} | Shows the image without enlarging or shrinking it. |

In {>menu-view>menu-view-fit-option}, choose whether to fit the whole image, its width, or its height.

### Zoom and scroll {#zoom}

- To zoom, use {>menu-view>menu-view-zoom}, or hold down Ctrl and turn the wheel. On Windows, you can also pinch with two fingers on a touchpad.
- Turn on {>menu-view-zoom-lock} to show the next images at the same zoom level.
- When the image is larger than the window, drag it to scroll.
- Turn on {>menu-view>menu-view-hover-scroll} to scroll by moving the cursor, without pressing a button.

### {=menu-view-rotate-option} {#rotate-view}

{>menu-view>menu-view-rotate-option} shows images rotated. You can also rotate only portrait images or only landscape images. To rotate the image file itself, see [Edit images](#edit).

### {=menu-view-quality} {#quality}

{>menu-view>menu-view-quality} sets how images are enlarged and shrunk. The default settings are suitable for most images.

| Item | Description |
| --- | --- |
| {=menu-view-interpolate}, {=menu-view-interpolate-out} | Makes the image look smooth when you zoom. If this is off, you see the individual pixels. |
| {=menu-method-window-shrink}, and so on | Sets the methods for shrinking and enlarging, separately for the window and full screen. Lanczos3 keeps fine details sharp, and Linear looks softer. Simple does no smoothing. |
| {=menu-method-linear-light} | Calculates brightness more accurately. Fine patterns do not become darker when the image is shrunk. |

### {=menu-view-manga} {#manga}

Turn on {>menu-view>menu-view-manga>menu-view-manga} to show two images side by side, like an open book.

| Item | Description |
| --- | --- |
| {=menu-manga-right-to-left}, {=menu-manga-left-to-right} | Sets the reading direction. When you read right to left, the left arrow key shows the next images. |
| {=menu-manga-one-back}, {=menu-manga-one-forward} | Moves by a single image. Use this when the wrong pages are shown together. |
| {=menu-manga-single-landscape} | Shows landscape images one at a time. |
| {=menu-manga-single-first} | Shows the first image in the folder by itself, as a cover. |

### {=menu-view-animation} {#animation}

GIF, APNG, WebP, and JPEG XL animations are played. In {>menu-view>menu-view-animation}, you can pause the animation and step through its frames.

| Item | Description |
| --- | --- |
| {=menu-view-animate} | If this is off, only the first frame is shown. |
| {=menu-view-anim-keep-time} | Skips frames to keep the playback speed when loading is too slow. If this is off, every frame is shown. |
| {=menu-view-anim-from-start}, {=menu-view-anim-resume} | Sets where the animation starts when you come back from another image. |

### {=menu-image-info} {#info}

Turn on {>menu-view>menu-image-info} to show the format, size, resolution, modified date, and other details to the right of the image. For animations, WebP, and JPEG XL, this includes whether the compression is lossless or lossy. For photos, this includes the camera, lens, exposure, and other Exif information. You can select and copy the values.

### Bars and window {#bars}

{>menu-view>menu-view-bars} shows or hides the menu bar, toolbar, status bar, and scroll bars. When the menu bar is hidden, right-click the image to open the same menus. You can choose the items shown in the status bar in the [settings](#settings-status).

| Item | Description |
| --- | --- |
| {=menu-toolbar-auto} | Hides the bars until they are needed. Move the cursor to the top of the image to show the toolbar, and to the bottom to show the status bar. The bars always work this way in full screen. |
| {=menu-toolbar-min-width} | When the window is resized to match the image, keeps it wide enough to show every toolbar button. |

In {>menu-view>menu-window}, you can keep the window on top of other windows or hide the title bar.

The title bar shows these states together with the file name.

| Label | State |
| --- | --- |
| {=tag-zoom} | The image is shown at a zoom level that you set. |
| {=tag-fit} | The image is enlarged or shrunk to fit the window. |
| {=tag-spread} | Two images are shown side by side. |
| {=tag-changed} | The image has unsaved changes. |
| {=tag-slide} | The slideshow is running. |
| {=tag-anim} | The image is animated. |
| {=tag-alpha} | The image has transparent areas. |
| {=tag-archive} | The image is inside an archive. |

### {=menu-other-theme} {#theme}

{>menu-other>menu-other-theme} sets the colors of the window.

| Item | Description |
| --- | --- |
| {=theme-os} | Uses {>theme-light} or {>theme-dark} to match the OS setting. If the OS setting is not available, {>theme-dark} is used. |
| {=theme-light} | Light colors. |
| {=theme-dark} | Dark gray colors. This is the default. |
| {=theme-sabineko} | Dark colors based on the black and brown of a tortoiseshell cat. A cat appears when no image is open, and selected items have a paw mark. |

To change the colors of this help page, use {>menu-other-theme} above the contents. This setting is separate from the theme of the app.

To change the display language, choose Japanese or English in {>menu-other>menu-other-language}.

## Work with files {#files}

Use the {>menu-file} menu to rename, move, copy, or delete the current file.

| Item | Description |
| --- | --- |
| {=menu-file-rename} | Changes the file name and the extension. Changing the extension does not convert the image to another format. |
| {=menu-file-move}, {=menu-file-copy} | Moves or copies the file to another folder. |
| {=menu-file-delete} | Moves the file to the trash. |
| {=menu-file-reload} | Reads the file again. |

You can copy files out of an archive. You cannot rename, move, or delete files inside an archive.

> **Delete without using the trash**
> {@delete_forever} deletes the file permanently, without moving it to the trash. You cannot restore the file.

To copy the file name or the folder path, use {>menu-edit>menu-copy-name}.

### Move and copy {#transfer}

| Item | Description |
| --- | --- |
| {=transfer-folder} | Enter a path, click {>transfer-browse}, or drop a folder. A relative path starts from the folder of the current file. |
| {=transfer-same-name} | With {>same-name-ask}, you choose each time whether to overwrite the file or rename and keep both. With {>same-name-rename}, the file gets a free number, as in "photo (2).jpg", without asking. |
| {=transfer-use-registered} | You can register up to 10 folders and move or copy files with the numbered buttons. You can also assign [keys](#keys) for moving and copying to these folders. |

### {=menu-open-with} {#apps}

{>menu-file>menu-open-with} opens the current file in another app. In {>menu-app-settings}, you can register up to 9 apps for this menu.

| Item | Description |
| --- | --- |
| {=apps-name} | The name shown in the menu. If it is empty, the app is not shown. |
| {=apps-command} | The app to start. If it is empty, the file association of the OS is used. To add options, enter them like this: `"C:\app.exe" /option "($f)"`. `($f)` is replaced with the file path, and `($d)` with the folder path. |
| {=apps-send} | What to pass to the app. Choose the file for image editors, and the folder for file managers. |
| {=apps-window} (Windows) | The state of the app's window when it starts. |
| {=apps-verb} (Windows) | Usually, leave this empty. When the file association is used, `edit` may open the file in an editing app. |
| {=apps-inner-path} | When the image is inside an archive, passes the path of the archive followed by the path of the file inside it. |
| {=apps-archive-as-folder} | When the image is inside an archive, passes the path of the archive instead of the folder that contains it. |
| {=apps-exit-after} | Closes {app} after the other app starts. |
| {=apps-separator} | Divides the menu with a line. |
| {=apps-clear} | Empties the item selected in the list. Items 8 and 9, which are registered from the start, can also be emptied. |
| {=apps-reset} | Returns all items to their initial state. Item 8 becomes {>apps-current-file}, item 9 becomes {>apps-current-folder}, and the others become empty. |

Until you click {>button-ok} or {>button-apply}, you can undo {>apps-clear} and {>apps-reset} with {>button-cancel}.

## Edit images {#edit}

You can edit the current image and save it. The original file does not change until you save.

- To undo a change, choose {>menu-edit>menu-edit-undo}. To apply it again, choose {>menu-edit>menu-edit-redo}.
- When there are unsaved changes, the title bar shows {=tag-changed}. If you move to another image, you are asked whether to save them. You are not asked if the image was only rotated by 90° or flipped. You can change this in the [settings](#settings-edit).
- If you edit an animation, it becomes a still image of the current frame.

### Commands in the Image menu {#image-menu}

These commands in the {>menu-image} menu take effect immediately.

| Item | Description |
| --- | --- |
| {=menu-image-turn-left}, {=menu-image-turn-right} | Rotates the image by 90°. |
| {=menu-image-flip-vertical}, {=menu-image-flip-horizontal} | Flips the image. |
| {=menu-image-auto-contrast} | Increases the contrast by making the darkest part close to black and the brightest part close to white. |
| {=menu-image-auto-levels} | Adjusts red, green, and blue separately. This also corrects color casts. |
| {=menu-image-invert} | Inverts the brightness and the colors. |
| {=menu-image-gray} | Makes the image black and white. |

If an area is selected, color adjustments, sharpening, and blurring change only that area.

### Select an area {#select}

Turn on {>menu-edit>menu-edit-select} and drag over the image. You cannot select an area in full screen.

- To move the area, drag inside it.
- To resize the area, drag its corners or edges.
- To clear the selection, click outside the area.
- To finish, choose {>menu-edit-select} again.

| Item | Description |
| --- | --- |
| {=menu-edit-cut} | Moves the selected area to the clipboard. The area becomes transparent. |
| {=menu-edit-copy} | Copies the selected area to the clipboard. If nothing is selected, the whole image is copied. |
| {=menu-edit-paste} | Pastes the image on the clipboard at the top left of the selected area. Parts outside the area are not pasted. If nothing is selected, the image opens as a new image. |
| {=menu-edit-crop} | Keeps the selected area and removes everything around it. |

{>menu-edit>menu-edit-select-dialog} sets the area with numbers.

| Item | Description |
| --- | --- |
| {=select-horizontal}, {=select-vertical} | The positions of the edges in pixels. The top left of the image is 0. |
| {=select-size} | The size of the area. The top left corner does not move. |

If you choose a unit in {>menu-edit>menu-edit-select-unit}, the position and size of the area are multiples of that unit. With {>select-unit-custom}, you can set separate units for the position and the size.

### Create a new image {#new}

{>menu-edit>menu-edit-new} creates an image with the size and background that you choose. {>menu-edit>menu-edit-paste-new} opens the image on the clipboard as a new image. No file is created until you save.

### {=resize-title} {#resize}

{>menu-image>menu-image-resize} changes the number of pixels or the resolution.

| Item | Description |
| --- | --- |
| {=resize-resample} | If this is off, only the resolution (the printed size) changes. The number of pixels stays the same. |
| {=resize-ratio} | The size compared with the current image, which is 100%. |
| {=resize-keep-ratio} | When you change the width or the height, the other changes automatically. |
| {=resize-shrink}, {=resize-enlarge} | Lanczos3 is suitable for most images. To enlarge pixel art to 2 or 3 times its size, use Simple. |
| {=resize-linear} | Prevents fine patterns and night scenes from becoming darker when they are shrunk. |
| {=resize-sharpen} | Corrects the slight blur caused by shrinking. |
| {=resize-dpi} | The number of pixels per inch or per cm. This changes the size when you print by the image's DPI. |

### {=canvas-title} {#canvas}

{>menu-image>menu-image-canvas} adds margins around the image or cuts off its edges. The image itself is not enlarged or shrunk.

| Item | Description |
| --- | --- |
| {=canvas-anchor} | Where the original image is placed. In the center, the margins are the same on opposite sides. |
| {=new-background} | The color of the margins. |

### {=rotate-title} {#rotate}

{>menu-image>menu-image-rotate} rotates the image by the angle that you enter. Positive values rotate clockwise, and negative values rotate counterclockwise. The image becomes larger so that its corners are not cut off, and the added area is filled with the color set in {>new-background}.

### {=levels-title} {#levels}

{>menu-image>menu-image-levels} adjusts the range between dark and bright. The graph shows the number of pixels at each brightness, from dark (left) to bright (right).

| Item | Description |
| --- | --- |
| {=levels-input} | Move the triangles below the graph, or enter numbers. Parts darker than the left triangle become black, and parts brighter than the right triangle become white. Move the middle triangle (gamma) to the left to brighten the midtones. |
| {=levels-output} | The values that the darkest and brightest parts get. Swap the two values to invert the brightness. |
| {=levels-each} | Adjusts red, green, and blue separately. Use this to correct the color cast of a photo. |
| {=levels-auto} | Sets the {>levels-input} values to match the brightness range used in the image. |

The windows for levels, brightness, hue, unsharp mask, and Gaussian blur have these items for checking the result while you adjust it.

| Item | Description |
| --- | --- |
| {=adjust-preview} | Shows the result on the image. If this is off, the original image is shown. |
| {=adjust-compare} | {>compare-line} shows the image before the change to the left of a line and the image after the change to the right. Drag the line to move it. {>compare-side} shows both images next to each other at the current zoom level. They scroll and zoom together. |
| "<<" buttons | Resets only that value. To reset all values, click {>adjust-reset}. |

### {=brightness-title} {#brightness}

{>menu-image>menu-image-brightness} adjusts the brightness, contrast, and gamma.

| Item | Description |
| --- | --- |
| {=brightness-brightness} | Adds this number to the value of every pixel, from -255 to 255. |
| {=brightness-contrast} | Changes the difference between dark and bright. At -255 everything is gray, and at 255 only black and white remain. |
| {=brightness-gamma} | Changes only the midtones. Black and white stay the same. |

### {=hue-title} {#hue}

{>menu-image>menu-image-hue} adjusts the hue, saturation, and lightness.

| Item | Description |
| --- | --- |
| {=hue-unify} | Gives the whole image a single hue, like a sepia photo. |
| {=hue-gray} | How brightness is calculated when you lower the saturation or use a single hue. {>hue-gray-luma} is suitable for most images. |

### {=sharpen-title} {#sharpen}

In the {>menu-image>menu-image-sharpness} menu, {>menu-image-sharpen-weak} and {>menu-image-sharpen-strong} sharpen the edges by a fixed amount. To adjust the amount yourself, choose {>menu-image-sharpen}. The result is easier to check when the image is shown at 100%.

| Item | Description |
| --- | --- |
| {=sharpen-radius} | The width of the edges to sharpen. |
| {=sharpen-amount} | How strongly the edges are sharpened. If the value is too large, white or black borders appear along the edges. |
| {=sharpen-threshold} | With a larger value, only parts where the color changes strongly are sharpened. This keeps noise in photos from standing out. |

### {=blur-title} {#blur}

{>menu-image>menu-image-sharpness>menu-image-blur} blurs the image. The same menu has blurs with a fixed strength and {>menu-image-blur-soft}.

| Item | Description |
| --- | --- |
| {=sharpen-radius} | A larger value makes the blur stronger. |
| {=blur-transparency} | How much of the original image remains. A larger value makes the blur weaker. |

## Save images {#save}

- {>menu-file>menu-file-save} replaces the original file with the current image.
- {>menu-file>menu-file-save-as} saves the image as another file, in the format and quality that you choose.

You can save as BMP, GIF, JPEG, PNG, or WebP (lossless). Images inside archives, animations, images shown side by side, JPEG XL, and SVG cannot be overwritten, so they are saved as another file.

| Item | Description |
| --- | --- |
| {=save-format} | JPEG is suitable for photos, and PNG or WebP for illustrations and screenshots. GIF can have up to 256 colors. |
| {=save-alpha} | Keeps transparent areas or fills them with a color. In JPEG and BMP, they are always filled. |
| {=save-keep-metadata} | Keeps information such as when and where a photo was taken. We recommend turning this off for images that you publish on the internet. |
| {=save-keep-time} | Gives the saved file the same modified date as the original file. |

The following items depend on the format.

| Item | Description |
| --- | --- |
| {=save-jpeg-quality} (JPEG) | Higher values look better and make larger files. |
| {=save-jpeg-subsampling} (JPEG) | 4:4:4 keeps the full color detail. 4:2:0 makes smaller files, but the edges of red text and similar parts may look blurry. |
| {=save-jpeg-progressive} (JPEG) | On slow connections, the whole image appears first and then becomes sharper. The quality is the same. |
| {=save-png-level}, {=save-png-filter} (PNG) | Changes the file size and the time it takes to save. The quality is the same. |
| {=save-gif-dither} (GIF) | Scatters small dots so that color transitions look smoother when the number of colors is reduced. |
| {=save-bmp-top-down} (BMP) | Usually, leave this off. Some apps cannot open files saved this way. |

## Print {#print}

{>menu-file>menu-print} prints the current image and shows a preview. Each sheet contains one image.

| Item | Description |
| --- | --- |
| {=print-choose} (Windows) | Sets the printer, paper, and orientation. These settings are reset when you close {app}. |
| {=print-paper}, {=print-orientation} (Linux) | Sets the paper and orientation. Choose the printer and the number of copies in the window that appears after you click {>print-button-next}. If that window is not available, a PDF is created and opened. |
| {=print-size-fit} | Prints the image at the largest size that fits inside the margins. |
| {=print-size-dpi} | Uses the resolution recorded in the image file. If there is none, 72 dpi is used. |
| {=print-size-fixed} | Sets the width and height. If {>print-keep-ratio} is off, the image can be stretched. |
| {=print-rotate} | Rotates the image by 90° when its orientation differs from the paper. |
| {=print-margins} | The space from the edges of the paper. Parts of the image in the margins are not printed. |
| {=print-center} | Drag the image in the preview to change its position. Click this button to move it back to the center. |

## Set the wallpaper {#wallpaper}

{>menu-other>menu-wallpaper} uses the current image as the desktop wallpaper.

{>menu-wallpaper-remove} removes the wallpaper that you set with {app} and leaves a solid background color. If another image is used as the wallpaper, it does not change.

> **On Linux**
> Some desktop environments do not let apps choose the position of the image or remove the wallpaper. In that case, use the settings of your desktop. For details, see [Differences between Windows and Linux](#os-differences).

## Settings {#settings}

Choose {>menu-other>menu-other-settings}. Changes take effect when you click {>button-ok} or {>button-apply}. {>button-apply} is available only when there are changes.

If you do not know where a setting is, type a word in {>settings-search} at the top left. Click a result to open the page that contains it. The search also covers descriptions, choices, and the key and mouse settings. To start typing right away, press Ctrl+F.

### {=settings-tab-view} {#settings-view}

| Item | Description |
| --- | --- |
| {=settings-zoom-step} | How much the zoom level changes each time you zoom in or out. {>settings-zoom-step-table} goes through fixed levels such as 25%, 50%, and 100%. With {>settings-zoom-step-fixed}, you set the amount yourself. |
| {=settings-fit-max-enlarge} 200% {=settings-fit-max-enlarge-after} | Prevents small images from being enlarged too much when they are fitted to the window. |
| {=settings-simple-enlarge-from} 400% {=settings-simple-enlarge-from-after} | Use this to view pixel art or to check individual pixels. |

### {=settings-tab-background} {#settings-background}

| Item | Description |
| --- | --- |
| {=settings-checker-tile} | Shows a checkerboard in the transparent areas of images. If this is off, only {>settings-checker-color1} is used. |
| {=settings-checker-size} | The size of the squares. |
| {=settings-checker-color1}, {=settings-checker-color2} | The colors of the checkerboard. Change them if they are hard to tell apart from the image. |

### {=settings-tab-filename} {#settings-filename}

These settings are for the file name shown over the image in full screen, or when the title bar is hidden. To show or hide the file name, use {>menu-view>menu-window}.

| Item | Description |
| --- | --- |
| {=settings-filename-corner} | Where the file name is shown. |
| {=settings-filename-size}, {=settings-filename-color} | The size and color of the text. |
| {=settings-filename-background}, {=settings-filename-bg-color} | Use these if the text is hard to read over the image. The background can be translucent. |

### {=settings-tab-status} {#settings-status}

Choose the items shown in the status bar. You can also right-click the status bar and choose them from the menu. Choices made in the menu take effect immediately.

To show or hide the status bar itself, use {>menu-view>menu-view-bars}.

| Item | Description |
| --- | --- |
| {=settings-status-frame} | Shown only for animations. |
| {=settings-status-sort} | The order selected in {>menu-list>menu-sort}. "(reversed)" is added when the order is reversed. |
| {=settings-status-memory} | The amount of memory used by the current image. |
| {=settings-status-load-time} | The time it took to load the image. |

Warnings, progress messages, and selection details are always shown, regardless of these choices.

### {=settings-tab-window} {#settings-window}

| Item | Description |
| --- | --- |
| {=settings-start-position} | The position and size of the window the next time you start the app. If the window would be outside the screen, it is moved inside. |
| {=settings-single-instance} | Prevents a new window from opening for every file. Even when this is on, you can open another window with {>menu-file>menu-new-window}. |
| {=settings-activate-on-handover}, {=settings-activate-on-drop} | Turn these off to change the image while you continue to work in another app. |

### {=settings-tab-move} {#settings-move}

| Item | Description |
| --- | --- |
| {=settings-skip-count} | The number of files that {>menu-list-skip-prev} and {>menu-list-skip-next} move. |
| {=settings-end} | What happens when you try to move past the first or last file. You can also continue with the next folder. |
| {=settings-end-sound} | Plays a sound when you reach the first or last file. |
| {=settings-folder-first} | Whether the first or the last image is shown after you move to a folder. You can set this for each way of moving. |

### {=settings-tab-list} {#settings-list}

| Item | Description |
| --- | --- |
| {=settings-explorer-order} (Windows) | Moves through the images in the same order that you saw in Explorer. |
| {=settings-watch} | Reads the list again when files are added to or removed from the folder. Turn this off if you cannot remove a USB drive. |
| {=settings-gone} | What happens when the current file is deleted, for example by another app. |
| {=settings-list-include} | Includes files that are usually hidden. |
| {=settings-open-last-file} | Use this to continue where you left off. |
| {=settings-save-history} | If this is off, the list of recent files is not kept when you close the app. |
| {=settings-history-folder-moves} | Lets you return to the files that you were viewing, even after moving through several folders. |

### {=settings-tab-files} {#settings-files}

| Item | Description |
| --- | --- |
| {=settings-files-delete} | You can restore files from the trash. You cannot restore files that were deleted permanently. |
| {=settings-files-confirm} | Turn these off to save steps when you sort many files. |
| {=settings-files-same-name} | For moving and for copying, choose whether to ask in a dialog, rename and keep both, or overwrite without asking. This also applies to the registered folders. |
| {=settings-files-next-after-removal} | Lets you continue sorting while you view the images. If this is off, the image that you deleted or moved stays on the screen. |
| {=settings-files-sort-after-rename} | If this is off, the file keeps its position until the list is refreshed. |

### {=settings-tab-edit} {#settings-edit}

| Item | Description |
| --- | --- |
| {=settings-save-confirm} | If this is off, {>menu-file-save} saves without confirmation. |
| {=settings-save-dialog} | Lets you choose the quality and other options each time you save. If this is off, the previous options are used. |
| {=settings-save-keep-folder} | {>menu-file-save-as} starts in the folder where you last saved. If this is off, it starts in the folder of the current image. |
| {=settings-unsaved-confirm} | If this is off, unsaved changes are discarded without confirmation. |
| {=settings-unsaved-ignore-turns} | Does not ask whether to save when the image was only rotated or flipped. |
| {=settings-cut} | Makes the area transparent or fills it with a color. |
| {=settings-paste-new} | If this is off and nothing is selected, the image is pasted at the top left of the current image. |
| {=settings-undo-steps}, {=settings-undo-memory} | How many changes you can undo. When either limit is reached, the oldest changes can no longer be undone. |

### {=settings-tab-manga} {#settings-manga}

| Item | Description |
| --- | --- |
| {=settings-manga-rotate-first} | The order used with the [rotate options](#rotate-view). If this is off, the two images are joined first and then rotated. |
| {=settings-manga-heights} | How to join two images with different heights. Filling keeps the size of the images, and matching makes their heights the same. |
| {=settings-manga-reversed} | Makes the toolbar buttons and the slider in the jump window follow the reading direction. |

### {=settings-tab-font} {#settings-font}

| Item | Description |
| --- | --- |
| {=settings-font-family} | The font for menus and settings. |
| {=settings-font-file} | The path of a font file, for a font that is not installed in the OS. This is used before {>settings-font-family}. |

### {=settings-tab-transfer} {#settings-transfer}

You can save the settings to a file to move them to another computer or to use as a backup.

| Item | Description |
| --- | --- |
| {=settings-export-button} | Saves the current settings to a file, including the key and mouse settings and the registered apps and folders. If you have bookmarks, you choose whether to include them. Changes are not included until you click {>button-apply}. |
| {=settings-import-button} | Replaces all current settings with those in the selected file. The imported settings take effect when you click {>button-apply} or {>button-ok}. Click {>button-cancel} to cancel the import. You can also select `{id}.toml` from another location. If the file contains bookmarks, you choose whether to import them. They are added to the end of the current list. Bookmarks with a path that is already bookmarked are not added. |
| {=settings-restore-button} | Cancels the import and restores the settings from before it. This is available after an import until you click {>button-apply} or {>button-ok}. |

The exported file does not contain the following items, and an import does not change them.

- Recent files, and the folders you last saved, moved, or copied to
- The position and size of the window

If you include bookmarks, the exported file contains image file names and folder paths. The paths of registered apps, folders, and font files are included even without bookmarks. Be careful when sharing the file.

If registered apps, folders, or fonts are not found on the computer, they are listed after the import.

## Key and mouse settings {#input}

Choose {>menu-other>menu-other-input}.

### {=input-tab-keys} {#keys}

| Item | Description |
| --- | --- |
| {=input-key-add} | Select a command in the list, click this button, and then press the key that you want to assign. If the key is used by another command, it moves to the selected one. |
| Buttons with key names | Click one to remove the key or to choose the key shown in the menus. |
| {=input-reset-one}, {=input-reset-all} | Restores the default keys of the selected command or of all commands. |

### {=input-tab-mouse} {#mouse}

| Item | Description |
| --- | --- |
| {=input-held} | Assigns other commands to actions made while you hold down the selected button. |
| Clicks and wheel | Sets the command for each action. |
| {=input-drag} | Sets what happens when you move the mouse while holding the button: scroll, zoom, or move the window. |

### {=input-tab-mouse-options} {#mouse-options}

| Item | Description |
| --- | --- |
| {=input-wheel-scroll} | How far the image scrolls when you turn the wheel or drag. |
| {=input-wheel-sensitivity} | With a lower value, you need to turn the wheel further. Adjust this if several images go by at once. |
| {=input-drag-zoom}, {=input-drag-zoom-direction} | The speed of zooming by dragging, and the direction that enlarges the image. |
| {=input-drag-zoom-fast} | Use this if zooming large images is slow. |
| {=input-drag-slack} | Increase this if your clicks are treated as drags. |
| {=input-hover-margin} | For hover scroll. When the cursor is this close to the edge of the window, the image is scrolled to its edge. |
| {=input-hover-min} | Increase this if hover scroll is too slow. |
| {=input-gestures} | If this is off, touching the screen does not change the image or zoom. |
| {=input-ignore-activating-click} | Prevents the image from changing when you click the window to switch to {app} from another app. |

## Default keys {#default-keys}

You can change them on the {>input-tab-keys} page of {>menu-other>menu-other-input}. Names that start with `Num` are keys on the numeric keypad, which work when NumLock is on. On Linux with Wayland, the numeric keypad keys are not available.

{keys}

## Default mouse actions {#default-mouse}

You can change them on the {>input-tab-mouse} page of {>menu-other>menu-other-input}.

{mouse}

### Touch screen {#touch}

| Action | Result |
| --- | --- |
| Swipe left or right | Shows the previous or next image |
| Use two fingers | Zooms and scrolls |
| Press and hold | Opens the menu |

## Launch options {#launch}

Use these options when you start the app from a shortcut or the command line. You can combine them with the path of a file.

| Option | Description |
| --- | --- |
| `/slide` | Starts the slideshow immediately. |
| `/getclip` | Opens the image on the clipboard in a new window. |
| `/blank` | Starts without opening anything. |
| `/newwnd` | Opens a new window even if the app is set to use a single window. |
| `/user=name` | Uses separate settings for each name. The settings and bookmarks are saved in `user/name/` in the same folder as the program. |

Example: `{id} /slide "C:\Photos"`

## Where settings are saved, and uninstalling {#saved}

The settings are saved in the same folder as the program. If you move the whole folder to another location, the app keeps the same settings.

| File | Contents |
| --- | --- |
| `{id}.toml` | Settings |
| `{id}-bookmarks.toml` | Bookmarks |

To open this folder, choose {>menu-other>menu-other-about} and click {>about-open-settings-folder}.

> **If you use file associations**
> Only the file associations are registered with the OS. After you move the program, open {>menu-other>menu-other-assoc} and click {>assoc-fix-exe}.

To uninstall the app, click {>assoc-none} for both images and archives in {>menu-other>menu-other-assoc}, and then delete the folder.

## Troubleshooting {#trouble}

### The settings are not saved

The settings cannot be saved if the folder of the program is not writable. Avoid folders such as `Program Files`, and keep the program in a folder that you can write to.

### You want to restore the default settings

Close {app}, and then move `{id}.toml` to another location or delete it.

### The app does not start

If there is a file named `{id}-error.log` in the folder of the program, it contains the reason.

### The menu bar is not shown

Right-click the image and turn on {>menu-view>menu-view-bars>menu-view-menu-bar}.

### The images are not in the same order as in Explorer

If you did not open the file from Explorer, the order selected in {>menu-list>menu-sort} is used. To use the same order as Explorer, choose {>menu-list>menu-sort>menu-sort-explorer}.

## Differences between Windows and Linux {#os-differences}

These are the supported systems and the main features that work differently, or have different settings, on Windows and Linux.

<div class="os">

| Feature | Windows | Linux |
| --- | --- | --- |
| Supported systems | Windows 11 (64-bit). Windows 10 is not supported and has not been tested. | 64-bit (x86_64) systems with glibc 2.35 or later, such as Ubuntu 22.04, Linux Mint 21, Debian 12, or later versions of these. |
| [Sort order](#sort) | {>menu-sort-explorer} is available. | {>menu-sort-explorer} is not available. |
| [Files included in the list](#settings-list) | You can choose whether to include hidden files, system files, and protected operating system files. | You can choose only for hidden files. Names that start with “.” are treated as hidden. |
| [Deleting files that cannot go to the trash](#files) | You can delete them permanently after a confirmation. | The reason is shown and the files are not deleted. |
| [Move and copy](#files) | The progress is shown if it takes time. | The progress is not shown. |
| [Unit of file association](#assoc) | Set for each extension. | Set for each file type. Extensions of the same type change together. |
| [Setting the default app](#assoc) | Choose {app} in Windows Settings. | Click {>assoc-set-default}. |
| [Opening other apps](#apps) | You can set {>apps-window} and {>apps-verb}. | {>apps-window} and {>apps-verb} are not available. |
| [Setting the wallpaper](#wallpaper) | You can choose the position of the image. | Available on Cinnamon, MATE, and desktop environments that let apps set the wallpaper. Some desktop environments do not let you choose the position. |
| [Removing the wallpaper](#wallpaper) | Available. | Available on Cinnamon and MATE. |
| [Print](#print) | Set the printer, paper, orientation, and number of copies in the print window. | Set the paper and orientation in the print window, and the printer and number of copies in the next window. If the next window is not available, a PDF is created and opened. |
| Title bar color | It matches the theme of the app. | It follows the settings of the desktop environment. |
| [Pinch on a touchpad](#zoom) | Zooms in and out. | Not available. Hold down Ctrl and turn the wheel instead. |

</div>

> **Not available on Linux with Wayland**
> Dropping files, the numeric keypad keys, setting the window position at startup, and keeping the window always on top are not available. They are available on X11.

## About this software {#about}

{app} is an image viewer for going through the images in folders and archives. It runs on Windows 11 and Linux.

{app} is independently developed software whose controls are modeled on those of the image viewer MassiGra. It is not affiliated with, associated with, or endorsed by the author of MassiGra. Do not send inquiries about {app} to the author of MassiGra.

Choose {>menu-other>menu-other-about} to see the version and license of {app}. It also has links to the third-party software licenses, the web version of this help, and the GitHub repository. Links open in your default browser.
