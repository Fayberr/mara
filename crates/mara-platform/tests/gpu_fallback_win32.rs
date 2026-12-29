//! Live Windows probe settling whether a flip-model DXGI swapchain blocks
//! later GDI (`softbuffer`) presentation to the same HWND.

#![cfg(all(windows, feature = "gpu"))]

#[path = "../src/gpu_win32.rs"]
mod gpu_win32;

use mara_cpu::{CpuRenderer, Target};
use mara_gpu::{Adapter, Gpu};
use mara_scene::{Damage, GlyphBitmap, GlyphKey, GlyphSource, Op, RectOp, Scene, Shape};
use mara_types::{Color, Rect};
use std::cell::RefCell;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, InvalidateRect,
    ReleaseDC, SRCCOPY, SelectObject, UpdateWindow, ValidateRect,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CWP_SKIPDISABLED, CWP_SKIPTRANSPARENT, ChildWindowFromPointEx, GetClientRect, GetWindowRect,
    HTCLIENT, SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SendMessageW, SetWindowPos, ShowWindow, WM_NCHITTEST,
};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::platform::windows::EventLoopBuilderExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes, WindowId};

#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(hwnd: HWND, hdc_blt: windows::Win32::Graphics::Gdi::HDC, flags: u32) -> i32;
}

const PW_RENDERFULLCONTENT: u32 = 2;

struct NoGlyphs;
impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _key: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

fn hwnd_of(window: &Window) -> HWND {
    match window.window_handle().unwrap().as_raw() {
        RawWindowHandle::Win32(h) => HWND(h.hwnd.get() as *mut _),
        other => panic!("expected Win32 handle, got {other:?}"),
    }
}

struct PumpApp(Rc<RefCell<Option<HWND>>>);

impl ApplicationHandler for PumpApp {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}
    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::RedrawRequested)
            && let Some(hwnd) = *self.0.borrow()
        {
            // SAFETY: prevents infinite WM_PAINT spinning while pumping.
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
        }
    }
}

fn pump(event_loop: &mut EventLoop<()>, app: &mut PumpApp, ms: u64) {
    let deadline = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < deadline {
        let _ = event_loop.pump_app_events(Some(Duration::from_millis(10)), app);
    }
}

fn read_dc_rgb(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> (u8, u8, u8) {
    // SAFETY: creates a 1x1 DIB section matching the requested center pixel.
    unsafe {
        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old = SelectObject(mem, bmp.into());
        let _ = BitBlt(mem, 0, 0, w, h, Some(hdc), x, y, SRCCOPY);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u32; (w * h) as usize];
        GetDIBits(
            mem,
            bmp,
            0,
            h as u32,
            Some(px.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        );
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        let p = px[(h / 2 * w + w / 2) as usize];
        (
            ((p >> 16) & 0xff) as u8,
            ((p >> 8) & 0xff) as u8,
            (p & 0xff) as u8,
        )
    }
}

fn capture_both(hwnd: HWND, cx_off: i32, cy_off: i32) -> ((u8, u8, u8), (u8, u8, u8)) {
    // SAFETY: reads a 3x3 patch around the requested client offset via both
    // PrintWindow(PW_RENDERFULLCONTENT) and desktop screen BitBlt.
    unsafe {
        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        let mut origin = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut origin);

        // PrintWindow into memory DC (window coords, not client coords -> add client offset).
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let ww = cr.right.max(1) + 40;
        let wh = cr.bottom.max(1) + 60;
        let bmp = CreateCompatibleBitmap(screen, ww, wh);
        let old = SelectObject(mem, bmp.into());
        let ok = PrintWindow(hwnd, mem, PW_RENDERFULLCONTENT);
        let mut wr = RECT::default();
        let _ = GetWindowRect(hwnd, &mut wr);
        let pw_x = (origin.x - wr.left + cx_off).clamp(1, ww - 2);
        let pw_y = (origin.y - wr.top + cy_off).clamp(1, wh - 2);
        let pw = if ok != 0 {
            read_dc_rgb(mem, pw_x - 1, pw_y - 1, 3, 3)
        } else {
            (0, 0, 0)
        };
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);

        let scr = read_dc_rgb(screen, origin.x + cx_off - 1, origin.y + cy_off - 1, 3, 3);
        let _ = ReleaseDC(None, screen);
        (pw, scr)
    }
}

