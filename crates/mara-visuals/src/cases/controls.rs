use crate::{Case, Limits, case};
use mara_testing::{Role, TestApp, role_name};
use mara_types::{
    Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, WindowEvent,
};
use mara_ui::prelude::*;
use mara_widgets::popover;
use mara_widgets::*;

const OWN: &str = "widgets have Mara's own look";

pub const CASES: &[Case] = &[
    case("controls-rtl-inputs", |cx| rtl_page(cx, Theme::light(), rtl_inputs), "")
        .size(380, 440)
        .prepare(rtl_search)
    .animation()
        .text()
        .own(OWN),
    case("controls-rtl-inputs-dark", |cx| rtl_page(cx, Theme::dark(), rtl_inputs), "")
        .size(380, 474)
        .scale(1.25)
        .prepare(rtl_choose)
    .animation()
        .text()
        .own(OWN),
    case("controls-rtl-values", |cx| rtl_page(cx, Theme::light(), rtl_values), "")
        .size(594, 450)
        .prepare(settle)
        .text()
        .own(OWN),
    case("controls-rtl-values-dark", |cx| rtl_page(cx, Theme::dark(), rtl_values), "")
        .size(594, 450)
        .scale(1.25)
        .prepare(settle)
        .text()
        .own(OWN),
    case("controls-rtl-navigation", |cx| rtl_page(cx, Theme::light(), rtl_navigation), "")
        .size(640, 366)
        .prepare(rtl_submenu)
        .text()
        .own(OWN),
    case("controls-rtl-navigation-dark", |cx| rtl_page(cx, Theme::dark(), rtl_navigation), "")
        .size(640, 366)
        .scale(1.25)
        .prepare(rtl_submenu)
        .text()
        .own(OWN),
    case("controls-rtl-overlays", |cx| rtl_page(cx, Theme::light(), rtl_overlays), "")
        .size(440, 290)
        .prepare(rtl_popover)
        .text()
        .own(OWN),
    case("controls-rtl-overlays-dark", |cx| rtl_page(cx, Theme::dark(), rtl_overlays), "")
        .size(440, 290)
        .scale(1.25)
        .prepare(rtl_popover)
        .text()
        .own(OWN),
    case("controls-rtl-dialog", |cx| rtl_page(cx, Theme::light(), rtl_dialog), "")
        .size(410, 260)
        .prepare(settle)
        .animation()
        .text()
        .own(OWN),
    case("controls-rtl-dialog-dark", |cx| rtl_page(cx, Theme::dark(), rtl_dialog), "")
        .size(410, 260)
        .scale(1.25)
        .prepare(settle)
        .animation()
        .text()
        .own(OWN),
    case("controls-button-states", button_states, "")
        .size(360, 200)
        .prepare(focus_first)
        .animation()
        .own(OWN),
    case("controls-button-states-dark", button_states_dark, "")
        .size(360, 200)
        .scale(1.25)
        .prepare(focus_first)
        .animation()
        .own(OWN),
    case("controls-button-hover", button_hover, "")
        .prepare(hover_save)
        .own(OWN),
    case("controls-button-pressed", button_hover, "")
        .prepare(press_save)
        .own(OWN),
    case("controls-toggles", toggles, "")
        .size(360, 180)
        .scale(1.25)
        .prepare(focus_second)
        .own(OWN),
    case("controls-toggles-dark", toggles_dark, "")
        .size(360, 180)
        .prepare(settle)
        .own(OWN),
    case("controls-slider", sliders, "")
        .scale(1.25)
        .prepare(focus_first)
        .own(OWN),
    case("controls-range-slider", range_sliders, "")
        .size(216, 152)
        .prepare(focus_first)
        .text()
        .own(OWN),
    case("controls-range-slider-dark", range_sliders_dark, "")
        .size(216, 152)
        .scale(1.25)
        .text()
        .own(OWN),
    case("controls-text-fields", fields, "")
        .size(280, 220)
        .prepare(focus_first)
        .animation()
        .own(OWN),
    case("controls-text-area", areas, "")
        .size(280, 300)
        .prepare(settle)
        .own(OWN),
    case("controls-area-resize", |cx| resize_areas(cx, Theme::light()), "")
        .size(320, 260)
        .prepare(resize_hover)
        .text()
        .own(OWN),
    case("controls-area-resize-dark", |cx| resize_areas(cx, Theme::dark()), "")
        .size(320, 260)
        .scale(1.25)
        .prepare(resize_focus_and_press)
        .text()
        .own(OWN),
    case("controls-highlight", highlighted, "")
        .size(280, 120)
        .scale(1.25)
        .prepare(settle)
        .own(OWN),
    case("controls-value-fields", value_fields_light, "")
        .size(576, 440)
        .prepare(open_date_calendar)
        .text()
        .own(OWN),
    case("controls-value-fields-dark", value_fields_dark, "")
        .size(576, 440)
        .scale(1.25)
        .prepare(open_date_calendar)
        .text()
        .own(OWN),
    case("controls-time-field", time_fields_light, "")
        .size(392, 342)
        .prepare(focus_and_hover_time)
        .animation()
        .text()
        .own(OWN),
    case("controls-time-field-pressed", time_fields_light, "")
        .size(392, 342)
        .prepare(press_time)
        .text()
        .own(OWN),
    case("controls-time-picker", time_fields_light, "")
        .size(392, 342)
        .prepare(open_time_picker)
        .text()
        .own(OWN),
    case("controls-time-picker-dark", time_fields_dark, "")
        .size(392, 342)
        .scale(1.25)
        .prepare(open_time_picker)
        .text()
        .own(OWN),
    case("controls-date-range", date_range_light, "")
        .size(300, 324)
        .text()
        .own(OWN),
    case("controls-date-range-preview-dark", date_range_dark, "")
        .size(300, 324)
        .scale(1.25)
        .prepare(preview_date_range)
        .text()
        .own(OWN),
    case("controls-select", selects, "")
        .size(280, 220)
        .prepare(open_select)
        .animation()
        .own(OWN),
    case("controls-combobox", comboboxes, "")
        .size(280, 200)
        .prepare(search_combobox)
        .animation()
        .own(OWN),
    case("controls-progress", progresses, "")
        .scale(1.25)
        .prepare(to_300)
        .animation()
        .own(OWN),
    case("controls-tabs", tab_bars, "")
        .size(280, 180)
        .prepare(focus_first)
        .own(OWN),
    case("controls-dialog", dialogs, "")
        .size(340, 220)
        .prepare(settle)
        .own(OWN),
    case("controls-popover", popovers, "")
        .prepare(click_open)
        .own(OWN),
    case("controls-menu", menus, "")
        .size(240, 200)
        .prepare(click_open)
        .own(OWN),
    case("controls-tooltip", tooltips, "")
        .scale(1.25)
        .prepare(hover_save_long)
        .own(OWN),
    case("controls-toast", toasting, "")
        .size(420, 220)
        .prepare(click_open)
        .own(OWN),
    case("controls-accordion", accordion, r#"
    <style>
      .h { height: 32px; padding: 0 10px; display: flex; align-items: center; justify-content: space-between;
           background: #e2e8f0; border-bottom: 1px solid #94a3b8 }
      .p { padding: 8px 10px; line-height: 20px; height: 56px }
    </style>
    <div style="margin: 12px; width: 200px; border: 1px solid #94a3b8; border-radius: 8px; overflow: hidden">
      <div class="h"><span>Shipping</span><span>+</span></div>
      <div class="h"><span>Payment</span><span>-</span></div>
      <div class="p">Card ending in 4242<br>Expires 08 / 29</div>
      <div class="h" style="border: 0"><span>Review</span><span>+</span></div>
    </div>
"#)
    .size(240, 200)
    .text()
    .prepare(open_payment),
    case("controls-table", table, r#"
    <style>
      .r { display: flex; height: 24px; align-items: center; border-bottom: 1px solid #cbd5e1 }
      .r span:first-child { width: 120px; padding-left: 8px }
      .r span:last-child { width: 80px; text-align: right; padding-right: 8px }
    </style>
    <div style="margin: 12px; width: 200px">
      <div class="r" style="background: #1e293b; color: white"><span>Name</span><span>Size v</span></div>
      <div style="height: 100px; overflow: hidden; position: relative">
        <div style="position: absolute; top: -30px; width: 200px">
          <div class="r"><span>golf.rs</span><span>912</span></div>
          <div class="r"><span>bravo.md</span><span>640</span></div>
          <div class="r"><span>echo.png</span><span>512</span></div>
          <div class="r"><span>alpha.txt</span><span>300</span></div>
          <div class="r"><span>foxtrot.py</span><span>128</span></div>
          <div class="r"><span>delta.js</span><span>77</span></div>
          <div class="r"><span>charlie.c</span><span>9</span></div>
        </div>
      </div>
    </div>
"#)
    .loosen(
        Limits {
            off_pixels: 0.005,
            mean: 0.65,
        },
        "right aligned text: same places at 8x, only the color fringes of the two text rasterizers \
         differ in phase",
    )
    .prepare(sort_and_scroll),
    case("controls-tree", tree, r#"
    <style> .r { height: 22px; line-height: 22px; white-space: pre } </style>
    <div style="padding: 12px">
      <div class="r">v src</div>
      <div class="r" style="padding-left: 16px">v cases</div>
      <div class="r" style="padding-left: 32px; background: #bfdbfe">boxes.rs</div>
      <div class="r" style="padding-left: 32px">text.rs</div>
      <div class="r" style="padding-left: 16px">lib.rs</div>
      <div class="r">&gt; tests</div>
    </div>
"#)
    .text()
    .prepare(open_cases_folder),
    case("controls-list-box", list_box, r#"
    <style> .r { height: 24px; line-height: 24px; padding-left: 8px } .s { background: #2563eb; color: white } </style>
    <div style="margin: 16px; width: 160px; border: 1px solid #64748b; border-radius: 6px; overflow: hidden">
      <div class="r">Apple</div><div class="r s">Banana</div><div class="r">Cherry</div>
      <div class="r s">Damson</div><div class="r">Elder</div>
    </div>
"#)
    .text()
    .prepare(choose_two),
    case("controls-split", split, r#"
    <div style="display: flex; width: 240px; height: 160px">
      <div style="width: 150px; background: #dbeafe"></div>
      <div style="width: 6px; background: #475569"></div>
      <div style="flex: 1; display: flex; flex-direction: column">
        <div style="height: 60px; background: #dcfce7"></div>
        <div style="height: 6px; background: #475569"></div>
        <div style="flex: 1; background: #fef3c7"></div>
      </div>
    </div>
"#)
    .scale(1.25)
    .prepare(drag_dividers),
    case("controls-drag-sort", reordering, "")
        .prepare(lift_a_row)
        .animation()
        .own(OWN),
    case("controls-file-field", file_field, r#"
    <div style="margin: 20px; display: flex; align-items: center; gap: 10px">
      <div style="height: 30px; padding: 0 12px; line-height: 20px; display: flex; align-items: center; border: 1px solid #64748b; border-radius: 6px; background: #f1f5f9">Choose file</div>
      <span style="line-height: 20px">report.pdf</span>
    </div>
"#)
    .size(240, 80)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.01,
            mean: 0.65,
        },
        "same places at 7x: text color fringes and the coverage of the 1 px round corners differ",
    ),
];

fn settle(app: &mut TestApp) {
    app.advance(600);
}

fn to_300(app: &mut TestApp) {
    app.advance(300);
}

fn focus_first(app: &mut TestApp) {
    app.key("Tab");
    app.advance(400);
}

fn focus_second(app: &mut TestApp) {
    app.key("Tab");
    app.key("Tab");
    app.advance(600);
}

fn hover_save(app: &mut TestApp) {
    app.move_to(50.0, 36.0);
    app.advance(600);
}

fn hover_save_long(app: &mut TestApp) {
    app.move_to(50.0, 36.0);
    app.advance(1500);
}

fn pointer(app: &mut TestApp, kind: PointerEventKind, x: f32, y: f32) {
    app.window_event(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        kind,
        PointerType::Mouse,
        Point::new(x, y),
        Modifiers::default(),
    )));
}

fn press(app: &mut TestApp, x: f32, y: f32) {
    pointer(app, PointerEventKind::Move, x, y);
    pointer(app, PointerEventKind::Down(PointerButton::Primary), x, y);
}

fn press_save(app: &mut TestApp) {
    press(app, 50.0, 36.0);
    app.advance(600);
}

fn click_open(app: &mut TestApp) {
    app.click_at(50.0, 36.0);
    app.advance(800);
}

/// Buttons in all variants, disabled, loading, and links.
fn buttons() -> Element {
    let line = || row().gap(8.0).align(Align::Center);
    column()
        .padding(16.0)
        .gap(10.0)
        .child(
            line()
                .child(button("Save").primary())
                .child(button("Open"))
                .child(button("Ghost").ghost())
                .child(button("Delete").danger()),
        )
        .child(
            line()
                .child(button("Save").primary().disabled(true))
                .child(button("Open").disabled(true))
                .child(button("Ghost").ghost().disabled(true))
                .child(button("Delete").danger().disabled(true)),
        )
        .child(
            line()
                .child(button("Small").small())
                .child(button("Large").large().primary())
                .child(button("Wait").loading(|| true)),
        )
        .child(
            line()
                .child(link("A link"))
                .child(button("Add").icon(icons::PLUS))
                .child(icon_button(icons::TRASH, "Delete")),
        )
}

fn button_states(cx: Scope) -> Element {
    let theme = cx.signal(Theme::light());
    themed(theme, |_| buttons())
}

fn button_states_dark(cx: Scope) -> Element {
    let theme = cx.signal(Theme::dark());
    themed(theme, |_| {
        buttons()
            .width(360.0)
            .height(200.0)
            .bg(Theme::dark().colors.canvas)
    })
}

fn button_hover(_: Scope) -> Element {
    column()
        .padding(20.0)
        .gap(16.0)
        .align(Align::Start)
        .child(button("Save changes").primary())
        .child(button("Save changes").primary())
}

fn toggle_page(cx: Scope) -> Element {
    let on = cx.signal(true);
    let off = cx.signal(false);
    let plan = cx.signal(1_usize);
    column()
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .gap(16.0)
                .child(checkbox(on).label("On"))
                .child(checkbox(off).label("Off"))
                .child(checkbox(off).mixed(|| true).label("Some"))
                .child(checkbox(on).label("Locked").disabled(true)),
        )
        .child(
            row()
                .gap(16.0)
                .child(switch(on).label("Wifi"))
                .child(switch(off).label("Sound"))
                .child(switch(on).label("Locked").disabled(true)),
        )
        .child(radio_group(plan, ["Free", "Team", "Business"]))
}

fn toggles(cx: Scope) -> Element {
    let theme = cx.signal(Theme::light());
    themed(theme, toggle_page)
}

fn toggles_dark(cx: Scope) -> Element {
    let theme = cx.signal(Theme::dark());
    themed(theme, |cx| {
        toggle_page(cx)
            .width(360.0)
            .height(180.0)
            .bg(Theme::dark().colors.canvas)
    })
}

fn value_fields_light(cx: Scope) -> Element {
    themed(cx.signal(Theme::light()), value_fields)
}

fn value_fields_dark(cx: Scope) -> Element {
    themed(cx.signal(Theme::dark()), value_fields)
}

fn value_fields(cx: Scope) -> Element {
    let today = Date::new(2026, 12, 15).expect("a valid date");
    let date = cx.signal(Date::new(2026, 12, 24));
    let color = cx.signal(Color::hex(0x3465d9).with_alpha(0.65));
    row()
        .width(576.0)
        .height(440.0)
        .align(Align::Start)
        .padding(16.0)
        .gap(16.0)
        .bg(use_theme().with(|theme| theme.colors.canvas))
        .child(
            column()
                .width(274.0)
                .gap(10.0)
                .child(
                    row()
                        .gap(10.0)
                        .child(
                            number_field(cx.signal(24.5))
                                .range(0.0, 100.0)
                                .step(0.5)
                                .unit("px")
                                .width(132.0)
                                .aria_label("Width"),
                        )
                        .child(
                            number_field(cx.signal(12.0))
                                .unit("ms")
                                .width(132.0)
                                .aria_label("Delay")
                                .disabled(true),
                        ),
                )
                .child(
                    date_field(date)
                        .width(274.0)
                        .today(today)
                        .blocked(|day| day.weekday() == Weekday::Sunday),
                ),
        )
        .child(color_picker(color).swatches([
            Color::hex(0x3465d9),
            Color::hex(0xc93737),
            Color::hex(0x1a7c44),
            Color::WHITE,
            Color::BLACK,
        ]))
}

fn open_date_calendar(app: &mut TestApp) {
    app.click(role_name(Role::Button, "Open calendar"));
    app.advance(600);
    app.key("Right");
    app.advance(600);
}

fn time_fields_light(cx: Scope) -> Element {
    themed(cx.signal(Theme::light()), time_fields)
}

fn time_fields_dark(cx: Scope) -> Element {
    themed(cx.signal(Theme::dark()), time_fields)
}

fn time_fields(cx: Scope) -> Element {
    let palette = use_theme().with(|theme| theme.colors);
    let labeled = |name, field: TimeField| {
        column()
            .gap(6.0)
            .child(text(name))
            .child(field.width(164.0).aria_label(name))
    };
    row()
        .width(392.0)
        .height(342.0)
        .padding(24.0)
        .gap(16.0)
        .align(Align::Start)
        .bg(palette.canvas)
        .color(palette.text)
        .child(labeled(
            "Start",
            time_field(cx.signal(Time::new(17, 15, 0))).step(15 * 60),
        ))
        .child(
            column()
                .gap(16.0)
                .child(labeled(
                    "End",
                    time_field(cx.signal(Time::new(18, 30, 45)))
                        .format(TimeFormat::Hour12)
                        .seconds(true),
                ))
                .child(labeled(
                    "Reminder",
                    time_field(cx.signal(None)).disabled(true),
                )),
        )
}

fn focus_and_hover_time(app: &mut TestApp) {
    app.key("Tab");
    let buttons = app.find_all(role_name(Role::Button, "Open time picker"));
    if let Some(bounds) = buttons.get(1).and_then(|id| app.ui().bounds(*id)) {
        app.move_to(
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
        );
    }
    settle(app);
}

fn press_time(app: &mut TestApp) {
    let buttons = app.find_all(role_name(Role::Button, "Open time picker"));
    if let Some(bounds) = buttons.first().and_then(|id| app.ui().bounds(*id)) {
        press(
            app,
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
        );
    }
    settle(app);
}

fn open_time_picker(app: &mut TestApp) {
    app.key("Tab");
    app.key("Alt+Down");
    settle(app);
    app.key("Down");
    settle(app);
}

fn december(day: u8) -> Date {
    Date::new(2026, 12, day).expect("a valid day")
}

fn date_range_light(cx: Scope) -> Element {
    themed(cx.signal(Theme::light()), move |cx| {
        range_month(cx, Some(DateRange::new(december(6), december(13))))
    })
}

fn date_range_dark(cx: Scope) -> Element {
    themed(cx.signal(Theme::dark()), |cx| range_month(cx, None))
}

fn range_month(cx: Scope, initial: Option<DateRange>) -> Element {
    column()
        .width(300.0)
        .height(324.0)
        .padding(24.0)
        .bg(use_theme().with(|theme| theme.colors.canvas))
        .child(
            date_range(cx.signal(initial))
                .today(december(15))
                .min_days(3)
                .max_days(10)
                .blocked(|day| day.weekday() == Weekday::Sunday),
        )
}

fn preview_date_range(app: &mut TestApp) {
    app.click(role_name(Role::Cell, "Friday, 11 December 2026"));
    app.hover(role_name(
        Role::Cell,
        "Sunday, 20 December 2026, unavailable",
    ));
    settle(app);
}

fn sliders(cx: Scope) -> Element {
    let a = cx.signal(0.62_f32);
    let b = cx.signal(0.0_f32);
    let c = cx.signal(100.0_f32);
    column()
        .padding(24.0)
        .gap(20.0)
        .child(slider(a).width(190.0))
        .child(slider(b).width(150.0))
        .child(slider(c).range(0.0, 100.0).step(5.0).width(120.0))
        .child(slider(a).width(190.0).disabled(true))
}

fn range_sliders(cx: Scope) -> Element {
    let from = cx.signal(25.0);
    let to = cx.signal(75.0);
    let level = cx.signal(60.0);
    row()
        .width(216.0)
        .height(152.0)
        .bg(use_theme().with(|theme| theme.colors.canvas))
        .padding((16.0, 12.0))
        .gap(27.0)
        .child(
            column()
                .padding_top(34.0)
                .gap(38.0)
                .child(
                    range_slider(from, to)
                        .range(0.0, 100.0)
                        .step(5.0)
                        .labeled_marks([(0.0, "0"), (50.0, "50"), (100.0, "100")])
                        .bubble()
                        .width(140.0),
                )
                .child(
                    range_slider(from, to)
                        .range(0.0, 100.0)
                        .width(140.0)
                        .disabled(true),
                ),
        )
        .child(slider(level).range(0.0, 100.0).vertical().height(120.0))
}

fn range_sliders_dark(cx: Scope) -> Element {
    let theme = cx.signal(Theme::dark());
    themed(theme, range_sliders)
}

fn fields(cx: Scope) -> Element {
    let name = cx.signal(String::from("Ada Lovelace"));
    let empty = cx.signal(String::new());
    let secret = cx.signal(String::from("hunter22"));
    let search = cx.signal(String::new());
    let bad = cx.signal(String::from("not-an-email"));
    column()
        .padding(16.0)
        .gap(8.0)
        .child(text_input(name))
        .child(text_input(empty).placeholder("Required"))
        .child(text_input(secret).password())
        .child(
            text_input(search)
                .placeholder("Search")
                .prefix(
                    svg_path(icons::SEARCH)
                        .view_box(0.0, 0.0, 16.0, 16.0)
                        .size(14.0),
                )
                .suffix(kbd("Ctrl K")),
        )
        .child(text_input(bad).invalid(|| true))
}

fn areas(cx: Scope) -> Element {
    let fixed = cx.signal(String::from(
        "Several lines of text\nwith a second one, and a third that is long enough to wrap by itself.",
    ));
    let grown = cx.signal(String::from("one\ntwo\nthree\nfour\nfive"));
    let empty = cx.signal(String::new());
    column()
        .padding(16.0)
        .gap(10.0)
        .child(text_area(fixed).rows(3, 3))
        .child(text_area(grown).rows(1, 8))
        .child(text_area(empty).rows(1, 8).placeholder("Grows as you type"))
}

fn resize_areas(cx: Scope, theme: Theme) -> Element {
    let canvas = theme.colors.canvas;
    themed(cx.signal(theme), move |cx| {
        let notes = cx.signal(String::from("Field notes\nFollow the trail to the bridge"));
        let rtl = cx.signal(String::from("הערות\nכאן מתחיל השביל"));
        let closed = cx.signal(String::from("Archived notes"));
        column()
            .bg(canvas)
            .padding(16.0)
            .gap(12.0)
            .child(text_area(notes).rows(2, 4).resizable(AreaResize::Both))
            .child(
                column()
                    .direction(Direction::RightToLeft)
                    .child(text_area(rtl).rows(2, 4).resizable(AreaResize::Height)),
            )
            .child(
                text_area(closed)
                    .rows(2, 4)
                    .resizable(AreaResize::Height)
                    .disabled(true),
            )
    })
}

fn resize_hover(app: &mut TestApp) {
    let grips = app.find_all(mara_testing::role(Role::Separator));
    let grip = app.ui().bounds(grips[0]).expect("first grip bounds");
    app.move_to(grip.x + 8.0, grip.y + 8.0);
    settle(app);
}

fn resize_focus_and_press(app: &mut TestApp) {
    app.key("Tab");
    app.key("Tab");
    app.key("Down");
    let grips = app.find_all(mara_testing::role(Role::Separator));
    let rtl = app.ui().bounds(grips[1]).expect("RTL grip bounds");
    app.touch_down(1, rtl.x + 8.0, rtl.y + 8.0);
    app.touch_move(1, rtl.x + 8.0, rtl.y + 20.0);
    settle(app);
}

fn highlighted(cx: Scope) -> Element {
    let value = cx.signal(String::from("Hello @maria, see #mara for TODO items"));
    column()
        .padding(16.0)
        .child(text_area(value).rows(2, 2).highlight(|paragraph| {
            let mut spans = Vec::new();
            let mut start = 0;
            for word in paragraph.split(' ') {
                let range = start..start + word.len();
                start = range.end + 1;
                let style = if word.starts_with('@') {
                    SpanStyle {
                        color: Some(Color::hex(0x2563eb)),
                        weight: Some(700),
                        ..SpanStyle::default()
                    }
                } else if word.starts_with('#') {
                    SpanStyle {
                        color: Some(Color::hex(0x16a34a)),
                        italic: Some(true),
                        ..SpanStyle::default()
                    }
                } else if word == "TODO" {
                    SpanStyle {
                        background: Some(Color::hex(0xfde047)),
                        underline: Some(true),
                        ..SpanStyle::default()
                    }
                } else {
                    continue;
                };
                spans.push(mara_widgets::Span { range, style });
            }
            spans
        }))
}

fn selects(cx: Scope) -> Element {
    let chosen = cx.signal(1_usize);
    column().padding(16.0).align(Align::Start).child(select(
        chosen,
        ["Berlin", "Lisbon", "Tokyo", "Toronto", "Zurich"],
    ))
}

fn open_select(app: &mut TestApp) {
    app.click_at(60.0, 32.0);
    app.advance(800);
}

fn comboboxes(cx: Scope) -> Element {
    let city = cx.signal(String::new());
    column().padding(16.0).align(Align::Start).child(
        combobox(city, ["Berlin", "Lisbon", "Tokyo", "Toronto", "Zurich"]).placeholder("City"),
    )
}

fn search_combobox(app: &mut TestApp) {
    app.click_at(40.0, 32.0);
    app.type_text("to");
    app.advance(800);
}

fn progresses(cx: Scope) -> Element {
    let part = cx.signal(0.33_f32);
    column()
        .padding(20.0)
        .gap(16.0)
        .child(progress(part))
        .child(progress(cx.signal(1.0_f32)))
        .child(progress(cx.signal(0.0_f32)))
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(spinner().size(24.0))
                .child(badge("Neutral"))
                .child(badge("Done").tone(Tone::Success)),
        )
}

fn tab_bars(cx: Scope) -> Element {
    let tab = cx.signal(1_usize);
    let range = cx.signal(2_usize);
    column()
        .padding(16.0)
        .gap(16.0)
        .child(
            tabs(tab)
                .tab("General", |_| text("General settings"))
                .tab("Privacy", |_| text("Privacy settings"))
                .tab("About", |_| text("About this program")),
        )
        .child(segmented(range, ["Day", "Week", "Month"]))
}

fn dialogs(cx: Scope) -> Element {
    let open = cx.signal(true);
    column()
        .padding(16.0)
        .child(text("Behind the dialog"))
        .child(
            dialog(open, "Rename file")
                .description("The new name is used everywhere.")
                .width(290.0)
                .actions(|_| {
                    row()
                        .gap(8.0)
                        .child(button("Cancel"))
                        .child(button("Rename").primary())
                }),
        )
}

fn popovers(cx: Scope) -> Element {
    let open = cx.signal(false);
    column().padding(20.0).align(Align::Start).child(
        button("Share link")
            .on_click(move || open.set(true))
            .into_element()
            .child(popover(open, |_| {
                column()
                    .gap(8.0)
                    .child(text("Anyone with the link"))
                    .child(button("Copy").primary())
            })),
    )
}

fn menus(_: Scope) -> Element {
    column().padding(20.0).align(Align::Start).child(
        menu(button("File menu"))
            .item(menu_item("New").shortcut("Ctrl+N"))
            .item(menu_item("Autosave").checked(|| true))
            .item(menu_item("Print").disabled(true))
            .separator()
            .item(menu_item("Delete").icon(icons::TRASH).danger()),
    )
}

fn tooltips(_: Scope) -> Element {
    column()
        .padding(20.0)
        .align(Align::Start)
        .child(button("Save changes").tooltip(tooltip_with_keys("Save now", "Ctrl+S")))
}

fn toasting(cx: Scope) -> Element {
    let toasts = Toasts::new(cx);
    column()
        .width(420.0)
        .height(220.0)
        .padding(20.0)
        .align(Align::Start)
        .child(button("Upload").on_click(move || {
            toasts.show(
                toast("Upload finished")
                    .description("report.pdf is in your files")
                    .success()
                    .persistent(),
            );
        }))
        .child(toaster(toasts))
}

fn accordion(cx: Scope) -> Element {
    let open = cx.signal(0_usize);
    let line = Color::hex(0x94a3b8);
    let section = move |index: usize, title: &'static str, last: bool| {
        column()
            .child(
                row()
                    .height(32.0)
                    .padding((0.0, 10.0))
                    .align(Align::Center)
                    .justify(Justify::SpaceBetween)
                    .bg(Color::hex(0xe2e8f0))
                    .border_bottom(if last { 0.0 } else { 1.0 }, line)
                    .on_click(move || open.set(index))
                    .child(text(title))
                    .child(text_rx(move || if open.get() == index { "-" } else { "+" })),
            )
            .child(show(
                move || open.get() == index,
                move |_| {
                    column()
                        .padding((8.0, 10.0))
                        .height(56.0)
                        .child(text("Card ending in 4242").line_height(LineHeight::Px(20.0)))
                        .child(text("Expires 08 / 29").line_height(LineHeight::Px(20.0)))
                },
            ))
    };
    column().padding(12.0).align(Align::Start).child(
        column()
            .width(200.0)
            .border(1.0, line)
            .radius(8.0)
            .overflow(Overflow::Hidden)
            .child(section(0, "Shipping", false))
            .child(section(1, "Payment", false))
            .child(section(2, "Review", true)),
    )
}

fn open_payment(app: &mut TestApp) {
    app.click("Payment");
    app.advance(300);
}

fn cells(left: impl Into<SharedStr>, right: impl Into<SharedStr>) -> Element {
    row()
        .height(24.0)
        .shrink(0.0)
        .align(Align::Center)
        .border_bottom(1.0, Color::hex(0xcbd5e1))
        .child(text(left).width(120.0).padding_left(8.0))
        .child(
            text(right)
                .width(80.0)
                .padding_right(8.0)
                .text_align(TextAlign::Right),
        )
}

fn table(cx: Scope) -> Element {
    let by_size = cx.signal(false);
    let files = cx.signal(vec![
        ("alpha.txt", 300_u32),
        ("bravo.md", 640),
        ("charlie.c", 9),
        ("delta.js", 77),
        ("echo.png", 512),
        ("foxtrot.py", 128),
        ("golf.rs", 912),
    ]);
    column().padding(12.0).align(Align::Start).child(
        column()
            .width(200.0)
            .child(
                cells("Name", "Size v")
                    .bg(Color::hex(0x1e293b))
                    .color(Color::WHITE)
                    .on_click(move || {
                        if !by_size.get_untracked() {
                            by_size.set(true);
                            files.update(|f| f.sort_by_key(|a| std::cmp::Reverse(a.1)));
                        }
                    }),
            )
            .child(
                column()
                    .height(100.0)
                    .overflow_y(Overflow::Scroll)
                    .scrollbar(false)
                    .test_id("body")
                    .child(each(
                        files,
                        |f| f.0,
                        |_, f| {
                            let (name, size) = f.get_untracked();
                            cells(name, size.to_string())
                        },
                    )),
            ),
    )
}

fn sort_and_scroll(app: &mut TestApp) {
    app.click("Size v");
    app.scroll(mara_testing::test_id("body"), -30.0);
    app.advance(1500);
}

fn tree(cx: Scope) -> Element {
    let src = cx.signal(true);
    let folder = cx.signal(false);
    let chosen = cx.signal("");
    let leaf_row = move |name: &'static str, depth: f32| {
        text(name)
            .height(22.0)
            .line_height(LineHeight::Px(22.0))
            .padding_left(16.0 * depth)
            .bg_rx(move || {
                if chosen.get() == name {
                    Color::hex(0xbfdbfe)
                } else {
                    Color::TRANSPARENT
                }
            })
            .on_click(move || chosen.set(name))
    };
    let folder_row = move |name: &'static str, depth: f32, open: Signal<bool>| {
        text_rx(move || format!("{} {name}", if open.get() { "v" } else { ">" }))
            .height(22.0)
            .line_height(LineHeight::Px(22.0))
            .padding_left(16.0 * depth)
            .on_click(move || open.update(|o| *o = !*o))
    };
    let tests = cx.signal(false);
    column()
        .padding(12.0)
        .width(240.0)
        .child(folder_row("src", 0.0, src))
        .child(show(src, move |_| {
            column()
                .child(folder_row("cases", 1.0, folder))
                .child(show(folder, move |_| {
                    column()
                        .child(leaf_row("boxes.rs", 2.0))
                        .child(leaf_row("text.rs", 2.0))
                }))
                .child(leaf_row("lib.rs", 1.0))
        }))
        .child(folder_row("tests", 0.0, tests))
}

