use probe_common::metrics;
use probe_common::scene::{self, Card, HEIGHT, WIDTH};
use probe_common::{ProbeArgs, build_report, elapsed_ms};
use softbuffer::{Context, Surface};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

/// Quarter-resolution scratch buffer for the 3 blurred blobs.
const BLUR_W: usize = (WIDTH / 4) as usize;
const BLUR_H: usize = (HEIGHT / 4) as usize;

struct CpuRenderer {
    blob_a: Vec<[f32; 4]>,
    blob_b: Vec<[f32; 4]>,
}

impl CpuRenderer {
    fn new() -> Self {
        let len = BLUR_W * BLUR_H;
        Self {
            blob_a: vec![[0.0; 4]; len],
            blob_b: vec![[0.0; 4]; len],
        }
    }

    fn render(&mut self, buf: &mut [u32], width: u32, height: u32, phase: f32) {
        let w = width as usize;
        let h = height as usize;
        if w == 0 || h == 0 || buf.len() < w * h {
            return;
        }

        // 1. Render 3 large blobs into a quarter-resolution premultiplied buffer and box-blur it.
        self.render_blurred_blobs(phase);

        // 2. Draw background gradient blended with the blurred blob layer.
        let inv_w = 1.0 / (w.max(1) as f32);
        let inv_h = 1.0 / (h.max(1) as f32);
        let sx_scale = (BLUR_W - 1) as f32 / (w.max(2) - 1) as f32;
        let sy_scale = (BLUR_H - 1) as f32 / (h.max(2) - 1) as f32;

        for y in 0..h {
            let ty = y as f32 * inv_h;
            let by = y as f32 * sy_scale;
            let by0 = (by as usize).min(BLUR_H - 1);
            let by1 = (by0 + 1).min(BLUR_H - 1);
            let fy = by - by0 as f32;
            let row = &mut buf[y * w..(y + 1) * w];

            for (x, px) in row.iter_mut().enumerate() {
                let tx = x as f32 * inv_w;
                let t = (tx * 0.55 + ty * 0.45).clamp(0.0, 1.0);
                let mut r =
                    scene::BG_TOP_LEFT[0] + (scene::BG_BOTTOM_RIGHT[0] - scene::BG_TOP_LEFT[0]) * t;
                let mut g =
                    scene::BG_TOP_LEFT[1] + (scene::BG_BOTTOM_RIGHT[1] - scene::BG_TOP_LEFT[1]) * t;
                let mut b =
                    scene::BG_TOP_LEFT[2] + (scene::BG_BOTTOM_RIGHT[2] - scene::BG_TOP_LEFT[2]) * t;

                let bx = x as f32 * sx_scale;
                let bx0 = (bx as usize).min(BLUR_W - 1);
                let bx1 = (bx0 + 1).min(BLUR_W - 1);
                let fx = bx - bx0 as f32;

                let c00 = self.blob_a[by0 * BLUR_W + bx0];
                let c10 = self.blob_a[by0 * BLUR_W + bx1];
                let c01 = self.blob_a[by1 * BLUR_W + bx0];
                let c11 = self.blob_a[by1 * BLUR_W + bx1];

                let top0 = c00[0] + (c10[0] - c00[0]) * fx;
                let top1 = c00[1] + (c10[1] - c00[1]) * fx;
                let top2 = c00[2] + (c10[2] - c00[2]) * fx;
                let top3 = c00[3] + (c10[3] - c00[3]) * fx;

                let bot0 = c01[0] + (c11[0] - c01[0]) * fx;
                let bot1 = c01[1] + (c11[1] - c01[1]) * fx;
                let bot2 = c01[2] + (c11[2] - c01[2]) * fx;
                let bot3 = c01[3] + (c11[3] - c01[3]) * fx;

                let br = top0 + (bot0 - top0) * fy;
                let bg = top1 + (bot1 - top1) * fy;
                let bb = top2 + (bot2 - top2) * fy;
                let ba = (top3 + (bot3 - top3) * fy).clamp(0.0, 1.0);

                // Premultiplied src-over onto opaque background.
                let inv_a = 1.0 - ba;
                r = br + r * inv_a;
                g = bg + g * inv_a;
                b = bb + b * inv_a;

                *px = pack_rgb(r, g, b);
            }
        }

        // 3. Draw 40 translucent rounded cards with subtle 1px border highlight.
        let cards = scene::cards(phase);
        for card in &cards {
            draw_rounded_card(buf, w, h, card);
        }
    }

