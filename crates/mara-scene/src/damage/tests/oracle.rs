use super::*;

const W: usize = 64;
const H: usize = 48;
const VIEW: (u32, u32) = (W as u32, H as u32);
type Pixels = [u32; W * H];

#[derive(Clone, Debug)]
enum Item {
    Rect(IntRect, u8),
    Layer {
        area: IntRect,
        radius: i32,
        backdrop: bool,
        children: Vec<Item>,
    },
}

fn paint(items: &[Item], canvas: &mut Pixels) {
    for item in items {
        match item {
            Item::Rect(area, color) => {
                for (i, dst) in canvas.iter_mut().enumerate() {
                    if inside(*area, i) {
                        *dst = u32::from(*color);
                    }
                }
            }
            Item::Layer {
                area,
                radius,
                backdrop,
                children,
            } => {
                if *backdrop {
                    let behind = *canvas;
                    for (i, dst) in canvas.iter_mut().enumerate() {
                        if inside(*area, i) {
                            *dst = sample(&behind, i, *radius);
                        }
                    }
                }
                let mut group = [0; W * H];
                paint(children, &mut group);
                for (i, dst) in canvas.iter_mut().enumerate() {
                    if inside(*area, i) {
                        let group_color = sample(&group, i, *radius);
                        if group_color != 0 {
                            *dst = group_color;
                        }
                    }
                }
            }
        }
    }
}

fn inside(area: IntRect, index: usize) -> bool {
    let (x, y) = ((index % W) as i32, (index / W) as i32);
    area.x <= x && x < area.right() && area.y <= y && y < area.bottom()
}

fn sample(src: &Pixels, index: usize, radius: i32) -> u32 {
    let (x, y) = ((index % W) as i32, (index / W) as i32);
    let mut sum = 0_u32;
    for yy in (y - radius).max(0)..=(y + radius).min(H as i32 - 1) {
        for xx in (x - radius).max(0)..=(x + radius).min(W as i32 - 1) {
            sum = sum.wrapping_add(src[yy as usize * W + xx as usize]);
        }
    }
    sum
}

fn emit(items: &[Item], scene: &mut Scene) {
    for item in items {
        match item {
            Item::Rect(area, color) => {
                scene.push(Op::Rect(RectOp::new(
                    Rect::from(*area),
                    Color::rgb8(*color, 0, 0),
                )));
            }
            Item::Layer {
                area,
                radius,
                backdrop,
                children,
            } => {
                let mut layer = Layer::new(Rect::from(*area));
                layer.filters = Arc::from([Filter::Blur(*radius as f32 / 3.0)]);
                if *backdrop {
                    let mut effect = Backdrop::new(Rect::from(*area));
                    effect.filters = layer.filters.clone();
                    layer.backdrop = Some(Arc::new(effect));
                }
                scene.push_layer(layer);
                emit(children, scene);
                scene.pop_layer();
            }
        }
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: u32) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.0 >> 32) % u64::from(n)) as usize
    }

    fn item(&mut self, depth: usize) -> Item {
        let x = self.next(W as u32) as i32 - 3;
        let y = self.next(H as u32) as i32 - 3;
        if depth < 2 && self.next(3) == 0 {
            Item::Layer {
                area: IntRect::new(x, y, self.next(22) as i32 + 5, self.next(22) as i32 + 5),
                radius: 1 + self.next(3) as i32,
                backdrop: self.next(2) == 0,
                children: (0..5).map(|_| self.item(depth + 1)).collect(),
            }
        } else {
            Item::Rect(
                IntRect::new(x, y, self.next(8) as i32 + 1, self.next(8) as i32 + 1),
                1 + self.next(255) as u8,
            )
        }
    }

    fn edit(&mut self, items: &mut Vec<Item>, depth: usize) {
        if items.is_empty() {
            items.push(self.item(depth));
            return;
        }
        let i = self.next(items.len() as u32);
        match self.next(5) {
            0 => items.insert(i, self.item(depth)),
            1 => {
                items.remove(i);
            }
            2 => {
                let j = self.next(items.len() as u32);
                items.swap(i, j);
            }
            3 if matches!(items[i], Item::Layer { .. }) => {
                if let Item::Layer { children, .. } = &mut items[i] {
                    self.edit(children, depth + 1);
                }
            }
            _ => items[i] = self.item(depth),
        }
    }
}

#[test]
fn seeded_diff_contains_every_changed_pixel_in_the_brute_force_model() {
    let mut rng = Rng(0xc7ef_d172_6bb3_a06b);
    let mut partial = 0;
    let mut changed_pixels = 0;
    let mut tracker = DamageTracker::new();
    for case in 0..350 {
        let old: Vec<_> = (0..9).map(|_| rng.item(0)).collect();
        let mut new = old.clone();
        let edits = 1 + rng.next(5);
        for _ in 0..edits {
            rng.edit(&mut new, 0);
        }

        let to_scene = |items: &[Item]| {
            let mut scene = Scene::new(VIEW, Color::TRANSPARENT);
            emit(items, &mut scene);
            scene
        };
        tracker.update(&to_scene(&old));
        let damage = tracker.update(&to_scene(&new));

        let mut before = [0; W * H];
        let mut after = [0; W * H];
        paint(&old, &mut before);
        paint(&new, &mut after);
        partial += usize::from(matches!(damage, Damage::Rects(_)));
        for (i, (a, b)) in before.iter().zip(after).enumerate() {
            if *a != b {
                changed_pixels += 1;
                let point = ((i % W) as i32, (i / W) as i32);
                assert!(
                    covered(damage, point, VIEW),
                    "case {case} missed {point:?}: {damage:?}\nold={old:?}\nnew={new:?}"
                );
            }
        }
    }
    assert!(partial > 200 && changed_pixels > 9000);
}
