use mara_scene::Shape;
use mara_scene::host::native::Placement;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            CombineRgn, CreatePolygonRgn, CreateRectRgn, DeleteObject, HRGN, RGN_AND, SetWindowRgn,
            WINDING,
        },
        UI::{
            Input::KeyboardAndMouse::{GetActiveWindow, GetFocus, SetFocus, VIRTUAL_KEY},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, HWND_TOP, IsChild, PostMessageW, SW_HIDE,
                SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
                SetWindowPos, ShowWindow, WM_KEYDOWN, WM_KEYUP, WS_CHILD, WS_CLIPCHILDREN,
                WS_CLIPSIBLINGS, WS_EX_NOPARENTNOTIFY,
            },
        },
    },
    core::{PCWSTR, Result, w},
};

pub(super) struct Viewport {
    pub window: HWND,
    parent: HWND,
}

impl Viewport {
    pub fn new(parent: HWND) -> Result<Self> {
        // SAFETY: parent is the live UI-thread window from the native host.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_NOPARENTNOTIFY,
                w!("STATIC"),
                PCWSTR::null(),
                WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                0,
                0,
                0,
                0,
                Some(parent),
                None,
                None,
                None,
            )?
        };
        let viewport = Self { window, parent };
        // Windows puts a new child below the others, and one of them may be the surface the
        // graphics card draws the whole window into: the page would work, but not be seen. That
        // surface goes to the bottom itself when it is the later one, see `gpu_win32.rs` in
        // `mara-platform`. What Mara draws over the page is not above it in this order: the page is
        // hidden meanwhile, and a picture of it is drawn instead.
        // SAFETY: the child was made above on this thread.
        unsafe {
            SetWindowPos(
                window,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )?;
        }
        Ok(viewport)
    }

    pub fn prepare(&self, place: &Placement) -> Result<()> {
        let v = place.visible.round_out();
        // SAFETY: this moves our child before the runtime queries its client rectangle.
        unsafe {
            SetWindowPos(
                self.window,
                None,
                v.x,
                v.y,
                v.width,
                v.height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )?;
        }
        self.clip(place);
        self.show(true);
        Ok(())
    }

    pub fn place(
        &self,
        controller: &ICoreWebView2Controller,
        place: &Placement,
        old: Option<&Placement>,
    ) -> Result<()> {
        let v = place.visible.round_out();
        let b = place.bounds.round_out();
        // SAFETY: the controller is parented to this live viewport on our STA.
        unsafe {
            if old.is_none_or(|old| old.visible != place.visible) {
                SetWindowPos(
                    self.window,
                    None,
                    v.x,
                    v.y,
                    v.width,
                    v.height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                )?;
                let _ = controller.NotifyParentWindowPositionChanged();
            }
            controller.SetBounds(RECT {
                left: b.x - v.x,
                top: b.y - v.y,
                right: b.right() - v.x,
                bottom: b.bottom() - v.y,
            })?;
        }
        if old.is_none_or(|old| {
            old.visible != place.visible || old.rounded_clips != place.rounded_clips
        }) {
            self.clip(place);
        }
        Ok(())
    }

    pub fn show(&self, visible: bool) {
        // SAFETY: this is the owned child; these flags do not activate it.
        unsafe {
            let _ = ShowWindow(
                self.window,
                if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
    }

    pub fn post_accelerator(&self, pressed: bool, key: VIRTUAL_KEY, lparam: i32) {
        let message = if pressed { WM_KEYDOWN } else { WM_KEYUP };
        // SAFETY: the viewport's host is alive. Posting defers application code until the
        // synchronous WebView2 callback has returned, and avoids a second system-menu action.
        unsafe {
            let _ = PostMessageW(
                Some(self.parent),
                message,
                WPARAM(usize::from(key.0)),
                LPARAM(lparam as isize),
            );
        }
    }

    pub fn parent_focused(&self) -> bool {
        // SAFETY: `GetActiveWindow` returns the thread's active window handle without dereferencing.
        unsafe { GetActiveWindow() == self.parent }
    }

    pub fn parent_has_focus(&self) -> bool {
        // SAFETY: `GetFocus` returns the thread's focused window handle without dereferencing.
        unsafe { GetFocus() == self.parent }
    }

    pub fn relinquish_focus(&self) {
        // SAFETY: both HWNDs belong to this UI thread. Only reclaim our own child's focus.
        unsafe {
            let focus = GetFocus();
            if focus == self.window || IsChild(self.window, focus).as_bool() {
                let _ = SetFocus(Some(self.parent));
            }
        }
    }

    fn clip(&self, place: &Placement) {
        if place.rounded_clips.is_empty() {
            // SAFETY: removes the window's owned region on its UI thread.
            unsafe { SetWindowRgn(self.window, None, true) };
            return;
        }
        let v = place.visible.round_out();
        // SAFETY: creates an independent GDI region constructed from valid device coordinates.
        let region = unsafe { CreateRectRgn(0, 0, v.width, v.height) };
        if region.is_invalid() {
            return;
        }
        for shape in &place.rounded_clips {
            let points = contour(*shape, v.x, v.y);
            // SAFETY: the polygon points are a live slice; CombineRgn may use the destination as input.
            unsafe {
                let corner = CreatePolygonRgn(&points, WINDING);
                if !corner.is_invalid() {
                    CombineRgn(Some(region), Some(region), Some(corner), RGN_AND);
                    let _ = DeleteObject(corner.into());
                }
            }
        }
        // SAFETY: on success the window takes ownership of the region.
        unsafe {
            if SetWindowRgn(self.window, Some(HRGN(region.0)), true) == 0 {
                let _ = DeleteObject(region.into());
            }
        }
    }
}

impl Drop for Viewport {
    fn drop(&mut self) {
        // SAFETY: this is still the viewport's owning UI thread.
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

fn contour(shape: Shape, ox: i32, oy: i32) -> Vec<POINT> {
    let r = shape.rect;
    let c = shape.normalized_radii();
    let corners = [
        (r.right() - c.top_right, r.y + c.top_right, c.top_right),
        (
            r.right() - c.bottom_right,
            r.bottom() - c.bottom_right,
            c.bottom_right,
        ),
        (
            r.x + c.bottom_left,
            r.bottom() - c.bottom_left,
            c.bottom_left,
        ),
        (r.x + c.top_left, r.y + c.top_left, c.top_left),
    ];
    let mut points = Vec::with_capacity(36);
    let k = 0.552_284_8 + (0.909_057_1 - 0.552_284_8) * shape.smoothing.clamp(0.0, 1.0);
    for (i, (x, y, radius)) in corners.into_iter().enumerate() {
        for j in 0..=8 {
            let t = j as f32 / 8.0;
            let (u, v) = if shape.smoothing == 0.0 {
                let (s, c) = (t * std::f32::consts::FRAC_PI_2).sin_cos();
                (s, -c)
            } else {
                let axis = |t: f32| 1.0 + ((3.0 * k - 3.0) + (2.0 - 3.0 * k) * t) * t * t;
                (axis(1.0 - t), -axis(t))
            };
            let (u, v) = match i {
                0 => (u, v),
                1 => (-v, u),
                2 => (-u, -v),
                _ => (v, -u),
            };
            points.push(POINT {
                x: (x + radius * u).round() as i32 - ox,
                y: (y + radius * v).round() as i32 - oy,
            });
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{GW_CHILD, GW_HWNDNEXT, GetWindow, WS_POPUP};

    fn child(parent: Option<HWND>) -> HWND {
        let style = if parent.is_some() { WS_CHILD } else { WS_POPUP };
        // SAFETY: a system class, and a parent of this thread or none.
        unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                PCWSTR::null(),
                style,
                0,
                0,
                10,
                10,
                parent,
                None,
                None,
                None,
            )
        }
        .expect("a window")
    }

    #[test]
    fn each_new_page_lies_above_what_was_there() {
        let parent = child(None);
        let surface = child(Some(parent));
        let first = Viewport::new(parent).expect("a page");
        let second = Viewport::new(parent).expect("another page");
        let mut order = Vec::new();
        // SAFETY: walks the children of a live window of this thread.
        unsafe {
            let mut next = GetWindow(parent, GW_CHILD).ok();
            while let Some(at) = next {
                order.push(at);
                next = GetWindow(at, GW_HWNDNEXT).ok();
            }
        }
        assert_eq!(order, [second.window, first.window, surface]);
        drop((first, second));
        // SAFETY: made above; its child goes with it.
        unsafe { DestroyWindow(parent) }.expect("destroyed");
    }
}