fn open_cases_folder(app: &mut TestApp) {
    app.click("> cases");
    app.click("boxes.rs");
    app.move_to(230.0, 150.0);
    app.advance(300);
}

fn list_box(cx: Scope) -> Element {
    let chosen = cx.signal(Vec::<usize>::new());
    column().padding(16.0).align(Align::Start).child(
        column()
            .width(160.0)
            .border(1.0, Color::hex(0x64748b))
            .radius(6.0)
            .overflow(Overflow::Hidden)
            .children(
                ["Apple", "Banana", "Cherry", "Damson", "Elder"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let on = move || chosen.with(|c| c.contains(&i));
                        text(name)
                            .height(24.0)
                            .line_height(LineHeight::Px(24.0))
                            .padding_left(8.0)
                            .bg_rx(move || {
                                if on() {
                                    Color::hex(0x2563eb)
                                } else {
                                    Color::TRANSPARENT
                                }
                            })
                            .color_rx(move || if on() { Color::WHITE } else { Color::BLACK })
                            .on_click(move || chosen.update(|c| c.push(i)))
                    }),
            ),
    )
}

fn choose_two(app: &mut TestApp) {
    app.click("Banana");
    app.click("Damson");
    app.move_to(230.0, 150.0);
    app.advance(300);
}

