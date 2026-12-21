# SabiView English
# { $app } is replaced with the app name.

menu-file = File
menu-file-exit = Exit
menu-view = View
menu-view-fit-window = Fit image to window
menu-view-fit-large-only = Fit only large images to window
menu-view-original = Original size
menu-view-zoom-in = Zoom in
menu-view-zoom-out = Zoom out
menu-view-toggle-original-fit = Original size ⇔ Fit to window
menu-view-fullscreen = Full screen
menu-view-interpolate-out = Smooth when zooming out
menu-method = Scaling method
menu-method-window-shrink = Window: shrink with
menu-method-window-enlarge = Window: enlarge with
menu-method-fullscreen-shrink = Full screen: shrink with
menu-method-fullscreen-enlarge = Full screen: enlarge with
menu-method-linear-light = Compute in linear light (slower)
menu-view-menu-bar = Menu bar
menu-view-status-bar = Status bar
menu-view-interpolate = Smooth when zooming in
menu-list = List
menu-list-prev = Previous file
menu-list-next = Next file
menu-list-first = First file
menu-list-last = Last file
menu-other = Other
menu-other-language = Language
language-auto = Follow the OS setting
menu-other-about = About

empty-hint = Drop an image file here
loading = Loading…
error-load = Could not load { $file } ({ $reason })
error-not-image = No readable image file: { $path }
warn-settings-readonly = Settings cannot be saved because the program folder is not writable: { $dir }
warn-settings-broken = The settings file could not be read, so defaults are used: { $reason }
warn-settings-save = Could not save settings: { $reason }
warn-truncated = Part of the image is missing (the file is cut off)
menu-view-animate = Animate animated images
menu-view-anim-keep-time = Skip frames to keep time when behind
menu-view-anim-keep-time-tip = Off: when decoding falls behind, wait for each frame (show every frame).
    On: skip frames that would be late and keep playback in time.
status-frame = Frame { $frame } / { $count }
status-zoom = { $percent }%
about-text = { $app } { $version }
anim-stats = Per frame: decode { $decode } ms / prepare { $prepare } ms / requested { $delay } ms
anim-stats-none = Not measured yet
anim-stats-cached = The first loop is cached; later loops play without decoding
anim-stats-decode-bound = Decoding cannot keep up; skipping frames will not make it faster
anim-stats-prepare-bound = Preparing frames is the bottleneck; "skip frames to keep time" keeps it in time
anim-stats-ok = Keeping up