fn solid_scene(w: u32, h: u32, bg: Color, sq: Option<(Rect, Color)>) -> Scene {
    let mut s = Scene::new((w, h), bg);
    if let Some((r, c)) = sq {
        s.push(Op::Rect(RectOp::new(Shape::rect(r), c)));
    }
    s
}

fn draw_cpu(
    ctx: &softbuffer::Context<winit::event_loop::OwnedDisplayHandle>,
    window: &Arc<Window>,
    scene: &Scene,
    damage: Option<Rect>,
) -> softbuffer::Surface<winit::event_loop::OwnedDisplayHandle, Arc<Window>> {
    let mut surface =
        softbuffer::Surface::new(ctx, Arc::clone(window)).expect("softbuffer surface");
    let size = window.inner_size();
    let w = NonZeroU32::new(size.width.max(1)).unwrap();
    let h = NonZeroU32::new(size.height.max(1)).unwrap();
    surface.resize(w, h).expect("softbuffer resize");
    let mut buf = surface.buffer_mut().expect("buffer_mut");
    let mut renderer = CpuRenderer::new();
    let mut target = Target::new(&mut buf, w.get(), h.get());
    renderer.render(scene, &Damage::Full, &mut NoGlyphs, &mut target);
    if let Some(r) = damage {
        buf.present_with_damage(&[softbuffer::Rect {
            x: r.x as u32,
            y: r.y as u32,
            width: NonZeroU32::new(r.width as u32).unwrap(),
            height: NonZeroU32::new(r.height as u32).unwrap(),
        }])
        .expect("present_with_damage");
    } else {
        buf.present().expect("present");
    }
    surface
}

fn report(label: &str, pw: (u8, u8, u8), scr: (u8, u8, u8), expect: (u8, u8, u8)) {
    let close = |a: (u8, u8, u8), b: (u8, u8, u8)| {
        a.0.abs_diff(b.0) <= 6 && a.1.abs_diff(b.1) <= 6 && a.2.abs_diff(b.2) <= 6
    };
    eprintln!(
        "PROBE {label:28} expect={expect:?} print_window={pw:?} ({}) screen={scr:?} ({})",
        if close(pw, expect) { "OK" } else { "WRONG" },
        if close(scr, expect) { "OK" } else { "WRONG" },
    );
    assert!(
        close(pw, expect),
        "{label}: PrintWindow got {pw:?}, expected {expect:?}"
    );
}