fn split(cx: Scope) -> Element {
    let across = cx.signal(90.0_f32);
    let down = cx.signal(100.0_f32);
    let held = cx.signal(0_u8);
    let grip = move |which: u8| {
        column()
            .shrink(0.0)
            .bg(Color::hex(0x475569))
            .cursor(if which == 1 {
                CursorIcon::ColResize
            } else {
                CursorIcon::RowResize
            })
            .on_pointer_down(move |e| {
                e.capture_pointer();
                held.set(which);
            })
            .on_pointer_move(move |e| match held.get_untracked() {
                1 if which == 1 => _ = across.set(e.position().x - 3.0),
                2 if which == 2 => _ = down.set(e.position().y - 3.0),
                _ => {}
            })
            .on_pointer_up(move |_| held.set(0))
    };
    row()
        .width(240.0)
        .height(160.0)
        .child(
            column()
                .shrink(0.0)
                .width_rx(move || across.get())
                .bg(Color::hex(0xdbeafe)),
        )
        .child(grip(1).width(6.0))
        .child(
            column()
                .grow(1.0)
                .child(
                    column()
                        .shrink(0.0)
                        .height_rx(move || down.get())
                        .bg(Color::hex(0xdcfce7)),
                )
                .child(grip(2).height(6.0))
                .child(column().grow(1.0).bg(Color::hex(0xfef3c7))),
        )
}

