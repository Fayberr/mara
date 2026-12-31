#[cfg(feature = "desktop")]
mod integration;

use std::{cell::Cell, rc::Rc};

use mara::platform::WindowId;
use mara::prelude::*;
use mara::scene::Path;

use crate::style::*;

const STACKED: &str = "M3 8H17V21H3Z M7 8V3H21V16H17";
const OVERLAY: &str =
    "M3 3H9 M3 3V9 M21 3H15 M21 3V9 M3 21H9 M3 21V15 M21 21H15 M21 21V15 M8 12H16 M12 8V16";
const PLAYER: &str = "M3 5H21V19H3Z M10 8L16 12L10 16Z";
const FRAME: &str = "M3 3H21V21H3Z M3 8H21";
const TRAY: &str = "M3 7H21V19H3Z M3 14H8L10 16H14L16 14H21";
const BELL: &str = "M5 17H19L17 14V9A5 5 0 0 0 7 9V14Z M10 20H14";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Inspector,
    Overlay,
    Player,
    Widget,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Inspector, Self::Overlay, Self::Player, Self::Widget];

    fn description(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Inspector => (
                "Inspector",
                "A separate window with its own focus and native frame.",
                STACKED,
            ),
            Self::Overlay => (
                "Layout guide",
                "A transparent overlay. Clicks pass through to the window underneath.",
                OVERLAY,
            ),
            Self::Player => (
                "Mini player",
                "A compact, silent transport that stays above other windows.",
                PLAYER,
            ),
            Self::Widget => (
                "Frameless widget",
                "A draggable station readout with its own close button.",
                FRAME,
            ),
        }
    }

    fn window(self) -> Window {
        let title = self.description().0;
        match self {
            Self::Inspector => Window::new(title).size(424.0, 256.0).min_size(344.0, 220.0),
            Self::Overlay => Window::new(title)
                .size(436.0, 218.0)
                .frameless(true)
                .transparent(true)
                .bg(Color::TRANSPARENT)
                .click_through(ClickThrough::All)
                .focus_policy(FocusPolicy::Never)
                .show_in_taskbar(false)
                .always_on_top(true)
                .on_monitor(
                    MonitorPlacement::new(Anchor::TopRight)
                        .in_work_area(true)
                        .offset(40.0, 54.0),
                ),
            Self::Player => Window::new(title)
                .size(344.0, 124.0)
                .frameless(true)
                .always_on_top(true)
                .resizable(false)
                .on_monitor(
                    MonitorPlacement::new(Anchor::BottomRight)
                        .in_work_area(true)
                        .offset(28.0, 22.0),
                ),
            Self::Widget => Window::new(title)
                .size(284.0, 158.0)
                .frameless(true)
                .on_monitor(
                    MonitorPlacement::new(Anchor::TopLeft)
                        .in_work_area(true)
                        .offset(48.0, 88.0),
                ),
        }
    }
}

#[derive(Clone)]
pub struct Windows {
    open: Rc<Cell<[Option<WindowId>; 4]>>,
    revision: Signal<u64>,
    #[cfg(feature = "desktop")]
    integration: integration::Integration,
}

impl Windows {
    pub fn new(cx: Scope, _toasts: Toasts) -> Self {
        let open = Rc::new(Cell::new([None; 4]));
        let cleanup = open.clone();
        cx.on_cleanup(move || {
            for id in cleanup.get().into_iter().flatten() {
                let _ = mara::close_window(id);
            }
        });
        Self {
            open,
            revision: cx.signal(0),
            #[cfg(feature = "desktop")]
            integration: integration::Integration::new(cx, _toasts),
        }
    }

    fn toggle(&self, kind: Kind, settings: Settings, toasts: Toasts) {
        let index = kind as usize;
        if let Some(id) = self.open.get()[index] {
            if let Err(error) = mara::close_window(id) {
                toasts.show(
                    toast("Could not close the window")
                        .description(error.to_string())
                        .danger(),
                );
            }
            return;
        }
        let Some(main) = mara::try_use_window() else {
            toasts.show(toast("Desktop window required").description(kind.description().1));
            return;
        };
        if kind == Kind::Overlay {
            let support = main.capabilities().with_untracked(|c| c.click_through_all);
            if let Support::Unsupported(reason) = support {
                toasts.show(
                    toast("Click-through unavailable")
                        .description(reason)
                        .danger(),
                );
                return;
            }
        }
        let closed = self.clone();
        match open_window(crate::fonts(kind.window()), move |cx| {
            let local = settings.follow(cx);
            local.install(cx);
            cx.on_cleanup(move || closed.record(index, None));
            auxiliary(cx, kind, local)
        }) {
            Ok(id) => self.record(index, Some(id)),
            Err(error) => {
                toasts.show(
                    toast("Could not open the window")
                        .description(error.to_string())
                        .danger(),
                );
            }
        }
    }

    fn record(&self, index: usize, id: Option<WindowId>) {
        let mut open = self.open.get();
        open[index] = id;
        self.open.set(open);
        self.revision.update(|n| *n += 1);
    }
}

