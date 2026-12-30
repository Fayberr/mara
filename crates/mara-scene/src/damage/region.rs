use super::bounds::Bounds;
use mara_types::IntRect;

const MAX_RECTS: usize = 8;

/// Which pixels of a physical-size scene must be rendered again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Damage {
    #[default]
    None,
    Full,
    Rects(DamageRects),
}

impl Damage {
    /// Builds a partial region, coalescing rectangles if there are more than eight.
    pub fn from_rects(rects: impl IntoIterator<Item = IntRect>) -> Self {
        let mut region = Region::default();
        for rect in rects {
            region.add(Bounds::from_pixels(rect));
        }
        region.into_damage()
    }

    /// Combines invalidations from the frames since a presentation buffer was used.
    /// Full remains full. The window size is only needed when resolving rectangles.
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        match (*self, *other) {
            (Self::Full, _) | (_, Self::Full) => Self::Full,
            (Self::None, damage) | (damage, Self::None) => damage,
            (Self::Rects(a), Self::Rects(b)) => {
                Self::from_rects(a.as_slice().iter().chain(b.as_slice()).copied())
            }
        }
    }

    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// Resolves full damage and clips partial damage to the supplied window size.
    pub fn rects(&self, size: (u32, u32)) -> impl ExactSizeIterator<Item = IntRect> {
        let window = Bounds::window(size).to_pixels();
        let mut rects = DamageRects::default();
        match self {
            Self::None => {}
            Self::Full if !window.is_empty() => rects.push(window),
            Self::Full => {}
            Self::Rects(stored) => {
                for &rect in stored.as_slice() {
                    if let Some(clipped) = rect.intersect(window) {
                        rects.push(clipped);
                    }
                }
            }
        }
        rects.rects.into_iter().take(usize::from(rects.len))
    }

    /// Area of finalized damage. Overlapping rectangles are painted separately.
    pub(super) fn painted_area(&self, window: Bounds) -> f64 {
        match self {
            Self::None => 0.0,
            Self::Full => window.area(),
            Self::Rects(rects) => rects.iter().map(|&r| Bounds::from_pixels(r).area()).sum(),
        }
    }
}

/// Inline storage for up to eight integer damage rectangles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DamageRects {
    rects: [IntRect; MAX_RECTS],
    len: u8,
}

impl DamageRects {
    pub fn as_slice(&self) -> &[IntRect] {
        &self.rects[..usize::from(self.len)]
    }

    fn push(&mut self, rect: IntRect) {
        self.rects[usize::from(self.len)] = rect;
        self.len += 1;
    }
}

impl std::ops::Deref for DamageRects {
    type Target = [IntRect];

    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Region {
    rects: [Bounds; MAX_RECTS + 1],
    len: usize,
}

impl Default for Region {
    fn default() -> Self {
        Self {
            rects: [Bounds::EMPTY; MAX_RECTS + 1],
            len: 0,
        }
    }
}

impl Region {
    pub(super) fn bounds(&self) -> &[Bounds] {
        &self.rects[..self.len]
    }

    pub(super) fn add(&mut self, rect: Bounds) {
        if !rect.has_area() || self.bounds().iter().any(|other| other.contains(rect)) {
            return;
        }

        let mut index = 0;
        while index < self.len {
            if rect.contains(self.rects[index]) {
                self.remove(index);
            } else {
                index += 1;
            }
        }
        self.rects[self.len] = rect;
        self.len += 1;
        if self.len > MAX_RECTS {
            self.merge_cheapest();
        }
    }

    fn remove(&mut self, index: usize) {
        self.len -= 1;
        self.rects[index] = self.rects[self.len];
    }

    fn merge_cheapest(&mut self) {
        let mut best = (0, 1, f64::INFINITY);
        for (i, &a) in self.bounds().iter().enumerate() {
            for (j, &b) in self.bounds().iter().enumerate().skip(i + 1) {
                let waste = a.union(b).area() - (a.area() + b.area() - a.intersect(b).area());
                if waste < best.2 {
                    best = (i, j, waste);
                }
            }
        }
        let (i, j, _) = best;
        let merged = self.rects[i].union(self.rects[j]);
        self.remove(j);
        self.remove(i);
        self.add(merged);
    }

    /// Every rectangle is painted on its own, overlaps twice. Joins the pairs
    /// whose union is no more to paint than the two of them apart, such as a
    /// pane at its old and its new place.
    pub(super) fn coalesce(&mut self) {
        let mut i = 0;
        while i + 1 < self.len {
            let a = self.rects[i];
            let worth = (i + 1..self.len).find(|&j| {
                let b = self.rects[j];
                a.union(b).area() <= a.area() + b.area()
            });
            match worth {
                Some(j) => {
                    let joined = a.union(self.rects[j]);
                    self.remove(j);
                    self.remove(i);
                    self.add(joined);
                    // The larger one may now be worth joining with others.
                    i = 0;
                }
                None => i += 1,
            }
        }
    }

    pub(super) fn finish(self, window: Bounds) -> Damage {
        let mut clipped = Self::default();
        for &rect in self.bounds() {
            clipped.add(rect.intersect(window).round_out());
        }
        clipped.coalesce();
        let threshold = window.area() * 0.7;
        if clipped.bounds().iter().map(|rect| rect.area()).sum::<f64>() > threshold
            && clipped.covered_area() > threshold
        {
            Damage::Full
        } else {
            clipped.into_damage()
        }
    }

    fn covered_area(&self) -> f64 {
        // Sweep across the at most sixteen rectangle edges, counting overlapping
        // y intervals once in each strip.
        let mut x = [0.0; MAX_RECTS * 2];
        for (edges, rect) in x.as_chunks_mut::<2>().0.iter_mut().zip(self.bounds()) {
            edges.copy_from_slice(&[rect.left, rect.right]);
        }
        let x = &mut x[..self.len * 2];
        x.sort_unstable_by(f64::total_cmp);

        let mut area = 0.0;
        for edges in x.windows(2) {
            let (left, right) = (edges[0], edges[1]);
            if left == right {
                continue;
            }
            let mut y = [(0.0, 0.0); MAX_RECTS];
            let mut len = 0;
            for rect in self.bounds() {
                if rect.left < right && rect.right > left {
                    y[len] = (rect.top, rect.bottom);
                    len += 1;
                }
            }
            y[..len].sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let (mut bottom, mut coverage) = (f64::NEG_INFINITY, 0.0);
            for &(start, end) in &y[..len] {
                coverage += (end - bottom.max(start)).max(0.0);
                bottom = bottom.max(end);
            }
            area += (right - left) * coverage;
        }
        area
    }

    fn into_damage(self) -> Damage {
        let mut rects = DamageRects::default();
        for rect in self.bounds() {
            let pixels = rect.to_pixels();
            if !pixels.is_empty() {
                rects.push(pixels);
            }
        }
        if rects.len == 0 {
            Damage::None
        } else {
            Damage::Rects(rects)
        }
    }
}
