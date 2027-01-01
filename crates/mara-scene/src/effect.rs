//! Effects of elements: app code that paints a box, changes what is drawn in it, or changes
//! what is behind it. A renderer runs the WGSL on the graphics card, or a function per pixel.

use crate::{Brush, Image, Sampling};
use mara_types::{Affine, Color, Insets, Point, Rect, SharedStr, Size};
use std::fmt::{self, Write as _};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Follows the application's source, so that its line numbers stay.
const HELPERS: &str = include_str!("effect.wgsl");

/// Follows the helpers where an effect has pictures.
const IMAGE_HELPERS: &str = include_str!("effect_images.wgsl");

/// How many pictures an effect can have.
pub const MAX_IMAGES: usize = 4;

/// The fields of `Params` in front of those of the application.
const HEADER: &str = "struct Params {
    mara_forward: vec4<f32>,
    mara_inverse: vec4<f32>,
    mara_origin: vec4<f32>,
    mara_box: vec4<f32>,
    mara_pointer: vec4<f32>,
";
const HEADER_FLOATS: usize = 20;

/// What one parameter holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParamKind {
    Number,
    Point,
    /// Straight alpha, sRGB encoded.
    Color,
}

impl ParamKind {
    fn floats(self) -> usize {
        match self {
            Self::Number => 1,
            Self::Point => 2,
            Self::Color => 4,
        }
    }
}

/// A named parameter of an effect.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EffectParam {
    pub name: SharedStr,
    pub kind: ParamKind,
    /// The length of an array, `None` for a single value.
    pub count: Option<usize>,
}

impl EffectParam {
    /// How many numbers it takes in [`ElementEffect::values`].
    pub fn floats(&self) -> usize {
        self.kind.floats() * self.count.unwrap_or(1)
    }

    /// Alignment and size in the uniform block, in floats.
    fn room(&self) -> (usize, usize) {
        match self.count {
            Some(count) => (4, 4 * count),
            None => (self.kind.floats(), self.kind.floats()),
        }
    }
}

/// Paints one pixel of an effect on the processor. Returns straight alpha, sRGB encoded.
pub type EffectCpu = fn(&EffectPixel<'_>) -> Color;

/// What an effect is made of. Shared by all its uses.
pub struct EffectCode {
    id: u64,
    wgsl: SharedStr,
    params: Box<[EffectParam]>,
    images: usize,
    lines: u32,
    cpu: Option<EffectCpu>,
    origin: SharedStr,
    told: AtomicBool,
}

impl fmt::Debug for EffectCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EffectCode")
            .field("origin", &self.origin)
            .field("params", &self.params)
            .finish_non_exhaustive()
    }
}

impl PartialEq for EffectCode {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl EffectCode {
    /// `source` defines `fn paint(at: Place) -> vec4<f32>`. `origin` names the effect in
    /// messages, best with the place where it is made. `images` is the number of its pictures.
    pub fn new(
        source: &str,
        params: impl Into<Box<[EffectParam]>>,
        images: usize,
        cpu: Option<EffectCpu>,
        origin: impl Into<SharedStr>,
    ) -> Self {
        let params = params.into();
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        params.hash(&mut hasher);
        let images = images.min(MAX_IMAGES);
        images.hash(&mut hasher);
        cpu.map(|cpu| cpu as usize).hash(&mut hasher);
        let mut wgsl = format!("{source}\n{HEADER}");
        if images > 0 {
            let _ = writeln!(wgsl, "    mara_images: array<vec4<f32>, {MAX_IMAGES}>,");
        }
        for param in &params {
            let kind = match (param.kind, param.count) {
                (_, Some(count)) => format!("array<vec4<f32>, {count}>"),
                (ParamKind::Number, None) => "f32".to_owned(),
                (ParamKind::Point, None) => "vec2<f32>".to_owned(),
                (ParamKind::Color, None) => "vec4<f32>".to_owned(),
            };
            // Writing to a string does not fail.
            let _ = writeln!(wgsl, "    {}: {kind},", param.name);
        }
        wgsl.push_str("}\n");
        wgsl.push_str(HELPERS);
        if images > 0 {
            wgsl.push_str(IMAGE_HELPERS);
        }
        Self {
            id: hasher.finish(),
            wgsl: wgsl.into(),
            params,
            images,
            lines: source.lines().count() as u32,
            cpu,
            origin: origin.into(),
            told: AtomicBool::new(false),
        }
    }

