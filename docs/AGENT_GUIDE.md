# Mara API cheat sheet

A condensed reference for people and coding agents. The [guide](GUIDE.md) explains each topic properly.

## Imports
`use mara::prelude::*;` re-exports `App`, `Decorations`, `RenderMode`, `Window`, `open_window`, all of `mara_ui::prelude::*` (including `batch`, `untrack`, `on_cleanup`, `provide_context`, `use_context`, `effect`, `memo`, `signal`, `spawn`, `with_owner`, `SignalSender`, `TimerHandle`, `sleep`, `channel`, `oneshot`, `FocusExt`, `FocusHandle`, `Leaf`, `LeafCx`, `leaf`, `Painter`, `Path`, `Stroke`, `LineCap`, `LineJoin`, `ImageId`, `NodeId`, `RichText`, `Span`, `SpanStyle`, `TextStyle`, `TextWrap`, `KeyCode`, `KeyEvent`, `Modifiers`, `PointerButton`, `PointerType`, `ImeEvent`, `WheelDelta`), and themed widgets (`ButtonVariant`, `ControlSize`, `Theme`, `Tone`, `avatar`, `badge`, `button`, `card`, `checkbox`, `divider`, `icon_button`, `icons`, `label`, `link`, `progress`, `provide_theme`, `radio_group`, `segmented`, `slider`, `spinner`, `switch`, `tabs`, `text_area`, `text_input`, `themed`, `use_theme`). Note: prelude `divider` is the themed one.
Not in `mara::prelude`:
- `mara::reactive::{Runtime, RuntimeStats}`
- `mara::{close_window, platform, reactive, scene, types, ui, widgets}`

## API Reference by Task

### App and Window
```text
App::new() -> App | App::window<E: IntoElement + 'static, F: FnOnce(Scope) -> E + 'static>(self, Window, F) -> Self
App::run(self) -> mara::Result<()>
open_window<E: IntoElement + 'static, F: FnOnce(Scope) -> E + 'static>(Window, F) -> mara::Result<WindowId>
mara::close_window(WindowId) -> mara::Result<()>  // windows share one thread and may share signals of the one that stays open; wrap each in themed
Window::new(impl Into<SharedStr>) -> Window
  .size(w, h) .min_size(w, h) .max_size(w, h) .position(x, y) .resizable(bool)
  .frameless(bool) .decorations(Decorations) .transparent(bool) .maximized(bool)
  .always_on_top(bool) .icon(WindowIcon) .render_mode(RenderMode)
  .bg(Color) .text_color(Color) .font_size(f32) .font(bytes) .system_fonts(bool) .bounds(WindowBounds) | special: .click_through(ClickThrough) .focus_policy(FocusPolicy) .show_in_taskbar(bool) .layer(WindowLayer) .edge_reserve(EdgeReserve) .on_monitor(MonitorPlacement) | RenderMode::{LowRam (default), LowCpu (needs `gpu`, else an error), Auto} | own bar with .frameless(true): titlebar_drag(el), titlebar_interactive(el) around every control in it, titlebar_maximize(el) on the one button where Windows may show its layouts (or interactive); mark rows, not texts; removing a bar clears its regions (example: guide_window_bar.rs)
use_window() -> WindowHandle (panics outside a window) | try_use_window() -> Option (tests): signals .size() .bounds() .scale_factor() .focused() .maximized() .fullscreen() .occluded() .color_scheme() .monitors() .capabilities() .unsupported_setting() | .minimize() .toggle_maximize() .set_fullscreen(bool) .set_title(s) .on_close_requested(|| CloseDecision::{Allow,Prevent}) .close() .drag() .bring_to_front() .request_attention(Attention) | .hwnd() (win) .taskbar(desktop_id) (desktop) | .set_click_through .set_focus_policy .set_show_in_taskbar .set_layer .set_edge_reserve(Option<EdgeReserve>) .place_on_monitor .refresh_monitors
```

### Reactive (`mara_reactive`)
```text
Scope: Copy, !Send
  Scope::new_root() -> Scope | Scope::current() -> Option<Scope>
  .child_scope() -> Scope | .dispose() | .is_alive() -> bool
  .signal<T: 'static>(T) -> Signal<T>
  .memo<T: PartialEq + 'static>(impl FnMut() -> T + 'static) -> Memo<T>
  .effect(impl FnMut() + 'static)
  .on_cleanup(impl FnOnce() + 'static)
  .provide_context<T: 'static>(T) | .use_context<T: Clone + 'static>() -> Option<T>
  .spawn(impl Future<Output = ()> + 'static)
Signal<T>: Copy, !Send (get/try_get/get_untracked require T: Clone)
  .get() -> T | .get_untracked() -> T | .try_get() -> Option<T>
  .with(|&T| -> R) -> R | .with_untracked(|&T| -> R) -> R | .try_with(|&T| -> R) -> Option<R>
  .set(T) -> bool | .update(|&mut T|) -> bool
  .sender() -> SignalSender<T>   // where T: Send + 'static
SignalSender<T>: Clone, Send
  .set(T) -> bool                // queues write + wakes UI; no .update()
Memo<T>: Copy, !Send (same get/with/try_*/untracked methods as Signal; read-only)
batch<R>(impl FnOnce() -> R) -> R | untrack<R>(impl FnOnce() -> R) -> R
with_owner<R>(Scope, impl FnOnce() -> R) -> R
Runtime::flush() | Runtime::poll_tasks() | Runtime::has_pending_work() -> bool | Runtime::set_waker(Arc<dyn Fn() + Send + Sync>) | Runtime::stats() -> RuntimeStats
```

