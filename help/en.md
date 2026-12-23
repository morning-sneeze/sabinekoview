{app} is an image viewer for going through the images in folders and archives with the keyboard and mouse. It runs on Windows and Linux.

The keys and mouse actions on this page are the ones assigned at first. To see your own assignments after changing them, choose "Other > List of keys and mouse actions".

## Opening images {#open}

You can open images in any of these ways.

- Drop an image file, a folder or an archive on the window.
- Choose one with "File > Open".
- Check the formats in "Other > File associations", then right-click an image file and choose the app. If you make it the default app, a double click opens the image.
- Choose "File > Paste image from clipboard" to show a copied image in a new window.

After that, the → and ← keys or the wheel move through the images in the same folder. When the contents of the folder change, the list follows by itself.

### Supported formats

| Kind | Formats |
| --- | --- |
| Images | BMP, GIF, JPEG, PNG, APNG, WebP, JPEG XL, SVG |
| Archives | zip (cbz), 7z (cb7), tar (cbt), tar.gz, tar.bz2, tar.xz |

An archive is shown like a folder, without unpacking it. Archives with a password, RAR, and archives inside archives are not supported.

### {=assoc-title} {#assoc}

"Other > File associations" decides which formats can be opened with {app}.

| Item | What it does |
| --- | --- |
| {=assoc-images} / {=assoc-archives} | Checking a format registers it with the OS at once, so that you can choose this app from the right-click menu. Clearing the check removes it at once. |
| {=assoc-fix-exe} | Shown only after the program was moved. Registers the current location. |
| {=assoc-open-settings} (Windows) | Windows decides in its settings which app a double click opens. This opens that screen. |
| {=assoc-set-default} (Linux) | Makes a double click open the checked formats with this app. |

## Moving to other images {#move}

These are in the "List" menu.

- Move to the **previous, next, first or last file**. "Skip back" and "Skip forward" pass over a set number of files.
- **Previous and next image folder** look for folders and archives with images, across levels. **Previous and next folder at the same level** only go through folders at the same depth.
- **Jump** lets you pick a file with a slider or by number.
- **Sort files** orders the files by name, date, size or extension, or shuffles them. On Windows, "Same as Explorer" uses the order of the open Explorer window.
- **Slideshow** moves to the next image after a set time.

Recent files and bookmarks are in the "File" menu. A bookmark takes you straight back to a file, even to a page inside an archive.

"View > Thumbnails" shows the images of the folder as small pictures to choose from.

### {=jump-title} {#jump}

Moves to any image in the list.

| Item | What it does |
| --- | --- |
| {=jump-number} | Enter a number or move the slider to choose the image. |
| {=jump-preview} | Shows a small preview of the image. Turn it off if the images are slow to load. |

### {=slide-title} {#slide}

Moves to the next image after a set time.

| Item | What it does |
| --- | --- |
| {=slide-fullscreen} | Starts in fullscreen. |
| {=slide-random} | Shows the images in random order instead of the list order. |
| {=slide-repeat} | Starts again from the beginning after the last image. |
| {=slide-next-folder} | Continues with the next image folder after the last image. |
| {=slide-only-below} | Keeps the slideshow from going on to folders elsewhere. |
| {=slide-seconds} | How many seconds each image stays, from 0.1. |

## Changing how images are shown {#view}

These are in the "View" menu.

- **Display options** choose whether to fit the image to the window, show it at its original size, or fit the window to the image.
- **Fit options** choose whether to fit the whole image, its width or its height.
- **Rotate options** can also rotate only portrait or only landscape images.
- To **zoom**, you can also hold Ctrl and turn the wheel, or pinch on a touchpad. "Lock zoom" keeps the same ratio for the next images.
- When the image is larger than the window, drag with the left button to scroll. With "Hover scroll", moving the cursor is enough.
- **Image quality** chooses how images are enlarged and shrunk. If you are not sure, leave it as it is.

### Manga mode

Shows two images side by side, like an open book. You can read right to left or left to right. Covers and landscape images can be shown alone.