pub fn view(_cx: Scope, windows: Windows, toasts: Toasts) -> Element {
    let settings = settings();
    page("windows-scroll")
        .child(page_title(
            "Windows",
            "Desktop surfaces you can open, move and close.",
        ))
        .child(
            grid()
                .grid_columns([fr(1.0), fr(1.0)])
                .gap(12.0)
                .grow(1.0)
                .shrink(0.0)
                .children(Kind::ALL.into_iter().map(|kind| {
                    let (title, description, glyph) = kind.description();
                    let go = windows.clone();
                    let index = kind as usize;
                    card(title, description, glyph)
                        .child(preview(kind))
                        .child(dynamic(move |_| {
                            go.revision.get();
                            let opened = go.open.get()[index].is_some();
                            let go = go.clone();
                            button(if opened {
                                "Close window"
                            } else {
                                "Open window"
                            })
                            .test_id(format!("window-{index}"))
                            .align_self(Align::Start)
                            .on_click(move || go.toggle(kind, settings, toasts))
                        }))
                })),
        )
        .child(
            grid()
                .grid_columns([fr(1.0), fr(1.0)])
                .gap(12.0)
                .child(tray_card(windows.clone(), toasts))
                .child(notification_card(windows, toasts)),
        )
}

fn card(title: &'static str, description: &'static str, icon: &'static str) -> Element {
    surface(column())
        .padding(14.0)
        .gap(8.0)
        .min_width(0.0)
        .child(
            row()
                .align(Align::Center)
                .gap(8.0)
                .child(glyph(icon, 19.0, tone(|p| p.accent_text)))
                .child(text(title).font_weight(660).font_size(15.0)),
        )
        .child(muted(description).font_size(11.0))
}

fn preview(kind: Kind) -> Element {
    let tint = tone(|p| p.accent_text);
    let well = tone(|p| p.sunken);
    let plate = tone(|p| p.raised);
    let line = tone(|p| p.border);
    let art = canvas(move |p, size| {
        let x = (size.width / 2.0).round();
        let y = (size.height / 2.0).round();
        let bounds = |dx, dy, w, h| Rect::new(x + dx, y + dy, w, h);
        let shade = line();
        let ink = tint();
        match kind {
            Kind::Inspector => {
                p.fill_rounded(bounds(-70.0, -31.0, 118.0, 54.0), 6.0, shade);
                p.fill_rounded(bounds(-38.0, -17.0, 108.0, 48.0), 6.0, plate());
                p.fill_rounded(bounds(-30.0, -8.0, 28.0, 29.0), 4.0, ink.with_alpha(0.40));
                for (dx, dy, w) in [(7.0, -4.0, 46.0), (7.0, 4.0, 36.0), (7.0, 12.0, 45.0)] {
                    p.fill_rounded(bounds(dx, dy, w, 2.0), 1.0, ink.with_alpha(0.55));
                }
            }
            Kind::Overlay => {
                p.fill_rounded(bounds(-61.0, -23.0, 122.0, 46.0), 5.0, shade);
                guides(p, Rect::new(x - 86.0, y - 28.0, 172.0, 56.0), ink);
            }
            Kind::Player => {
                p.fill_rounded(bounds(-83.0, -16.0, 166.0, 39.0), 7.0, plate());
                p.fill_rounded(bounds(-75.0, -9.0, 25.0, 25.0), 4.0, ink.with_alpha(0.42));
                p.fill_rounded(bounds(-41.0, 1.0, 103.0, 3.0), 1.5, shade);
                p.fill_rounded(bounds(-41.0, 1.0, 51.0, 3.0), 1.5, ink);
            }
            Kind::Widget => {
                p.fill_rounded(bounds(-69.0, -27.0, 138.0, 54.0), 6.0, plate());
                let mut trace = Path::new();
                for (i, high) in [5.0, 11.0, 9.0, 20.0, 14.0, 26.0, 21.0, 32.0]
                    .into_iter()
                    .enumerate()
                {
                    let point = Point::new(x - 55.0 + i as f32 * 15.0, y + 18.0 - high);
                    if i == 0 {
                        trace.move_to(point);
                    } else {
                        trace.line_to(point);
                    }
                }
                p.stroke_path(trace, 1.5, ink);
            }
        }
    })
    .width(pct(100.0))
    .height(pct(100.0));
    row()
        .grow(1.0)
        .min_height(80.0)
        .radius_rx(settings().radius)
        .bg_rx(well)
        .child(art)
}

fn guides(p: &mut Painter, rect: Rect, color: Color) {
    let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
    let mut corners = Path::new();
    for (ox, oy, sx, sy) in [
        (0.0, 0.0, 1.0, 1.0),
        (w, 0.0, -1.0, 1.0),
        (w, h, -1.0, -1.0),
        (0.0, h, 1.0, -1.0),
    ] {
        corners
            .move_to(Point::new(x + ox + 15.0 * sx, y + oy))
            .line_to(Point::new(x + ox, y + oy))
            .line_to(Point::new(x + ox, y + oy + 12.0 * sy));
    }
    p.stroke_path(corners, 2.0, color);
}

