# What can be shown: the list against the web

Everything a web page, and so Tauri, can show, and whether Mara can show it too. Matching this is the baseline set in the
[vision](VISION.md) and step 1 of the [roadmap](ROADMAP.md). It is a list of abilities, not of programs.

- **works**: an app can do it with Mara's calls. There is a test, and the picture was looked at enlarged, next to the same thing drawn by
  Chromium where that makes sense. The third column names the test.
- **missing**: an app has no sensible way to do it. The third column says what is in the way.
- **not tested**: the calls seem to be there, but nobody has looked at the result yet.

The pictures come from `crates/mara-visuals` and are drawn by the software renderer.

A test keeps this page honest: counts and test names must be right.

**Works 312, missing 16, not tested 3, together 331.**

## Text

Cases: `crates/mara-visuals/src/cases/text.rs`, `text_lines.rs` and `text_paint.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Sizes from tiny to huge | works | `text-size-range`, `text-sizes`; 5 to 96 px |
| Weights from thin to black | works | `text-weights` |
| Italic, real and slanted | works | `text-italic`, `crates/mara-visuals/tests/fonts.rs::italic_takes_the_real_italic_face_when_the_app_brings_one`; a made-up slant is less steep than the browser's |
| Condensed and wide letters (`font-stretch`) | works | `crates/mara-visuals/tests/fonts.rs::condensed_and_normal_faces_match_by_width_when_available`. The test uses a condensed face. |
| Several styles in one paragraph | works | `text-mixed-styles` |
| Color per word | works | `text-word-colors` |
| Tint behind words | works | `text-tint`; corners always round by 3 px |
| Underline and strikethrough | works | `text-decorations`, `text-links`; same place and thickness as the browser |
| Underline with own color, thickness, distance | works | `text-decoration-patterns`. Each line has its own metrics and color |
| Wavy, dotted, dashed, double underline | works | `text-decoration-patterns`, `text-decoration-patterns-125`. Same rhythm and gaps as the browser |
| Line above text | works | `text-decoration-patterns`. Dashed overline on a span |
| Text filled with a gradient | works | `text-fill-gradient`, `text-fill-word`, `text-fill-inherited`, `text-fill-emoji-underline`; letters keep colored subpixel edges, the browser turns them gray; a filled part that wraps gets one gradient over both lines, the browser cuts one gradient across them; emoji keep their colors, the browser fills them too |
| Text filled with a picture or moving content | works | `text-fill-picture`, `crates/mara-ui/tests/text_paint.rs::a_new_fill_or_a_live_picture_repaints_without_layout`; a live picture through `text_fill_rx`, not a playing video |
| Outlined text, with and without fill | works | `text-stroke`, `text-stroke-behind`, `text-stroke-only`, `text-paint-scaled`, `text-paint-turned`; corners are round, pointed in the browser; underline and strikethrough are not outlined |
| Text shadow, one and several | works | `text-shadow`, `text-shadow-neon`; spread and inset have no meaning for text and are ignored |
| Glowing text | works | `text-glow` |
| Letter spacing | works | `text-letter-spacing` |
| Word spacing | works | `text-paragraph-spacing`, `text-paragraph-spacing-125` |
| Line height | works | `text-line-height` |
| Tabs with a set width | works | `text-paragraph-spacing` and `tab_stops_align_carets_and_selections_after_different_prefixes` |
| Left, center, right aligned | works | `text-align`; at scale 1.25 some lines sit 1 px off |
| Justified text | works | `text-justify` |
| First line indent and hanging indent | works | `text-paragraph-spacing`. Both indent from the reading-side edge |
| Wrapping, balanced and pretty wrapping | works | `text-balance-pretty`, `text-wrap` |
| Very long words break | works | `text-long-word`; addresses break after slashes, unlike the browser |
| Choose where lines may break, soft hyphen | works | `text-line-breaks`, `text-line-breaks-125`, `text-soft-hyphens`, `text-soft-hyphens-125`, `crates/mara-ui/tests/selection.rs::soft_hyphens_are_neither_copied_nor_in_the_way_of_a_search`; anywhere, only between words, or not inside a part |
| Automatic hyphenation | works | `text-automatic-hyphens`, `text-automatic-hyphens-125`. An app callback supplies discretionary breaks for a language. The original source stays intact. |
| Keep spaces and line breaks as typed | works | `text-keep-spaces` |
| One line cut with an ellipsis | works | `text-ellipsis-line` |
| Cut after some lines with an ellipsis | works | `text-ellipsis-lines` |
| Superscript and subscript | works | `text-baseline-positions`, `text-baseline-positions-125`. Same shift as the browser |
| Capitals, small capitals, case change | works | `text-display-case`, `text-display-case-125`, `fonts-typography-controls`, `fonts-typography-controls-125`, and `native_small_capitals_keep_the_font_size_when_available`. Source bytes are preserved |
| Big first letter over several lines | works | `text-first-letter`, `text-first-letter-125`, `crates/mara-ui/tests/text_frames.rs::a_big_first_letter_is_read_and_copied_with_its_word`; the program chooses its size |
| Text flowing around a picture or shape | works | `text-around-boxes`, `text-around-boxes-125`, `crates/mara-ui/tests/text_frames.rs::a_box_beside_the_text_can_change_and_be_clicked`; around boxes at either side, not along a curved outline |
| Text in columns | works | `text-columns`, `text-columns-125`, `crates/mara-ui/tests/text_frames.rs::a_drag_through_columns_copies_in_reading_order`; the text of one element, not several elements |
| Vertical text (Japanese) | missing | no call |
| Turned text | works | `text-turned`; gray smoothing |
| Text along a curve | works | `crates/mara-ui/tests/canvas_text.rs::text_on_path_respects_anchor_direction_and_accessibility`. `vector-text-path` and `vector-text-path-125` compare both at the same curve. Mara uses grayscale smoothing on turned glyphs and Chromium uses colored subpixel edges. The limits are 2.40% off and 0.90 mean at 1×, and 2.10% off and 0.85 mean at 1.25×. |
| Right to left text and mixed directions | works | `text-bidi` |
| Arabic joining, combining marks | works | `text-arabic` |
| Small readings above or below letters (ruby) | works | `ruby_reserves_inline_space_and_uses_source_carets`, `crates/mara-ui/tests/text_frames.rs::ruby_is_read_once_and_selection_copies_the_base`. `text-ruby`, `text-ruby-125`, `text-ruby-lines`, `text-ruby-lines-125`. Readings use the content em box and borrow available leading. The pair occupies the wider of the two texts. Unlike in a browser, a reading never reaches over the letters beside it or into the space around the paragraph; the browser pages switch that off. |
| Emoji in color, inside text | works | `text-emoji` |
| Pictures and elements inside a line | works | `text-inline-elements`, `text-inline-baseline`, `text-inline-baseline-125`, `text-inline-align`, `text-inline-align-125`, `crates/mara-ui/tests/rich_text.rs::an_inline_element_keeps_its_place_when_its_size_changes`; on the baseline, raised, or at the top, middle or bottom of the line. Without a choice, elements without text are centered on the capitals |
| Links inside text | works | `text-links`, `crates/mara-visuals/tests/text.rs::links_inside_text_report_which_one_was_clicked` |
| Selected text with own colors | works | `text-selection`, `crates/mara-visuals/tests/text.rs::selection_uses_the_colors_of_each_text_and_copies_it_all` |
| Marked search hits inside text | works | `text-search-hits` |
| List markers and numbers | works | `text-lists`; the program builds them |
| Emphasis marks above or below letters | works | `crates/mara-text/src/emphasis.rs::emphasis_marks_each_grapheme_and_preserves_line_breaks`; filled dot, hollow circle, sesame or a custom sign. `text-emphasis`, `text-emphasis-125` check both sides, a font glyph and a synthesized ring. |
| Underline that skips the tails of letters | works | `text-decoration-patterns`. Skips ink by default, with a switch to draw through it |
| No blank space above and below text (`text-box-trim`) | works | `text-trim`, `text-trim-125`, `crates/mara-ui/tests/text_frames.rs::capitals_line_up_with_the_box_beside_them` |
| Raise or lower text in a line | works | `text-baseline-positions`. Logical pixels relative to the baseline |
| Letters grown to fill the line | works | `text-fit-width`, `text-fit-width-125`. Fits one line or a chosen number of wrapped lines between a minimum and a maximum size. |
| Punctuation hanging past the edge | works | `text-hanging-punctuation`, `text-hanging-punctuation-125`; compared with a browser page that moves the signs by hand, because Chromium has no such setting |
| Space between Latin and East Asian letters | missing | the call `text_autospace` exists and has a layout test; the bundled fonts have no such letters, so it was not compared with a browser, and lines that wrap there are open |
| Own ending for cut text, fade, cut by height | works | `text-endings`, `text-endings-125`, `text-cut-to-height`, `text-cut-to-height-125`, `crates/mara-ui/tests/text_endings.rs::a_link_as_the_ending_is_clicked`, `crates/mara-ui/tests/text_endings.rs::text_is_cut_to_the_height_there_is`; the ending is one styled piece of text, which can be a link |
| Error marks under words | works | `text-error-marks`, `crates/mara-visuals/tests/text.rs::misspelled_words_get_red_marks_and_others_do_not`; in text fields only, plain text has no call |
| Own text cursor: shape, color, blinking | works | `text-caret-line`, `text-caret-block`, `text-caret-block-125`, `text-caret-underline`, `crates/mara-widgets/tests/caret_look.rs::it_blinks_at_its_own_pace_and_a_steady_one_never_wakes`; in `text_input` and `text_area` |
| Nested quotation marks and counters | works | `text-quotes-counters`; the program writes them |

## Fonts

Cases: `crates/mara-visuals/src/cases/fonts.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Own font files | works | `crates/mara-visuals/tests/fonts.rs::an_own_icon_font_draws_its_shapes` |
| Variable fonts: weight | works | `fonts-variable-weight`; weight 100 a little darker than the browser |
| Variable fonts: any axis | works | `fonts-typography-controls`. Checked with `wght` and `opsz` |
| Font features: ligatures, alternates, fractions | works | `fonts-typography-controls` exercises fractions and kerning switches. Arbitrary OpenType tags use the same setting |
| Equal width digits | works | `crates/mara-visuals/tests/fonts.rs::equal_width_digits_line_up_in_a_column`; the test skips where the font Lato is not installed |
| Fallback for missing letters | works | `fonts-fallback`, `crates/mara-visuals/tests/fonts.rs::letters_the_named_font_lacks_come_from_another_font` |
| Color fonts | works | `text-emoji`, `crates/mara-visuals/tests/fonts.rs::a_color_bitmap_font_keeps_its_own_colors`; two of the color font formats tried |
| Icon fonts | works | `crates/mara-visuals/tests/fonts.rs::an_own_icon_font_draws_its_shapes` |
| Smooth text on any scale (1.25, 1.5, 2) | works | `fonts-scale-125`, `fonts-scale-150`, `fonts-scale-200`; at 1.25 some lines sit 1 px lower |
| Color palettes of color fonts | works | `fonts-custom-palette`, `fonts-custom-palette-125`; fonts with layered colors, not those with pictures |
| Emoji as plain text | missing | the call `emoji_presentation` exists and a test shows one color; not compared with a browser, and fonts with pictures are open |
| Kerning and optical size on or off | works | `fonts-typography-controls`. `kern` as a feature, optical sizing as a switch or explicit `opsz` |
| Match a fallback font in size | works | `fonts-fallback-size`, `fonts-fallback-size-125` check a per-family size factor. X-height matching uses the primary and fallback face metrics when supplied. |
| Bigger text by system setting | works | `system-text-size`, `system-text-size-125`, `crates/mara-ui/tests/system_look.rs::text_grows_with_the_system_and_nonsense_is_normal`; the program multiplies its sizes or asks the theme to |

