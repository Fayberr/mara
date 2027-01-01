# Status

An honest inventory of what works in Mara, what has not yet been tested on real hardware, what is not implemented, and known issues. For project direction and upcoming milestones, see [VISION.md](VISION.md) and [ROADMAP.md](ROADMAP.md). For an item-by-item comparison with web rendering, see [VISUALS.md](VISUALS.md).

## Supported

- **Visuals and compositing:** shapes, gradients (linear, radial with custom focus, conic, repeating, OKLCH and other color spaces), arbitrary clip shapes with matching hit testing, shadows, squircles, blend modes, coverage/cutout compositing modes, alpha and luminance masks, blur, refracting glass, RGBA color matrices, 3D perspective transforms, and light/dark themes. CPU and GPU renderers are verified against each other pixel by pixel.
- **Boxes and borders:** multiple layered backgrounds with independent sizing, positioning, repetition, and clipping areas; gradient borders; solid, dashed, dotted, double, groove, ridge, inset, and outset borders; animated dash offsets; non-layout outlines; oval, cut, scooped, and notched corners; 9-slice image frames; border captions; and clipping content to text or arbitrary elements.
- **Text:** rich styled spans, underlines/overlines/strikethroughs in five patterns with custom color and offset, superscript/subscript, small caps, display-only text case, tab stops, first-line and hanging indents, OpenType features and variable font axes, wrapping, color glyphs, IME input, cross-element selection, undo, and spellcheck underlines (app provides the dictionary).
- **Text in layouts:** inline elements and float-like side boxes, configurable line breaking, soft hyphens, custom truncation endings and fades, text-box trim, multi-column text, ruby annotations, emphasis marks, text along a path, hanging punctuation, fit-to-width sizing, custom hyphenation callbacks, fallback font size matching, custom color-font palettes, and customizable carets.
- **Lists:** virtualized lists (`virtual_list`) supporting 100,000+ variable-height rows, fine-grained row updates (`ListSignal`), drag-to-reorder, and scroll anchoring when content above changes or the window resizes.
- **Canvas:** `canvas` immediate-mode 2D drawing for paths with fill rules, stroked paths with any brush, text, image regions, and patterns, with nested transforms, clips, blend modes, filters, hard-edge (non-antialiased) mode, and path hit testing.
- **Animation:** interruptible transitions and springs, keyframe scripts with pause/seek/reverse/speed control, stepped timing, additive transforms, motion along a path, animating to/from `auto` or content sizes, shared-element transitions across views, and layout glide animations.
- **Custom effects (`effects` feature):** per-pixel WGSL shaders for element backgrounds, overlays, and backdrops with reactive parameters, time, pointer coordinates, and up to four image inputs; built-in effects for ripple, dissolve, distortion, directional blur, mesh gradients, silhouette grow/shrink, and relief/lamp lighting.
- **3D scenes (`3d` and `gltf` features, requires `gpu`):** procedural and custom meshes in scene graphs, materials (color, texture, metallic/roughness, glass, emissive), directional/point/ambient lighting, soft shadows, pointer picking, orbit camera, glTF 2.0 loading with skeletal and morph-target animations, and 2D UI elements pinned to 3D points.
- **Export (`export` feature):** off-screen rendering of elements or window content to images or PNG at any scale factor.
- **Right-to-left (RTL):** inherited direction (`LeftToRight`, `RightToLeft`, `ByText`) across layout, text, scrolling, overlays, and all built-in widgets, with logical `start`/`end` style setters.
- **Widgets:** buttons, text inputs and text areas, sliders (including range, vertical, and labeled marks), tabs, segmented controls, menus, menu bars with shortcuts, dialogs, popovers, tooltips, toasts, collapsible sections, split panes, number fields, date/range calendars and date fields, time fields, color picker, virtualized data tables (100,000+ rows with sorting, frozen columns, column resize/reorder), and trees (100,000+ nodes with lazy loading and drag-and-drop). Built-in widgets support per-part visual customization.
- **Layout and scrolling:** flexbox, grid (named areas, dense packing, masonry), content-sized tables (`cell_table`), calculated lengths, content-based sizing, container-size queries, reversed wrapping, visual ordering, gap divider lines, sticky positioning, scroll snapping, overscroll bounce, custom scrollbars with gutter reservation, and scroll containment.
- **Images and video frames:** PNG, JPEG, WebP, GIF, BMP, ICO, animated PNG/GIF, a vector subset of Lottie, clipboard images, bounded image cache eviction, and rendering app-supplied video frames (NV12, I420, BGRA).
- **Windows:** multi-window apps, custom frameless title bars, full screen, transparent and always-on-top windows, popups extending past window bounds (Windows and X11), and special window settings (click-through, non-activating focus policy, hide from taskbar, window layer, screen-edge reservation, explicit monitor placement).
- **Desktop integration (`desktop` feature):** tray icons, notifications, global shortcuts, single instance, deep links, native file dialogs, drag-and-drop (outgoing drag not supported on Wayland), system accent color, text scale, reduced transparency, custom cursor images, screen keyboard safe area, and screen color picking.
- **Accessibility (`access` feature):** OS screen reader bridge via AccessKit on Windows and Linux.
- **Tools:** deterministic headless test driver (`mara-testing`), headless CLI and daemon (`mara-headless` with snapshots, JSON trees, visual lint, scripts, filmstrips, and video output via `ffmpeg`), live reload (`mara-dev`), and packaging/installer helpers (`mara-ship`).