### Elements and Control Flow (`mara_ui`)
```text
row() column() stack() grid() spacer() divider() -> Element | cell_table() of cell_row() / header_row(): columns by content, up to some hundred rows (large data: widgets::table)
text(impl Into<SharedStr>) -> Element
text_rx<T: Display + 'static>(impl Reactive<T>) -> Element
rich_text(impl IntoIterator<Item = TextRun>) -> Element
span(impl Into<SharedStr>) -> TextRun  // .color .weight .bold .italic .size .family .underline .strikethrough .overline .letter_spacing .link(u64) .ruby("reading" | Ruby::new("reading").under()) .emphasis(TextEmphasis); also the run typography setters below
inline(impl IntoElement) -> TextRun  // .inline_align(InlineAlign::{Auto,Baseline,Shift(px up),Top,Middle,Bottom,StartSide,EndSide}); the last two stand beside the paragraph and text flows around them (keep away with margins)
image(Image) -> Element | image_rx(impl Reactive<Image>) -> Element
path(impl Into<Arc<Path>>) -> Element | svg_path(&str) -> Element
Element inherent (debug warning once per site on wrong kind): .fit(ImageFit) .view_box(x,y,w,h) .fill(Color) .stroke(w, Color) .reset_on(source)
Element: .child(impl IntoElement) .children(impl IntoIterator<Item = impl IntoElement>) .border_caption(Align, impl IntoElement): in a gap of the upper border .cut_to(impl IntoElement): shows the box only where that is painted, e.g. a text
canvas(impl FnMut(&mut Painter, Size) + 'static) -> Element
leaf<T: 'static>(impl Leaf, impl Reactive<T>) -> Element
show<E: IntoElement + 'static>(impl Reactive<bool>, impl Fn(Scope) -> E + 'static) -> Element
show_else<A, B>(impl Reactive<bool>, impl Fn(Scope) -> A, impl Fn(Scope) -> B) -> Element
each<T: Clone+PartialEq+'static, K: Hash+Eq+'static, E>(impl Reactive<Vec<T>>, impl Fn(&T)->K, impl Fn(Scope, Signal<T>)->E) -> Element
dynamic<E: IntoElement + 'static>(impl Fn(Scope) -> E + 'static) -> Element
virtual_list<T, K, E>(impl Reactive<Vec<T>>, est_h: f32, impl Fn(&T)->K, impl Fn(Scope, Signal<T>)->E) -> Element
```