## Color

Cases: `crates/mara-visuals/src/cases/color.rs` and `system.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Solid and see-through colors | works | `color-alpha` |
| OKLCH and mixed colors | works | `color-oklch` |
| Wide color (Display P3) and HDR | missing | output is sRGB |
| Light and dark theme, following the system | works | `color-theme`, `crates/mara/src/context.rs::window_host_syncs_signals_and_actions`; the program connects the system setting to the theme |
| High contrast mode of the system | works | `color-high-contrast`, `crates/mara-visuals/tests/color.rs::a_view_follows_the_high_contrast_setting_both_ways`; the program reacts itself, widgets do not |
| The accent color of the system | works | `system-accent-orange`, `system-accent-pale-125`, `crates/mara-ui/tests/system_look.rs::code_sees_the_look_and_every_change`; the program hands it to the theme, which shifts a color nobody could read |
| Text color chosen by contrast | works | `color-contrast`; calculated by the program |
| Less transparency by system setting | works | `system-glass`, `system-glass-plain`, `system-glass-plain-125`, `crates/mara-ui/tests/system_look.rs::glass_turns_plain_and_back`; the program names the plain color; no Linux desktop has the setting |
| Accent color, text size and less transparency as Windows reports them | works | watched on Windows 11 on January 1, 2027 with `crates/mara/examples/desktop_check`: changed while the program ran, followed within a second; `crates/mara-platform/src/system.rs::the_registry_values_are_understood` covers only reading the values |
| The same as a real Linux desktop reports them | not tested | only ran against a made-up session bus |

## Boxes and backgrounds

Cases: `crates/mara-visuals/src/cases/boxes.rs`, `ovals.rs` and `backgrounds.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Filled box | works | `boxes-filled` |
| Same and different round corners | works | `boxes-corners` |
| Oval corners (different radius across and down) | works | `boxes-oval`, `boxes-oval-125`, `crates/mara-ui/tests/ovals.rs::a_radius_and_oval_corners_replace_each_other_and_move_between`; pixels or percent |
| Pill, circle, ellipse | works | `boxes-pill-circle`, `boxes-ellipse-path`, `boxes-oval`, `boxes-oval-glass`, `crates/mara-ui/tests/ovals.rs::clicks_and_hover_follow_the_ellipse_also_for_what_it_cuts`; clipping, shadows, borders and glass follow the ellipse too |
| Squircle corners | works | `boxes-squircle` |
| Cut, scooped and notched corners (`corner-shape`) | works | `boxes-corner-shapes`, `boxes-corner-shapes-125`, `crates/mara-ui/tests/ovals.rs::clicks_and_children_stay_inside_corners_of_every_shape`; also per corner and any curve between; does not glide to another shape; glass bends light as with round corners, and a blur behind such a box that also fades or has a filter keeps square corners |
| Picture as background, filling the box | works | `boxes-picture-background` |
| Background picture with own size and place | works | `backgrounds-layers`, `backgrounds-layers-125`; pixels, percent, sums, cover, contain or its own size |
| Repeating background pattern | works | `backgrounds-layers`, `backgrounds-repeats`, `backgrounds-repeats-125`; pictures and gradients, across and down on their own; at 1.25 thin lines all get the same weight, the browser draws them one and two pixels wide in turn |
| Several backgrounds on one box | works | `backgrounds-layers`, `crates/mara-ui/tests/backgrounds.rs::a_plain_background_and_layers_replace_each_other`; a transition between lists switches at once |
| Background only behind the padding or the content | works | `backgrounds-layers`, `crates/mara-ui/tests/backgrounds.rs::layers_fill_their_part_of_the_box_without_gaps` |
| Half pixel positions stay sharp | works | `boxes-half-pixels` |
| Background that stays while content scrolls | works | `boxes-fixed-background`; as a layer behind |
| Pattern with gaps or whole tiles | works | `backgrounds-repeats`, `backgrounds-repeats-125`; tiles with gaps lie on whole pixels, the browser blurs their edges at 1.25 |
| Two pictures fading into each other | works | `boxes-crossfade`; by stacking |

