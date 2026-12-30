# Status

What works, what has not been tried on real hardware, and what is missing, as of December 2026. This is an inventory, not a to-do list. For where the project is heading, see the [vision](VISION.md) and the [roadmap](ROADMAP.md). For an item by item comparison with a web browser, see [VISUALS.md](VISUALS.md).

## Works, with tests
- **Looks:** shapes, gradients, shadows, squircles, blend modes, masks, blur, glass, tilting flat surfaces in 3D, transitions, springs, and light and dark themes. Both renderers are compared pixel by pixel.
- **Text:** styled text, wrapping, color glyphs, input methods, selection across elements, undo, and spelling marks (the app provides the checker).
- **Lists:** 100,000 and more rows with different heights, and reordering by dragging. What you are reading stays in place when rows above it change or the window is resized.
- **Pictures:** PNG, JPEG, WebP, GIF, animated PNG, part of Lottie, and pictures on the clipboard. Pixels from an app can be handed over as straight RGBA or premultiplied BGRA. Video frames can be shown; Mara does not decode video.
- **Windows:** several windows, custom title bar, see-through, always on top, and popups past the window edge (Windows and X11).
- **Frames:** quick resizes are combined into one frame, and an app can be told when a frame was handed to the window system (`Window::on_after_present`).
- **Desktop:** tray icon, notifications, global shortcuts, single instance, deep links, file dialogs, and dragging in and out (not out on Wayland).
- **Screen readers:** optional `access` feature, checked live on Windows and Linux.
- **Tools:** headless tests; a headless app CLI (`mara-headless`: snapshots, JSON trees, visual lint, scripts, filmstrips, crop, daemon, video via `ffmpeg`, motion trace); live reload; installer; update and crash report support; and size and speed budgets.

## Never tried on real hardware
- Touch, pen, and touchpad input, moving a window between real monitors, and Wayland.
- The web view on Windows has never shown a page: it does not start in the windowless test setup. On Linux it opens the browser.
- Fast glass and video were measured without a window, not watched on a screen. Only one graphics card (RTX 3080 Ti) was used.
- The Snap Layouts flyout, taskbar badges, a real installer run, and code signing.

## Missing
- Everything under "Next steps" in [ROADMAP.md](ROADMAP.md), plus game controllers and locking the mouse.
- For a comparison with what a web page can show, see [VISUALS.md](VISUALS.md), which has the full list.
- Common widgets: table, split areas, tree, number field, date and color picker, menu bar. A sortable 100,000 row table was built from the existing widgets in about 60 lines as a trial, so nothing blocks them.
- In `mara-widgets`, how a widget works and how it looks are one piece. A `select` row, for example, can only be plain text.

## Known weak spots
- Resizing a window with a long plain list (not `virtual_list`) still lays out every row again.
- The December 2026 changes to resizing and frame timing were tested headless and under a virtual X11 display, not yet in a running Windows app.
- A box rotated by an odd angle differs between the two renderers by up to 36 of 255 levels in its four corner pixels.
- Replacing the entire content of a large view repaints everything (about 20 ms on the ARM server, processor renderer).
- The graphics card renderer repaints scrolled areas instead of moving them.
- `virtual_list` and `each` take the whole list on every change. With 20,000 rows, one change costs about 11 ms. Wanted: per item updates.
- Text at scale 1.25 can show a 1 px seam between selected lines (`paint/fragment.rs`).