    /// The same for the same source, parameters and function.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The source with the parameters and Mara's helpers behind it.
    pub fn wgsl(&self) -> &SharedStr {
        &self.wgsl
    }

    /// How many of its lines the application wrote. They are the first ones.
    pub fn lines(&self) -> u32 {
        self.lines
    }

    pub fn params(&self) -> &[EffectParam] {
        &self.params
    }

    pub fn cpu(&self) -> Option<EffectCpu> {
        self.cpu
    }

    /// What messages call it.
    pub fn origin(&self) -> &SharedStr {
        &self.origin
    }

    /// True the first time, so that a message about it is printed once.
    pub fn tell(&self) -> bool {
        !self.told.swap(true, Ordering::Relaxed)
    }
}

/// A picture an effect reads, and how.
#[derive(Clone, Debug)]
pub struct EffectImage {
    pub image: Image,
    /// Smooth between its pixels, or each pixel as a hard square.
    pub sampling: Sampling,
    /// Whether it goes on beside itself. Otherwise its edge does.
    pub repeat: bool,
}

impl EffectImage {
    /// Smooth, and with its edge going on.
    pub fn new(image: Image) -> Self {
        Self {
            image,
            sampling: Sampling::Linear,
            repeat: false,
        }
    }

    /// Shows each pixel as a hard square.
    pub fn sharp(mut self) -> Self {
        self.sampling = Sampling::Nearest;
        self
    }

    /// Lets it go on beside itself.
    pub fn repeat(mut self) -> Self {
        self.repeat = true;
        self
    }

    fn is_smooth(&self) -> bool {
        self.sampling != Sampling::Nearest
    }

    /// Whether all of its pixels are there.
    pub fn is_whole(&self) -> bool {
        let (w, h) = self.image.size;
        let count = (w as usize).checked_mul(h as usize);
        w > 0 && h > 0 && count == Some(self.image.pixels.len())
    }

    /// The premultiplied pixel at a position, which may be outside.
    fn texel(&self, x: i32, y: i32) -> u32 {
        let (w, h) = (self.image.size.0 as i32, self.image.size.1 as i32);
        let (x, y) = match self.repeat {
            true => (x.rem_euclid(w), y.rem_euclid(h)),
            false => (x.clamp(0, w - 1), y.clamp(0, h - 1)),
        };
        self.image.pixels[y as usize * w as usize + x as usize]
    }
}

impl From<Image> for EffectImage {
    fn from(image: Image) -> Self {
        Self::new(image)
    }
}

impl PartialEq for EffectImage {
    fn eq(&self, other: &Self) -> bool {
        let key = |e: &Self| (e.image.id, e.image.revision, e.image.size);
        key(self) == key(other) && self.sampling == other.sampling && self.repeat == other.repeat
    }
}

/// What an effect reads and replaces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EffectInput {
    /// Nothing: it paints a shape.
    #[default]
    None,
    /// What has been drawn so far in the layer around it, which it replaces. The layer must
    /// have a surface of its own, and the operation must be directly in it.
    Layer,
    /// What is behind a [`Backdrop`](crate::Backdrop).
    Behind,
}

/// One use of an effect, with the values of its parameters.
#[derive(Clone, Debug)]
pub struct ElementEffect {
    pub code: Arc<EffectCode>,
    /// The numbers of all parameters, one after the other.
    pub values: Arc<[f32]>,
    pub images: Arc<[EffectImage]>,
    /// Device pixels per logical pixel, before the transform of the operation.
    pub scale: f32,
    /// Seconds.
    pub time: f32,
    /// In logical pixels from the corner of the box, with whether it is over it.
    pub pointer: Option<(Point, bool)>,
    /// How far from a pixel it may read, in device pixels.
    pub reach: f32,
    pub input: EffectInput,
    /// How much larger the box is on each side than the shape that is painted, in device
    /// pixels before the transform.
    pub outset: Insets,
    /// Painted where neither the WGSL nor a function can be used.
    pub stand_in: Option<Brush>,
}