If the pairs are off by one, use "Forward one page" or "Back one page".

### Animation

GIF, APNG, WebP and JPEG XL animations are played. While paused, you can step through the frames in both directions.

### {=menu-other-theme} {#theme}

"Other > Theme" changes the colors of the window. In every theme, text and marks stand out clearly from their background, and selected items have a mark as well as a color.

| Item | Description |
| --- | --- |
| {=theme-os} | Switches between "{=theme-light}" and "{=theme-dark}" to match the system. If the system setting is unknown, "{=theme-dark}" is used. |
| {=theme-light} | Light colors. |
| {=theme-dark} | Dark gray colors. This is the default. |
| {=theme-sabineko} | Dark colors based on the black and brown of a tortoiseshell cat. The cat peeks in when no image is open, and selected items have a paw mark. |

## Working with files {#files}

The "File" menu can rename, move, copy and delete the current file.

- You can register up to 10 folders for moving and copying, and assign keys to them.
- "Delete" puts the file in the trash. "Delete permanently" does not, and cannot be undone.
- Files inside an archive can be copied out, but not renamed, moved or deleted.
- "Open with another app" holds up to 9 apps that you use often.
- "Open another window" opens the same file in another window, or sends just the image you see to a new window.

### Moving and copying {#transfer}

Moves the current file to another folder, or makes a copy there.

| Item | What it does |
| --- | --- |
| {=transfer-folder} | Type it, choose it with "Browse", or drop a folder. A relative path starts from the folder of this file. |
| {=transfer-confirm} | If this is off, files are overwritten without asking. |
| {=transfer-use-registered} | Register up to 10 folders that you use often, and move or copy with the numbered buttons. |

### {=apps-title} {#apps}

Sets up to 9 apps for the "File > Open with another app" menu.

| Item | What it does |
| --- | --- |
| {=apps-name} | The name in the menu. If it is empty, the item is not shown. |
| {=apps-command} | The app to start. If it is empty, the system association is used. To add options, write it like `"C:\app.exe" /option "($f)"`. `($f)` becomes the file path and `($d)` the folder path. |
| {=apps-send} | What to pass to the app. Use the file for image editors, and the folder for file managers. |
| {=apps-window} (Windows) | The size of the window of the app. |
| {=apps-verb} (Windows) | Usually left empty. When using the association, `edit` may run the Edit action. |
| {=apps-inner-path} | While viewing an image in an archive, passes which image it is, not only the archive. |
| {=apps-archive-as-folder} | While viewing an archive, passes the archive itself instead of the folder it is in. |
| {=apps-exit-after} | Use it to switch over to the other app. |
| {=apps-separator} | Divides the menu into groups. |

### {=bookmarks-title} {#bookmarks}

"File > Bookmarks" marks images, or pages inside archives, so that you can open them later.

| Item | What it does |
| --- | --- |
| {=bookmarks-open} | Opens the image of the selected bookmark. A double click does the same. |
| {=bookmarks-rename} | Changes the name of the bookmark. The name of the file does not change. |
| {=bookmarks-remove} | Removes the bookmark. The file is not deleted. |

## Editing images {#edit}

You can turn and flip the current image and save it. The original file does not change until you save.

- The "Image" menu rotates the image left or right and flips it vertically or horizontally.
- "Edit > Undo" goes back to the image before a change, and "Redo" does the change again. You can set the number of steps in the settings.
- While there are changes, the window title shows 〈Changed〉. If you move to another image without saving, you are asked whether to save. You are not asked if the image was only rotated by 90° or flipped (you can change this in the settings).
- An animation becomes a still image of the current frame when you change it.

### Select an area {#select}

Turn on "Edit > Selection mode" and drag over the image to select an area. Drag inside the area to move it, and drag the white handles on its corners and edges to resize it. You can also grab an edge anywhere between the handles. Press outside the area to clear it. Choose "Selection mode" again to go back to normal.