fn auxiliary(cx: Scope, kind: Kind, s: Settings) -> Element {
    let handle = use_window();
    let exit = handle.clone();
    let (size, scale, focused) = (handle.size(), handle.scale_factor(), handle.focused());
    if kind == Kind::Overlay {
        return stack()
            .full()
            .center()
            .pointer_events(false)
            .child(
                canvas(|p, size| {
                    guides(
                        p,
                        Rect::new(7.0, 7.0, size.width - 14.0, size.height - 14.0),
                        Color::hex(0x7ce4bc),
                    );
                })
                .full()
                .absolute(),
            )
            .child(
                row()
                    .padding((6.0, 10.0))
                    .radius(9.0)
                    .bg(Color::rgba8(10, 26, 22, 210))
                    .child(
                        text("Layout guide · click-through")
                            .font_size(13.0)
                            .color(Color::hex(0xb9f9e3)),
                    ),
            );
    }
    let top = row()
        .height(30.0)
        .shrink(0.0)
        .align(Align::Center)
        .padding_left(10.0)
        .child(
            text(kind.description().0)
                .font_weight(620)
                .font_size(12.0)
                .grow(1.0),
        )
        .child(titlebar_interactive(
            action("Close window", CLOSE, move || exit.close()).size(30.0),
        ));
    let body = match kind {
        Kind::Player => mini(cx),
        Kind::Widget => column()
            .grow(1.0)
            .padding(10.0)
            .gap(5.0)
            .child(kicker("NORTH PIER · GAUGE"))
            .child(text("1.28 m").font_weight(670).font_size(26.0))
            .child(muted("Chart datum · Rising")),
        _ => column()
            .grow(1.0)
            .padding(16.0)
            .gap(8.0)
            .child(page_title(
                "Window inspector",
                "This window has its own bounds and keyboard focus.",
            ))
            .child(
                text_rx(move || {
                    let size = size.get();
                    format!(
                        "{:.0} × {:.0} logical px · {:.2}×",
                        size.width,
                        size.height,
                        scale.get()
                    )
                })
                .font_family("JetBrains Mono"),
            )
            .child(
                text_rx(move || if focused.get() { "Focused" } else { "Inactive" })
                    .color_rx(tone(|p| p.accent_text)),
            ),
    };
    column()
        .full()
        .font_family("Inter Variable")
        .font_size_rx(s.text_size)
        .color_rx(tone(|p| p.text))
        .bg_rx(tone(|p| p.surface))
        .child(if kind == Kind::Inspector {
            top
        } else {
            titlebar_drag(top)
        })
        .child(body)
}

fn mini(cx: Scope) -> Element {
    let playing = cx.signal(false);
    let position = cx.signal(0.24);
    column()
        .padding(9.0)
        .gap(6.0)
        .child(
            row()
                .align(Align::Center)
                .gap(8.0)
                .child(action("Play or pause", PLAYER, move || {
                    playing.update(|on| *on = !*on)
                }))
                .child(
                    column()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text("Slow Meridian").font_weight(650))
                        .child(
                            text_rx(move || if playing.get() { "Playing" } else { "Paused" })
                                .font_size(11.0)
                                .color_rx(tone(|p| p.text_muted)),
                        ),
                ),
        )
        .child(
            slider(position)
                .range(0.0, 1.0)
                .step(0.01)
                .aria_label("Seek"),
        )
        .child(show(playing, move |cx| {
            cx.interval(ms(200), move || {
                position.update(|p| *p = (*p + 0.01).fract())
            });
            row().size(0.0)
        }))
}

fn tray_card(_windows: Windows, _toasts: Toasts) -> Element {
    let root = card(
        "System tray",
        "Install a temporary icon with a menu to remove it.",
        TRAY,
    );
    #[cfg(feature = "desktop")]
    {
        root.child(_windows.integration.tray_button())
    }
    #[cfg(not(feature = "desktop"))]
    {
        root.child(desktop_feature(_toasts))
    }
}

fn notification_card(_windows: Windows, _toasts: Toasts) -> Element {
    let root = card(
        "Notification",
        "Send and dismiss a silent desktop notification.",
        BELL,
    );
    #[cfg(feature = "desktop")]
    {
        root.child(_windows.integration.notification_buttons())
    }
    #[cfg(not(feature = "desktop"))]
    {
        root.child(desktop_feature(_toasts))
    }
}

#[cfg(not(feature = "desktop"))]
fn desktop_feature(toasts: Toasts) -> Element {
    button("Desktop feature")
        .align_self(Align::Start)
        .on_click(move || {
            toasts.show(toast("Desktop integration is optional").description(
                "Build with the desktop feature to enable system tray and notifications.",
            ));
        })
        .into_element()
}
