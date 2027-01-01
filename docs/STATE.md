# Status

What works, what has not been tried on real hardware, and what is missing, as of January 1, 2027. This is an inventory, not a to-do list. For where the project is heading, see the [vision](VISION.md) and the [roadmap](ROADMAP.md). For an item by item comparison with a web browser, see [VISUALS.md](VISUALS.md).

## Works, with tests
- **Looks:** shapes, gradients (own center, oval, repeating, several color spaces), cutting any element to any shape with clicks that follow it, shadows, squircles, blend modes, masks, blur, glass, tilting flat surfaces in 3D, transitions, springs, and light and dark themes. Both renderers are compared pixel by pixel.
- **Boxes:** several backgrounds with own size, place, repetition and area, gradient borders, double and carved border styles, dashes that move, an outline that takes no room, oval, cut, scooped and notched corners, ellipses, stretchable frames cut from a picture, a caption in a border, and boxes, pictures and video cut to the letters of a text.
- **Text:** styled text, underlines, overlines and strikethroughs in five patterns with own color and place, raised and lowered text, small capitals, display-only case, tab stops, indents, font features and axes, wrapping, color glyphs, input methods, selection across elements, undo, and spelling marks (the app provides the checker).
- **Text in layouts:** elements and pictures standing on the baseline or elsewhere in a line, choosing where lines break, soft hyphens, own endings and fades for cut text, no blank space above and below, columns, text that flows around boxes at its sides, and an own text cursor in fields. Small readings and emphasis marks at letters, text along a curve, punctuation that hangs past the edge, a size that fits the width, breaking words by rules the app provides, fallback fonts matched in size, and own colors for color fonts.
- **Lists:** 100,000 and more rows with different heights, changes that cost only the changed rows (`ListSignal`), and reordering by dragging. What you are reading stays in place when rows above it change or the window is resized.
- **Drawing:** `canvas` draws shapes with holes, lines with any fill, text, parts of pictures and patterns, all of it turned, scaled, cut, faded and blended in nested groups. Paths tell whether a point is inside them or on their line. Edges can be drawn without smoothing.
- **Movement:** transitions and springs that can be interrupted, scripts with stops that can be paused, moved, reversed and run at another speed, steps, several movements added up, movement along a path, gliding to and from the size of the content, elements that turn into others when a page changes, and boxes that glide when a list or grid is arranged anew.
- **Effects:** free color matrices, several masks by alpha or brightness with own size, place and repetition, adding light and cutting modes, blending between backgrounds, and round gradients with a focus or between two circles.
- **Own effects:** small WGSL functions on the background of an element, over it or on what is behind it, with parameters, time, pointer and up to four pictures; finished ones for ripple, dissolve, distortion, blur in one direction, mesh gradients, silhouettes that grow or shrink, and light that makes a relief (feature `effects`).
- **3D scenes:** shapes of the app or ready-made ones in groups, with colors, pictures, metal and glass, sun, point and surrounding light, one soft shadow, clicks on things, a camera that people can turn and zoom (feature `3d` with `gpu`), models from glTF files with bones and shape keys (feature `gltf`), and elements that follow a place in the scene.
- **Turning and tilting:** skew and free matrices, cards with a hidden back side, a movable vanishing point, blending kept inside a group, and sepia.
- **Export:** a view or the content of a window as a picture or PNG at any scale (feature `export`).
- **Right to left:** layout, text, scrolling, overlays and all controls, set for an element or a window or taken from the text, with start and end forms of the setters for sides.
- **Controls:** buttons, text fields, sliders (also with two handles, upright, with labeled marks), tabs, menus, dialogs and more; a table (100,000 rows, sorting, moving and resizing columns, columns that stay in place), split areas, a tree (100,000 nodes, children loaded when opened, dragging), a menu bar with shortcuts, sections that open and close, a number field, a date field with calendar, a calendar for ranges of days, a time field, and a color picker. An app can replace the look of their parts and keep how they work ("Your own look" in the [guide](GUIDE.md)).
- **Layout and scrolling:** calculated sizes and ranges, sizes by content, content that depends on the size of its container, grids without holes, lines that wrap upward, lines in the gaps between children, children in another order than in the code, scrolling that rests on items, scrolling that springs back past the end, scrollbars with their own look and room, and inner areas that keep scrolling to themselves.
- **Tables by content and grids:** columns as wide as their content needs, cells over several columns and rows, shared lines and a header that sticks; named grid areas and masonry.
- **Sticky elements:** held at the edges of the area they scroll in, as `position: sticky` in a browser.
- **Showcase:** `crates/mara/examples/showcase`, an app with nine pages. It was built for Windows but not tried there by its developers.
- **Pictures:** PNG, JPEG, WebP, GIF, BMP, ICO, animated PNG, part of Lottie, and pictures on the clipboard. Pixels from an app can be handed over as straight RGBA or premultiplied BGRA. Pictures out of view give up their memory beyond a budget. Video frames can be shown; Mara does not decode video.
- **Windows:** several windows, custom title bar, full screen, see-through, always on top, and popups past the window edge (Windows and X11). On January 1, 2027 an own title bar, full screen, a small window on top, file dialogs, notifications, a web page, own pointers, picking a color and following the settings of Windows were clicked through on a real Windows 11 desktop with two screens (`crates/mara/examples/desktop_check`).
- **Windows that are not normal apps:** let clicks through (all or outside chosen areas), never take the keyboard, stay out of the taskbar, stay behind or on top, reserve a screen edge, open on a chosen monitor. Tested under a virtual X11 display. On Windows a self-checking program confirmed the settings of the first four on a hidden desktop.
- **Frames:** quick resizes are combined into one frame, and an app can be told when a frame was handed to the window system (`Window::on_after_present`).
- **Desktop:** tray icon, notifications, global shortcuts, single instance, deep links, file dialogs, and dragging in and out (not out on Wayland).
- **Taken from the system:** its accent color, text size and less transparency, each followed while the program runs and only if the program asks; an own picture as the mouse pointer; fields and dialogs that stay clear of a keyboard on the screen; and picking a color from anywhere on the screen.
- **Screen readers:** optional `access` feature, checked live on Windows and Linux.
- **Tools:** headless tests; a headless app CLI (`mara-headless`: snapshots, JSON trees, visual lint, scripts, filmstrips, crop, daemon, video via `ffmpeg`, motion trace); live reload; installer; update and crash report support; and size and speed budgets.

