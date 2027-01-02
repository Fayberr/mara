# Mara architecture

This file is the contract between crates. Code that disagrees with it is a bug in one of the two.

This page describes how Mara is built today. For where it is headed, see the [vision](VISION.md). Anything missing here has not been ruled out.

## Goals
1. **Show anything.** No visual ceiling across standard windows, overlays, and desktop components.
2. **0% CPU when idle.** The loop sleeps in the OS until input, a timer or a wakeup arrives.
3. **Low memory.** Below comparable toolkits. The default CPU tier loads no GPU driver, and a small window takes about 10 MB.
4. **Fast builds.** Few dependencies, small crates, no proc macros in the public API.
5. **Pay only for what is used.** Heavy capabilities sit behind features and load nothing until they are needed.
6. **Easy to write**, for people and for AI agents: plain functions, concrete types, readable errors.

Windows and Linux (Wayland and X11) are first class. macOS is deferred. Keep OS-specific code behind modules.

## Crates

```
mara-types     geometry, color, SharedStr, input event types          (no dependencies)
mara-reactive  signals, memos, effects, scopes, UI-thread tasks       (no Mara dependencies)
mara-scene     display list, layers, damage, GlyphSource trait        -> types
mara-text      Parley layout, fonts, glyph rasterizers                -> types, scene
mara-cpu       CPU renderer (RenderMode::LowRam)                      -> types, scene
mara-gpu       GPU renderer (RenderMode::LowCpu)                      -> types, scene, cpu (coverage masks)
mara-media     image decoding, animated images, bounded cache          -> types, scene
mara-ui        node tree, style, layout, input, animation             -> types, reactive, scene, text, [cpu]
mara-widgets   buttons, inputs, menus, dialogs, lists, theme          -> ui and below, public API only
mara-platform  winit windows, event loop, presentation, OS hooks      -> types, scene, cpu, [gpu]
mara-webview   optional embedded system browser and fallback          -> types, reactive, scene, ui, widgets
mara-testing   headless app driver and PNG snapshots                  -> types, reactive, scene, text, cpu, ui
mara-headless  optional CLI, daemon, scripts, strips, video           -> types, reactive, scene, cpu, ui, testing, [gpu]
mara-picture   picture elements and simple SVG icons                  -> types, reactive, scene, ui, media
mara-3d        3D scenes as elements, optional                        -> types, reactive, scene, ui, [media]
mara-lottie    a player for part of the Lottie format                 -> types, scene
mara-video     optional video playback core and backend interface      -> reactive, scene
mara-desktop   tray, notifications, shortcuts, install, updates       -> types, reactive
mara-dev       live reload while developing                           (no Mara dependencies)
mara-ship      packaging, installers, release signing (a tool)        -> desktop
mara-visuals   picture comparison with a browser (tests only)         -> types, scene, ui, widgets, picture, testing, [gpu]
mara-dylib     Mara as one shared library, for debug builds           -> types, reactive, scene, text, cpu, ui, widgets,
                                                                         platform, [picture]
mara           facade: App, Window, prelude                           -> types, reactive, scene, ui, widgets, platform,
                                                                         [picture, 3d, webview, desktop, lottie, video, headless, dev, dylib]
```

In brackets: only with a feature. Test-only dependencies are omitted. `mara-dylib` is outside the workspace and is built by the `dynamic` feature of `mara`.

Renderers never depend on `mara-ui` or `mara-text`. `mara-ui` never depends on a renderer or on winit,
so the whole UI runs headless in tests. `mara-gpu` is an optional feature of `mara` (`gpu`): an app
that does not enable it compiles no GPU code.

## Coordinates and pixels
- `mara-ui` works in **logical** pixels (f32). The paint step multiplies by the window scale factor.
- A `Scene` is in **physical** pixels. Renderers never see the scale factor.
- The paint step snaps box edges to whole physical pixels. Border widths snap to at least 1 physical
  pixel when non-zero. Text baselines snap to whole pixels unless the text is inside a
  running transform. Horizontal glyph positions keep quarter-pixel precision.
- Origin top left, y down.

## Color
- `Color` is straight-alpha, sRGB-encoded, `f32` per channel.
- **All blending happens in sRGB-encoded space**, like browsers. Translucent borders and shadows copied
  from CSS must look the same.
- Gradients interpolate in premultiplied sRGB by default. `ColorSpace::Oklch` is opt-in per gradient.
- Glyph coverage gets a contrast/gamma correction based on text color luminance before blending.

## mara-types