## Untested platforms and hardware

- Touch, pen, and touchpad input on real hardware (tested with synthetic events only).
- Wayland sessions and monitors with differing DPI scale factors.
- Multiple embedded web views in a single window on Windows, and web view recovery after a lost GPU device. (On Linux, `webview` opens the system browser.)
- Refracting glass and video playback performance in a live window on a hardware GPU.
- Special window modes on real desktops: Windows `AppBar` edge reservation, overlays alongside fullscreen apps, Windows click-through to underlying windows, and special windows under real X11 window managers. (Wayland does not support most special window positioning/layering controls and reports them as unsupported.)
- End-to-end installer execution and code signing.
- Live Linux desktop reporting of system accent color and text scale (tested against a simulated D-Bus session only).
- glTF 2.0 models on a hardware GPU (tested on software Vulkan only).
- Custom effects in a live window on a hardware GPU (verified off-screen against CPU output).
- `Alt`-alone menu bar activation under real window managers and Windows (tested with synthetic key events only).

## Not yet implemented

- macOS support.
- Video file decoding and audio playback (planned; see [ROADMAP.md](ROADMAP.md)).
- Printing, game controller input, and pointer lock.
- Window close interception (for unsaved-changes prompts), a reactive fullscreen state signal, and exposing the raw Windows `HWND` handle needed by `Taskbar`.
- Wide-gamut color (Display P3) and HDR output.
- Vertical text layout.
- 3D environment maps (skyboxes/IBL), spot lights, and compressed glTF meshes (Draco/meshopt) or KTX textures.
- Custom raw GPU drawing API inside a UI element.

## Known issues

- **Custom title bar on Windows:** hovering the maximize button does not trigger Windows Snap Layouts yet (`Win+Z` works), and the maximize icon does not switch to a restore glyph while maximized. Removing a custom title bar element entirely leaves its hit region active until replaced; hide it with zero height instead.
- **WebView2 initial click:** the first click into an embedded web view on Windows can focus the page's first focusable element rather than the clicked target.
- **Long non-virtualized lists:** resizing a window with a large plain `each` list re-lays out every row (roughly 60 ms per update at 20,000 rows). Use `virtual_list` for large lists.
- **Text layout limitations:** text floats only support rectangular side boxes, multi-column text applies within a single text element, and neither is supported in text inputs. Turned text uses grayscale antialiasing and appears slightly softer than Chromium. Text drawn on a `canvas` cannot be selected or read by screen readers.
- **Fractional DPI scaling:** at scales like 1.25, a percentage-based border width can leave a 1 px gap beside content, a 1 px box used as a divider can round to 2 px (use borders or `divider` instead), and text selection can show a 1 px seam between lines.
- **Rounded border clipping:** in a rounded box that clips its children, a faint bleed of child color can appear along the curved border corners (most visible with dark solid borders).
- **3D rendering:** only directional (sun) lights cast shadows, intersecting transparent glass panes do not sort/blend accurately, glTF textures always repeat at edges, alpha-cutout surfaces cast full-geometry shadows, mipmap generation for large model textures runs on the UI thread, and CPU image export renders a gray placeholder for 3D scenes.
- **Custom effects:** built-in outline and relief effects sample every pixel within their radius (making large radii expensive), effect image inputs do not generate mipmaps (which can shimmer when heavily minified), and popups do not forward pointer coordinates to effects.
- **Shared-element transitions:** elements with 3D perspective transforms do not animate via `shared(...)`.
- **Scrolling:** scrolling a circularly clipped area repaints the whole region rather than shifting pixels. `scroll_into_view` can place a target row beneath a sticky header.
- **System text scaling:** checkboxes and switches do not currently scale up with the system text scale setting.
- **Accessibility:** `cell_table` exposes rows, cells, and headers, but not cell span counts. Table, tree, divider, and number-field roles are verified in the accessibility tree but not yet tested with live screen readers.
- **9-slice image frames:** rotated or scaled 9-slice frames have not been audited for seam artifacts.