### Styling (`Styled` trait, static / `_rx` twin)
```text
Units: f32 (logical px), pct(f32), auto(), fr(f32), grid_span(u16); limited grid tracks: track_up_to(max) track_between(min, max), then .into() on plain lengths beside them
Sizing (width height size min_* max_*): any length | sums pct(100.0) - 48.0 | .clamp(min, max) .at_least(min) .at_most(max) | min_content() max_content() fit_content()
Container: by_width(|w: Memo<f32>| view) | by_size(|s: Memo<Size>| view): a column whose content reads the size it got; that size comes from outside (stretch, width, grow), never from the content
Edges: From<f32> | From<Length> | From<(f32, f32)> (v,h) | From<(f32, f32, f32, f32)> (t,r,b,l)
Tracks: From<u16> | From<[Length; N]> | From<[f32; N]> | From<Vec<Length>> | Tracks::auto_fill(min) | auto_fit(min)
Size: width height size min_width min_height max_width max_height aspect_ratio
Direction (inherited): direction(Direction::{ByText,LeftToRight,RightToLeft}) | whole window: Window::direction(..), mara::ui::set_direction(..) at any time. start/end setters follow it, left/right never do: padding_start margin_start border_start(w,Color) radius_start(r | (top, bottom)) sticky_start start(inset), each with _end/end. .in_rtl(|s| s...) styles right to left only; Event::is_rtl(); ScrollHandle x counts from where content starts. Widgets inherit direction and horizontal keys follow visible positions. The saturation and brightness area keeps its axes. translate_inline moves toward end. Overlay::at(..).direction_from(node_ref) reads like the opener. Spacing: padding padding_{x,y,top,right,bottom,left} margin margin_{x,y,top,right,bottom,left} gap row_gap column_gap
Flex: grow shrink basis wrap wrap_reverse reverse align(Align) justify(Justify) align_self justify_self justify_items align_content gap_lines row_lines column_lines((w, Color) | GapLine::new(w, Color).style(BorderStyle)): in the middle of the gaps, never at the edges, no room of their own; order(i32: place among the siblings, default 0; focus, screen readers and selection keep the order of the code)
Grid: grid_columns grid_rows grid_auto_columns grid_auto_rows grid_column grid_row grid_dense(bool: fill holes; focus order stays that of the code) masonry(bool: items keep their heights, each goes to the column that ends highest) grid_areas(["head head", "side main"]) with grid_area("main") on the children. No subgrid. In a cell_table: cell_lines(w, Color) one line between cells, spans by grid_column/grid_row(grid_span(n)), align for content in cells, sticky_top on a header_row
Pos/Scroll: position(Position) inset top right bottom left overflow overflow_x overflow_y scrollbar stick_to_end z_index
Scrollbars: scrollbar(bool) scrollbar_gutter(bool: room beside the content) scrollbar_style(ScrollbarStyle::new() .thickness .hover_thickness .inset .radius .min_length .color .hover_color .track .always(bool))
Nested scrolling: contain_scroll(bool): at its end the inner scroller does not move the outer one
Pull past the end: bounce(bool): finger, touchpad and momentum pull content past its end, it springs back; off by default and with reduced motion
Snapping: scroll_snap(Snap::{Always,Near}) on the scroller, snap_to(SnapAlign::{Start,Center,End}) on the items (in a virtual_list: on the element each row returns)
Sticky: sticky_top sticky_bottom sticky_left sticky_right (px; CSS position: sticky: held that far inside the nearest scroller's border, never leaves the parent's content box; NAN: off)
Paint: bg(Background | BgLayer | [BgLayer; N]: first on top) radius(Corners) radius_xy((across, down): px or pct) .ellipse() smoothing corner_shape(CornerShape::{Round,Squircle,Cut,Scoop,Notch,Superellipse(k)} | [tl, tr, br, bl]: within the radius) border(w,Color) border_{top,right,bottom,left}(w,Color)
  border_width(Edges) border_color(BorderColors) border_style(BorderStyle::{Solid,Dashed,Dotted,Double,Groove,Ridge,Inset,Outset}) border_fill(Background: over all four sides as one) border_dash_offset(n: clockwise by n dashes, a loop 0..1 is seamless) shadow(Shadows)
  BgLayer::new(paint) .size(w,h: px|pct|sum|auto()) .cover() .contain() .natural() .place(x,y: pct of the room beside it) .repeat(Repeat::{Once,Tile,Space,Round}) .repeat_xy(..) .area(BoxArea::{Border,Padding,Content}) .sharp() .blend(BlendMode: with the layers after it) .by_brightness() (masks)
  outline_with((w, Color) | Outline::new(w, paint) .offset(px) .style(BorderStyle) .dash_offset(n)): outside the box, takes no room, over its content
  frame(Frame::new(image, cut_px) .width(w) .repeat(Repeat) .repeat_xy(..) .hollow() .outset(px) .sharp()): nine parts in place of the border lines; None takes it away
Text (inherited): color font_size font_weight(u16) font_family italic line_height(f32|LineHeight)
  letter_spacing text_align(TextAlign) text_wrap(bool) max_lines(u32) ellipsis(bool)
  underline_with strikethrough_with overline_with (TextDecoration); .underline() .strikethrough() .overline() use browser placement, thickness = size / 10
  TextDecoration::new(DecorationStyle::{None,Solid,Double,Dotted,Dashed,Wavy}) .color .thickness .offset .skip_ink
  text_baseline(TextBaseline::{Normal,Shift(f32),Superscript,Subscript}); text_emphasis(TextEmphasis::new(EmphasisMark::{Dot,Circle,Sesame,Custom(SharedStr)}) with optional .under())
  font_width(ratio) font_variations([([u8;4], f32)]) font_features([([u8;4], u16)]) optical_sizing(bool) small_caps(bool)
  word_spacing(px) tab_width(px) text_indent(TextIndent::{FirstLine(f32),Hanging(f32)}); hanging_punctuation(HangingPunctuation::{None,Start,End,Both}); text_autospace(bool); text_fit(TextFit::new(min_px,max_px).lines(n)); font_size_adjust(FontSizeAdjust), emoji_presentation(EmojiPresentation), font_palette(FontPalette)
  text_ending(" more" | span("\u{2026} more").bold().link(1) | fade_out(px)): instead of the ellipsis; cut_to_height(bool): as many lines as fit the element, with or instead of max_lines; text_trim(TextTrim::{None,Top,Bottom,Both}): no space above capitals or below the last baseline; text_columns(TextColumns::count(n) | min_width(px) .at_most(n) .gap(px) .fill_height(px)): balanced without fill_height; not in text fields
  line_breaks(LineBreaks::{Words,Anywhere,KeepWords,Never}); span(..).no_break() | .line_breaks(..); a soft hyphen (\u{AD}) shows only where a line breaks at it, copying and find_in_text(text, needle) -> Vec<Range> skip it; hyphenator(Hyphenator::new(|word| Vec<usize>)) supplies word-local byte offsets
  text_case(TextCase::{Original,Uppercase,Lowercase,Capitalize}); selection and copy use source bytes
Letters (inherited): text_fill(Background) text_stroke(TextStroke) text_shadow(Shadows; spread/inset ignored)
  TextStroke::new(width, paint).behind() | (f32, Color); span(..).fill(Background) for part of a paragraph
Compositing: opacity blend(BlendMode) isolate(bool) filter(Filters) backdrop_filter(Filters) backdrop_blur(f32) glass(Glass) mask(Background | BgLayer | [BgLayer; N]); Filter::Sepia(0..=1) and Filter::Matrix(RgbaMatrix::new([[r,g,b,a,offset]; 4])) work in both filter chains. BlendMode::{PlusLighter,In,Out,Atop,Xor,Erase,Keep} go by coverage: put the parts into one isolate(true) element, or they cut the window
Transform: translate(x,y) scale(f32) scale_xy(x,y) rotate skew(x_degrees,y_degrees) affine(Affine) rotate_x rotate_y perspective perspective_origin(x,y) backface_hidden(bool) transform(Transform3d) transform_origin(x,y)
  add_translate(x,y) add_scale(f32) add_rotate(f32) (every call counts, on top of the above; transitions leave them alone) along(&Route, 0..1) along_rx(&Route, source)
Motion/Behavior/A11y: transition(Transition) cursor(CursorIcon | mara::ui::CursorPicture::new(Image, (hot_x, hot_y)).for_scale(f32, Image).or(CursorIcon)) visible pointer_events disabled focusable test_id role(Role) aria_label aria_value aria_detail(AccessDetail: row/column count and index, sort, min/max/now)
Shortcuts: .full() .center() .absolute() .bold() .rounded_full()
Color: Color::{TRANSPARENT,BLACK,WHITE,new,rgb8,rgba8,hex(0xRRGGBB),parse("#.."),oklch(l,c,h)} .with_alpha .mix .mix_oklch
Gradients: linear_gradient(deg, stops) radial_gradient(stops) conic_gradient(deg, stops)  // .oklch(); radial: .at(x,y) .circle_radius(r) .focus(x,y) .focus_circle(x,y,r)
Shadow: Shadow::new(x, y, blur, color) .spread(f32) .inset()
```