## Borders and outlines

Cases: `crates/mara-visuals/src/cases/borders.rs` and `edges.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Border on all or single sides | works | `borders-single-sides`, `rounded-border` |
| Different color and width per side | works | `borders-per-side` |
| Dashed and dotted | works | `borders-dashed-corner`, `borders-dashed-dotted`; spacing around curves differs slightly |
| Double, groove, ridge, inset, outset | works | `borders-carved`, `borders-carved-125`; the same shades as the browser, also for the outline |
| Gradient border | works | `borders-fill`, `borders-fill-125`, `crates/mara-ui/tests/edges.rs::a_border_fill_blends_with_a_color_and_gives_way_to_a_later_one`; follows round corners |
| Picture border | works | `borders-frame`, `borders-frame-125`, `crates/mara-ui/tests/frame.rs::corners_keep_their_size_and_no_seam_shows_at_any_scale`; nine parts, stretched or repeated, also without a border as a bubble or button |
| Outline outside the box with distance | works | `borders-outline`, `borders-outline-125`, `crates/mara-ui/tests/edges.rs::an_outline_lies_over_the_content_and_fades_in_and_out`; takes no room, follows round corners, any border style, color or gradient |
| Hairline of one real pixel | works | `borders-hairline` |
| Children and lines meet borders without a gap at fractional scales | works | `borders-meet-light`, `borders-meet-dark`, `crates/mara-ui/tests/border_snap.rs::a_child_meets_its_parents_border_at_every_position`; widths are whole device pixels, rounded down, as in Chromium |
| See-through border over a background | works | `borders-see-through` |
| Lines between rows and columns | works | `layout-gap-lines-grid`, `layout-gap-lines-grid-125`, `layout-gap-lines-flow`, `layout-gap-lines-flow-125`, `layout-gap-lines-styles`, `layout-gap-lines-styles-125`, `layout-gap-lines-masonry`, `crates/mara-ui/tests/gap_lines.rs::a_line_is_in_the_middle_between_the_margins_of_two_items`; beside an item with margins the line is in the middle of the gap, where Chromium puts it next to the later item; no curves or pictures as lines |
| Border with a caption in a gap | works | `borders-caption`, `borders-caption-125`, `crates/mara-ui/tests/box_parts.rs::a_caption_stands_on_the_line_and_the_content_begins_below_it`; with every border style; a box with a caption should not itself scroll or cut off, or the caption is cut too |
| Moving dashes on a border | works | `borders-moved-dashes`, `crates/mara-ui/tests/edges.rs::dashes_run_around_the_box_and_come_back`; also for the outline |

## Shadows and glows

Cases: `crates/mara-visuals/src/cases/shadows.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Soft shadow with offset and spread | works | `box-shadow`; a light fringe at round corners, see [STATE.md](STATE.md) |
| Several shadows | works | `shadows-several` |
| Shadow inside the box | works | `shadows-inset`; blur differs by a few levels |
| Shadow on round corners | works | `shadows-round-corners`; light fringe at round corners |
| Shadow following any shape or picture (`drop-shadow`) | works | `shadows-drop` |
| Colored glow | works | `shadows-glow`; blur differs by a few levels |

## Gradients