impl ElementEffect {
    /// How many whole pixels around a pixel it may read.
    pub fn halo(&self) -> i32 {
        match self.input {
            EffectInput::None => 0,
            _ if self.reach.is_finite() => (self.reach.max(0.0).ceil() as i32).saturating_add(1),
            _ => i32::MAX,
        }
    }

    /// Ready to paint the shape within `rect` under `transform`. `None` if nothing of it can show.
    /// `texel` gives premultiplied pixels of what it reads, also outside of it.
    pub fn frame<'a>(
        &'a self,
        rect: Rect,
        transform: Affine,
        texel: &'a dyn Fn(i32, i32) -> u32,
    ) -> Option<EffectFrame<'a>> {
        let Insets {
            top,
            right,
            bottom,
            left,
        } = self.outset;
        let rect = rect.inset(Insets::new(-top, -right, -bottom, -left));
        let Affine([a, b, c, d, _, _]) = transform;
        let forward = [a, b, c, d].map(|v| v * self.scale);
        let Affine([a, b, c, d, _, _]) =
            Affine([forward[0], forward[1], forward[2], forward[3], 0.0, 0.0]).inverse()?;
        Some(EffectFrame {
            effect: self,
            forward,
            inverse: [a, b, c, d],
            origin: transform.transform_point(rect.origin()),
            size: Size::new(rect.width / self.scale, rect.height / self.scale),
            texel,
        })
    }

    /// The bytes of `Params` for the shape within `rect` under `transform`. The pictures are
    /// side by side in one texture, each as far from its left edge as `offsets` says.
    pub fn uniforms(&self, rect: Rect, transform: Affine, offsets: &[u32]) -> Option<Vec<u8>> {
        let frame = self.frame(rect, transform, &|_, _| 0)?;
        let mut floats: Vec<f32> = Vec::with_capacity(HEADER_FLOATS + self.values.len() * 2);
        floats.extend(frame.forward);
        floats.extend(frame.inverse);
        let reads = match self.input {
            EffectInput::None => 0.0,
            EffectInput::Layer => 1.0,
            EffectInput::Behind => 2.0,
        };
        floats.extend([frame.origin.x, frame.origin.y, self.reach.max(0.0), reads]);
        floats.extend([frame.size.width, frame.size.height, self.scale, self.time]);
        let (pointer, hover) = frame.pointer();
        floats.extend([pointer.x, pointer.y, hover, 0.0]);
        if self.code.images > 0 {
            for i in 0..MAX_IMAGES {
                floats.extend(match (self.images.get(i), offsets.get(i)) {
                    (Some(e), Some(&x)) => {
                        let (w, h) = e.image.size;
                        let mode = u8::from(e.is_smooth()) + 2 * u8::from(e.repeat);
                        [x as f32, w as f32, h as f32, f32::from(mode)]
                    }
                    _ => [0.0; 4],
                });
            }
        }
        let mut values = self.values.iter().copied();
        for param in &self.code.params {
            let (align, room) = param.room();
            floats.resize(floats.len().next_multiple_of(align), 0.0);
            let end = floats.len() + room;
            let each = param.kind.floats();
            for _ in 0..param.count.unwrap_or(1) {
                floats.extend(values.by_ref().take(each));
                if param.count.is_some() {
                    floats.resize(floats.len().next_multiple_of(4), 0.0);
                }
            }
            // Also where there are fewer values than declared.
            floats.resize(end, 0.0);
        }
        floats.resize(floats.len().next_multiple_of(4), 0.0);
        Some(floats.iter().flat_map(|v| v.to_le_bytes()).collect())
    }
}

/// An effect placed on the screen, to paint pixels of it on the processor.
pub struct EffectFrame<'a> {
    effect: &'a ElementEffect,
    /// Logical pixels of the box to device pixels, and back, without the move.
    forward: [f32; 4],
    inverse: [f32; 4],
    /// The device position of the top left corner of the box.
    origin: Point,
    size: Size,
    texel: &'a dyn Fn(i32, i32) -> u32,
}

impl fmt::Debug for EffectFrame<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EffectFrame")
            .field("effect", self.effect)
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