### Interaction, Focus, Scroll (`Interactive` trait)
```text
States: .hover .active .focus .focus_visible .disabled_style .enter .exit   // |s: StateStyle| s...
Click/Pointer: .on_click(|| R) .on_click_event(|&mut Event| R) .on_double_click .on_link(|u64| R)
  .on_pointer_{down,down_capture,up,move,enter,leave} .on_wheel
Keys/Focus/IME: .on_key_down .on_key_down_capture .on_key_up .on_focus .on_blur .on_ime .on_paste
  .focus_handle(FocusHandle) .autofocus() .node_ref(NodeRef) .scroll_handle(ScrollHandle) .tooltip(|cx| E) .tooltip_after(Duration, |cx| E)
Event: .alt_alone() (key up of a lone Alt) .remember_focus(handle) .blur() .position() .local_position() .button() .pointer_type() .modifiers() .click_count() .delta() .size()
  .key() -> Option<&KeyEvent> | .link() -> Option<u64> | .ime() -> Option<&ImeEvent> | .pasted() -> Option<&str>
  .stop_propagation() | .prevent_default() | .capture_pointer()
  .copy_to_clipboard(impl Into<SharedStr>) | .request_paste() | .focus(FocusHandle)
FocusHandle (cx.focus_handle(), Copy): .get() -> Option<NodeId>
ScrollHandle (cx.scroll_handle()): .info() .offset() .scroll_to(Point) .scroll_by(Point) .to_start() .to_end() .jump_to(Point) .jump_to_start() .jump_to_end() .scroll_into_view(NodeRef) .scroll_to_index(usize) .scroll_to_index_aligned(usize, RowAlign::{Start,Center,End,At(y)}); on a virtual_list: .on_rows_in_view(|r: RowsInView<K>| r.first, r.last, r.first_top)
Selection: .selectable() .unselectable() .selection_color(Color) .copy_text(impl Into<SharedStr>)
```