fn run_fallback_probe(event_loop: &mut EventLoop<()>) {
    let active_hwnd = Rc::new(RefCell::new(None));
    let mut app = PumpApp(Rc::clone(&active_hwnd));
    let _ = event_loop.pump_app_events(Some(Duration::from_millis(10)), &mut app);

    eprintln!("STEP creating window 1");
    let attrs = WindowAttributes::default()
        .with_title("mara-gpu-fallback-probe")
        .with_inner_size(winit::dpi::PhysicalSize::new(320u32, 240u32))
        .with_position(winit::dpi::PhysicalPosition::new(100i32, 100i32));
    #[allow(deprecated)]
    let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
    let hwnd = hwnd_of(&window);
    *active_hwnd.borrow_mut() = Some(hwnd);
    eprintln!("STEP window 1 created hwnd={:?}", hwnd.0);
    pump(event_loop, &mut app, 150);

    // 1. Hardware D3D11 flip-model swapchain on child HWND presents RED.
    let size = window.inner_size();
    let host = gpu_win32::SwapchainHost::new(&window).expect("child swapchain host");
    host.sync_size();
    eprintln!(
        "STEP opening hardware GPU on child HWND {}x{}",
        size.width, size.height
    );
    let (mut gpu, mut surface) =
        Gpu::for_window(Adapter::Hardware, host.target(), size.width, size.height)
            .expect("hardware GPU");
    eprintln!("GPU_DESC {}", gpu.description());
    let red = solid_scene(size.width, size.height, Color::hex(0xff0000), None);
    let presented = gpu
        .present(&mut surface, &red, &Damage::Full, &mut NoGlyphs)
        .expect("present red");
    eprintln!("RED_PRESENTED {presented:?}");
    pump(event_loop, &mut app, 150);

    // Check hit testing and ChildWindowFromPointEx pass straight through to main HWND.
    // SAFETY: `hwnd` is the live window of this test.
    unsafe {
        let mut pt = POINT { x: 160, y: 120 };
        let child_hit = ChildWindowFromPointEx(hwnd, pt, CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT);
        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
        let lparam =
            windows::Win32::Foundation::LPARAM(((pt.y as isize) << 16) | (pt.x as isize & 0xffff));
        let nc = SendMessageW(hwnd, WM_NCHITTEST, None, Some(lparam));
        eprintln!(
            "HIT_TEST child_hit_is_parent={} wm_nchittest={} (HTCLIENT={})",
            child_hit == hwnd,
            nc.0,
            HTCLIENT
        );
        assert_eq!(
            child_hit, hwnd,
            "disabled child HWND must not intercept drag/hit tests"
        );
        assert_eq!(
            nc.0 as u32, HTCLIENT,
            "parent WM_NCHITTEST must return HTCLIENT"
        );
    }

    let (pw, scr) = capture_both(hwnd, 160, 120);
    report("1_gpu_child_red", pw, scr, (255, 0, 0));

    // 2. Drop GPU surface + device + child HWND (simulated unrecoverable device loss).
    eprintln!("STEP closing GPU surface + device + child HWND");
    gpu.close(surface);
    drop(gpu);
    drop(host);
    pump(event_loop, &mut app, 80);
    // SAFETY: `hwnd` is the live window of this test.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, true);
        let _ = UpdateWindow(hwnd);
    }

    // 3. Switch to softbuffer (GDI) on the exact same pristine main HWND -> GREEN.
    eprintln!("STEP opening softbuffer GDI on main HWND");
    let ctx = softbuffer::Context::new(event_loop.owned_display_handle()).expect("sb context");
    let green = solid_scene(size.width, size.height, Color::hex(0x00ff00), None);
    let mut cpu_surface = draw_cpu(&ctx, &window, &green, None);
    pump(event_loop, &mut app, 200);
    let (pw, scr) = capture_both(hwnd, 160, 120);
    report("2_gdi_after_loss_green", pw, scr, (0, 255, 0));

    // 4. Resize to 400x300 -> BLUE with YELLOW square at (200,150).
    // SAFETY: `hwnd` is the live window of this test.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            416,
            339,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    pump(event_loop, &mut app, 200);
    let size2 = window.inner_size();
    eprintln!("RESIZED_TO {}x{}", size2.width, size2.height);
    let blue_yellow = solid_scene(
        size2.width,
        size2.height,
        Color::hex(0x0000ff),
        Some((Rect::new(160.0, 110.0, 80.0, 80.0), Color::hex(0xffff00))),
    );
    drop(cpu_surface);
    cpu_surface = draw_cpu(&ctx, &window, &blue_yellow, None);
    pump(event_loop, &mut app, 200);
    let (pw, scr) = capture_both(hwnd, 60, 60);
    report("3_resize_blue_bg", pw, scr, (0, 0, 255));
    let (pw, scr) = capture_both(hwnd, 200, 150);
    report("3_resize_yellow_sq", pw, scr, (255, 255, 0));

    // 5. Move window to (220, 180).
    // SAFETY: `hwnd` is the live window of this test.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            220,
            180,
            0,
            0,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE,
        );
    }
    pump(event_loop, &mut app, 200);
    let (pw, scr) = capture_both(hwnd, 60, 60);
    report("4_move_blue_bg", pw, scr, (0, 0, 255));

    // 6. Partial repaint: magenta square at (20,20,80,80).
    let partial_scene = solid_scene(
        size2.width,
        size2.height,
        Color::hex(0x0000ff),
        Some((Rect::new(20.0, 20.0, 80.0, 80.0), Color::hex(0xff00ff))),
    );
    drop(cpu_surface);
    cpu_surface = draw_cpu(
        &ctx,
        &window,
        &partial_scene,
        Some(Rect::new(20.0, 20.0, 80.0, 80.0)),
    );
    pump(event_loop, &mut app, 200);
    let (pw, scr) = capture_both(hwnd, 60, 60);
    report("5_partial_magenta", pw, scr, (255, 0, 255));

    // 7. Minimize and restore.
    // SAFETY: `hwnd` is the live window of this test.
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
    pump(event_loop, &mut app, 150);
    // SAFETY: `hwnd` is the live window of this test.
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
    }
    pump(event_loop, &mut app, 250);
    let (pw, scr) = capture_both(hwnd, 60, 60);
    report("6_restore_magenta", pw, scr, (255, 0, 255));
    drop(cpu_surface);
    drop(window);

    // 8. Reverse direction: RenderMode::Auto (GDI CYAN first -> promote to GPU ORANGE).
    let attrs2 = WindowAttributes::default()
        .with_title("mara-gpu-promote-probe")
        .with_inner_size(winit::dpi::PhysicalSize::new(320u32, 240u32))
        .with_position(winit::dpi::PhysicalPosition::new(140i32, 140i32));
    #[allow(deprecated)]
    let w2 = Arc::new(event_loop.create_window(attrs2).expect("create window 2"));
    let h2 = hwnd_of(&w2);
    *active_hwnd.borrow_mut() = Some(h2);
    pump(event_loop, &mut app, 150);
    let s2 = w2.inner_size();
    let cyan = solid_scene(s2.width, s2.height, Color::hex(0x00ffff), None);
    let sb2 = draw_cpu(&ctx, &w2, &cyan, None);
    pump(event_loop, &mut app, 150);
    let (pw, scr) = capture_both(h2, 160, 120);
    report("7_promote_start_cyan", pw, scr, (0, 255, 255));
    drop(sb2);
    let host2 = gpu_win32::SwapchainHost::new(&w2).expect("promote child swapchain host");
    host2.sync_size();
    let (mut gpu2, mut surf2) =
        Gpu::for_window(Adapter::Hardware, host2.target(), s2.width, s2.height)
            .expect("promote hardware GPU");
    let orange = solid_scene(s2.width, s2.height, Color::hex(0xff8800), None);
    gpu2.present(&mut surf2, &orange, &Damage::Full, &mut NoGlyphs)
        .expect("present orange");
    pump(event_loop, &mut app, 200);
    let (pw, scr) = capture_both(h2, 160, 120);
    report("8_promote_gpu_orange", pw, scr, (255, 136, 0));
    gpu2.close(surf2);
    drop(gpu2);
    drop(host2);

    // 9. Bonus: round-trip back to GDI after promotion!
    let pink = solid_scene(s2.width, s2.height, Color::hex(0xff00aa), None);
    let sb3 = draw_cpu(&ctx, &w2, &pink, None);
    pump(event_loop, &mut app, 200);
    let (pw, scr) = capture_both(h2, 160, 120);
    report("9_roundtrip_gdi_pink", pw, scr, (255, 0, 170));
    drop(sb3);
}

#[test]
#[ignore = "live Windows desktop probe for flip-model swapchain to GDI fallback"]
fn flip_model_to_gdi_fallback_probe() {
    let mut builder = EventLoop::builder();
    builder.with_any_thread(true);
    let mut event_loop = builder.build().expect("event loop");
    run_fallback_probe(&mut event_loop);
}