fn apply([a, b, c, d]: [f32; 4], x: f32, y: f32) -> Point {
    Point::new(a * x + c * y, b * x + d * y)
}

impl EffectFrame<'_> {
    fn pointer(&self) -> (Point, f32) {
        let (at, over) = self.effect.pointer.unwrap_or_default();
        (at, f32::from(u8::from(over)))
    }

    /// Paints the pixel with its center at `device`.
    pub fn pixel(&self, paint: EffectCpu, device: Point) -> Color {
        let pos = apply(
            self.inverse,
            device.x - self.origin.x,
            device.y - self.origin.y,
        );
        let (pointer, hover) = self.pointer();
        paint(&EffectPixel {
            pos,
            uv: Point::new(pos.x / self.size.width, pos.y / self.size.height),
            size: self.size,
            scale: self.effect.scale,
            time: self.effect.time,
            pointer,
            hover,
            device,
            frame: self,
        })
    }
}

/// What the processor version of an effect works with: the same as `Place` in WGSL.
///
/// ```
/// use mara_scene::effect::EffectPixel;
/// use mara_types::Color;
///
/// // fn paint(at: Place) -> vec4<f32> {
/// //     let color = picture(at.pos);
/// //     return vec4<f32>(color.xyz * params.light, color.w);
/// // }
/// fn paint(at: &EffectPixel<'_>) -> Color {
///     let color = at.picture(at.pos);
///     let light = at.number("light");
///     Color::new(color.r * light, color.g * light, color.b * light, color.a)
/// }
/// ```
#[derive(Debug)]
pub struct EffectPixel<'a> {
    /// From the top left corner of the box, in logical pixels, turned and scaled with it.
    pub pos: Point,
    /// The same from 0 to 1. Outside of that range beyond the box.
    pub uv: Point,
    /// Width and height of the box in logical pixels.
    pub size: Size,
    /// Device pixels per logical pixel, without transforms.
    pub scale: f32,
    /// Seconds it has been shown, 0 unless the effect is timed.
    pub time: f32,
    /// The pointer, measured like `pos`, if the effect follows it.
    pub pointer: Point,
    /// 1 while the pointer is over the box, otherwise 0.
    pub hover: f32,
    device: Point,
    frame: &'a EffectFrame<'a>,
}

impl EffectPixel<'_> {
    fn values(&self, name: &str, kind: ParamKind) -> &[f32] {
        let effect = self.frame.effect;
        let mut start = 0;
        for param in &effect.code.params {
            let end = start + param.floats();
            if *param.name == *name && param.kind == kind {
                return effect.values.get(start..end).unwrap_or(&[]);
            }
            start = end;
        }
        if effect.code.tell() {
            eprintln!(
                "mara: the effect {} has no {kind:?} named `{name}`, 0 is used",
                effect.code.origin
            );
        }
        &[]
    }

    /// The number with this name, 0 if there is none.
    pub fn number(&self, name: &str) -> f32 {
        self.number_at(name, 0)
    }

    pub fn point(&self, name: &str) -> Point {
        self.point_at(name, 0)
    }

    pub fn color(&self, name: &str) -> Color {
        self.color_at(name, 0)
    }

    /// One number of an array, 0 outside of it.
    pub fn number_at(&self, name: &str, index: usize) -> f32 {
        let values = self.values(name, ParamKind::Number);
        values.get(index).copied().unwrap_or(0.0)
    }

    pub fn point_at(&self, name: &str, index: usize) -> Point {
        match self.values(name, ParamKind::Point).as_chunks().0.get(index) {
            Some(&[x, y]) => Point::new(x, y),
            None => Point::ZERO,
        }
    }

    pub fn color_at(&self, name: &str, index: usize) -> Color {
        match self.values(name, ParamKind::Color).as_chunks().0.get(index) {
            Some(&[r, g, b, a]) => Color::new(r, g, b, a),
            None => Color::TRANSPARENT,
        }
    }

    /// A picture at a position from 0 to 1, as `image` in WGSL. The first has the index 0.
    /// Transparent if there is none.
    pub fn image(&self, index: usize, uv: Point) -> Color {
        let images = &self.frame.effect.images;
        let Some(e) = images.get(index).filter(|e| e.is_whole()) else {
            return Color::TRANSPARENT;
        };
        let (x, y) = (uv.x * e.image.size.0 as f32, uv.y * e.image.size.1 as f32);
        match e.is_smooth() {
            true => bilinear(x - 0.5, y - 0.5, &|x, y| e.texel(x, y)),
            false => bilinear(x.floor(), y.floor(), &|x, y| e.texel(x, y)),
        }
    }

    /// Width and height of a picture in its own pixels.
    pub fn image_size(&self, index: usize) -> Size {
        let image = self.frame.effect.images.get(index);
        image.map_or(Size::ZERO, |e| {
            Size::new(e.image.size.0 as f32, e.image.size.1 as f32)
        })
    }

    /// What the effect changes, as `picture` in WGSL: the element with its children, or what
    /// is behind it, at a position measured like [`pos`](Self::pos).
    pub fn picture(&self, pos: Point) -> Color {
        let frame = self.frame;
        if frame.effect.input == EffectInput::None {
            return Color::TRANSPARENT;
        }
        let step = apply(frame.forward, pos.x - self.pos.x, pos.y - self.pos.y);
        let reach = frame.effect.reach.max(0.0);
        // Not `clamp`, which would panic for a reach that is no number.
        let hold = |v: f32| v.max(-reach).min(reach);
        bilinear(
            self.device.x + hold(step.x) - 0.5,
            self.device.y + hold(step.y) - 0.5,
            frame.texel,
        )
    }
}

