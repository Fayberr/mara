use mara_scene::Shape;
use mara_scene::host::native::Placement;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{
            CombineRgn, CreatePolygonRgn, CreateRectRgn, DeleteObject, HRGN, RGN_AND, SetWindowRgn,
            WINDING,
        },
        UI::{
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, IsChild, SW_HIDE, SW_SHOWNOACTIVATE,
                SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow, WS_CHILD, WS_CLIPCHILDREN,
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
        Ok(Self { window, parent })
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