    fn render_blurred_blobs(&mut self, phase: f32) {
        let blobs = scene::blobs(phase);
        let scale_x = WIDTH as f32 / BLUR_W as f32;
        let scale_y = HEIGHT as f32 / BLUR_H as f32;

        for y in 0..BLUR_H {
            let py = (y as f32 + 0.5) * scale_y;
            for x in 0..BLUR_W {
                let px = (x as f32 + 0.5) * scale_x;
                let mut r = 0.0_f32;
                let mut g = 0.0_f32;
                let mut b = 0.0_f32;
                let mut a = 0.0_f32;
                for blob in &blobs {
                    let dx = px - blob.cx;
                    let dy = py - blob.cy;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let cov = (1.0 - (dist - blob.radius + 16.0) / 32.0).clamp(0.0, 1.0);
                    let sa = blob.color[3] * cov;
                    if sa > 0.001 {
                        let inv = 1.0 - sa;
                        r = blob.color[0] * sa + r * inv;
                        g = blob.color[1] * sa + g * inv;
                        b = blob.color[2] * sa + b * inv;
                        a = sa + a * inv;
                    }
                }
                self.blob_a[y * BLUR_W + x] = [r, g, b, a];
            }
        }

        // Three separable box passes approximate a wide Gaussian blur.
        let radius = 10_usize;
        for _ in 0..3 {
            box_blur_h(&self.blob_a, &mut self.blob_b, BLUR_W, BLUR_H, radius);
            box_blur_v(&self.blob_b, &mut self.blob_a, BLUR_W, BLUR_H, radius);
        }
    }
}

fn box_blur_h(src: &[[f32; 4]], dst: &mut [[f32; 4]], w: usize, h: usize, radius: usize) {
    let norm = 1.0 / (radius * 2 + 1) as f32;
    for y in 0..h {
        let row = y * w;
        let mut sum = [0.0_f32; 4];
        for k in 0..=radius {
            let p = src[row + k.min(w - 1)];
            sum[0] += p[0];
            sum[1] += p[1];
            sum[2] += p[2];
            sum[3] += p[3];
        }
        // Mirror left edge with pixel 0.
        let p0 = src[row];
        for _ in 0..radius {
            sum[0] += p0[0];
            sum[1] += p0[1];
            sum[2] += p0[2];
            sum[3] += p0[3];
        }
        for x in 0..w {
            dst[row + x] = [sum[0] * norm, sum[1] * norm, sum[2] * norm, sum[3] * norm];
            let sub_x = x.saturating_sub(radius);
            let add_x = (x + radius + 1).min(w - 1);
            let ps = src[row + sub_x];
            let pa = src[row + add_x];
            sum[0] += pa[0] - ps[0];
            sum[1] += pa[1] - ps[1];
            sum[2] += pa[2] - ps[2];
            sum[3] += pa[3] - ps[3];
        }
    }
}