- "Cut" copies the selected area to the clipboard and makes it transparent (or fills it with a color).
- "Copy" copies the selected area to the clipboard, or the whole image when nothing is selected.
- "Paste" puts the image on the clipboard at the top left of the selected area. Anything outside the area is dropped. When nothing is selected, it becomes a new image.
- "Crop to selection" keeps only the selected area.
- With a "Selection unit", the position and size of the area are multiples of that unit. "Custom" lets you set the units of the start point and the size separately.

| Item | Description |
| --- | --- |
| {=select-horizontal} / {=select-vertical} | Positions of the edges. The top left pixel of the image is 0. |
| {=select-size} | Size of the area. The top left corner stays in place. |

### Make a new image {#new}

"Edit > New image" makes a blank image with the size and background you choose. "Paste as new image" opens the image on the clipboard. Neither becomes a file until you save it.

### Resize {#resize}

"Image > Resize" changes the number of pixels, or the resolution used for printing.

| Item | Description |
| --- | --- |
| {=resize-resample} | When off, only the resolution (the size when printed) changes and the pixels stay as they are. |
| {=resize-ratio} | The size relative to the current image (100%). |
| {=resize-keep-ratio} | Changing the width also changes the height, and the other way around. |
| {=resize-shrink} / {=resize-enlarge} | Lanczos3 is a good choice for most images. Simple suits pixel art enlarged by a whole number. |
| {=resize-linear} | Prevents fine patterns and night scenes from getting darker when shrunk. |
| {=resize-sharpen} | Restores the slight blur caused by shrinking. |
| {=resize-dpi} | The number of pixels per inch (or per cm). It decides the printed size when printing by the resolution of the image. |

### Canvas size {#canvas}

"Image > Canvas size" adds a margin around the image or cuts it off. The image itself is not resized.

| Item | Description |
| --- | --- |
| {=canvas-anchor} | Where the current image is placed. In the middle, the margin is the same on all sides. |
| {=new-background} | The color of the added area. |

### Rotate by angle {#rotate}

"Image > Rotate by angle" rotates the image by any angle. A positive angle is clockwise, a negative one counterclockwise. The image grows so that no corner is cut off, and the added area gets the background color.

### Levels {#levels}

"Image > Levels" changes the range of brightness in the image. The graph shows how many pixels have each value, from dark (left) to bright (right).

You can watch the image while you make this and the following adjustments. If an area is selected, only that area changes, and the graph shows that area.

| Item | Description |
| --- | --- |
| {=levels-input} | Move the triangles below the graph or type the values. Everything darker than the left one becomes black, and everything brighter than the right one becomes white. Moving the middle one (gamma) to the left brightens the midtones. |
| {=levels-output} | The values the darkest and brightest parts get. Swapping them inverts light and dark. |
| {=levels-each} | Sets red, green and blue separately, for example to remove a color cast. |
| {=levels-auto} | Stretches the used range to the full range. "Auto contrast" and "Auto levels" (red, green and blue separately) do this directly from the menu. |
| {=adjust-preview} | When off, the original image is shown. |
| {=adjust-compare} | How the image before and after the change is shown. "Divider" shows the image before the change to the left of a line, and the image after it to the right. Drag the line to move it. "Side by side" shows both images next to each other at the current zoom. Drag either image to see the parts that do not fit; both move together, and zoom together too. |

The buttons marked "<<" return only that item to the initial value written on the button. "Reset" returns all items.

### Brightness {#brightness}

"Image > Brightness" changes the brightness and the contrast, from -255 to 255. The brightness is added to the pixel values as it is. A contrast of -255 makes everything gray, and 255 leaves only black and white. Gamma changes only the midtones and leaves black and white as they are.

### Hue {#hue}

"Image > Hue" changes the hue and the saturation.

| Item | Description |
| --- | --- |
| {=hue-unify} | Gives the whole image the same hue, for example for a sepia photo. |
| {=hue-gray} | How the brightness is calculated when the saturation is lowered or a single hue is used. "Luminance" is a good choice for most images. |

### Unsharp mask {#sharpen}