/// Mixes the four pixels around a position counted in pixels from the center of the first.
fn bilinear(x: f32, y: f32, texel: &dyn Fn(i32, i32) -> u32) -> Color {
    let (left, top) = (x.floor(), y.floor());
    let (tx, ty) = (x - left, y - top);
    let (x, y) = (left as i32, top as i32);
    let get = |dx: i32, dy: i32| {
        let p = texel(x.saturating_add(dx), y.saturating_add(dy));
        [16, 8, 0, 24].map(|shift| ((p >> shift) & 0xff) as f32 / 255.0)
    };
    if tx == 0.0 && ty == 0.0 {
        return straight(get(0, 0));
    }
    let above = lerp(get(0, 0), get(1, 0), tx);
    let below = lerp(get(0, 1), get(1, 1), tx);
    straight(lerp(above, below, ty))
}

fn lerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t)
}

/// A color with its alpha multiplied in, as `premultiplied` in WGSL.
pub fn premultiplied(color: Color) -> [f32; 4] {
    let Color { r, g, b, a } = color;
    [r * a, g * a, b * a, a]
}

/// The opposite of [`premultiplied`].
pub fn straight([r, g, b, a]: [f32; 4]) -> Color {
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    Color::new(r / a, g / a, b / a, a)
}

/// From one color to another without dark edges where one is transparent.
pub fn blend(from: Color, to: Color, amount: f32) -> Color {
    straight(lerp(premultiplied(from), premultiplied(to), amount))
}

/// One color laid on another.
pub fn over(top: Color, bottom: Color) -> Color {
    let (a, b) = (premultiplied(top), premultiplied(bottom));
    straight(std::array::from_fn(|i| a[i] + b[i] * (1.0 - top.a)))
}

/// A random number from 0 to 1 for a whole cell of a grid. The same as on the graphics card.
pub fn random(x: f32, y: f32) -> f32 {
    let cell = |v: f32| (v.floor() as i32).cast_unsigned();
    let mut h = cell(x)
        .wrapping_mul(0x8da6_b343)
        .wrapping_add(cell(y).wrapping_mul(0xd816_3841));
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_215.0
}

/// Smooth noise from 0 to 1, with bumps about one unit wide.
pub fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let ease = |f: f32| f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let (tx, ty) = (ease(x - i), ease(y - j));
    let mix = |a: f32, b: f32, t: f32| a * (1.0 - t) + b * t;
    let top = mix(random(i, j), random(i + 1.0, j), tx);
    let bottom = mix(random(i, j + 1.0), random(i + 1.0, j + 1.0), tx);
    mix(top, bottom, ty)
}