Cases: `crates/mara-visuals/src/cases/gradients.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Linear, any angle | works | `linear-gradient` |
| Several stops, hard edges between colors | works | `gradients-stops` |
| Circle gradient from the middle | works | `gradients-radial` |
| Circle gradient with own center and size | works | `gradients-radial-circle` |
| Oval gradient | works | `gradients-radial-ellipse` |
| Cone gradient | works | `gradients-conic`; hard edges not smoothed, as in the browser |
| Cone gradient with own center | works | `gradients-conic-center` |
| Repeating gradients (stripes) | works | `gradients-repeating`, `gradients-repeating-scaled`; hard edges smoothed analytically, jagged in the browser |
| Smooth color path (OKLCH) | works | `gradients-oklch` |
| Fade to see-through without gray | works | `gradients-fade` |
| Stops in pixels instead of shares | works | `gradients-pixel-stops`, `gradients-pixel-stops-scaled` |
| Several gradients layered | works | `gradients-layered`; by stacking |
| Mesh gradient: colors that flow into each other from points anywhere in the box | works | `effects-mesh`, `effects-mesh-125`; with `mara::ui::effects::mesh_gradient`; the web only fakes it |
| Mesh gradient of bent patches, as drawing programs have it | missing | the points have no edges to bend; an own effect can compute it |
| Focus off center, between two circles | works | `gradients-circles`, `gradients-circles-125`, `crates/mara-cpu/tests/gradients.rs::hard_edges_between_two_circles_are_smooth_and_moving_them_leaves_no_traces`; the edge of the cone between circles that lie apart is not smoothed, as in the browser |
| Other color paths, the long way around, midpoints | works | `gradients-color-paths`, `gradients-reuse-dark`; OKLab, linear sRGB, HSL, OKLCH/HSL hue directions and midpoints |

## Cutting and masking

Cases: `crates/mara-visuals/src/cases/clipping.rs` and `masks.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Cut content to a box | works | `clipping-box` |
| Cut content to round corners | works | `clipping-round` |
| Cut any element to a circle, polygon or free shape | works | `clipping-shapes`, `clipping-shapes-dark`, `clipping-compose`, `crates/mara-ui/tests/clip.rs::video_and_image_are_clipped_by_clip_shape`; axis-aligned rect and rounded-rect paths use the fast analytic clip |
| Cut to a shape with holes | works | `clipping-hole`, `clipping-shapes-dark`; `FillRule::EvenOdd` or opposite-winding `FillRule::NonZero` |
| Clicks follow the cut shape | works | `crates/mara-ui/tests/clip.rs::hit_hover_and_cursor_follow_shape_and_holes`, `crates/mara-ui/tests/clip.rs::rotated_clip_hit_test_follows_rotated_shape`; hover and cursor follow too, keyboard focus and accessibility are unchanged |
| Animated cut shape | works | `crates/mara-ui/tests/clip.rs::prop_clip_interpolates_matching_shapes_and_switches_otherwise`, `crates/mara-ui/tests/clip.rs::polygon_animation_same_count_interpolates_and_different_count_switches`; `Prop::Clip` interpolates matching shapes and point counts, switches otherwise |
| Fade out edges with a gradient mask | works | `clipping-fade-mask` |
| Picture as a mask | works | `clipping-picture-mask` |
| Brightness as a mask, several masks | works | `masks-brightness`, `masks-brightness-125`, `masks-combined`, `masks-combined-125`, `crates/mara-ui/tests/masks.rs::brightness_and_alpha_agree_where_they_mean_the_same`; `BgLayer::by_brightness`, and a list of layers, which `BgLayer::blend` can also intersect, subtract or exclude; round corners keep their edge, the browser cuts it twice and thins it |
| Content cut to text | works | `masks-cut-to-text`, `masks-cut-to-text-125`, `crates/mara-ui/tests/box_parts.rs::a_box_shows_only_where_its_shape_is_and_takes_clicks_everywhere`, `crates/mara-ui/tests/box_parts.rs::pictures_and_videos_are_cut_as_well`; to any other element as well; clicks still go to the whole box |
| Mask with own size, place and repeat | works | `masks-tiles`, `masks-tiles-125`, `crates/mara-ui/tests/masks.rs::a_mask_ends_at_the_box_and_turns_and_scrolls_with_it`; as backgrounds, and nothing shows outside the box |
| Cut a little outside the box | works | `clipping-outside`, `crates/mara-ui/tests/clip.rs::negative_inset_clips_outside_box_and_hits_overflowing_child`; negative insets and out-of-box coordinates expand the clip |

## Mixing and filters

Cases: `crates/mara-visuals/src/cases/compositing.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| See-through group as a whole | works | `group-opacity` |
| All 16 blend modes | works | `compositing-blend-modes` |
| Blend mode of a background with its own color | works | `backgrounds-blend`, `backgrounds-blend-125`, `crates/mara-ui/tests/cutting.rs::backgrounds_mix_with_each_other_and_not_with_the_page`; `BgLayer::blend`, each layer with those below it |
| Keep blending inside a group (`isolation`) | works | `compositing-isolation`, `compositing-isolation-125`; use `isolate(true)` |
| Blur | works | `compositing-blur`; a few levels off |
| Brightness, contrast, saturation | works | `compositing-adjust` |
| Gray, inverted, turned hue | works | `compositing-recolor` |
| Sepia | works | `compositing-sepia`, `compositing-sepia-125`; on content and backdrop |
| Own RGBA color matrix | works | `compositing-matrix`, `compositing-matrix-125`, `crates/mara-visuals/tests/compositing.rs::a_matrix_moves_from_nothing_on_content_and_on_what_is_behind`; on content and backdrop, `Filter::Matrix` |
| Several filters in a row | works | `compositing-filter-chain` |
| Blur what is behind (frosted glass) | works | `compositing-backdrop-blur`; a few levels off |
| Color filters on what is behind | works | `compositing-backdrop-colors` |
| Refracting glass | works | `compositing-glass`, `crates/mara-visuals/tests/compositing.rs::glass_bends_what_is_behind_it_near_its_edge_only`; bends at the rim only |
| Distortion and turbulence (SVG filters), ripple, dissolve | works | `effects-finished`, `effects-finished-125`, `crates/mara-visuals/tests/effects.rs::a_dissolving_element_is_whole_at_first_and_gone_at_the_end`; with `mara::ui::effects`; Mara's own noise, so not the same bumps as `feTurbulence` |
| Lighting (SVG filters) | works | `filters-light`, `filters-light-125` against `feDiffuseLighting` and `feSpecularLighting`, `filters-light-turned`, `filters-light-turned-125`, `crates/mara-visuals/tests/effects.rs::light_falls_on_the_edges_that_face_it_and_moves_with_a_signal`, `crates/mara-visuals/tests/effects.rs::a_lamp_is_brightest_under_it_and_follows_a_signal`; with `mara::ui::effects::relief` and `lamp`; no spot light |
| Film grain and noise | works | `compositing-noise`, `crates/mara-visuals/tests/compositing.rs::noise_grains_the_pane_more_when_it_is_stronger`; only as a glass pane |
| Add light, erase, keep the overlap (`plus-lighter`, `xor`) | works | `compositing-cover-elements`, `compositing-cover-elements-125`, `compositing-cover-drawing`, `compositing-cover-drawing-125`, `crates/mara-ui/tests/cutting.rs::an_element_cuts_all_of_its_group_and_nothing_behind_it`; on elements inside an `isolate(true)` one, and on groups in a drawing |
| Blur in one direction | works | `effects-streak`, `effects-streak-125` against `feGaussianBlur`, `effects-finished` at an angle |
| Grow or shrink a silhouette | works | `filters-grow`, `filters-grow-125`, `filters-grow-text`, `filters-grow-text-125` against `feMorphology`, `filters-grow-round`, `filters-grow-round-125`, `crates/mara-visuals/tests/effects.rs::a_silhouette_grows_and_shrinks_by_what_it_is_told`; with `mara::ui::effects::grow` |

## Moving and turning

Cases: `crates/mara-visuals/src/cases/transforms.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Shift, scale, rotate | works | `transforms-shift-scale-rotate`, `rotated-box-quarter-turn` |
| Skew and free matrix | works | `transforms-skew-matrix`, `transforms-skew-matrix-125`; both follow `Prop::Transform` |
| Own turning point | works | `transforms-origin` |
| Tilt in 3D with perspective | works | `transforms-tilt-3d`; always turns around x first |
| Shared 3D space for several pictures (cube, card stack) | works | `crates/mara-3d/tests/scene.rs::a_picture_lies_upright_on_a_box`, `crates/mara-3d/tests/scene.rs::glass_shows_what_is_behind_it`; as shapes of a 3D scene with a picture on them |
| Shared 3D space for several elements with their children | missing | each layer is flat on its own, and a 3D scene takes pictures, not elements |
| Hide the back side | works | `transforms-card-flip`, `transforms-card-flip-125`; also removes pointer hits |
| Move along a path | works | `animation-path`; also turning with it |
| Sharp text while scaled | works | `transforms-scaled-text` |
| Mirrored | works | `transforms-mirrored`; gray smoothing |
| Move the vanishing point | works | `transforms-card-flip`, `transforms-card-flip-125` |