The "Image > Sharpen / Blur" menu has sharpening and blurring with fixed strengths. "Unsharp mask" lets you set the details of the sharpening.

It is best to check the effect with the image shown at 100%.

| Item | Description |
| --- | --- |
| {=sharpen-radius} | How wide the emphasized band around the edges is. |
| {=sharpen-amount} | The strength. If it is too large, edges get white or black borders. |
| {=sharpen-threshold} | With a larger value, only parts where the color changes strongly are sharpened. It keeps noise from standing out. |

### Gaussian blur {#blur}

"Image > Sharpen / Blur > Gaussian blur" blurs the image.

| Item | Description |
| --- | --- |
| {=sharpen-radius} | A larger value makes the blur stronger. |
| {=blur-transparency} | How much of the original image remains. A larger value makes the blur fainter. |

### Saving {#save}

"File > Save" replaces the original file with the current image. "File > Save as" lets you choose the format and quality and saves another file.

Images in archives, animations, two-page spreads, JPEG XL and SVG can't be overwritten, so "Save" also saves them as another file.

| Item | What it does |
| --- | --- |
| {=save-format} | JPEG is good for photos, and PNG or WebP for drawings and screenshots. If you type the extension of another format when you choose the place, that format is used. |
| {=save-jpeg-quality} | The quality of a JPEG. Higher values look better and make larger files. |
| {=save-png-level} | How small a PNG file is made. The quality is the same. |
| {=save-alpha} | Keeps the transparent areas or fills them with a color. JPEG and BMP can't keep them, so they are filled. |
| {=save-keep-metadata} | Whether to keep when and where a photo was taken. Turn it off for images that you put on the internet. |
| {=save-keep-time} | Gives the new file the same modified date as the original file. |

## Setting the wallpaper {#wallpaper}

"Other > Set as wallpaper" makes the current image your wallpaper. On Linux, some desktops do not let the app choose the placement. In that case, change it in the desktop settings.

The wallpaper image is kept in the same folder as the settings file. "Remove the wallpaper set here" removes the wallpaper, leaves only the background color, and deletes this image. If the current wallpaper is another image, it stays as it is and only the leftover image is deleted. On Linux, some desktops do not let the app remove the wallpaper. In that case, change it in the desktop settings.

## Printing {#print}

"File > Print" prints the current image, with a preview. One image is printed on each sheet.

- For the **image size**, you can fill the area inside the margins, follow the DPI of the image, or set the size yourself. An image without a DPI value is treated as 72.
- For the **position**, drag the image in the preview.
- Anything outside the margins is not printed.
- On Windows, "Choose printer and paper" changes the printer, the paper and the orientation. These go back to the original ones when you close the app.
- On Linux, choose the paper and orientation and press "Next". A window for the printer and copies opens. If that window is not available, the page is opened as a PDF.

| Item | What it does |
| --- | --- |
| {=print-size-fit} | The largest size that fits inside the margins. |
| {=print-size-dpi} | The size given by the resolution written in the image file, or 72 if there is none. |
| {=print-size-fixed} | Set the width and height, for example to print a photo at a certain size. If "{=print-keep-ratio}" is off, the image is stretched. |
| {=print-rotate} | Turns the image by 90 degrees, for example to print a landscape image large on portrait paper. |
| {=print-margins} | The space from the edges of the paper. Anything outside is not printed. |
| {=print-center} | You can drag the image in the preview. This moves it back to the center. |

## Settings {#settings}

Choose "Other > Settings". Changes are used when you press "OK" or "Apply".

### {=settings-tab-view} {#settings-view}

| Item | What it does |
| --- | --- |
| {=settings-zoom-step} | How much one zoom in or out changes the size. "{=settings-zoom-step-table}" suits most uses. With "{=settings-zoom-step-fixed}", you set the steps below 100% and above. |
| {=settings-fit-max-enlarge} 200% {=settings-fit-max-enlarge-after} | Keeps small images from being enlarged too much to fit the window. |
| {=settings-simple-enlarge-from} 400% {=settings-simple-enlarge-from-after} | For pixel art, or to check single pixels. |