fn box_blur_v(src: &[[f32; 4]], dst: &mut [[f32; 4]], w: usize, h: usize, radius: usize) {
    let norm = 1.0 / (radius * 2 + 1) as f32;
    for x in 0..w {
        let mut sum = [0.0_f32; 4];
        for k in 0..=radius {
            let p = src[k.min(h - 1) * w + x];
            sum[0] += p[0];
            sum[1] += p[1];
            sum[2] += p[2];
            sum[3] += p[3];
        }
        let p0 = src[x];
        for _ in 0..radius {
            sum[0] += p0[0];
            sum[1] += p0[1];
            sum[2] += p0[2];
            sum[3] += p0[3];
        }
        for y in 0..h {
            dst[y * w + x] = [sum[0] * norm, sum[1] * norm, sum[2] * norm, sum[3] * norm];
            let sub_y = y.saturating_sub(radius);
            let add_y = (y + radius + 1).min(h - 1);
            let ps = src[sub_y * w + x];
            let pa = src[add_y * w + x];
            sum[0] += pa[0] - ps[0];
            sum[1] += pa[1] - ps[1];
            sum[2] += pa[2] - ps[2];
            sum[3] += pa[3] - ps[3];
        }
    }
}

fn draw_rounded_card(buf: &mut [u32], w: usize, h: usize, card: &Card) {
    let x0 = (card.x.floor() as i32 - 1).max(0) as usize;
    let y0 = (card.y.floor() as i32 - 1).max(0) as usize;
    let x1 = ((card.x + card.w).ceil() as i32 + 1).min(w as i32) as usize;
    let y1 = ((card.y + card.h).ceil() as i32 + 1).min(h as i32) as usize;

    let half_w = card.w * 0.5;
    let half_h = card.h * 0.5;
    let cx = card.x + half_w;
    let cy = card.y + half_h;
    let r = card.radius.min(half_w).min(half_h);
    let inner_w = half_w - r;
    let inner_h = half_h - r;

    for y in y0..y1 {
        let py = y as f32 + 0.5;
        let qy = (py - cy).abs() - inner_h;
        let row = &mut buf[y * w..y * w + w];
        for (x, dst_px) in row.iter_mut().enumerate().take(x1).skip(x0) {
            let px = x as f32 + 0.5;
            let qx = (px - cx).abs() - inner_w;
            let ox = qx.max(0.0);
            let oy = qy.max(0.0);
            let outside = (ox * ox + oy * oy).sqrt();
            let inside = qx.max(qy).min(0.0);
            let dist = outside + inside - r;

            let fill_cov = (0.5 - dist).clamp(0.0, 1.0);
            if fill_cov <= 0.001 {
                continue;
            }
            // Subtle 1px rim highlight around the card perimeter.
            let border_cov = (1.0 - (dist + 0.5).abs()).clamp(0.0, 1.0) * 0.22;
            let fa = card.color[3] * fill_cov;
            let dr = ((*dst_px >> 16) & 0xff) as f32 / 255.0;
            let dg = ((*dst_px >> 8) & 0xff) as f32 / 255.0;
            let db = (*dst_px & 0xff) as f32 / 255.0;

            let mut out_r = card.color[0] * fa + dr * (1.0 - fa);
            let mut out_g = card.color[1] * fa + dg * (1.0 - fa);
            let mut out_b = card.color[2] * fa + db * (1.0 - fa);

            if border_cov > 0.001 {
                out_r = out_r * (1.0 - border_cov) + 1.0 * border_cov;
                out_g = out_g * (1.0 - border_cov) + 1.0 * border_cov;
                out_b = out_b * (1.0 - border_cov) + 1.0 * border_cov;
            }
            *dst_px = pack_rgb(out_r, out_g, out_b);
        }
    }
}