fn drag_dividers(app: &mut TestApp) {
    app.drag((93.0, 80.0), (153.0, 80.0));
    app.drag((200.0, 103.0), (200.0, 63.0));
    app.move_to(20.0, 20.0);
    app.advance(300);
}

fn reordering(cx: Scope) -> Element {
    let order = cx.signal(vec![1_u32, 2, 3, 4]);
    let reorder = Reorder::new(cx, order).on_move(move |m: Move<u32>| {
        order.update(|o| {
            o.retain(|&k| k != m.key);
            let at = o
                .iter()
                .position(|&k| Some(k) == m.before)
                .unwrap_or(o.len());
            o.insert(at, m.key);
        });
    });
    let rows = reorder.clone();
    let list = column().width(180.0).child(each(
        order,
        |&k| k,
        move |cx, item| {
            let k = item.get_untracked();
            let line = row()
                .height(30.0)
                .padding_x(10.0)
                .align(Align::Center)
                .border_bottom(1.0, Color::hex(0xcbd5e1))
                .child(text(format!("Task {k}")));
            rows.item(cx, k, line, move |_| {
                column()
                    .padding((6.0, 10.0))
                    .radius(6.0)
                    .bg(Color::hex(0x1e293b))
                    .color(Color::WHITE)
                    .child(text(format!("Moving task {k}")))
            })
        },
    ));
    column()
        .padding(20.0)
        .align(Align::Start)
        .child(reorder.area(list))
}