## Layout

Cases: `crates/mara-visuals/src/cases/layout.rs`, `direction.rs` and `tables.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Rows and columns with gaps | works | `layout-flex-flow`, `flex-row` |
| Growing, shrinking, wrapping | works | `layout-flex-flow` |
| Alignment on both axes and on the baseline | works | `layout-baseline-axes`, `flex-row` |
| Grid with tracks, spans, auto fill | works | `layout-grid-resize` |
| Named grid areas | works | `layout-named-areas`, `layout-named-areas-125`, `crates/mara-ui/tests/layout.rs::named_areas_place_items_and_can_change` |
| Subgrid | missing | taffy, the layout engine, has none; rows that share columns by content can be a `cell_table` |
| Masonry | works | `layout-masonry`, `layout-masonry-125`, `layout-masonry-rtl`, `crates/mara-ui/tests/layout.rs::masonry_puts_each_item_into_the_column_that_ends_highest`; compared with places worked out by hand, because this Chromium has no masonry |
| Free placement over other content | works | `layout-overlap-order` |
| Stays at a screen edge while scrolling (`fixed`) | works | `layout-fixed-edge`; placed outside the scrolled part |
| Sticks to the edge of a scrolled area (`sticky`) | works | `scroll-sticky-sections`, `scroll-sticky-table`, `crates/mara-ui/tests/sticky.rs::a_header_is_held_until_the_end_of_its_section_pushes_it_out`; the padding of the scrolled area is not taken off the view as in Chromium; a row of a virtual list cannot itself be held |
| Placed next to another element (anchor) | works | `layout-anchors` |
| Layers with order | works | `layout-overlap-order` |
| Min, max, percent, aspect ratio | works | `layout-sizing-limits`, `crates/mara-ui/tests/sizing.rs::a_column_is_as_tall_as_its_boxes_with_bounded_ratios` |
| Size by content, clamp and calculated sizes | works | `layout-calculated-sizes`, `layout-calculated-sizes-125`, `layout-content-sizes`, `layout-content-sizes-125`, `crates/mara-ui/tests/sizing.rs::bounds_by_content_follow_the_content`; widths, heights and their bounds; sums of pixels and percent only |
| Change by window size | works | `layout-grid-resize`, `crates/mara/src/context.rs::window_host_syncs_signals_and_actions`; the program reads the window size |
| Change by the size of a parent (container query) | works | `layout-container-width`, `layout-container-width-125`, `crates/mara-ui/tests/container.rs::nested_containers_settle_in_one_update_without_sizes_that_do_not_last`; the size of the container never comes from its content |
| Right to left layout | works | `rtl-rows`, `rtl-rows-125`, `rtl-sides`, `rtl-sides-125`, `rtl-text`, `rtl-text-125`, `rtl-scrolled`, `rtl-scrolled-125`, `rtl-sticky`, `rtl-overlays`, `rtl-scrollbars`, `crates/mara-ui/tests/direction.rs::overlays_go_the_way_of_what_they_open_from`; set, or taken from the first letter |
| Tables with column widths by content | works | `table-columns`, `table-columns-125`, `table-content`, `table-content-125`, `table-content-rtl`, `table-spans`, `table-spans-125`, `table-sticky-header`, `table-sticky-header-125`, `crates/mara-ui/tests/cell_table.rs::screen_readers_get_rows_cells_and_headers`; `cell_table`; room that is left is shared equally, as in a grid, while a browser gives wide columns more |
| Overlap with negative margins | works | `layout-overlap-order` |
| Lines that wrap upward (reversed wrapping) | works | `layout-reverse-dense`, `layout-reverse-dense-125` |
| Other order than in the code | works | `layout-visual-order`, `layout-visual-order-125`, `crates/mara-ui/tests/layout.rs::an_order_moves_children_but_not_the_focus_or_screen_readers`; focus, screen readers and selection keep the order of the code |
| Fill holes in a grid | works | `layout-reverse-dense`, `layout-reverse-dense-125`, `crates/mara-ui/tests/layout.rs::focus_follows_the_code_where_a_dense_grid_moves_items` |
| Pages with headers and footers | missing | with printing |
| Hide or flip when an anchor runs out of space | works | `layout-anchors`; flipping tried, hiding not |

## Scrolling

Cases: `crates/mara-visuals/src/cases/scrolling.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Scroll both ways | works | `scroll-both-axes` |
| Smooth scrolling to a place | works | `scroll-pager-in-flight` |
| Snap to items | works | `scroll-snap-items`, `scroll-snap-items-125`, `crates/mara-ui/tests/scroll_snap.rs::a_wheel_notch_goes_to_the_next_item_and_back`, `crates/mara-ui/tests/scroll_snap.rs::a_virtual_list_snaps_to_rows_it_has_not_measured`; wheel, touchpad, finger, keys, scrollbar and program; tried with synthetic input only |
| Own look for scrollbars | works | `scroll-bar-look`, `scroll-bar-look-125`, `crates/mara-ui/tests/scrollbars.rs::a_bar_that_always_shows_has_its_own_look_and_wakes_nothing`; plain colors, corners and sizes; a thumb with a picture has to be built from parts |
| Fading edges while scrolling | works | `scroll-linked-effects`; built from parts |
| Endless and very long lists | works | `scroll-virtual-append` |
| Effects tied to the scroll position | works | `scroll-linked-effects` |
| Parallax | works | `scroll-linked-effects` |
| Scroll inside scroll | works | `scroll-nested-handoff` |
| Pull past the end (bounce) | works | `scroll-pulled-past-end`, `scroll-pulled-past-end-125`, `crates/mara-ui/tests/bounce.rs::a_finger_pulls_against_a_growing_pull_and_the_content_springs_back`, `crates/mara-ui/tests/bounce.rs::momentum_goes_past_the_end_and_comes_back`; `bounce(true)` on a scrolled area, off with less motion; tried with synthetic input only |
| Keep the place when content above grows | works | `scroll-virtual-append`; tried in the virtual list only |
| Space kept free for the scrollbar | works | `scroll-bar-look`, `crates/mara-ui/tests/scrollbars.rs::kept_room_is_there_before_and_after_content_needs_a_bar`, `crates/mara-ui/tests/scrollbars.rs::content_ends_where_the_kept_room_starts` |
| Inner area does not move the outer one | works | `crates/mara-ui/tests/scrolling.rs::a_contained_list_at_its_end_leaves_the_outer_one_alone` |
| Page dots and arrows | works | `scroll-pager-in-flight`; built from parts |
| Appear when scrolled into view | works | `scroll-linked-effects`; the program compares the scroll position |

## Pictures