### Animation, Overlays, Widgets, Canvas
```text
Anim: ms(u64) -> Duration | Ease::{LINEAR,DEFAULT,IN,OUT,IN_OUT,cubic_bezier,steps(n),steps_start(n)} | Spring::new(stiffness, damping)
  Transition::new(props, dur, ease) | Transition::spring(props, spring) | Transition::timed(props, timing) | .delay(dur); el.shared("name", timing): takes the place of the one with that name that goes away in the same update; el.glide(timing): own new place and size
  Prop::{Bg,Color,Border,Radius,Shadow,Outline,Opacity,Transform,Filter,BackdropFilter,BackdropBlur,Glass,Mask,Width,Height,Size,Padding,Margin,Gap,Inset,Grow,Font,Position,All,Content}  // Width/Height also to and from auto(); Content: an auto size glides whenever the content changes it (not in All)
  animated<T: Animatable>(impl Reactive<T>, impl Into<Timing>) -> Animated<T>
  Keyframes::new(dur, stops) .ease(Ease) .repeat(n) .forever() .alternate() .delay(dur) .ease_at(offset, Ease) .play() | .play_on(Playback) -> Animated<T>
  cx.playback() -> Playback (Copy; one clock for all its scripts): .pause() .resume() .seek(Duration) .reverse() .set_speed(f32) .restart() .speed() .time() | reactive: .is_paused() .ended()
  Route::new(&Path) .turning() | .at(0..1) -> (x, y) .direction(0..1) -> degrees .length()
  mara::ui::{reduced_motion() -> bool, high_contrast() -> bool} (reactive, follow the system) | set_reduced_motion(Option<bool>) (None: system) | {accent_color() -> Option<Color>, text_scale() -> f32, less_transparency() -> bool} (reactive, read from the system once used) | safe_area() -> Edges (`.padding_rx(safe_area)`; what an on-screen keyboard covers, Windows only) | keyboard_area() -> Option<Rect>
Overlay: cx.node_ref() -> NodeRef | cx.overlay(Overlay, |cx| E) -> OverlayHandle (follows opener visibility; closes if anchor unmounts)
  Overlay::{popover(), dialog(), at(Point), tooltip()} .anchor(NodeRef) .placement(Placement: Start/End lines and Before/After sides follow the direction) .gap(f32)
  .match_anchor_width(bool) .dismiss_on_outside_press(bool) .dismiss_on_escape(bool) .take_focus(bool) .trap_focus(bool) .modal(bool) .scrim(Color)
  overlay(Signal<bool>, Overlay, |cx| E) -> Element | popover(Signal<bool>, |cx| E) -> Element
  OverlayHandle: .close() | .is_open() -> bool
Theme: Theme::light() | Theme::dark() | .with_accent(Color) .with_text_scale(f32) | theme.symbol(px) -> f32 (a mark beside text, grown with it) | provide_theme(Theme) -> Signal<Theme> | use_theme() -> Signal<Theme>
  themed(Signal<Theme>, impl Fn(Scope) -> E + 'static) -> Element
Widgets (all impl Styled + IntoElement; interactive ones impl Interactive):
  button(label) icon_button(icon, name)   // .primary .secondary .ghost .danger .small .large .icon .loading .disabled .disabled_rx .prefix(el) .suffix(el); custom_button(label, |ButtonState|)
  checkbox(Signal<bool>)                  // .label .mixed .on_change(|bool| R) .box_view .row_view(|state, box|)
  switch(Signal<bool>)                    // .label .on_change(|bool| R) .track_view .thumb_view .row_view
  radio_group(Signal<usize>, opts)        // .on_change(|usize| R) .box_view .row_view
  slider(Signal<f32>)                     // .range(min, max) .step(f32) .on_change(|f32| R) .vertical() .marks([f32]) .bubble() .thumb_size .track_view .fill_view .thumb_view .mark_view .bubble_view
  range_slider(from, to)                  // mara::widgets, same parts, .min_distance(f32), .on_change(|from, to| R), both sliders support .labeled_marks
  tabs(Signal<usize>)                     // .tab(title, |cx| E) .on_change(|usize| R) .tab_view .indicator_view .bar_view .panel_view(|PanelState, el|)
  segmented(Signal<usize>, opts)          // .on_change(|usize| R) .tab_view .indicator_view .bar_view
  select(Signal<usize>, opts)             // .button_view .option_view .popup_view .empty_view .option_height .popup_width .on_change(|usize| R)
  combobox(Signal<String>, opts)          // .placeholder .on_change(|usize| R) .frame_view .button_view .option_view .popup_view .empty_view .option_height .popup_width
  toaster(Toasts) | toast_layer(Toasts)   // toasts.show(toast(title).description().success().danger().action(label, f)); .toast_view(|state, action, close|) .action_view .close_view .place_view(|stack|)
  dialog(Signal<bool>, title) // .description .body .actions .width .popup_view(|content|) .scrim; confirm(Signal<bool>, title) .description .confirm_label .cancel_label .destructive() .on_confirm(|| R) .on_cancel(|| R: not on Escape) .popup_view .scrim; popover(open, |cx| E).popup_view; tooltip(label) | tooltip_with_keys(label, "Ctrl+K") | tooltip_view(label, |TooltipState|), all for el.tooltip(..)
  split_row() split_column()              // .pane(pane(el).size(px)|.share(w).min().max().collapsible(Signal<bool>).label()) .sizes(Signal<Vec<PaneSize>>) .divider_view .grab
  number_field(Signal<f64>)               // .range .step .precision .unit .prefix .scrub .steppers(Steppers) .decimal_mark .frame_view .button_view .unit_view .on_change(|f64|)
  table(ListSignal<T>, key)               // .column(table_column(title, |cx, Signal<T>| el).width|.share|.content().sortable()) .frozen(n) .select_mode .selection .sorting .order .widths .on_sort .on_activate .row_view .header_view .header_bar_view .grip_view .empty_view
  tree(TreeData<T,K>, |&T| name)          // data = tree_data(cx, key): .add .extend .add_later .load .remove .update .move_to .open .reveal; .item_view .guides .select_mode .selection .on_load .on_move(|k, target, DropPlace|) .can_drop .on_activate .row_view .toggle_view .guide_view .waiting_view
  section(title, |cx| E)                  // .open(Signal<bool>) | .grouped(Signal<Option<usize>>, n) .on_toggle .header_view; animated height
  calendar(Signal<Option<Date>>) date_range(Signal<Option<DateRange>>)  // .today .first_weekday .min .max .blocked(|Date|) .names .shown(Signal<Date>) .on_change .on_range .day_view .weekday_view .title_view .nav_view .header_view(|prev, title, next|)
  DateRange::new(Date, Date)              // orders endpoints; .days() includes both; date_range .min_days(u32) .max_days(u32); calendar_range is an alias
  date_field(Signal<Option<Date>>)        // .order(DateOrder) .separator .min .max .blocked .today; commits on Enter or blur; Alt+Down opens the calendar; .frame_view .button_view .popup_view .calendar_view(|c| c)
  time_field(Signal<Option<Time>>)        // Time::new(hour, minute, second); .format(TimeFormat::Hour12) .seconds(bool) .min .max .step(seconds); Enter or blur commits, Alt+Down opens, arrows step the part at the caret; .frame_view .button_view .popup_view .option_view
  color_picker(Signal<Color>)             // .alpha(false) .swatches([Color]) .names .on_change .track_view .thumb_view .swatch_view .preview_view .field_view .pipette(name, mara::pick_screen_color) (that is async -> Option<Color>, from anywhere on the screen; None: canceled or no way)
  menu_bar()                              // .menu(title, menu_items()).content(el) .title_view .collapsed_view .bar_view; Alt alone or F10 focus the first title (again or Escape goes back), Down/Enter/Space open; item shortcuts work from the content
  text_input(Signal<String>)              // .placeholder .max_length .invalid .password .prefix .suffix .on_change(|&str| R) .on_submit(|&str| R)
  text_area(Signal<String>)               // .rows(min, max) .resizable(mara::widgets::AreaResize::{Height,Width,Both}) .placeholder .max_length .invalid .on_change(|&str| R) .on_submit(|&str| R)
  .caret(Caret::new().color(Color).width(px).shape(CaretShape::{Line,Block,Underline}).blink(None | Some(Duration))) | .caret_rx(..) on text_input and text_area
  progress(impl Reactive<f32>) -> Element | spinner().size(f32) | badge(label).tone(Tone) | avatar(name).image(img).size(f32)
  list_item(title) | sidebar_item(icon, title): .icon .leading(el) .detail(text) .trailing(el) .selected(impl Reactive<bool>) .on_click | empty_state(icon, title) .description(text) .action(el) | kbd("Ctrl+K") | card().child(..).children(..) | label(text) -> Element | link(text) | divider() -> Element
  Reorder::new(cx, order: impl Reactive<Vec<K>>)   // .can_drag(|&K|) .accepts(|&K, Option<&K>|) .on_move(|Move{key, before}|) .item(cx, key, row, preview) .area(list)
  menu(trigger) context_menu(area) | menu_item(label).icon(icons::..) | .icon_view(|| element); menus and menu_bar: .row_view(|MenuRow|) .popup_view .separator_view .heading_view .popup_inset | icons::{CHECK,MINUS,PLUS,CLOSE,SEARCH,TRASH,ARROW_RIGHT}
Desktop (feature `desktop`, mara::desktop; example guide_desktop.rs): event_channel(cx) -> (tx, rx), rx.on_event(cx, |ev|) | TrayIcon::new(TrayConfig, tx) .set_icon(RgbaIcon) .set_menu(Vec<MenuItem>) .set_tooltip(&str) .set_badge(Option<u32>) .set_overlay_icon(Option<RgbaIcon>) | window.taskbar(desktop_id) or Taskbar::new(desktop_id, hwnd: Option<isize>) .set_badge .set_progress(ProgressState, 0..1) .flash(n) .clear_flash() | autostart::{set_autostart(id, name, &exe, &[args], on), is_autostart_enabled(id)} | deeplink::{register_scheme(scheme, name, &exe), unregister_scheme, is_scheme_registered}: the link comes as an argument, through SingleInstance::acquire(id, &args, tx) too | format_placement(&WindowPlacement) parse_placement(&str) save_placement load_placement; keep handles alive | Web view (feature `webview`, page embedded on Windows only; example guide_web_view.rs): webview(url | Source::html(s)) .allow_messages_from(Origin) .navigation_policy(|Navigation| Decision::{Allow,Deny,OpenOutside}) .permission_policy(|&Origin, Permission| bool) .document_start(js) .allow_downloads(b) .dev_tools(b: debug builds) .muted(b) .user_agent(s) .zoom(f) .background(c) .profile(Profile) .on_event(|WebViewEvent|) .handle(): .navigate .post_message(text) .open_outside() .clear_data() .status(); in the page chrome.webview.postMessage(text)
With export feature: mara::export::element(view, UiConfig { size, scale, clear, .. }), png(&Image), clipboard_image(&Image), WindowHandle::export_picture(Options { scale, clear }, callback) for next content frame, Ui::export_picture(Options) for last painted frame
Painter (canvas; fill = Color, gradient, Image or Pattern): .fill_rect .fill_rounded .circle .stroke_rect .fill_path .fill_path_rule(path, FillRule, fill) .stroke .stroke_fixed(path, Stroke, fill) .stroke_path .line .shadow .image .hard_edges(|p| ..)
  .translate(Point, |p| R) .rotate(degrees, around, |p| R) .scale(f32, |p| R) .transform(Affine, |p| R) .clip_rect(rect, |p| R) .clip_rounded(rect, radius, |p| R) .clip_path(path, FillRule, |p| R)
  .group(opacity | BlendMode | Filter | DrawGroup::new().opacity().blend().isolate().filter().mask(rect, fill), |p| R)
  .image_with(image, rect, DrawImage::new().part(rect).sharp().opacity().radius()) | Pattern::new(image).transform(Affine).sharp()
  .text(text, Point) .text_with(text, Point, DrawText::new().size().weight().fill().width() .center|.end .middle|.baseline|.bottom) .measure(text, &DrawText) -> TextSize{width,height,baseline}; `.text_on_path(text, &Path, &PathText)` or element `text_on_path(text, Path, PathText)`; .size .weight .color .start_offset(px) .side(PathTextSide::Reverse) .align .spacing
Own effects (feature `effects`, on the graphics card with `gpu`; mara::ui::Effect): Effect::new(wgsl with `fn paint(at: Place) -> vec4<f32>`) | mara::effect_file!("x.wgsl") (reloads under `dev`) .param(name, f32|Point|Color|[..]) .reach(px) .timed() .follows_pointer() .image(EffectImage::new(img).sharp().repeat()) .cpu(fn(&EffectPixel) -> Color) .stand_in(Background) | .with(name, value) .with_image(i, img) -> Effect | .bg_effect(e) | .effect(e) over the element and its children | .backdrop_effect(e) on what is behind | all _rx; Prop::Effect moves parameters | use_window().graphics_card() -> Signal<bool> | WGSL: at.{pos,uv,size,scale,time,pointer,hover} params.name (arrays: vec4) picture(pos) pixel_step(steps) image(i, uv) image_size(i) blend over premultiplied straight random noise turbulence; EffectPixel: same fields, .number(name) .point .color .number_at(name, i) .picture(Point), helpers in mara::scene::effect | finished, mara::ui::effects: ripple(px){radius,center,width} dissolve(){amount,size,edge} distort(px){size,speed} streak(sigma){angle} grow(px, Color){by: -px..px,color,round} (outline of any shape or text, thinner below 0) relief(height, soft){angle,elevation} (light on the alpha) lamp(height, soft, above){light: Point}, both {soft: 0..soft,height,diffuse,shine,sharpness,color} mesh_gradient([((x,y),Color)]){points,colors}
3D (features `3d` + `gpu`; mara::space::*): scene3d() .camera(Camera::new(at, target).angle(deg)|.flat(height)) | .orbit(Orbit::new(camera).zoom(min, max)); on the Orbit: .turn_by(right, up: degrees) .zoom_by(factor) .move_by(right, up: parts of the height seen) .set(camera) .camera() .reset() | .light(Light::sun(dir).shadow()|.soft(0..1) | ::point(at).reach(d) | ::around(sky, ground)) .color .strength | .node(..) .nodes(iter) .nodes_rx(|| Vec<Node>) .stand_in(|cx| el) .child(el on top) + Styled | node(Mesh::{cube(size),ball(r),plane(w,d),cylinder(r,h),new(&[Vertex],indices),from_points(..)}) | group() .child | .at((x,y,z)) .turn(Turn::{x,y,z}(deg)) .size(s) .material(Color | Material::new(c).metal(0..1).rough(0..1).picture(img).glow(c, s).two_sided().unlit()), all _rx; .shown_rx .no_shadow .cursor .on_click .on_click_event(|hit| hit.{at,local,normal}) .on_pointer_{enter,leave,down,up,move} | y is up; animate angles, not Turn; .color(c) tints any node | pin(Spot|(x,y,z), el).at(local).offset(x,y).above(gap).hide_behind().smaller_beyond(d).click_through() on scene3d().pin(..), Spot::new() on node .spot(s) | glTF (feature `gltf`): cx.load_model(path|bytes|include_bytes!) -> ModelLoad .state() .file() | ModelFile::open(..) .bounds() .parts() .surfaces() .clips() .cameras() .lights() .notes() | model(load|file|path) -> Node .part(name, |p| p..) .surface(name, color) .surface_rx(name, source) .play("Clip"|Play::new(n).once().on(playback).mix(share)) | Camera::frame(bounds) | mara-testing (feature `3d`) shows the stand-in
Path (mara::scene::Path): Path::new() .move_to .line_to .quad_to .cubic_to .close | Path::{rect,circle,from_svg} .bounds() .contains(point, FillRule) .stroke_contains(point, &Stroke, tolerance)
```