fn lift_a_row(app: &mut TestApp) {
    press(app, 60.0, 35.0);
    pointer(app, PointerEventKind::Move, 70.0, 75.0);
    pointer(app, PointerEventKind::Move, 80.0, 112.0);
    app.advance(600);
}

fn file_field(cx: Scope) -> Element {
    let name = cx.signal(String::from("report.pdf"));
    column().padding(20.0).child(
        row()
            .gap(10.0)
            .align(Align::Center)
            .child(
                row()
                    .height(30.0)
                    .padding_x(12.0)
                    .align(Align::Center)
                    .border(1.0, Color::hex(0x64748b))
                    .radius(6.0)
                    .bg(Color::hex(0xf1f5f9))
                    .child(text("Choose file").line_height(LineHeight::Px(20.0))),
            )
            .child(text_rx(move || name.get()).line_height(LineHeight::Px(20.0))),
    )
}

fn rtl_page(cx: Scope, theme: Theme, view: fn(Scope) -> Element) -> Element {
    column()
        .direction(Direction::RightToLeft)
        .child(themed(cx.signal(theme), move |cx| {
            column().padding(18.0).child(view(cx))
        }))
}

fn rtl_inputs(cx: Scope) -> Element {
    let value = cx.signal("ירושלים".to_owned());
    let prefix = svg_path(icons::SEARCH)
        .view_box(0.0, 0.0, 16.0, 16.0)
        .size(16.0);
    let cities = ["ירושלים", "חיפה", "תל אביב"];
    column()
        .gap(9.0)
        .child(
            text_input(value).aria_label("חיפוש").prefix(prefix).suffix(
                icon_button(icons::CLOSE, "ניקוי")
                    .ghost()
                    .small()
                    .on_click(move || value.set(String::new())),
            ),
        )
        .child(
            text_area(cx.signal(String::new()))
                .rows(2, 2)
                .placeholder("הערות נוספות"),
        )
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(checkbox(cx.signal(true)).label("הצגה"))
                .child(switch(cx.signal(true)).label("מעקב"))
                .child(radio_group(cx.signal(1), ["רגיל", "מתקדם"])),
        )
        .child(progress(|| 0.34))
        .child(slider(cx.signal(28.0)).range(0.0, 100.0))
        .child(range_slider(cx.signal(22.0), cx.signal(64.0)).range(0.0, 100.0))
        .child(
            tabs(cx.signal(1))
                .tab("פרטים", |_| text("פרטי העיר"))
                .tab("מפה", |_| text("מפת העיר")),
        )
        .child(segmented(cx.signal(1), ["יום", "שבוע", "חודש"]))
        .child(
            row()
                .gap(12.0)
                .child(select(cx.signal(0), cities).aria_label("עיר"))
                .child(
                    combobox(cx.signal(String::new()), cities)
                        .aria_label("בחירת עיר")
                        .placeholder("בחירת עיר")
                        .width(166.0),
                ),
        )
}