```rust
pub struct Point { pub x: f32, pub y: f32 }
pub struct Size { pub width: f32, pub height: f32 }
pub struct Rect { pub x: f32, pub y: f32, pub width: f32, pub height: f32 }
//  from_ltrb, right(), bottom(), center(), contains(Point), intersect -> Option<Rect>, union,
//  inset(Insets), outset(f32), is_empty(), round_out()
pub struct IntRect { pub x: i32, pub y: i32, pub width: i32, pub height: i32 }
pub struct Insets { pub top: f32, pub right: f32, pub bottom: f32, pub left: f32 } // From<f32>, From<(f32, f32)>
pub struct Corners { pub top_left: f32, pub top_right: f32, pub bottom_right: f32, pub bottom_left: f32 } // From<f32>
pub struct Affine(pub [f32; 6]);       // a b c d e f, x' = a x + c y + e, y' = b x + d y + f
pub struct Homography(pub [f32; 9]);   // row major, a 3D transform applied to a flat layer
pub struct Transform3d { .. }          // builder: perspective, rotate_x/y/z, translate, scale -> Homography
pub struct Color { pub r: f32, pub g: f32, pub b: f32, pub a: f32 }
//  const rgb8, const rgba8, const hex(u32) (0xRRGGBB), parse("#rgb[a]" | "#rrggbb[aa]"), oklch, with_alpha,
//  mix (sRGB), mix_oklch, luminance, to_premul_bgra8() -> u32 (0xAARRGGBB)
pub struct SharedStr;                   // cheap Clone: &'static str or Arc<str>; From<&'static str>, From<String>
```

Input types (`PointerEvent`, `KeyEvent`, `Key`, `KeyCode`, `Modifiers`, `WheelDelta`, `ImeEvent`,
`CursorIcon`, `WindowEvent`) also live here so `mara-ui` does not need winit. Printable input is carried
as text from the OS, never rebuilt from key codes (AltGr, dead keys and IME depend on it).

## mara-scene

A `Scene` is a flat list of ops. Layers are push/pop pairs. Clone is cheap (`Arc` payloads).

```rust
pub struct Scene { pub size: (u32, u32), pub clear: Color, ops: Vec<Op> }

pub enum Op {
    Rect(RectOp), Border(BorderOp), Shadow(ShadowOp), Path(PathOp), Glyphs(GlyphRun), Image(ImageOp),
    Shader(ShaderOp), Video(VideoOp), PushLayer(Layer), PopLayer,
}

pub struct Shape { pub rect: Rect, pub radii: Corners, pub smoothing: f32 } // smoothing 0 = circle arc, 1 = full squircle
pub enum Brush { Solid(Color), Linear(Arc<LinearGradient>), Radial(Arc<RadialGradient>), Conic(Arc<ConicGradient>), Image(Arc<ImagePattern>) }

pub struct RectOp   { pub shape: Shape, pub brush: Brush, pub transform: Affine }
pub struct BorderOp { pub shape: Shape, pub widths: Insets, pub brushes: [Brush; 4], pub style: BorderStyle, pub transform: Affine }
pub struct ShadowOp { pub shape: Shape, pub color: Color, pub offset: Point, pub blur: f32, pub spread: f32, pub inset: bool, pub transform: Affine }
pub struct PathOp   { pub path: Arc<Path>, pub paint: PathPaint, pub brush: Brush, pub transform: Affine } // fill rule or stroke with caps, joins, dashes
pub struct ImageOp  { pub image: Image, pub dest: Shape, pub src: Option<Rect>, pub quality: Sampling, pub opacity: f32, pub transform: Affine }
pub struct GlyphRun { pub font: FontId, pub size: f32, pub brush: Brush, pub glyphs: Arc<[Glyph]>, pub transform: Affine, pub coords: Arc<[i16]>, pub skew: f32, pub embolden: bool }
pub struct Glyph    { pub id: u32, pub x: f32, pub y: f32 }

pub struct VideoOp  { pub id: VideoId, pub revision: u64, pub frame: Arc<VideoFrame>, pub dest: Shape, pub src: Option<Rect>, pub mirror: bool, pub opacity: f32, pub transform: Affine }

pub struct Layer {
    pub bounds: Rect,                 // device space, content outside is clipped away
    pub clip: Option<Clip>,           // Shape or Path, antialiased
    pub opacity: f32,                 // applied to the group as a whole
    pub blend: BlendMode,             // the CSS modes, adding light, and modes that cut (In, Out, Atop, Xor, Erase, Keep)
    pub isolated: bool,               // drawn against transparent pixels first, so that blending stays inside
    pub filters: Arc<[Filter]>,       // Blur(f32), Brightness, Contrast, Saturate, HueRotate, Grayscale, Sepia, Invert, DropShadow, Matrix
    pub backdrop: Option<Arc<Backdrop>>,
    pub mask: Option<Mask>,           // brush (gradient) or image, alpha or luminance
    pub projection: Option<Homography>,
}

pub struct Backdrop {
    pub shape: Shape,
    pub radii_down: Option<Corners>,  // for oval corners
    pub filters: Arc<[Filter]>,       // usually Blur + Saturate
    pub glass: Option<Glass>,         // edge refraction, thickness, dispersion, rim light, noise
    pub shader: Option<ShaderEffect>, // reads the filtered backdrop
}
```

- A layer with only a `clip` and default everything else must not allocate an off-screen buffer.
- `Image` is a cheap handle: id, size, revision, premultiplied BGRA8 pixels behind `Arc`. Animated
  images publish a new revision under the same id.