Cases: `crates/mara-visuals/src/cases/images.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| PNG, JPEG, WebP, GIF | works | `images-four-formats` |
| BMP, ICO | works | `crates/mara-media/tests/bmp_ico.rs::bmp_ico_bitfields_support_external_and_v3_through_v5_masks`, `crates/mara-media/tests/bmp_ico.rs::bmp_ico_icons_apply_legacy_and_masks_or_use_real_alpha`, `crates/mara-media/tests/bmp_ico.rs::bmp_ico_target_picks_smallest_adequate_entry_and_prefers_depth_on_ties` |
| AVIF, JPEG XL, HEIC | missing | no decoder |
| SVG files | works | `images-svg-icon`; icons and simple drawings with `use`, `transform` and symbols; no text, gradients, clips, masks or CSS |
| Animated pictures | works | `images-animated-gif`, `crates/mara-visuals/tests/images.rs::gif_advances_to_distinct_frames_and_pauses` |
| Fill, fit, stretch, own position | works | `images-fit-position` |
| Original size, not scaled | works | `images-native-size` |
| Sharp pixels when enlarged (pixel art) | works | `images-part-and-sharp`; in a `canvas` |
| Clean when made much smaller | works | `images-heavy-minification` |
| Round and cut pictures | works | `images-rounded-crop` |
| Turned by camera data (EXIF) | works | `images-exif-turn` |
| Placeholder and fade in | works | `images-placeholder-fade`, `crates/mara-visuals/tests/images.rs::decode_fades_from_the_placeholder_then_goes_idle` |
| Pictures made by the program, changing live | works | `images-live-pixels`, `crates/mara-visuals/tests/images.rs::live_image_revision_repaints_without_replacing_the_view` |
| Stretchable frame (nine parts) | works | `borders-frame`, `borders-frame-125` |
| Sharper file for sharper screens | works | `images-higher-density`, `images-standard-density`; chosen by the program; fine stripes come out a little paler at 1.25 |
| Show only a part of a picture | works | `images-part-and-sharp`; in a `canvas` |
| Read pixels back, export a picture | works | `images-export`, `images-export-125`; CPU export of an element or a window content frame into an image or PNG |

## Vector drawing

Cases: `crates/mara-visuals/src/cases/vector.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Paths with curves | works | `vector-curves-gradient` |
| Fill rules: holes | works | `vector-holes`; `fill_path_rule` in a `canvas` |
| Lines: width, ends, corners | works | `vector-stroke-caps-joins` |
| Dashed lines, moving dashes | works | `vector-moving-dashes-trace` |
| Gradient fill on a shape | works | `vector-curves-gradient` |
| Gradient or picture on a line | works | `vector-painted-lines`; a picture as a repeating `Pattern`, or fitted to the line's box |
| Shape drawing itself (line grows) | works | `vector-moving-dashes-trace`; by dashes |
| Shape turning into another shape | works | `vector-path-morph`; the program moves the points |
| Text in a drawing | works | `vector-text`, `crates/mara-ui/tests/canvas_text.rs::text_is_drawn_exactly_as_an_element_draws_it`; cannot be selected or read aloud, use `aria_label` |
| Turn, scale, group and cut inside a drawing | works | `vector-nested`, `vector-nested-in-turned`, `crates/mara-ui/tests/canvas.rs::a_partial_repaint_leaves_no_traces` |
| Blend and filters inside a drawing | works | `vector-blend-filters`; blends with the drawing and what lies behind the canvas |
| Thousands of shapes (charts) | works | `vector-many-marks` |
| Click on a shape, not its box | works | `crates/mara/tests/docs.rs::guide_drawing_click_finds_the_shape`, `crates/mara-ui/tests/canvas.rs::a_point_is_on_a_stroke_where_the_stroke_is_drawn`; the program asks the path |
| SVG symbols, markers, patterns | works | `images-svg-symbols`, `images-svg-symbols-125`, `images-svg-patterns`, `images-svg-patterns-125`; `svg_icon` reads them. Not read: a pattern on a line, `href` between patterns, `marker-mid` on a path with arcs |
| Line width that stays when zoomed | works | `vector-fixed-line`, `crates/mara-ui/tests/canvas.rs::a_fixed_line_is_as_wide_at_every_zoom`; `stroke_fixed` in a `canvas` |
| Hard edges without smoothing | works | `vector-hard-edges`, `crates/mara-ui/tests/canvas.rs::hard_edges_leave_no_pixel_between_two_colors`; `hard_edges` in a `canvas`, for shapes, lines, pictures and clips |
| Raw pixels drawn by the program | works | `vector-program-pixels`; as a picture |
| Pattern turned and scaled on its own | works | `vector-turned-pattern`; in a `canvas` |

## Movement