## Core Rules
- **Static vs `_rx`:** No blanket conversion exists. Static setters take `T` (or `impl Into<T>`); reactive setters take `impl Reactive<T>` (`Signal`, `Memo`, `Animated`, or `Fn() -> T + 'static`). Pair setters like `border(w, c)` take 2 args; `border_rx` takes a tuple `(w, c)`. Later calls win.
- **Scopes:** Create signals/memos/effects on the innermost `Scope` (`show`, `each`, `dynamic` pass a branch/row scope). Unmounting disposes children, effects, signals, tasks, and runs `on_cleanup` newest first. Reading a disposed signal panics; `set`/`update` return `false`.
- **When effects run:** `set()`/`update()` mark dirty without running effects. Effects run at `Runtime::flush()` or outermost `batch` end in creation order. Event handlers run inside `with_owner(node_scope, || batch(handler))`. `cx.effect` runs immediately on creation; `_rx` bindings run during mount inside `Ui::new`. `set()` notifies even for equal values; only `Memo` deduplicates via `PartialEq`.
- **`each` vs `dynamic`:** `each(items, key, |cx, item_sig| ...)` keeps row nodes and local state alive and pushes updates through `item_sig`. `dynamic(|cx| ...)` destroys and rebuilds its entire subtree whenever any tracked read changes. Use `virtual_list` (with bounded height + `min_height(0.0)`) for large scrolling lists.
- **Keys:** `.on_key_down` on the root of the view, also directly inside `themed(..)`, hears keys while nothing has focus (window-wide shortcuts). Without `e.prevent_default()` in `on_key_down`, default actions still run after bubbling: `Escape` closes overlays, `Tab` moves focus, `Enter`/`Space` clicks focused clickable nodes, and arrows/PageUp/PageDown/Home/End/Space scroll. Note: `WheelDelta` y is positive toward the top (opposite of `tools/shot --scroll`).
- **Widgets and theme:** Call `provide_theme` or wrap root in `themed(theme, ...)` so widgets share your theme signal instead of a disconnected fallback light theme.
- **Build gate:** Build and test with `cargo` (or `scripts/check` for the full workspace check), in the foreground.

