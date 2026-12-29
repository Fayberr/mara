//! Compare Inter text coverage with an installed headless Chromium.
//!
//! scripts/cargo run --release --manifest-path crates/mara-cpu/examples/chrome-contrast/Cargo.toml -- /path/to/chrome
use mara_cpu::{CpuRenderer, Target};
use mara_scene::{Damage, Layer, Op, Scene};
use mara_text::{Constraints, LineHeight, TextStyle, TextSystem, TextWrap};
use mara_types::{Color, Point, Rect};
use std::error::Error;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::Command;

const WIDTH: u32 = 680;
const ROW: u32 = 38;
const TEXT: &str = "The quick brown fox jumps over the lazy dog 012345";
const SIZES: [u32; 4] = [12, 14, 16, 24];
const PAIRS: [(u32, u32); 6] = [
    (0x131a24, 0xffffff),
    (0xffffff, 0x141b29),
    (0xffffff, 0x2563eb),
    (0xffe6a8, 0x452140),
    (0x0d402a, 0xa2e9ba),
    (0x8ddafd, 0x23356b),
];
const HEIGHT: u32 = ROW * (SIZES.len() * PAIRS.len()) as u32;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)?
            .as_nanos();
        let path = std::env::temp_dir().join(format!("mara-chrome-{}-{stamp}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let chrome = std::env::args_os()
        .nth(1)
        .ok_or("Pass the installed Chrome or Chromium executable")?;
    let scratch = Scratch::new()?;
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../assets/test-fonts");
    let font = fs::read(assets.join("InterVariable.ttf"))?;
    let chrome = browser(&chrome, &scratch.0, &font)?;
    let lcd = mara(&font, false);
    let gray = mara(&font, true);
    println!("Average ink per pixel, projected along foreground minus background");
    println!("size  foreground/background    Chrome    Mara LCD  relative   Mara gray relative");
    let (mut lcd_max, mut gray_max) = (0.0_f64, 0.0_f64);
    for (row, (size, fg, bg)) in rows().enumerate() {
        let start = row * (ROW * WIDTH) as usize;
        let end = start + (ROW * WIDTH) as usize;
        let c = ink(&chrome[start..end], fg, bg);
        let l = ink(&lcd[start..end], fg, bg);
        let g = ink(&gray[start..end], fg, bg);
        let err = |x: f64| 100.0 * (x / c - 1.0);
        lcd_max = lcd_max.max(err(l).abs());
        gray_max = gray_max.max(err(g).abs());
        println!(
            "{size:4}  #{fg:06x}/#{bg:06x}         {c:.5}  {l:.5} {:+7.2}%  {g:.5} {:+7.2}%",
            err(l),
            err(g)
        );
    }
    println!("Largest absolute relative error {lcd_max:.2}% LCD and {gray_max:.2}% grayscale");
    Ok(())
}

fn rows() -> impl Iterator<Item = (u32, u32, u32)> {
    SIZES
        .into_iter()
        .flat_map(|size| PAIRS.into_iter().map(move |(fg, bg)| (size, fg, bg)))
}

fn browser(
    chrome: &std::ffi::OsStr,
    scratch: &Path,
    font: &[u8],
) -> Result<Vec<u32>, Box<dyn Error>> {
    fs::write(scratch.join("Inter.ttf"), font)?;
    let mut html = format!(
        "<!doctype html><meta charset=utf-8><style>@font-face{{font-family:Fixture;src:url(Inter.ttf);font-weight:100 900;font-display:block}}body{{margin:0}}div{{box-sizing:border-box;height:{ROW}px;padding-left:12px;white-space:nowrap;overflow:hidden;font-family:Fixture;font-weight:500;line-height:{ROW}px}}</style>"
    );
    for (size, fg, bg) in rows() {
        write!(
            html,
            "<div style='font-size:{size}px;color:#{fg:06x};background:#{bg:06x}'>{TEXT}</div>"
        )?;
    }
    html.push_str("<script>document.fonts.load('500 14px Fixture').then(f=>{if(f.length===1){const m=document.createElement('i');m.style='position:absolute;top:0;left:0;width:1px;height:1px;background:#010203';document.body.append(m)}})</script>");
    let html_path = scratch.join("fixture.html");
    fs::write(&html_path, html)?;
    let png = scratch.join("chrome.png");
    let result = Command::new(chrome)
        .arg("--headless")
        .arg("--no-first-run")
        // This fixture contains only generated markup and a bundled local font.
        .arg("--no-sandbox")
        .arg("--host-resolver-rules=MAP * ~NOTFOUND")
        .arg("--disable-background-networking")
        .arg("--force-device-scale-factor=1")
        .arg("--virtual-time-budget=2000")
        .arg(format!("--window-size={WIDTH},{HEIGHT}"))
        .arg(format!(
            "--user-data-dir={}",
            scratch.join("profile").display()
        ))
        .arg(format!("--screenshot={}", png.display()))
        .arg(format!("file://{}", html_path.display()))
        .output()?;
    if !result.status.success() {
        return Err(format!(
            "Chromium exited {}\n{}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        )
        .into());
    }
    let mut decoder = png::Decoder::new(BufReader::new(File::open(png)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut bytes = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("invalid screenshot dimensions")?
    ];
    let info = reader.next_frame(&mut bytes)?;
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return Err("expected RGB screenshot".into()),
    };
    if (info.width, info.height) != (WIDTH, HEIGHT) {
        return Err("unexpected Chromium screenshot size".into());
    }
    if bytes[..3] != [1, 2, 3] {
        return Err("Chromium did not confirm that the Inter fixture loaded".into());
    }
    bytes[..3].copy_from_slice(&[0xff; 3]);
    Ok(bytes[..info.buffer_size()]
        .chunks_exact(channels)
        .map(|p| u32::from_be_bytes([255, p[0], p[1], p[2]]))
        .collect())
}

fn mara(font: &[u8], gray: bool) -> Vec<u32> {
    let mut glyphs = TextSystem::with_fonts_only(vec![font.to_vec()]);
    let mut scene = Scene::new((WIDTH, HEIGHT), Color::WHITE);
    for (i, (size, fg, bg)) in rows().enumerate() {
        let y = (i as u32 * ROW) as f32;
        let bounds = Rect::new(0.0, y, WIDTH as f32, ROW as f32);
        scene.push(Op::Rect(mara_scene::RectOp::new(bounds, Color::hex(bg))));
        if gray {
            let mut layer = Layer::new(bounds);
            // Isolation renders grayscale. Group opacity still rounds to 255.
            layer.opacity = 0.999;
            scene.push_layer(layer);
        }
        let style = TextStyle {
            family: "Inter".into(),
            size: size as f32,
            weight: 500,
            color: Color::hex(fg),
            wrap: TextWrap::NoWrap,
            line_height: LineHeight::Px(ROW as f32),
            ..TextStyle::default()
        };
        glyphs
            .layout(&TEXT.into(), &style, Constraints::default())
            .paint(Point::new(12.0, y), &mut scene);
        if gray {
            scene.pop_layer();
        }
    }
    let mut pixels = vec![0; (WIDTH * HEIGHT) as usize];
    CpuRenderer::new().render(
        &scene,
        &Damage::Full,
        &mut glyphs,
        &mut Target::new(&mut pixels, WIDTH, HEIGHT),
    );
    pixels
}

fn ink(pixels: &[u32], fg: u32, bg: u32) -> f64 {
    let delta = |pixel: u32, channel: usize| {
        (pixel >> (8 * channel) & 255) as f64 - (bg >> (8 * channel) & 255) as f64
    };
    let squared: f64 = (0..3).map(|c| delta(fg, c).powi(2)).sum();
    pixels
        .iter()
        .map(|&px| (0..3).map(|c| delta(px, c) * delta(fg, c)).sum::<f64>() / squared)
        .sum::<f64>()
        / pixels.len() as f64
}