### {=settings-tab-background} {#settings-background}

| Item | What it does |
| --- | --- |
| {=settings-checker-tile} | Shows a checkerboard behind the transparent parts of images. If it is off, only color 1 is used. |
| {=settings-checker-size} | How fine the pattern is. |
| {=settings-checker-color1} / {=settings-checker-color2} | The colors of the pattern. Change them if they are hard to tell from the image. |

### {=settings-tab-filename} {#settings-filename}

| Item | What it does |
| --- | --- |
| {=settings-filename-corner} | Where to show the file name over the image in fullscreen, or while the title bar is hidden. "View > Window" chooses whether to show it. |
| {=settings-filename-size} / {=settings-filename-color} | How the text looks. |
| {=settings-filename-background} / {=settings-filename-bg-color} | Use it if the text is hard to read over the image. The color can be translucent. |

### {=settings-tab-window} {#settings-window}

| Item | What it does |
| --- | --- |
| {=settings-start-position} | The position and size of the window at the next start. A window outside the screen is moved inside. |
| {=settings-single-instance} | Keeps windows from piling up each time you open a file. To compare images, use "File > Open another window". |
| {=settings-activate-on-handover} / {=settings-activate-on-drop} | Turn these off to change the image while you keep working in another app. |

### {=settings-tab-move} {#settings-move}

| Item | What it does |
| --- | --- |
| {=settings-skip-count} | How many files "Skip back" and "Skip forward" move. |
| {=settings-end} | What happens at the ends of the list. To keep going, you can move on to the next folder. |
| {=settings-end-sound} | Plays a sound at the ends of the list. |
| {=settings-folder-first} | Whether to show the first or the last image after moving to a folder, for each way of moving. |

### {=settings-tab-list} {#settings-list}

| Item | What it does |
| --- | --- |
| {=settings-explorer-order} (Windows) | Keeps the order that you saw in Explorer. |
| {=settings-watch} | Reads the list again when files are added or removed. Turn it off if you cannot eject a USB drive. |
| {=settings-gone} | What happens when, for example, another app deletes the file you are viewing. |
| {=settings-list-include} | Also lists files that are normally hidden. |
| {=settings-open-last-file} | Use it to continue where you left off. |
| {=settings-save-history} | If this is off, the files you viewed are not remembered after you close the app. |
| {=settings-history-folder-moves} | Lets you return to a file from the history even after going through many folders. |

### {=settings-tab-files} {#settings-files}

| Item | What it does |
| --- | --- |
| {=settings-files-delete} | A file in the trash can be restored. "Delete permanently" cannot be undone, whichever you choose here. |
| {=settings-files-confirm} | Turning these off saves time when you sort out many files. |
| {=settings-files-confirm-move} / {=settings-files-confirm-copy} | If these are off, files with the same name are overwritten without asking. |
| {=settings-files-next-after-removal} | Lets you go on sorting while you view the images. |
| {=settings-files-sort-after-rename} | If this is off, the file stays where it was until the list is refreshed. |

### {=settings-tab-edit} {#settings-edit}

| Item | What it does |
| --- | --- |
| {=settings-save-confirm} | Asks before the original file is overwritten. If this is off, it is overwritten at once. |
| {=settings-save-dialog} | Lets you choose the quality and so on each time you overwrite. |
| {=settings-save-keep-folder} | "Save as" starts from the folder used last time. Useful when you collect images in one folder. |
| {=settings-unsaved-confirm} | If this is off, unsaved changes are discarded without asking. |
| {=settings-cut} | Whether "Cut" leaves the area transparent or filled with a color. |
| {=settings-paste-new} | When off, "Paste" without a selection puts the image at the top left of the current image. |
| {=settings-undo-steps} / {=settings-undo-memory} | When either limit is reached, the oldest steps are dropped. |

### {=settings-tab-manga} {#settings-manga}