## Verified Compile Errors

| Code | Trigger | Fix |
|------|---------|-----|
| `E0308` | `fn v(cx: Scope) -> Element { card() }` (`expected Element, found Card`) | Return `impl IntoElement` or call `.into_element()`. |
| `E0277` | `column().bg(color_sig)` (`Background: From<Signal<Color>>` not satisfied) | Use `.bg_rx(color_sig)`. |
| `E0061`/`E0277` | `column().border_rx(w, Color::BLACK)` (`takes 1 argument`) | Pass tuple: `.border_rx(move \|\| (w.get(), Color::BLACK))`. |
| `E0277` | `thread::spawn(move \|\| { sig.set(1); })` (`*const T` cannot be sent) | Clone `let tx = sig.sender();` and call `tx.set(1)`. |
| `E0308` | `text("hi").text_wrap(TextWrap::NoWrap)` (`expected bool, found TextWrap`) | Pass a bool: `.text_wrap(false)`. |
| `E0507` | Moving owned `String` inside `show(open, move \|_\| text(label))` | Keep data in a `Copy` `Signal`, or clone inside the `Fn` closure. |

## Testing with `mara-testing`
```text
TestApp::new(view) | TestApp::builder().size(w,h).scale(s).clear(c).text_color(c).font_size(f).reduced_motion(b).accent_color(c).text_scale(f).less_transparency(b).verify_damage(b).snapshot_dir(p).snapshot_tolerance(u8).build(view)
Queries: "&str" (exact text) | text_contains(s) | role(Role) | role_name(Role, name) | test_id(id)
  (avoid importing mara_testing::query::text alongside mara_ui::text)
Actions: click double_click right_click hover move_to(x,y) click_at(x,y) drag(from,to) scroll(q, delta)
  key("Ctrl+Shift+A") type_text("hi") paste("txt") ime_preedit(s, range) ime_commit(s) advance(ms) settle() resize(w,h) set_scale(s) screen_keyboard(height) | touch: tap(q) long_press(q) swipe(from, to, ms) touch_down(finger, x, y) touch_move(..) touch_up(..) touch_cancel(..)
Checks: find(q)->Option<NodeId> find_all(q)->Vec<NodeId> assert_idle() snapshot("name") tree()->String
  render()->&Pixels: .rgb_at(x, y) .rgba_at(x, y) in physical pixels | stats()->UiStats last_damage()->&Damage diagnostics()->&[SharedStr] requests()->&[HostRequest] clipboard()->Option<&str>
System: window_event(WindowEvent::{ReducedMotionChanged(b),HighContrastChanged(b),ColorSchemeChanged(s)})
```
**Scroll sign:** `app.scroll(q, 40.0)` scrolls UP; negative `y` scrolls DOWN.
**Reading `app.tree()`:** Starts with `viewport: WxH logical (scale S)`. Fragments are flattened. Each node prints:
- Optional `>>> ` prefix marking ambiguous query matches.
- Kind (`Root`, `Role` variant like `Button`/`Tab`/`TextInput`, `Text`, `Scroll`, or `Box`).
- Optional fields: `id="..."` (`test_id`), `name="..."` (`aria_label`), `value="..."` (`aria_value`), `text="..."` (text node), `rect=(x, y, WxH)`.
- Flags: `[focus]`, `[focus-visible]`, `[hover]`, `[disabled]`, `[hidden]`, `[scroll x,y/max_x,max_y]`.