fn rtl_search(app: &mut TestApp) {
    app.click(role_name(Role::TextInput, "חיפוש"));
    app.key("Home");
    app.key("Shift+Left");
    app.advance(1500);
}

fn rtl_choose(app: &mut TestApp) {
    app.click(role_name(Role::TextInput, "בחירת עיר"));
    app.type_text("ח");
    app.advance(1500);
}

fn rtl_values(cx: Scope) -> Element {
    let month = december(15);
    let range = DateRange::new(december(7), december(17));
    let names = CalendarNames {
        months: [
            "ינואר",
            "פברואר",
            "מרץ",
            "אפריל",
            "מאי",
            "יוני",
            "יולי",
            "אוגוסט",
            "ספטמבר",
            "אוקטובר",
            "נובמבר",
            "דצמבר",
        ]
        .map(SharedStr::from_static),
        weekdays_short: ["ב׳", "ג׳", "ד׳", "ה׳", "ו׳", "ש׳", "א׳"].map(SharedStr::from_static),
        previous_month: "החודש הקודם".into(),
        next_month: "החודש הבא".into(),
        ..CalendarNames::default()
    };
    row()
        .align(Align::Start)
        .gap(18.0)
        .child(
            column()
                .width(270.0)
                .gap(9.0)
                .child(number_field(cx.signal(24.5)).step(0.5).unit("פיקסלים"))
                .child(time_field(cx.signal(Time::new(13, 30, 0))))
                .child(
                    date_field(cx.signal(None))
                        .today(month)
                        .names(names.clone()),
                )
                .child(
                    calendar_range(cx.signal(Some(range)))
                        .today(month)
                        .names(names),
                ),
        )
        .child(
            column()
                .width(270.0)
                .gap(12.0)
                .child(text("בחירת צבע").bold())
                .child(
                    color_picker(cx.signal(Color::hex(0x3465d9).with_alpha(0.62))).swatches([
                        Color::hex(0x3465d9),
                        Color::hex(0xa85264),
                        Color::hex(0x339370),
                        Color::BLACK,
                    ]),
                ),
        )
}