Cases: `crates/mara-visuals/src/cases/animation.rs` and `moves.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Smooth change of color, size, place | works | `animation-transition`, `animation-halfway` |
| Springs | works | `animation-springs`, `crates/mara-visuals/tests/animation.rs::a_loose_spring_passes_its_target_and_comes_back_to_it` |
| Own speed curves | works | `animation-curves`, `crates/mara-visuals/tests/animation.rs::curve_positions_match_css_within_a_pixel` |
| Speed in steps | works | `animation-steps` |
| Many step animations (keyframes) | works | `animation-keyframes`, `animation-subpixel-motion`, `animation-part-curves`, `crates/mara-visuals/tests/animation.rs::repainting_only_what_moved_gives_the_same_picture`; text moves in steps of a quarter pixel across and a whole one down |
| Repeat, back and forth, delay | works | `animation-repeat` |
| Pause, jump, reverse, change the speed of a running animation | works | `animation-playback`, `crates/mara-ui/tests/motion_control.rs::it_can_turn_around_jump_and_change_its_speed`; scripts, not transitions |
| Appear and disappear | works | `animation-appear` |
| Lists that glide when sorted | works | `animation-list-glide` |
| One element turning into another (view transition) | works | `moves-shared-start`, `moves-shared-start-125`, `moves-shared-middle`, `moves-shared-middle-125`, `moves-shared-end`, `moves-shared-end-125`, `moves-shared-text`, `moves-shared-text-125`, `moves-shared-photo`, `moves-shared-photo-125`, `moves-shared-number`, `moves-shared-number-125`, `crates/mara-ui/tests/shared.rs::a_change_halfway_goes_back_from_there`; not with elements turned in space |
| Boxes that glide when a grid changes | works | `moves-grid`, `moves-grid-125`, `moves-content-start`, `moves-content-start-125`, `moves-content-middle`, `moves-content-middle-125`, `moves-content-end`, `moves-content-end-125`, `crates/mara-ui/tests/shared.rs::a_sorted_list_and_a_changed_grid_glide_without_names` |
| Staggered start | works | `animation-stagger` |
| Typing, counting, shimmer, spinner | works | `animation-typing`, `animation-spinner`, `crates/mara-visuals/tests/animation.rs::the_spinner_keeps_turning` |
| Tied to pointer movement | works | `animation-pointer` |
| Less motion when the system asks | works | `animation-reduced-motion` |
| Lottie vector sticker frames and looping JSON playback | works | `crates/mara-lottie/tests/render_refs.rs::eased_moving_circle_matches_reference_positions` proves position easing, filled ellipses and the exclusive out point. `crates/mara-lottie/tests/render_refs.rs::trim_path_gradient_and_mask_render_expected_pixels` proves a trimmed Bézier stroke and an add-mask clip over a linear fill. `crates/mara-lottie/tests/render_refs.rs::precomp_and_malformed_json_behave_safely` proves a translated solid in a precomposition. `crates/mara-lottie/tests/render_refs.rs::parented_radial_gradient_stroke_moves_and_loops` proves parenting through a null layer, a radial stroke on a rounded rectangle, and elapsed-time looping. |
| Other Lottie vector combinations | works | Chromium comparisons at fixed frames and scales 1 and 1.25 cover keyframed anchor, scale, rotation, opacity and equal-point paths in nested groups (`crates/mara-lottie/tests/render_refs.rs::nested_transform_and_compatible_path_keyframes_match_chromium`), linear strokes and centered radial fills (`crates/mara-lottie/tests/render_refs.rs::linear_stroke_and_centered_radial_fill_match_chromium`), and precomposition timing (`crates/mara-lottie/tests/render_refs.rs::precomposition_start_stretch_and_visibility_match_chromium`). |
| Lottie features beyond the vector subset | missing | Image and text layers, expressions, layer effects, track mattes, repeaters, merge paths, subtract/intersect masks and gzip `.tgs` are unsupported. Add masks clip geometrically and multiply opacity. Radial gradients are centered, and gradient alpha stops only apply at matching color-stop offsets. |
| Thousands of particles | works | `animation-particles` |
| Several movements added up | works | `animation-added`; through the `add_` calls, elsewhere the last one wins |
| From fixed size to the size of the content | works | `animation-to-auto-height`, `animation-to-auto-width`, `animation-to-content-size`, `crates/mara-ui/tests/motion_fit.rs::content_that_changes_on_the_way_moves_the_goal` |

## Controls

Cases: `crates/mara-visuals/src/cases/controls.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Button, link, all states | works | `controls-button-states`, `controls-button-states-dark`, `controls-button-hover`, `controls-button-pressed` |
| Checkbox, radio, switch | works | `controls-toggles`, `controls-toggles-dark` |
| Slider | works | `controls-slider` |
| Slider with two handles, upright slider | works | `controls-range-slider`, `controls-range-slider-dark` |
| Text field, password, search | works | `controls-text-fields` |
| Several lines of text | works | `controls-text-area` |
| Text with formatting while typing | works | `controls-highlight` |
| Number field, date field with calendar, color picker | works | `controls-value-fields`, `controls-value-fields-dark`, `system-pipette`, `system-pipette-125` |
| Time field | works | `controls-time-field`, `controls-time-field-pressed`, `controls-time-picker`, `controls-time-picker-dark` |
| Range of days | works | `controls-date-range`, `controls-date-range-preview-dark` |
| Drop-down, also with search | works | `controls-select`, `controls-combobox` |
| Progress, spinner, meter | works | `controls-progress`; no separate meter colors tried |
| Tabs, segments | works | `controls-tabs` |
| Fold open, accordion | works | `controls-accordion`; by hand |
| Dialog, popover, tooltip, menu, toast | works | `controls-dialog`, `controls-popover`, `controls-tooltip`, `controls-menu`, `controls-toast` |
| Table with fixed header, sorting | works | `controls-table`; by hand |
| Tree | works | `controls-tree`; by hand |
| Dragging to sort | works | `controls-drag-sort`, `crates/mara-widgets/tests/reorder.rs::a_dragged_row_shows_where_it_lands_and_moves_there` |
| Focus ring from the keyboard | works | `controls-button-states` |
| Split areas to drag | works | `controls-split`, `crates/mara-visuals/tests/controls.rs::dividers_move_to_where_they_are_dragged`; by hand |
| Placeholder, invalid, required look | works | `controls-text-fields` |
| Option list showing several rows | works | `controls-list-box`; by hand |
| Marks and labels along a slider | works | `controls-range-slider`, `controls-range-slider-dark` |
| Field that grows with its text, corner to drag | works | `controls-text-area`, `controls-area-resize`, `controls-area-resize-dark`; mouse, touch, arrow keys, reset, minimum rows, RTL, disabled behavior and scrolling in `crates/mara-widgets/tests/area_resize.rs::mouse_drag_and_double_click_restore_content_sizing` and its companion tests |
| File field, file dialog | works | `controls-file-field`; the dialogs for one file, several, a folder and a name to save watched on Windows 11 on January 1, 2027 with `crates/mara/examples/desktop_check`; they belong to their window, but do not open exactly in its middle yet |
| Preview that follows while dragging | works | `controls-drag-sort` |
| Controls from right to left | works | `controls-rtl-inputs`, `controls-rtl-inputs-dark`, `controls-rtl-values`, `controls-rtl-values-dark`, `controls-rtl-navigation`, `controls-rtl-navigation-dark`, `controls-rtl-overlays`, `controls-rtl-overlays-dark`, `controls-rtl-dialog`, `controls-rtl-dialog-dark`; the saturation and brightness area of the color picker keeps its axes |

## Video, 3D and foreign content

