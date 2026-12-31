use mara_platform::{
    AfterPresentCallback, Decorations, FramePresented, RenderMode, WindowIcon, WindowOptions,
};
use mara_types::{
    ClickThrough, Color, EdgeReserve, FocusPolicy, MonitorPlacement, Point, SharedStr, Size,
    WindowBounds, WindowLayer,
};
use mara_ui::{Direction, UiConfig};

/// Builder for a native application window and its initial UI settings.
///
/// ```
/// use mara::Window;
/// let win = Window::new("Notes").size(800.0, 600.0).min_size(400.0, 300.0);
/// ```
#[derive(Clone, Debug)]
pub struct Window<C = NoAfterPresent> {
    options: WindowOptions,
    clear: Color,
    text_color: Color,
    font_size: f32,
    direction: Direction,
    reduced_motion: Option<bool>,
    fonts: Vec<Vec<u8>>,
    system_fonts: bool,
    after_present: C,
}

/// The callback slot of a window created without a listener.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct NoAfterPresent;

impl From<NoAfterPresent> for Option<AfterPresentCallback> {
    fn from(_: NoAfterPresent) -> Self {
        None
    }
}

impl Window {
    /// Creates a window builder with the given title and default dimensions.
    pub fn new(title: impl Into<SharedStr>) -> Self {
        Self {
            options: WindowOptions::new(title, Size::new(960.0, 640.0)),
            clear: Color::WHITE,
            text_color: Color::hex(0x0f172a),
            font_size: 14.0,
            direction: Direction::ByText,
            reduced_motion: None,
            fonts: Vec::new(),
            system_fonts: true,
            after_present: NoAfterPresent,
        }
    }
}