fn rtl_navigation(cx: Scope) -> Element {
    let data = tree_data(cx, |name: &&str| *name);
    data.add(None, "מסמכים");
    data.add(Some(&"מסמכים"), "דוחות");
    data.add(Some(&"מסמכים"), "ארכיון");
    data.add_later(None, "תמונות");
    data.open(&"מסמכים");
    let files = cx.list_signal(vec![("תקציב", 128), ("סיכום", 56), ("תוכנית", 84)]);
    column()
        .gap(12.0)
        .child(
            menu_bar()
                .menu(
                    "קובץ",
                    menu_items()
                        .item(
                            menu_item("שיתוף").submenu(
                                menu_items()
                                    .item(menu_item("העתקת קישור"))
                                    .item(menu_item("שליחה")),
                            ),
                        )
                        .item(menu_item("שמירה").shortcut("Ctrl+S")),
                )
                .menu("עריכה", menu_items().item(menu_item("העתקה"))),
        )
        .child(
            split_row()
                .height(150.0)
                .margin_top(62.0)
                .pane(
                    pane(mara_widgets::tree(data, |name| (*name).to_owned()).guides(true))
                        .size(200.0),
                )
                .pane(pane(
                    mara_widgets::table(files, |file| file.0)
                        .column(table_column("שם", |_, file: Signal<(&str, i32)>| {
                            text_rx(move || file.with(|f| f.0))
                        }))
                        .column(
                            table_column("גודל", |_, file: Signal<(&str, i32)>| {
                                text_rx(move || file.with(|f| f.1.to_string()))
                            })
                            .width(92.0)
                            .sortable(true),
                        )
                        .frozen(1),
                )),
        )
        .child(mara_widgets::section("מידע נוסף", |_| {
            text("קבצים שמורים")
        }))
}