Cases: `crates/mara-visuals/src/cases/media.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| Video frames, cut and round | works | `media-video-frames`, `media-video-placeholder-corners` |
| Playing video files, sound | missing | the app brings the decoder |
| Camera and screen capture picture | works | `media-camera`; as video frames; no real camera or screen used |
| Own effects on the graphics card (WebGL, WebGPU): a program for every pixel, as a background, over an element, or on what is behind it | works | `effects-background`, `effects-background-125`, `effects-over`, `effects-over-125`, `effects-behind`, `effects-behind-125`, `effects-waves`, `effects-waves-125`; the pictures here are from the version for the processor, and `crates/mara-visuals/tests/gpu.rs::software_gpu_matches_cpu` compares the WGSL on a software graphics driver with them |
| Own effects that read pictures | works | `effects-images`, `effects-images-125`; up to four, smooth or sharp, repeated or not; no smaller versions are kept, so a picture shown much smaller flickers when it moves |
| Own effects that run with time and follow the pointer | works | `crates/mara-visuals/tests/effects.rs::time_runs_only_while_somebody_sees_it`, `crates/mara-visuals/tests/effects.rs::the_pointer_is_measured_in_the_turned_box_and_wakes_only_over_it` |
| Drawing with the raw graphics device inside an element | missing | needs a contract for textures of the app |
| Real 3D scene: own and made shapes, colors, pictures, metal, light, a soft shadow, glass | works | `crates/mara-3d/tests/scene.rs::shapes_light_and_shadow_look_as_before`, `crates/mara-3d/tests/scene.rs::a_lit_plane_has_the_color_the_formulas_give`, `crates/mara-3d/tests/scene.rs::glass_shows_what_is_behind_it`; on a graphics card only, elsewhere the app's stand-in; tested with software drivers and on an RTX 3080 Ti; panes of glass that cut through each other do not mix correctly |
| Clicking things in a 3D scene, turning and zooming it by hand | works | `crates/mara-3d/tests/input.rs::nodes_hear_of_the_pointer_from_the_inside_out`, `crates/mara-3d/tests/input.rs::hands_and_keys_move_the_camera_and_a_drag_is_no_click` |
| 3D model files (glTF 2.0): shapes, parts by name, pictures, colors | works | `crates/mara-3d/tests/model.rs::a_chest_and_an_arm_look_as_before`, `crates/mara-3d/tests/model.rs::a_square_with_a_picture_is_the_same_as_one_made_in_code`, `crates/mara-3d/tests/model.rs::parts_are_found_by_name_clicked_colored_hidden_and_turned`, `crates/mara-3d/tests/model.rs::broken_files_never_panic`; on a software graphics driver; pictures always repeat at their edges, one set of picture coordinates per material, no spot lights |
| Normal maps, occlusion, pictures of metal and glow, cut out surfaces on models | works | `crates/mara-3d/tests/model.rs::a_normal_map_tilts_the_light`, `crates/mara-3d/tests/model.rs::occlusion_takes_the_soft_light_and_not_the_sun`, `crates/mara-3d/tests/model.rs::metal_rough_and_glow_come_from_their_pictures`, `crates/mara-3d/tests/model.rs::a_cut_edge_has_no_steps`; only from model files; cut out surfaces throw the shadow of the whole shape |
| Moving bones, shape keys and nodes of models, mixed and paused | works | `crates/mara-3d/tests/motion.rs::an_arm_bends_pauses_and_goes_to_a_time`, `crates/mara-3d/tests/motion.rs::movements_are_mixed_by_their_shares`, `crates/mara-3d/tests/motion.rs::a_shape_key_bends_a_shape_and_leaves_nothing_behind`, `crates/mara-3d/tests/motion.rs::a_movement_without_end_asks_for_frames_only_while_it_is_seen`; at most four bones for a corner and 1280 in a scene |
| Labels and buttons that follow a place in a 3D scene | works | `crates/mara-3d/tests/pins.rs::labels_on_a_scene_look_as_before`, `crates/mara-3d/tests/pins.rs::moving_the_camera_moves_the_element_without_layout`, `crates/mara-3d/tests/pins.rs::what_is_behind_something_or_the_camera_is_hidden`, `crates/mara-3d/tests/pins.rs::pinned_elements_are_clicked_focused_and_read_like_others` |
| Model files with compressed meshes (Draco, meshopt) or KTX pictures | missing | refused with an error that says so |
| A web page inside | works | optional, Windows only; watched on Windows 11 on January 1, 2027 with `crates/mara/examples/desktop_check`: buttons, typing, scrolling, size and full screen; after typing in the page, keys such as F11 do not reach the program yet; `crates/mara-webview/src/win/viewport.rs::each_new_page_lies_above_what_was_there` covers only the order, on Windows |
| PDF, formulas, maps, code colors | works | `media-page`, `media-map`, `media-code-colors`; drawn from parts; there is no reader for PDF files |
| Playback controls, subtitles, cover picture | works | `media-playback`; built from parts |
| Pick a color from the screen on Linux | works | One manual integration check picked `#22cc88` from a GTK window using `pick_screen_color` through the real GNOME portal, with nested Wayland on Xvfb and a private D-Bus session. The automated test `crates/mara-platform/src/screen_color/portal.rs::the_color_the_user_clicked_arrives` uses a simulated bus. |
| Pick a color from the screen on Windows | works | watched on Windows 11 on January 1, 2027 with `crates/mara/examples/desktop_check`, on two screens, by mouse and by keys; `crates/mara-platform/src/screen_color/loupe.rs::a_pixel_is_read_where_the_pointer_is` and the others there cover the magnifier and the keys |
| VR and AR | missing | not planned |

## Pointer, window and page

Cases: `crates/mara-visuals/src/cases/pointer.rs` and `system.rs`

| Thing | Status | Proof or note |
| --- | --- | --- |
| All mouse pointers | works | `crates/mara-visuals/tests/pointer.rs::every_pointer_shape_reaches_the_window`; checks what the window is asked to show, not the screen |
| Own picture as pointer | works | `crates/mara-visuals/tests/pointer.rs::an_own_picture_reaches_the_window_and_makes_way_again`; `crates/mara/tests/cursor_x11.rs` reads back what an X server shows at scale 1, 1.25 and 2 |
| Own picture as pointer on Windows | works | watched on Windows 11 on January 1, 2027 with `crates/mara/examples/desktop_check`, at 100 % on two screens: clicks land within 2 px of the marked point; `crates/mara-visuals/tests/pointer.rs::an_own_picture_reaches_the_window_and_makes_way_again` covers the way to the window |
| Own picture as pointer on Wayland | not tested | the same code through winit |
| Look changes on hover, press, focus | works | `pointer-states`, `pointer-pressed`, `pointer-hover` |
| Full screen | works | watched on Windows 11 on January 1, 2027 with `crates/mara/examples/desktop_check`: by button and by key, also from a maximized window, and back to the same place; `crates/mara/examples/desktop_check/tests.rs::f11_and_esc_work_while_nothing_has_the_keyboard` covers the keys |
| Changes when the window is see-through | works | `crates/mara-visuals/tests/pointer.rs::a_see_through_window_keeps_its_alpha_while_things_change`; checked in memory, not on a desktop |
| Zoom of everything | works | `pointer-zoom` |
| Printing | missing | no call |
| Small window above other programs (picture in picture) | works | watched on Windows 11 on January 1, 2027 with `crates/mara/examples/desktop_check`; `crates/mara/src/context.rs::desk_window_handle_syncs_and_click_region_reports_bounds` covers only that a layer is asked for |
| Own title bar with system buttons, area to drag | works | watched on Windows 11 on January 1, 2027 with `crates/mara/examples/desktop_check`: moving, double click, snapping, the three buttons, all edges; the layouts of Windows open with Win+Z, but not yet by resting on the maximize button; `crates/mara-platform/src/titlebar.rs::titlebar_priority_is_maximize_then_interactive_then_drag` covers what lies where |
| Notifications, badge on the program icon | works | watched on Windows 11 on January 1, 2027 with `crates/mara/examples/desktop_check`: a click on the notification and on its button arrive, badge and progress come and go; `crates/mara-desktop/src/notify.rs::a_message_with_control_characters_still_makes_a_toast` covers only the text of a notification |
| Room for a keyboard on the screen | works | `system-keyboard-area`, `system-keyboard-area-125`, `crates/mara-widgets/tests/screen_keyboard.rs::a_field_under_the_keyboard_scrolls_above_it`, `crates/mara-widgets/tests/screen_keyboard.rs::a_dialog_is_centered_in_what_is_left`; with a made-up keyboard |
| The touch keyboard of Windows | not tested | only compiled; Linux programs are not told about one |
| Safe areas of the screen: notch, round corners | missing | `safe_area()` has room for them, but no system is asked |