impl<C> Window<C> {
    /// Sets the initial content size in logical pixels.
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.options.size = Size::new(width, height);
        self
    }

    /// Sets the minimum content size in logical pixels.
    pub fn min_size(mut self, width: f32, height: f32) -> Self {
        self.options.min_size = Some(Size::new(width, height));
        self
    }

    /// Sets the maximum content size in logical pixels.
    pub fn max_size(mut self, width: f32, height: f32) -> Self {
        self.options.max_size = Some(Size::new(width, height));
        self
    }

    /// Sets the initial window position in logical pixels.
    pub fn position(mut self, x: f32, y: f32) -> Self {
        self.options.position = Some(Point::new(x, y));
        self
    }

    /// Opens the window where it was last: the size, and the position if some
    /// screen still shows that place. See
    /// [`WindowHandle::bounds`](crate::WindowHandle::bounds).
    pub fn bounds(mut self, bounds: WindowBounds) -> Self {
        self.options.size = bounds.size;
        self.options.screen_position = bounds.position;
        self
    }

    /// Controls whether the user can resize the window.
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.options.resizable = resizable;
        self
    }

    /// Uses a custom application-drawn frame when `true`, or native OS chrome when `false`.
    pub fn frameless(mut self, frameless: bool) -> Self {
        self.options.decorations = if frameless {
            Decorations::Custom
        } else {
            Decorations::System
        };
        self
    }

    /// Explicitly chooses system or custom window decorations.
    pub fn decorations(mut self, decorations: Decorations) -> Self {
        self.options.decorations = decorations;
        self
    }

    /// Requests a transparent window surface.
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.options.transparent = transparent;
        self
    }

    /// Opens the window maximized.
    pub fn maximized(mut self, maximized: bool) -> Self {
        self.options.maximized = maximized;
        self
    }

    /// Keeps the window above normal windows.
    pub fn always_on_top(mut self, always_on_top: bool) -> Self {
        self.options.always_on_top = always_on_top;
        self.options.layer = if always_on_top {
            WindowLayer::AlwaysOnTop
        } else {
            WindowLayer::Normal
        };
        self
    }

    /// Sets how pointer clicks interact with this window.
    pub fn click_through(mut self, mode: ClickThrough) -> Self {
        self.options.click_through = mode;
        self
    }

    /// Controls whether this window accepts keyboard focus.
    pub fn focus_policy(mut self, policy: FocusPolicy) -> Self {
        self.options.focus_policy = policy;
        self
    }

    /// Controls whether this window is listed in the taskbar and Alt+Tab.
    pub fn show_in_taskbar(mut self, show: bool) -> Self {
        self.options.show_in_taskbar = show;
        self
    }

    /// Sets the stacking layer relative to normal windows.
    pub fn layer(mut self, layer: WindowLayer) -> Self {
        self.options.layer = layer;
        self.options.always_on_top = layer == WindowLayer::AlwaysOnTop;
        self
    }

    /// Reserves a screen edge so maximized windows stay clear of it.
    pub fn edge_reserve(mut self, reserve: EdgeReserve) -> Self {
        self.options.edge_reserve = Some(reserve);
        self
    }

    /// Places the window relative to a monitor corner, edge, or center.
    pub fn on_monitor(mut self, placement: MonitorPlacement) -> Self {
        self.options.monitor_placement = Some(placement);
        self
    }

    /// Sets the window icon.
    pub fn icon(mut self, icon: WindowIcon) -> Self {
        self.options.icon = Some(icon);
        self
    }

    /// Selects the rendering backend for this window.
    pub fn render_mode(mut self, mode: RenderMode) -> Self {
        self.options.render_mode = mode;
        self
    }

    /// Calls `callback` on the UI thread after each new frame is handed to the OS.
    /// Screen visibility comes later. The first successful submission is frame 1.
    ///
    /// The callback can capture UI-thread signals and queue a redraw for the next turn.
    /// Failed or deferred attempts and unchanged frames produce no callback.
    pub fn on_after_present(
        self,
        callback: impl Fn(FramePresented) + 'static,
    ) -> Window<AfterPresentCallback> {
        Window {
            options: self.options,
            clear: self.clear,
            text_color: self.text_color,
            font_size: self.font_size,
            direction: self.direction,
            reduced_motion: self.reduced_motion,
            fonts: self.fonts,
            system_fonts: self.system_fonts,
            after_present: AfterPresentCallback::new(callback),
        }
    }

    /// Sets the window clear/background color.
    pub fn bg(mut self, color: Color) -> Self {
        self.clear = color;
        self
    }

    /// Sets the inherited default text color.
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = color;
        self
    }

    /// Sets the inherited default font size in logical pixels.
    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size;
        self
    }

    /// Which way the window reads, overlays included. See
    /// [`Styled::direction`](mara_ui::Styled::direction), and
    /// [`set_direction`](mara_ui::set_direction) to change it later.
    ///
    /// ```
    /// use mara::prelude::*;
    /// let window = Window::new("Settings").direction(Direction::RightToLeft);
    /// ```
    pub fn direction(mut self, direction: Direction) -> Self {
        self.direction = direction;
        self
    }

    pub(crate) fn reads(&self) -> Direction {
        self.direction
    }

    /// Overrides the OS reduced-motion preference for this window.
    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = Some(reduced);
        self
    }

    /// Registers an additional font byte buffer for this window.
    pub fn font(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.fonts.push(bytes.into());
        self
    }

    /// Controls whether installed OS system fonts are loaded for this window.
    pub fn system_fonts(mut self, enabled: bool) -> Self {
        self.system_fonts = enabled;
        self
    }

    /// Returns the underlying platform window options.
    pub fn options(&self) -> &WindowOptions {
        &self.options
    }

    pub(crate) fn into_parts(self) -> (WindowOptions, UiConfig, Option<AfterPresentCallback>)
    where
        C: Into<Option<AfterPresentCallback>>,
    {
        let config = UiConfig {
            size: self.options.size,
            scale: 1.0,
            clear: self.clear,
            text_color: self.text_color,
            font_size: self.font_size,
            reduced_motion: mara_platform::prefers_reduced_motion(),
            motion_override: self.reduced_motion,
            high_contrast: mara_platform::prefers_high_contrast(),
            fonts: self.fonts,
            system_fonts: self.system_fonts,
            ..UiConfig::default()
        };
        (self.options, config, self.after_present.into())
    }
}

#[cfg(test)]
#[test]
fn a_window_without_a_callback_can_cross_threads() {
    fn assert_send_and_sync<T: Send + Sync>(_: T) {}
    assert_send_and_sync(Window::new("Window"));
}