/// Noise from 0 to 1 with finer and finer detail, up to 8 layers of it.
pub fn turbulence(mut x: f32, mut y: f32, layers: i32) -> f32 {
    let (mut sum, mut total, mut size) = (0.0, 0.0, 1.0);
    for _ in 0..layers.clamp(1, 8) {
        sum += noise(x, y) * size;
        total += size;
        size *= 0.5;
        (x, y) = (x * 2.0 + 17.0, y * 2.0 + 31.0);
    }
    sum / total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn param(name: &'static str, kind: ParamKind, count: Option<usize>) -> EffectParam {
        EffectParam {
            name: name.into(),
            kind,
            count,
        }
    }

    fn element(params: Vec<EffectParam>, values: &[f32]) -> ElementEffect {
        ElementEffect {
            code: Arc::new(EffectCode::new("", params, 0, None, "test")),
            values: values.into(),
            images: Arc::default(),
            scale: 2.0,
            time: 0.0,
            pointer: None,
            reach: 3.0,
            input: EffectInput::Layer,
            outset: Insets::ZERO,
            stand_in: None,
        }
    }

    #[test]
    fn uniforms_follow_the_layout_of_wgsl() {
        let effect = element(
            vec![
                param("one", ParamKind::Number, None),
                param("two", ParamKind::Point, None),
                param("list", ParamKind::Number, Some(2)),
                param("four", ParamKind::Color, None),
                param("last", ParamKind::Number, None),
            ],
            &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0],
        );
        let bytes = effect
            .uniforms(Rect::new(10.0, 20.0, 30.0, 40.0), Affine::IDENTITY, &[])
            .unwrap();
        let floats: Vec<f32> = bytes
            .as_chunks()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        assert_eq!(floats[..4], [2.0, 0.0, 0.0, 2.0]);
        assert_eq!(floats[4..8], [0.5, 0.0, 0.0, 0.5]);
        assert_eq!(floats[8..12], [10.0, 20.0, 3.0, 1.0]);
        assert_eq!(floats[12..16], [15.0, 20.0, 2.0, 0.0]);
        // A point starts at an even float, an array and a color at a multiple of four.
        assert_eq!(floats[20..24], [1.0, 0.0, 2.0, 3.0]);
        assert_eq!(floats[24..32], [4.0, 0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 0.0]);
        assert_eq!(floats[32..], [6.0, 7.0, 8.0, 9.0, 10.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_pixel_knows_its_place_in_a_turned_box() {
        fn place(at: &EffectPixel<'_>) -> Color {
            Color::new(at.uv.x, at.uv.y, at.pos.x / 100.0, 1.0)
        }
        let effect = element(Vec::new(), &[]);
        // A box of 40 by 20 device pixels, turned a quarter around the origin.
        let turn = Affine([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]);
        let frame = effect
            .frame(Rect::new(0.0, 0.0, 40.0, 20.0), turn, &|_, _| 0)
            .unwrap();
        let seen = frame.pixel(place, Point::new(-5.0, 30.0));
        assert_eq!([seen.r, seen.g, seen.b], [0.75, 0.25, 0.15]);
    }

    #[test]
    fn reading_stops_at_the_declared_reach() {
        fn far(at: &EffectPixel<'_>) -> Color {
            at.picture(Point::new(at.pos.x + 50.0, at.pos.y))
        }
        let effect = element(Vec::new(), &[]);
        let texel = |x: i32, _: i32| if x == 13 { 0xffff_ffff } else { 0 };
        let frame = effect
            .frame(Rect::new(0.0, 0.0, 200.0, 20.0), Affine::IDENTITY, &texel)
            .unwrap();
        assert_eq!(frame.pixel(far, Point::new(10.5, 4.5)), Color::WHITE);
        assert_eq!(effect.halo(), 4);
    }

    #[test]
    fn noise_stays_in_range_and_is_smooth() {
        let mut before = noise(-3.0, 0.3);
        for i in 0..600 {
            let now = noise(-3.0 + i as f32 * 0.01, 0.3);
            assert!((0.0..=1.0).contains(&now));
            assert!((now - before).abs() < 0.03, "{now} after {before}");
            before = now;
        }
        assert!((0.0..=1.0).contains(&turbulence(1.5, 2.5, 20)));
    }
}
