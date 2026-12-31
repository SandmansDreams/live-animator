//! Pictures that pixel brushes are made of: the shape of a tip, and the grain of paper. They only
//! say how much paint there is, and the color comes from the brush.

/// One size of a picture.
#[derive(PartialEq)]
struct Level {
    size: (usize, usize),
    /// How much paint each pixel lets through. 255 is all of it.
    paint: Vec<u8>,
}

/// A picture of how much paint goes where. It keeps smaller copies of itself, so it's smooth and
/// quick at any size.
#[derive(PartialEq)]
pub struct Grain {
    /// Each half as big as the one before it.
    levels: Vec<Level>,
}

/// The longest side a picture for a brush can have. It's as big as the biggest brush needs.
pub const LONGEST: usize = 2048;

impl std::fmt::Debug for Grain {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (w, h) = self.size();
        write!(f, "Grain({w} × {h})")
    }
}

impl Level {
    /// The next smaller size. Each of its pixels is the average of the ones it covers.
    fn half(&self) -> Level {
        let (w, h) = self.size;
        let size = (w.div_ceil(2), h.div_ceil(2));
        let at = |x: usize, y: usize| u16::from(self.paint[y.min(h - 1) * w + x.min(w - 1)]);
        let paint = (0..size.0 * size.1).map(|n| {
            let (x, y) = (n % size.0 * 2, n / size.0 * 2);
            ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8
        });
        Level { size, paint: paint.collect() }
    }

    /// Between the middles of the four closest pixels, from 0 to 1.
    #[inline]
    fn between(&self, x: f32, y: f32, at: impl Fn(&Level, i64, i64) -> u8) -> f32 {
        let at = |x, y| f32::from(at(self, x, y));
        let (x, y) = (x - 0.5, y - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let (across, down) = (x - left, y - top);
        let (left, top) = (left as i64, top as i64);
        let upper = at(left, top) * (1.0 - across) + at(left + 1, top) * across;
        let lower = at(left, top + 1) * (1.0 - across) + at(left + 1, top + 1) * across;
        (upper * (1.0 - down) + lower * down) / 255.0
    }
}

impl Grain {
    /// From how much paint each pixel lets through, from 0 to 1. `None` if there's nothing in it, or
    /// not one value for each pixel.
    pub fn new(size: (usize, usize), paint: Vec<f32>) -> Option<Grain> {
        // Anything that isn't a number becomes 0.
        Grain::of(size, paint.into_iter().map(|v| (v * 255.0 + 0.5) as u8).collect())
    }
    /// The same with 255 for all of the paint, which is how it's kept.
    pub fn of(size: (usize, usize), paint: Vec<u8>) -> Option<Grain> {
        if size.0 == 0 || size.1 == 0 || size.0.checked_mul(size.1) != Some(paint.len()) {
            return None;
        }
        let mut levels = vec![Level { size, paint }];
        while let Some(last) = levels.last().filter(|l| l.size != (1, 1)) {
            let next = last.half();
            levels.push(next);
        }
        let too_big = levels.iter().take_while(|l| l.size.0.max(l.size.1) > LONGEST).count();
        levels.drain(..too_big);
        Some(Grain { levels })
    }

    pub fn size(&self) -> (usize, usize) {
        self.levels[0].size
    }
    /// How much paint each pixel lets through, row by row. 255 is all of it.
    pub fn paint(&self) -> &[u8] {
        &self.levels[0].paint
    }

    /// Without the empty edges around it, so its size is the size of what it paints.
    pub fn trimmed(self) -> Option<Grain> {
        let (w, h) = self.size();
        let marks = |n: &usize| self.paint()[*n] > 1;
        let inked: Vec<usize> = (0..w * h).filter(marks).collect();
        let (left, right) = (inked.iter().map(|n| n % w).min()?, inked.iter().map(|n| n % w).max()?);
        let (top, bottom) = (inked.first()? / w, inked.last()? / w);
        if (left, top, right, bottom) == (0, 0, w - 1, h - 1) {
            return Some(self);
        }
        let rows = (top..=bottom).flat_map(|y| self.paint()[y * w + left..=y * w + right].iter().copied()).collect();
        Grain::of((right - left + 1, bottom - top + 1), rows)
    }

    /// The copy to use when one pixel of the drawing covers this many of the picture's.
    fn level(&self, covers: f32) -> (&Level, f32) {
        let n = (covers.max(1.0).log2().round() as usize).min(self.levels.len() - 1);
        (&self.levels[n], self.levels[n].size.0 as f32 / self.size().0 as f32)
    }

    /// Reads it as a tip, with nothing around it. `covers` is how many of its pixels go in one of
    /// the drawing's, and places are counted in its own pixels.
    pub(crate) fn as_tip(&self, covers: f32) -> impl Fn(f32, f32) -> f32 + '_ {
        let (level, share) = self.level(covers);
        let down = level.size.1 as f32 / self.size().1 as f32;
        let (w, h) = level.size;
        move |x, y| {
            // Nearly always it's somewhere in the middle, where all four pixels are there.
            let (across, along) = (x * share - 0.5, y * down - 0.5);
            let (left, top) = (across as usize, along as usize);
            if across >= 0.0 && along >= 0.0 && left + 1 < w && top + 1 < h {
                let (upper, lower) = (&level.paint[top * w + left..][..2], &level.paint[(top + 1) * w + left..][..2]);
                let (across, along) = (across - left as f32, along - top as f32);
                let mix = |two: &[u8]| f32::from(two[0]) * (1.0 - across) + f32::from(two[1]) * across;
                return (mix(upper) * (1.0 - along) + mix(lower) * along) / 255.0;
            }
            level.between(x * share, y * down, |l, x, y| {
                let inside = x >= 0 && y >= 0 && (x as usize) < l.size.0 && (y as usize) < l.size.1;
                if inside { l.paint[y as usize * l.size.0 + x as usize] } else { 0 }
            })
        }
    }

    /// Reads it as paper, which repeats in every direction.
    pub(crate) fn as_paper(&self, covers: f32) -> impl Fn(f32, f32) -> f32 + '_ {
        let (level, share) = self.level(covers);
        let down = level.size.1 as f32 / self.size().1 as f32;
        move |x, y| {
            level.between(x * share, y * down, |l, x, y| {
                let (w, h) = (l.size.0 as i64, l.size.1 as i64);
                l.paint[(y.rem_euclid(h) * w + x.rem_euclid(w)) as usize]
            })
        }
    }
}