#[inline]
fn pack_rgb(r: f32, g: f32, b: f32) -> u32 {
    let ru = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let gu = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let bu = (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    (ru << 16) | (gu << 8) | bu
}

struct App {
    start: Instant,
    args: ProbeArgs,
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    renderer: CpuRenderer,
    frame_idx: u32,
    first_pixel_ms: Option<f64>,
    frame_samples_ms: Vec<f64>,
    idle_deadline: Option<Instant>,
    idle_cpu_start: f64,
    reported: bool,
}

impl App {
    fn new(start: Instant, args: ProbeArgs) -> Self {
        let cap = if args.no_anim {
            0
        } else {
            args.frames as usize
        };
        Self {
            start,
            args,
            window: None,
            surface: None,
            renderer: CpuRenderer::new(),
            frame_idx: 0,
            first_pixel_ms: None,
            frame_samples_ms: Vec::with_capacity(cap),
            idle_deadline: None,
            idle_cpu_start: 0.0,
            reported: false,
        }
    }

    fn finish(&mut self, event_loop: &ActiveEventLoop) {
        if self.reported {
            return;
        }
        self.reported = true;
        let idle_cpu_ms = (metrics::process_cpu_ms() - self.idle_cpu_start).max(0.0);
        let report = build_report(
            "probe-cpu",
            "software (softbuffer)",
            &self.args,
            self.first_pixel_ms.unwrap_or(0.0),
            &self.frame_samples_ms,
            idle_cpu_ms,
            "",
        );
        println!("{}", report.to_json_line());
        event_loop.exit();
    }

    fn start_idle(&mut self, event_loop: &ActiveEventLoop) {
        if self.idle_deadline.is_some() {
            return;
        }
        self.idle_cpu_start = metrics::process_cpu_ms();
        let deadline = Instant::now() + self.args.idle_duration();
        self.idle_deadline = Some(deadline);
        event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
        if self.args.idle_secs == 0 {
            self.finish(event_loop);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("probe-cpu")
            .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
            .with_resizable(false)
            .with_active(false);
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };
        let context = match Context::new(window.clone()) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("failed to create softbuffer context: {e}");
                event_loop.exit();
                return;
            }
        };
        let mut surface = match Surface::new(&context, window.clone()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("failed to create softbuffer surface: {e}");
                event_loop.exit();
                return;
            }
        };
        if let (Some(nw), Some(nh)) = (NonZeroU32::new(WIDTH), NonZeroU32::new(HEIGHT)) {
            let _ = surface.resize(nw, nh);
        }
        window.request_redraw();
        self.window = Some(window);
        self.surface = Some(surface);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.finish(event_loop);
            }
            WindowEvent::RedrawRequested => {
                let Some(surface) = self.surface.as_mut() else {
                    return;
                };
                let size = self
                    .window
                    .as_ref()
                    .map(|w| w.inner_size())
                    .unwrap_or_default();
                let w = size.width.max(1);
                let h = size.height.max(1);
                if let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) {
                    let _ = surface.resize(nw, nh);
                }

                let t0 = Instant::now();
                let phase = scene::frame_phase(self.frame_idx, self.args.no_anim);
                let Ok(mut buffer) = surface.buffer_mut() else {
                    eprintln!("failed to acquire softbuffer buffer");
                    event_loop.exit();
                    return;
                };
                self.renderer.render(&mut buffer, w, h, phase);
                if let Err(e) = buffer.present() {
                    eprintln!("failed to present softbuffer frame: {e}");
                    event_loop.exit();
                    return;
                }
                let dt_ms = elapsed_ms(t0);

                if self.first_pixel_ms.is_none() {
                    self.first_pixel_ms = Some(elapsed_ms(self.start));
                    if self.args.no_anim {
                        self.start_idle(event_loop);
                        return;
                    }
                } else if !self.args.no_anim {
                    self.frame_samples_ms.push(dt_ms);
                }

                self.frame_idx = self.frame_idx.saturating_add(1);
                if self.frame_idx <= self.args.frames {
                    if let Some(win) = &self.window {
                        win.request_redraw();
                    }
                } else {
                    self.start_idle(event_loop);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(deadline) = self.idle_deadline {
            if Instant::now() >= deadline {
                self.finish(event_loop);
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
        }
    }
}

fn main() {
    let start = Instant::now();
    let args = match ProbeArgs::parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("argument error: {e}");
            std::process::exit(2);
        }
    };
    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("failed to create event loop: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App::new(start, args);
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("event loop error: {e}");
        std::process::exit(1);
    }
}