fn rtl_submenu(app: &mut TestApp) {
    app.key("Tab");
    app.key("Down");
    app.key("Left");
    app.advance(1500);
}

fn rtl_overlays(cx: Scope) -> Element {
    let open = cx.signal(false);
    let toasts = Toasts::new(cx);
    toasts.show(
        toast("הקובץ נשמר")
            .description("אפשר להמשיך לערוך")
            .success()
            .persistent(),
    );
    column()
        .align(Align::Start)
        .child(
            button("שיתוף")
                .icon(icons::ARROW_RIGHT)
                .on_click(move || open.set(true))
                .into_element()
                .child(popover(open, |_| {
                    column()
                        .gap(8.0)
                        .child(text("כל מי שיש לו קישור"))
                        .child(button("העתקה"))
                })),
        )
        .child(toaster(toasts))
}

fn rtl_popover(app: &mut TestApp) {
    app.click("שיתוף");
    app.advance(1500);
}

fn rtl_dialog(cx: Scope) -> Element {
    column().child(text("המסמכים שלי")).child(
        dialog(cx.signal(true), "שינוי שם")
            .description("יש להזין שם חדש לקובץ.")
            .width(306.0)
            .body(|cx| text_input(cx.signal("סיכום ישיבה".to_owned())))
            .actions(|_| {
                row()
                    .gap(8.0)
                    .child(button("ביטול"))
                    .child(button("שמירה").primary())
            }),
    )
}
