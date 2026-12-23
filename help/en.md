{app} is an image viewer for going through the images in folders and archives with the keyboard and mouse. It runs on Windows and Linux.

The keys and mouse actions on this page are the ones assigned at first. To see your own assignments after changing them, choose "Other > List of keys and mouse actions".

## Opening images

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

## Moving to other images

These are in the "List" menu.

- Move to the **previous, next, first or last file**. "Skip back" and "Skip forward" pass over a set number of files.
- **Previous and next image folder** look for folders and archives with images, across levels. **Previous and next folder at the same level** only go through folders at the same depth.
- **Jump** lets you pick a file with a slider or by number.
- **Sort files** orders the files by name, date, size or extension, or shuffles them. On Windows, "Same as Explorer" uses the order of the open Explorer window.
- **Slideshow** moves to the next image after a set time.

Recent files and bookmarks are in the "File" menu. A bookmark takes you straight back to a file, even to a page inside an archive.

"View > Thumbnails" shows the images of the folder as small pictures to choose from.

## Changing how images are shown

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

## Working with files

The "File" menu can rename, move, copy and delete the current file.

- You can register up to 10 folders for moving and copying, and assign keys to them.
- "Delete" puts the file in the trash. "Delete permanently" does not, and cannot be undone.
- Files inside an archive can be copied out, but not renamed, moved or deleted.
- "Open with another app" holds up to 9 apps that you use often.
- "Open another window" opens the same file in another window, or sends just the image you see to a new window.

## Setting the wallpaper

"Other > Set as wallpaper" makes the current image your wallpaper. On Linux, some desktops do not let the app choose the placement. In that case, change it in the desktop settings.

The wallpaper image is kept in the same folder as the settings file. "Remove the wallpaper set here" removes the wallpaper, leaves only the background color, and deletes this image. If the current wallpaper is another image, it stays as it is and only the leftover image is deleted. On Linux, some desktops do not let the app remove the wallpaper. In that case, change it in the desktop settings.

## Printing

"File > Print" prints the current image, with a preview. One image is printed on each sheet.

- For the **image size**, you can fill the area inside the margins, follow the DPI of the image, or set the size yourself. An image without a DPI value is treated as 72.
- For the **position**, drag the image in the preview.
- Anything outside the margins is not printed.
- On Windows, "Choose printer and paper" changes the printer, the paper and the orientation. These go back to the original ones when you close the app.
- On Linux, choose the paper and orientation and press "Next". A window for the printer and copies opens. If that window is not available, the page is opened as a PDF.

## Default keys

Change them with "Other > Keys". `Num` means the numeric keypad with NumLock on.

{keys}

## Default mouse actions

Change them with "Other > Mouse".

{mouse}

On a touch screen, swipe left or right to change files, use two fingers to zoom and scroll, and press and hold for the menu.

## Launch options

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

## Where the settings are saved

The settings are saved in `{id}.toml` in the folder of the program, and the bookmarks in `{id}-bookmarks.toml`. Nothing is saved in the registry or in other folders, so you can move the whole folder and keep using it.

The one exception is the file association, which is registered with the OS. After moving the program, open "Other > File associations" and press "Switch to this one". Before you stop using the app, press "Clear all" there for both images and archives.

## If something goes wrong

**The settings are not saved**

The settings cannot be saved if the folder of the program is not writable. Keep the program in a folder you can write to, not in `Program Files` for example.

**You want the original settings back**

Close the app, then move `{id}.toml` somewhere else or delete it.

**The app does not start**

If there is a file named `{id}-error.log` in the folder of the program, it contains the reason.

**The order of the images differs from Explorer**

When you open a file from Explorer, the app uses the order of that window. Otherwise, choose "List > Sort files > Same as Explorer".