| Item | What it does |
| --- | --- |
| {=settings-manga-rotate-first} | If this is off, the two pages are joined first and then rotated. |
| {=settings-manga-heights} | How to match the heights of the two pages. Filling keeps their sizes, and matching leaves no gap. |
| {=settings-manga-reversed} | Makes the toolbar buttons and the slider of "Jump" follow the reading direction. |

### {=settings-tab-font} {#settings-font}

| Item | What it does |
| --- | --- |
| {=settings-font-family} | The font for menus and settings. It does not change the images. |
| {=settings-font-file} | The path of a font file that is not installed in the OS. It is used before the system font. |

## Key and mouse settings {#input}

Choose "Other > Keys" or "Other > Mouse".

### {=input-tab-keys} {#keys}

| Item | What it does |
| --- | --- |
| {=input-key-add} | Select a function in the list, press this, and then press the key to assign. If another function uses the key, it is moved here. |
| Buttons with key names | "{=input-key-remove}" removes the key. "{=input-key-first}" chooses the key shown in menus. |
| {=input-reset-one} / {=input-reset-all} | Returns the selected function, or all of them, to the first assignment. |

### {=input-tab-mouse} {#mouse}

| Item | What it does |
| --- | --- |
| {=input-held} | Actions while you hold the button chosen here can have other functions. |
| Clicks and wheel | Choose the function for each action from the menu. |
| {=input-drag} | What dragging with the button does: scroll, zoom or move the window. |

### {=input-tab-mouse-options} {#mouse-options}

| Item | What it does |
| --- | --- |
| {=input-wheel-sensitivity} | With a lower value, you have to turn the wheel more. Lower it if the images change too fast. |
| {=input-drag-zoom} / {=input-drag-zoom-direction} | The speed of zooming by dragging, and the direction that enlarges. |
| {=input-drag-zoom-fast} | Use it if zooming large images is slow. |
| {=input-drag-slack} | Raise it if your clicks turn into drags. |
| {=input-hover-margin} / {=input-hover-min} | For hover scroll: where the edge of the image comes into view, and the least movement when it is slow. |
| {=input-gestures} | Turn it off if touching the screen moves things by accident. |
| {=input-ignore-activating-click} | Keeps the image from changing when you click to come back from another app. |

## Default keys {#default-keys}

Change them with "Other > Keys". `Num` means the numeric keypad with NumLock on.

{keys}

## Default mouse actions {#default-mouse}

Change them with "Other > Mouse".

{mouse}

On a touch screen, swipe left or right to change files, use two fingers to zoom and scroll, and press and hold for the menu.

## Launch options {#launch}

You can add these when starting the app from a shortcut or a command, together with the path of a file.

| Option | What it does |
| --- | --- |
| `/slide` | Starts the slideshow at once |
| `/getclip` | Opens the image on the clipboard in a new window |
| `/blank` | Starts without opening anything |
| `/newwnd` | Opens another window even if the settings keep a single one |
| `/user=name` | Starts with separate settings for that name |

Example: `{id} /slide "C:\Photos"`

With `/user=name`, the settings and bookmarks are saved in `user/name/` in the folder of the program. Use it to keep different settings for different purposes.

## Where the settings are saved {#saved}

The settings are saved in `{id}.toml` in the folder of the program, and the bookmarks in `{id}-bookmarks.toml`. Nothing is saved in the registry or in other folders, so you can move the whole folder and keep using it.

The one exception is the file association, which is registered with the OS. After moving the program, open "Other > File associations" and press "Switch to this one". Before you stop using the app, press "Clear all" there for both images and archives.

## If something goes wrong {#trouble}

**The settings are not saved**

The settings cannot be saved if the folder of the program is not writable. Keep the program in a folder you can write to, not in `Program Files` for example.

**You want the original settings back**

Close the app, then move `{id}.toml` somewhere else or delete it.

**The app does not start**

If there is a file named `{id}-error.log` in the folder of the program, it contains the reason.

**The order of the images differs from Explorer**

When you open a file from Explorer, the app uses the order of that window. Otherwise, choose "List > Sort files > Same as Explorer".