**Video.** A `VideoFrame` is a single immutable decoded picture: NV12, I420 or BGRA planes (the decoder's
buffers behind `Arc`) or a shared GPU texture, with color matrix, range, rotation and timestamp.
Constructors check the size (1 to 16384 a side) and every plane, and renderers check again before reading.
Both tiers take the fixed point matrix, the coordinate mapping, the texel clamps and the tap count from
`mara-scene`, so they draw the same pixels. `VideoSource` is the `Send` hand-over: one picture, newest
wins, no queue, one wake per watcher until it has looked, and none for watchers that are not on screen.
Frames are dropped outside its lock, because dropping one may run the app's buffer return. Damage
compares `(id, revision)`: equal numbers mean equal pixels.
- `ShaderEffect { wgsl, uniforms, cpu: Option<CpuShader> }`. On the CPU tier the `cpu` function runs per
  pixel. Without one, the effect is skipped and its layer content still draws.
- **Effects of elements** (feature `effects`, `mara_scene::effect`). `ShaderEffect::element` holds an `ElementEffect`: the shared
  `EffectCode` (WGSL with the parameters and Mara's helpers behind it, a function per pixel), the values, the scale and the reach.
  Renderers work out the place of a pixel in its box from the operation's shape and transform, so a moved or turned operation
  needs no new values. `EffectInput` says what it reads: nothing (`Op::Shader` paints a shape), the layer around it (the operation
  replaces everything drawn in that layer so far, which must have a surface of its own), or what is behind a `Backdrop`. Sampling
  is held to the declared reach by the helpers, so damage grows by the reach and a partial repaint equals a full one.
  Both tiers compute places, samples and noise with the same formulas.
- `Scene::validate()` reports unbalanced layers. Builders assert it in debug builds.

- `ShadowOp.blur` is the CSS blur radius in physical pixels: sigma = blur / 2. `Filter::Blur` is sigma.
- `Layer.bounds`, `clip` and `mask` are in the layer's own space, before `projection`.

**Damage.** `DamageTracker::update(&Scene) -> Damage` compares the new op list against the previous one
using per-op bounds and content hashes. It returns `Damage::None`, `Damage::Full` or a short list of
`IntRect`. Any damage touching a layer with a blur, filter or backdrop grows to include every pixel that
effect could change (three sigma for blurs). False positives are acceptable, while a missed pixel is a bug.
The key test: rendering with damage into the previous frame equals a full render, on random scenes.

`DamageTracker::update_scrolling(&Scene) -> Update` also recognizes content that moved by
whole pixels inside an upright clip layer, such as a scrolled list. It returns a `Move` (copy the
pixels of `Move::source()` to `Move::area`) and the damage that remains after the copy. A renderer
that keeps the previous frame copies first (`mara_cpu::shift`), then paints the damage.
`Update::then` composes the updates of several frames for a buffer that is older than one.
Pixels are left to the copy only if every op reaching them is the same drawing moved by exactly that
distance, or one color covering both places. Gradients, patterns, shaders, and effects never move.
So a list over a gradient repaints, and `mara-ui` moves scrolled content by whole device pixels.

**Glyphs.** Renderers ask for bitmaps through this trait, and own their own cache or atlas:

```rust
pub trait GlyphSource {
    fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap>;
}
pub struct GlyphKey { pub font: FontId, pub glyph: u32, pub size: FixedSize, pub subpixel_x: u8 /* 0..4 */, pub mode: GlyphMode /* Gray | Lcd */, .. }
pub struct GlyphBitmap { pub left: i32, pub top: i32, pub width: u32, pub height: u32, pub format: GlyphFormat /* A8 | Lcd (RGB per pixel) | Bgra */, pub data: Vec<u8> }
```

LCD mode is used only when the destination is known opaque and there is no rotation or projection.
Otherwise grayscale. The renderer makes this choice per run.

## mara-cpu
- Draws straight into the window buffer (`&mut [u32]`, `0xAARRGGBB` premultiplied), so there is no
  second full-size copy. Off-screen buffers exist only for layers that need them, are sized to the
  visible damage, and come from a small pool that shrinks again.
- Entry point: `CpuRenderer::render(&mut self, &Scene, &Damage, &mut dyn GlyphSource, &mut Target)`.
- Fast paths for opaque rects, rounded rects (analytic coverage), glyph blits and 1:1 images.
  Arbitrary paths use device-space curve flattening and a shared analytic scanline coverage module.
- Shadows of rounded rects use a closed form or a cached nine-patch. Other shapes use a mask plus blur.
- Blur is three box passes at small radii and a downsampled version at large radii. The result must
  change smoothly with radius: animating 0 to 40 px shows no visible steps.
- Glass, blend modes, masks and projections all work here. They cost CPU only while something under
  them changes.
- Caches have byte limits and are exposed through `CpuRenderer::memory() -> MemoryStats`.
- Video is sampled and converted a row at a time straight into the window buffer. The covered middle
  is copied, and only edges compute coverage.

## mara-gpu
- One renderer, two thin devices. Scene walking, batching, atlases, passes and caches exist once and talk to
  an internal `Device` (buffers, textures, pipelines, passes, present). Two implementations: Direct3D 11 through the
  `windows` crate on Windows (chosen over wgpu for lower memory overhead and universal driver/WARP support), and wgpu with only the Vulkan backend on Linux.
- **All shaders are written once, in WGSL.** For D3D11 naga translates them to HLSL (shader model 5.0). Built-in shaders are
  translated ahead of time and checked in next to a test that proves they are current. App shaders are translated at run time.
- Same output contract as `mara-cpu`: sRGB blending in non-sRGB (`UNORM`) targets, same coverage, shadow and blur definitions, same
  glyph contrast step. Every scene in the shared test set is compared with the CPU tier: at most a small difference per
  channel, listed per scene, never a visible one.
- Nothing is drawn when nothing changed. Damage limits the work through scissor rectangles.
  Scrolled pixels are copied inside the canvas, in bands through a pooled texture of at most 256 rows. A
  picture has to round the same way wherever it stands, so shaders measure from the corner of its box.
- A lost device is rebuilt without the app noticing. If no usable GPU exists the window falls back to the CPU tier.
- Off-screen textures come from a pool that shrinks when idle. Budgets are visible through `MemoryStats`.
- Video keeps one texture per plane and source, refilled when the revision changes. A frame larger
  than the GPU's textures, or a shared texture that cannot be opened, is left out and reported by
  `Gpu::video_error` without failing the frame.

### Edge quality

- Both renderers must pass the same coverage sweep in `crates/mara-cpu/tests/edges.rs`.
  Compare edge pixels against at least 32x32 supersampling or an equivalently accurate reference.
  Mean absolute coverage error must be below 0.5%, and the worst pixel below 3%.
- Apply fill rules to geometry before integrating coverage. Strokes thinner than a device pixel
  retain their position and area as they move. Quantize only after integrating a pixel.
- Treat a box fill or image and its adjacent matching border as one surface. Integrate the interior and
  the rim separately and composite once at the outer edge. Opaque borders at least one device
  pixel wide can also cover a fill inset to their midpoint, and children cut there, which they are
  painted over. Applying a clip that repeats an existing silhouette must preserve its coverage.

## 3D pictures (feature `3d`)

Mara draws 3D on the same device as everything else. There is no second engine: a 3D picture is data in
a scene, and `mara-gpu` is the only code that talks to the graphics card.

- **The operation.** `Op::Space(SpaceOp)` places an `Arc<Space>` in a shape, like a video picture. A `Space` is one finished
  picture to draw, in device pixels: size, clear color, the numbers all draws share, one block of numbers per instance, an
  optional depth map seen from a light, and a list of `SpaceDraw`. A draw names a `SpaceShader` (WGSL plus how many numbers
  each vertex and instance has), a `SpaceMesh` (immutable, with an identity), up to three pictures, and how it covers.
  This is the whole contract. `mara-3d` only writes such data, and an app with its own shaders can write it too.
- **What a shader sees.** Binding 0 holds the shared numbers, 1 to 3 the pictures (sRGB, read as linear, with smaller versions),
  4 the depth map, 5 a repeating and 6 a comparing sampler. `vs_main` and `fs_main` draw the picture, `vs_depth` the depth map.
  Depth runs from 0 (near) to 1. Output is premultiplied sRGB: lighting is linear inside the shader, blending is Mara's.
  WGSL is translated and compiled at run time, as app shaders are. Built-in shaders are not touched.
- **Who owns what.** The renderer owns all textures and buffers. Per canvas and `Space::id` it keeps the finished picture (one
  sample per pixel), the instance buffer and the shared numbers. Meshes, pictures and shaders are kept once per identity
  and shared. Four-sample color, depth and the depth map exist once per device and size, sizes being rounded up to 64.
- **When it is drawn.** Only when `(id, revision, size)` differs from what is kept. Then the instances that changed are uploaded,
  the picture is drawn with depth and 4 samples, resolved, and composited like an image. Elements on top, clips, opacity,
  layers and a turned element reuse the finished picture. Turning or scaling the *element* resamples the picture, and its size in
  pixels is that of the untransformed box.
- **Damage and scrolling.** Damage compares the same three numbers and covers the operation's shape. A picture moved by whole
  pixels is copied like a video. A scene nobody changes costs nothing: no frame is asked for.
- **Release.** After a frame, whatever the canvas no longer shows is freed at once: picture, buffers, and meshes and textures
  no other picture uses. Shaders stay. Large shared targets go after 30 unused submissions or when the window trims
  on idling. After a lost device the next frame rebuilds everything from the data, which the scene still holds.
- **Without a graphics card.** An `Auto` window with an `Op::Space` moves to the card. Where there is none, and for a picture the
  card refuses (too large, a shader that does not compile), renderers fill the shape with `SpaceOp::plain`, a gray box.
  `mara-3d` learns from `mara_ui::graphics_card` that the processor paints, mounts the app's stand-in instead, and says so
  once if there is none. Pictures exported with the processor show the gray box.
- **Cost for others.** Without the feature neither the variant nor any of this code is compiled.
- **Model files** (feature `gltf` of `mara-3d`). An own reader, which adds no package: `gltf/json` and `gltf/buffers` take a
  file apart, check every offset, and charge what they make to a budget before making it. `read`, `shape`, and `pictures` turn it
  into the same meshes and materials an app makes. It runs on a thread of its own. What is read is shared through an `Arc`, and
  a list of weak references finds it again. `mount` stands it in the tree as ordinary nodes, one for each of the file.
- **Two sets of shaders.** Meshes of 8 numbers a vertex use `scene.wgsl`. Those of 16 (direction of pictures, color) or 24 (four
  bones and their weights) use `rich.wgsl`, which shares `light.wgsl` with it. A draw has three pictures, all read as sRGB. So
  the maps of a material are packed into two: tilt, rough and occlusion, and glow and metal. Numbers that are no
  colors are stored as the sRGB value that reads as them, which keeps filtering and smaller versions right.
- **Bones** are bent on the graphics card. Their places, three rows each, follow the shared numbers of the scene, up to the 64 KB
  Direct3D 11 takes, and an instance says where its own start. Shape keys are added up by the processor and make a new mesh.
- **Elements at a place.** A pinned element lies in a cover over the picture, and only the cover's transform follows the place.
  `Leaf::resizes` is false for a scene, so a change in it paints and lays nothing out.

## mara-text
- Parley for shaping, bidi, line breaking, styled spans, inline boxes and editing. Fontique for system
  fonts and fallback.
- `TextSystem` owns fonts and scratch space. `TextSystem::layout(&RichText, &TextStyle, Constraints)`
  returns `TextLayout`: size, lines, glyph runs, inline box positions, hit testing, caret and selection
  rects, ellipsis with a maximum line count.

```rust
pub struct TextSystem;
impl TextSystem {
    pub fn new() -> TextSystem;                               // system fonts
    pub fn with_fonts_only(fonts: Vec<Vec<u8>>) -> TextSystem; // tests: nothing from the system
    pub fn register_font(&mut self, data: Vec<u8>) -> Vec<SharedStr>; // family names
    pub fn layout(&mut self, text: &RichText, style: &TextStyle, c: Constraints) -> TextLayout;
}
pub struct RichText { pub text: SharedStr, pub spans: Vec<Span>, pub boxes: Vec<InlineBox> } // From<&'static str>, From<String>, From<SharedStr>
pub struct Span { pub range: Range<usize>, pub style: SpanStyle }    // every field Option: color, background, weight, italic, size, family, underline, strikethrough, letter_spacing, link id, options
pub struct InlineBox { pub index: usize, pub id: u64, pub width: f32, pub height: f32 }
pub struct TextStyle { pub family: SharedStr, pub size: f32, pub weight: u16, pub italic: bool, pub line_height: LineHeight, pub letter_spacing: f32, pub color: Color, pub align: TextAlign, pub wrap: TextWrap, pub max_lines: Option<u32>, pub ellipsis: bool, pub options: Option<Arc<TextOptions>>, .. }
// TextOptions holds what few texts need (lines under and through, raised text, font features, tabs, indents, columns, endings), so that plain text does not carry it.
pub struct Constraints { pub max_width: Option<f32>, pub scale: f32 } // sizes in and out are logical, shaping happens at size * scale

impl TextLayout {   // cheap Clone (Arc inside)
    pub fn size(&self) -> Size;  pub fn min_content_width(&self) -> f32;  pub fn first_baseline(&self) -> f32;
    pub fn is_truncated(&self) -> bool;
    pub fn paint(&self, origin_px: Point, out: &mut Scene);   // physical origin; glyph runs plus decorations
    pub fn hit_test(&self, p: Point) -> TextPosition;         // byte index + affinity, on grapheme boundaries
    pub fn caret_rect(&self, pos: TextPosition) -> Rect;
    pub fn selection_rects(&self, range: Range<usize>) -> Vec<Rect>;
    pub fn boxes(&self) -> &[PlacedBox];                      // id + rect
    pub fn link_at(&self, p: Point) -> Option<u64>;
}
```

- `TextSystem::layout_paragraphs` shapes and caches each paragraph on its own and stacks them behind the same
  `TextLayout`, so that editing shapes only the paragraph typed in. Editors use it, and labels use `layout`.
- `TextSystem` implements `GlyphSource`. Rasterizers: **FreeType** (the system library) on Linux, **DirectWrite** on Windows.
  Color glyphs are drawn from the font tables by shared code on both.
  Hinting is on for unrotated text. Color emoji works.

## mara-media
- Decodes PNG, JPEG, WebP, GIF, BMP and ICO from bytes or files to `Image`. It detects the format
  from content and uses the target size to choose an ICO entry.
- `ImageLoader` decodes on a small lazily started thread pool that ends when idle, can decode straight to a
  target size, deduplicates equal requests, supports cancellation, and calls back with a `Send` closure.
- `ImageCache` holds decoded pixels up to a byte limit (default 32 MB), least recently used first out.
- Hostile files give an error: limits on dimensions, frame count and total memory.
- Animated images decode frames on demand and keep at most a few. `Animation::frame_at(time)` gives the
  image and when the next one is due.

## mara-video
- Optional behind the `video` feature on `mara` (`mara::video`). It uses `mara-reactive` and `mara-scene`, with `libc` on Linux and the workspace Windows bindings on Windows. The UI and renderers receive decoded pictures through `VideoSource`.
- Contains `VideoPlayer` state machine, reactive signals, clock extrapolation, seek generation coalescing, single-frame `FrameSlot` hand-off, ordered message delivery, late-frame dropping with starvation guard, visibility gating, and non-blocking teardown on `Drop` or scope disposal.
- Player and backend contract: backends pace video frames and deliver each when due. Timeline-changing commands (`open`, `stop`, `seek`) carry a monotonic `generation: u64`, every backend event echoes its generation over a `mara_reactive::channel`, and old generations are discarded. `close` signals the worker without joining on the UI thread.
- On Linux, `GstBackend` loads GStreamer 1.x via `dlopen` on the worker thread at the first `open` and drives a `playbin`. It opens `Path`, `Url`, and `Bytes` (via `memfd_create`), maps `NV12`, `I420`, or `BGRA` `GstBuffer` planes without copying when the decoder puts them in one memory, and sleeps on the bus without a timeout.
- `decodebin` drops the error of a demuxer that fails while it is being connected. The worker listens in front of it and reports such an error when `decodebin` keeps the element.
- The worker runs one seek at a time and sends the newest waiting one when the pipeline has settled. Pictures take the new generation at the segment that follows the flush, so none from before the seek carries it. Times are stream times, so edit lists and trimmed files start at zero.
- When the audio sink fails, the worker restarts the pipeline at the same position with a silent sink that keeps time. Network sources pause while they buffer. Live sources do not preroll and cannot seek.
- `set_strict_licenses(true)` reads the licenses of the installed plugins when media is opened, allows the free ones and refuses everything else, through `autoplug-sort` and `autoplug-select`. FFmpeg decoders are allowed when the `libavcodec` that the plugin links reports the LGPL. Strict mode refuses to play when it cannot filter the decoders.
- Not handled on Linux: mirrored orientation tags (only the rotation applies), pixels that are not square, and the colors of BT.2020 and HDR (shown as BT.709).
- Zero-copy DMA-BUF GPU import on Linux is not implemented yet. It would need `video/x-raw(memory:DMABuf)` caps, `GstDmaBufMemory`/`GstVideoInfoDmaDrm` extraction into `SharedHandle::DmaBuf`, and multi-planar import with producer sync in `mara-gpu`.
- On Windows, the first `open` starts a worker in the multithreaded COM apartment, which loads Media Foundation and D3D11 from System32. Without Media Foundation, `open` ends in `PlaybackError::Unavailable`, which names the Media Feature Pack. Paths stay UTF-16, `Bytes` is an `IStream` over the original bytes, and opening a URL can be canceled.
- The worker drives an asynchronous Source Reader with one pending read per track, and sleeps until a callback, a command, the next picture or the next refill of the sound device. It has no deadline while paused or ended. Each track negotiates its decoder on its own. When one is missing, the error names the format and the other track plays.
- WASAPI plays sound in shared mode on the default device, and its clock paces the pictures. When the device fails, the worker takes the default device of that moment, and after a second failure within a second it goes on in silence with the system clock. Other speeds stretch the sound and keep its pitch.
- A seek lands on a key frame and decodes forward to the picture at the target. Times count from the first timestamp of the file. Transport streams have no index, so the worker steps back and seeks again when the source refuses a time or lands after it.
- Over HTTP, Media Foundation reports buffering only at the start. Later, a sample that is overdue for 250 ms pauses playback for at least a second.
- Pictures decode on the graphics card where possible. The worker copies each into a shared NV12 texture with a keyed mutex, from a pool of four per player, on one device for the process. The GPU renderer samples that texture. The CPU renderer and popups read it back on demand through `SharedVideoReadback`. When the graphics device is lost, playback resumes with software decoding. A hidden video is decoded but not delivered.
- `VideoPlayer::windows_stats` counts wakeups, pictures and their distance from the sound clock.
- Not handled on Windows: `set_strict_licenses(true)` refuses to play, because Media Foundation does not report licenses. Windows has no decoder for 10-bit H.264. An MP4 file with its index at the end does not open when it is cut off. In a transport stream whose sound ends early or has a hole, the picture can stand still for a moment. Playback stays on its sound device when the user chooses another default. Pixels that are not square, mirrored orientation, BT.2020 and HDR are treated as on Linux.
- Constructing a player loads no playback library and starts no thread or task. Targets other than Linux and Windows report `PlaybackError::Unsupported` on `open`.

## mara-reactive
- One runtime per UI thread. `Signal<T>` and `Memo<T>` are `Copy`, `!Send`, and point into a
  generational arena.
- Everything reactive belongs to a `Scope`. Disposing a scope disposes its children, effects, signals,
  tasks, then runs `on_cleanup` callbacks. Unmounting a subtree disposes its scope.
- `get()` on a disposed signal panics and names the place the signal was created. `try_get()` returns
  `Option`. `set()` and `update()` on a disposed signal do nothing and return `false`.
- Reads inside an effect or memo subscribe, while `get_untracked()` and `untrack()` do not.
- Writes are glitch free: an effect never sees a half-updated graph and runs at most once per flush.
  `batch(|| ..)` groups writes. Event handlers are batched automatically.
- Memos are lazy and stop propagation when the value is equal.
- Event handlers run with the scope of their node as owner, so a signal created there is released on
  unmount.
- `Signal::sender() -> SignalSender<T>` is `Send`: it queues a write to the UI thread and wakes the
  loop. Late writes to a disposed signal are dropped.
- `cx.spawn(future)` runs on the UI thread with a tiny built-in executor and is cancelled with its
  scope. There is no async runtime dependency.
- `set()` does not run effects. They run at `Runtime::flush()` or when the outermost `batch` ends, in
  creation order. `set()` notifies even for an equal value, and only memos compare.
- `mara-ui` runs handlers as `with_owner(scope, || batch(handler))`, and on every wake-up calls
  `poll_tasks()`, then `flush()`. Per-item scopes for `each` are children of the list's scope so the
  updating effect does not dispose them before each run.
- An effect cycle panics after 100 rounds and names the effects.
- The host installs one wake function: `Runtime::set_waker(Arc<dyn Fn() + Send + Sync>)`.

## mara-ui

**Elements.** `Element` is a concrete, owned description. Functions build it, mounting consumes it into
the retained node tree. Nothing re-runs a view function: updates change nodes in place through signals.

```rust
fn row_view(cx: Scope, item: Signal<Item>) -> Element
row() column() stack() grid() text(..) text_rx(..) image(..) svg_path(..) canvas(..)   // -> Element
button(..) text_input(..) checkbox(..) switch(..) slider(..) select(..) scroll(..)      // -> their builder
show(cond, |cx| ..)  show_else(..)  each(items, key, |cx, item| ..)  dynamic(|cx| ..)  virtual_list(..)
```

- Containers use `.child(impl IntoElement)` and `.children(iter)`.
- Shared style methods live in one trait, `Styled`, implemented by `Element` and every widget builder.
- **Static and reactive setters are separate:** `.bg(color)` takes a value, `.bg_rx(source)` takes a
  `Signal<T>`, `Memo<T>` or closure through `trait Reactive<T>`. There is no blanket conversion.
- State styles: `.hover(|s| s.bg(..))`, `.active(..)`, `.focus_visible(..)`, `.disabled_style(..)`.
- Transitions: `.transition(Transition::new([Prop::Bg, Prop::Transform], ms(150), Ease::OUT))`, springs with
  `Spring::new(stiffness, damping)`. Interrupting an animation continues from the current value and
  velocity. Enter and exit animations delay unmount until they finish.
- Lengths: plain `f32` is logical px, alongside `pct(50.0)`, `auto()`, and `fr(1.0)`.

**Tree.** Generational arena of nodes: style, computed style, layout, paint cache, handlers, scope.
Dirty flags (style, layout, paint) go up the tree, so an unchanged subtree costs nothing.

**Layout.** Taffy: flex, grid, block, absolute, scroll containers. Text measures through `mara-text`. What
taffy does not know is worked out around it: calculated sizes and sizes by content get a second style
(`layout/sized.rs`), tables hand it the cells of all rows as one grid (`cells.rs`), and containers tell
their size to their content before anything is painted (`container.rs`). Elements that use none of it
never enter that code.

**Direction.** `Direction` is inherited like the text style. Setters that say start or end are resolved
when the style is computed, so layout and painting only see left and right.

**Shapes the renderers do not know.** `Shape` has round and squircle corners. Oval corners, carved
borders, layered backgrounds and picture frames are put together in `paint/` from paths, clips and
strokes that both renderers have, which keeps the operations of a scene small.

**Input.** Hit testing respects transforms, clips, rounded corners and `z_index`. Events capture down and
bubble up, with `stop_propagation()` and pointer capture. Focus: Tab order, focus trap, `focus_visible`
only from the keyboard. Overlays (menus, tooltips, dialogs, popovers) render above everything in the
window with collision-aware placement.

- Positive `WheelDelta` y scrolls toward the top.
- `absolute` is relative to the direct parent.
- The waker is per UI thread and wakes the event loop, which then asks every window for its next frame.

**Host interface.** `Ui::new(root, UiConfig)` builds a tree. It implements `WindowContent`, the trait a
platform or a test drives. The trait lives in `mara-scene::host`, so `mara-platform` does not depend on
`mara-ui`:

```rust
pub trait WindowContent {
    fn handle(&mut self, event: WindowEvent) -> EventResult;
    fn frame(&mut self, now: Instant) -> Frame<'_>;     // flush effects, tick animations, layout, paint
    fn next_wakeup(&self) -> Wakeup;                    // Idle | At(Instant) | NextFrame
    fn take_requests(&mut self) -> Vec<HostRequest>;    // cursor, clipboard, IME area, window commands
    fn set_waker(&mut self, waker: Arc<dyn Fn() + Send + Sync>);
}
pub struct Frame<'a> { pub scene: &'a Scene, pub glyphs: &'a mut dyn GlyphSource }
```

`Wakeup::Idle` is the normal state. Only a running animation returns `NextFrame`. A blinking caret uses `At`.

**Effects.** An `Effect` is code, declared parameters and their values. `Effect::with` shares everything but the values, so a
changed parameter costs one small allocation and repaints what the effect can change. A timed effect has a clock per element that
runs from one paint to the next while the element is on screen, and only then asks for the next frame (`effect.rs`,
`paint/effects.rs`).

**Accessibility.** Widgets set a role, name, value and actions on their node from the start. AccessKit
connects them to the OS behind the `access` feature.

## Documents (feature `pdf`)

`mara::pdf` turns elements into the pages of a PDF file. It lives in `mara-ui/src/pdf/` and reads scenes as a renderer does.
Without the feature nothing of it is compiled, and no node or scene operation carries anything for it.

```rust
Document::new(Paper::A4).margins(mm(20.0)).title("Report").language("en")
    .header(|page| ..).footer(|page| ..)                  // number and count
    .write(&mut file, |flow| {                            // any io::Write
        flow.heading(el)?;                                // stays with what follows
        flow.add(el)?;                                    // goes on on the next page
        flow.table(|| head(), rows)?;                     // repeats the heading, takes rows one by one
        flow.page_break()
    })?;
pdf::link(url, el)  pdf::keep(el)  pdf::break_before(el)  pdf::with_next(el)   // inside a block
```

- **Flow.** One `Ui` holds one block at a time, laid out without motion at the resolution of the document (300 pixels per inch by
  default, 96 logical pixels are an inch). A full page is written at once and forgotten. Headers and footers are measured when
  a page starts and drawn after the last one, when the count is known.
- **Breaks** (`breaks.rs`). A block is cut along one height that crosses no line of text and no picture. Two lines stay together at the
  ends of a paragraph, the edge of a box stays with the content beside it, and rows of `table` stay whole. What is higher than a
  page is cut by weaker rules. Cells beside each other break at the same height, and rows of a `table` do not share column widths.
- **Text.** While a document is made, `TextSystem` gives every run a font id of its own, which leads to the characters of its clusters
  (`mara-text/src/recorded.rs`). Outlines of the glyphs used, of whatever font format and variable instance, are written as one CFF font
  per face. A glyph that stands for several texts has several codes, and clusters that are not one glyph per character name
  their text. Glyphs with colors are pictures with invisible text over them. Characters without a glyph are boxes without text.
- **Font permissions.** A font whose `OS/2` flags forbid embedding, subsetting or outlines is not embedded. Its text is drawn as shapes with
  invisible text over them.
- **Pictures of a part.** The CPU renderer draws what the file cannot hold: blurred shadows, filters, perspective, conic gradients, image
  patterns, effects, video, and blend modes that cut. Outlines still cut brushes sharply, and text inside stays searchable except in
  perspective. Behind glass only the backdrop is a picture. 3D scenes show the placeholder of the CPU renderer.
- **Images** keep their pixels, or the bytes of their JPEG file if the app passes it with `flow.original`. Pictures that load in the
  background have to be there before.
- The same content and fonts give the same bytes. There is no date in the file, no structure for screen readers, and no PDF/A.
  Mara does not send anything to a printer yet.

## mara-widgets
- Built only on the public API of `mara-ui`. If a widget needs something private, the public API is
  missing something and gets extended.
- `Theme` is a plain struct of tokens (colors, radii, spacing, type scale, motion) provided through
  context as a signal, with a light and a dark default. Switching it updates in place.
- Every widget is a builder that implements `Styled`, so an app can restyle any of them.
- Every widget works fully by keyboard, sets its accessibility role, and has a visible keyboard focus.
  The ring is two bands, `Theme::focus_ring`: the theme's color outside white or black. While the two
  contrast 9:1, one of them has 3:1 against any background, so it holds over pictures and glass.

## mara-platform
- winit for windows and input, softbuffer for the CPU tier. The CPU tier honors buffer age, copies
  scrolled pixels within the buffer and presents only what changed. The GPU tier does the same inside its
  canvas texture, with the same decisions of the damage tracker.
- Windows hook: frameless window with real shadow, resize borders, Snap Layouts on the maximize button,
  dark title bar, no white flash before the first frame.
- The window is shown only after its first frame is ready.
- `RenderMode::{LowRam, LowCpu, Auto}` is chosen at startup. `Auto` starts as `LowRam` and promotes if a
  window needs a GPU-only shader. Without the `gpu` feature `LowCpu` returns a clear error.
- The GPU tier compiles exactly one backend per OS: Direct3D 11 on Windows, wgpu with Vulkan on Linux.

## mara-webview

- The opt-in facade feature adds WebView2 on Windows and a browser fallback
  on Linux. No browser engine runs or loads when a leaf is constructed.
- The optional native-view host contract exports physical window-space
  placement, visibility and focus from UI layout. The platform attaches
  a child only when first visible, updates its clipping and focus on the
  window thread, and closes it before destroying the window. Native views
  are outside the renderer's display list and consume no renderer state.
- Windowed WebView2 keeps mouse, touch, keyboard and IME handling in the
  system. DirectComposition hosting requires manual event forwarding,
  pointer capture and cursor integration, and composition with both Mara
  presenters. It would also require a plan for effects that read back the
  main surface. A clipped HWND plus a temporary preview for overlapping
  inline overlays keeps those contracts separate.
- A Linux helper could isolate a separately installed engine but would
  still need a cross-process texture, input, IME and accessibility protocol
  under Wayland. Embedding a foreign X11 window does not give that contract
  on Wayland. The supported Linux integration is the system browser, with
  an app-owned loopback callback where the identity provider supports it.
  Mara links no WebKitGTK.


## Testing
- `mara-testing::TestApp` mounts a view headless with a fake clock: `click("Save")`, `type_text`, `key`,
  `advance(ms)`, `snapshot("name")`. Queries go by text, role or `test_id`.
- Tests use fonts checked into `assets/test-fonts` (OFL licensed), never system fonts.
- Headless tests are a safety net. Visible work is only finished once it has been looked at on a real screen.