Set `MARA_UPDATE_SNAPSHOTS=1` to write or update `tests/snapshots/<name>.png`. Call `app.advance(400)` after closing a dialog or animating before checking removal or `assert_idle()`.

## Visual Inspection with `tools/shot`
```text
tools/shot path/to/binary --click 200,72 --type "hello" --out after.png
tools/shot path/to/binary --scroll 540,410,12 --out scrolled.png
```
Flags: `--wait ms` (350), `--settle ms` (200), `--timeout s` (10), `--screen WxHxD` (1280x960x24), `--move x,y`, `--click x,y`, `--scroll x,y,steps` (positive steps scroll DOWN, negative UP), `--type text`, `--no-xvfb`. Runs under `xvfb-run` using Python stdlib + `libX11`/`libXtst`; inspect the saved PNG directly.

## Live Reload (`mara-dev` and `dev` feature)
```text
cargo run -p mara-dev -- run -p app [--bin name | --example name] [--features f] [--watch dir] [--poll] [--no-dev-feature] [-- <args>]
cx.keep<T: Keep + 'static>(name: &str, initial: T) -> Signal<T>   // KeepExt is in prelude
mara::keep_struct!(StructName { field_a, field_b });
mara::tweak!(literal | Color::hex(0xRRGGBB))   // numbers, bool, &str, Color::hex; zero-cost without `dev`
mara::live(view_fn)                            // rebuilds in place on tweak! changes under `dev`
```
- Hot restart keeps the old window open while building, hands over geometry/focus/kept state/test_id scroll+focus+input, and shows the first compile error or candidate crash in a dismissable overlay.
- Without `--features dev`, `cx.keep` is `cx.signal`, `tweak!` is the literal, `live` is the view itself, and zero `mara-dev` code ships.
- `tweak!` inside a reactive closure (`_rx`, canvas) or `mara::live` updates in ~1 frame without compiling; outside, `mara-dev` restarts the same binary without rebuilding.