## Never tried on real hardware
- Touch, pen, and touchpad input, monitors with different scales, and Wayland.
- Several web pages in one window on Windows, and a page in a window whose graphics device was lost. On Linux the web view opens the browser.
- Fast glass and video were measured without a window, not watched on a screen. Only one graphics card (RTX 3080 Ti) was used.
- Reserving a screen edge on Windows, bars next to full screen programs, clicks reaching the program below on Windows, and any of the special windows under a real X11 window manager. Wayland can do almost none of them and says so.
- A real installer run, and code signing.

## Missing
- Playing video files with sound: the next step in [ROADMAP.md](ROADMAP.md).
- Printing, game controllers and locking the mouse.
- Holding back a window that is about to close (to ask about unsaved work), a signal for full screen, and the handle of a Windows window (`HWND`), which `Taskbar` needs there.
- For a comparison with what a web page can show, see [VISUALS.md](VISUALS.md), which has the full list.

## Known weak spots
- Resizing a window with a long plain list (not `virtual_list`) still lays out every row again.
- Resizing by hand was tried only briefly in a running Windows app (January 1, 2027). Frames came on time there at about 160 per second, with a 3D scene and with gliding tiles.
- A frame cut from a picture was not checked for seams while turned or scaled.
- Text flows around rectangles only, and columns stay within one text element. Fields have neither.
- Cell tables tell screen readers rows, cells and headers, but not how far a cell spans.
- Found on a real Windows 11 desktop on January 1, 2027 and not solved yet: resting on the maximize button of an own title bar does not open the Snap Layouts (Win+Z does), that button keeps the sign for maximizing while the window is maximized, and the first click into a web page goes to its first element instead of the one clicked.
- The accent color and text size were never read from a real Linux desktop.
- With larger text from the system, check boxes and switches keep their size.
- 3D scenes were tested with a software graphics driver on Linux, and on January 1, 2027 on Direct3D 11 with an RTX 3080 Ti and with Microsoft's software driver. The lamp of `examples/model.rs` was also turned, zoomed and clicked in a real window on the RTX, with no frame slower than 60 per second. Model files have not been tried there. Drawn again on the RTX, a few pixels can differ by 1 or 2 of 255 levels.
- Model files and their shaders were tested on the software graphics driver under Linux only. Pictures on models always repeat at their edges, cut out surfaces throw the shadow of the whole shape, and the smaller versions of large pictures are made in the window's thread, which can hold it up when a model first shows.
- Only the sun of a 3D scene throws a shadow, panes of glass that cut through each other mix wrongly, and exported pictures show a gray box in place of the scene.
- An element turned in space (3D tilt) does not turn into another one, it is simply there.
- Outlines and reliefs made by the finished effects look at every pixel in their range, so large sizes cost much.
- Pictures in an own effect have no smaller versions, so they flicker when shown much smaller. Popups do not tell effects where the pointer is.
- Turned text is a little softer than in Chromium.
- Text drawn in a `canvas` cannot be selected and is not read aloud.
- Replacing the entire content of a large view repaints everything (about 20 ms on the ARM server, processor renderer).
- In a rounded box with a border that cuts its content, a little of the content's color shows in the border at the corners. It is invisible with the theme's own borders and visible with a solid black one.
- The graphics card renderer draws the edges of cut elements and the corners of turned boxes exactly and moves scrolled areas instead of repainting them. On January 1, 2027 all pictures of `mara-gpu` and `mara-visuals` were compared with the processor renderer on Direct3D 11, with an RTX 3080 Ti and with Microsoft's software driver, without a window: no difference above the limits of the tests. Until then, borders with unequal widths and missing sides, such as table lines, could disappear there. A scrolled frame of a full 800 x 700 list took 0.57 ms there instead of 0.94, building the scene and waiting for the card included.
- A plain `each` with 20,000 rows takes about 60 ms per change, because the parent lays out all of them. Use `virtual_list` for long lists.
- At a scale such as 1.25, a border width given in percent can leave a 1 px gap beside the content, and a line drawn as a box 1 px wide can come out 2 px thick. Draw lines as borders or with `divider`.
- A scrolled area cut to a circle is repainted as a whole.
- On the processor renderer, the first picture of a page full of large gradients, glass or pictures takes 27 to 32 ms on the ARM server, because nothing is cached yet. Scrolling such a page takes 8 to 10 ms per frame, at worst 15 (before the row work of December 2026: 21 to 43, at worst 56).
- Scrolling that rests on items was tried with made-up touchpad and finger events only.
- `scroll_into_view` can leave a row under a sticky heading, as in Chromium.
- When the whole bar of an own title bar is removed from the view, its place still moves the window until another bar is there. Hide it instead.
- Alt alone, which reaches the menu bar, was tested with made-up key events, not under a real window manager or on Windows.
- Own effects were drawn on a real graphics card without a window only.
- The roles for tables, trees, dividers and number fields were tested in the accessibility tree, not with a screen reader. Row and column numbers may not reach the system yet.
- Text at scale 1.25 can show a 1 px seam between selected lines (`paint/fragment.rs`).
