//! The paint bucket on pixels.

use crate::command::Refused;
use crate::pixels::{Area, Pixels, for_rows, blank};
use crate::project::Color;
use geom::{Rect, Vec2};

/// How a fill decides where to stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// How different a color can be and still get filled, from 0 to 1.
    pub range: f32,
    /// The widest opening it treats as closed, in pixels.
    pub gap: f32,
}

/// How far a fill goes in under a soft edge.
const UNDER: usize = 64;
/// How far it looks around a smooth edge for the color on the other side.
const EDGE: usize = 2;

impl Pixels {
    /// Fills the area around a place in the drawing. An area with no line all the way around it is only
    /// filled as far as the edge of the `stage`, which is given as a part of the drawing.
    pub fn filled(&self, at: Vec2, color: Color, reach: &Reach, stage: &Rect) -> Result<Pixels, Refused> {
        const OFF: Refused = Refused("Click on the stage to fill something there.");
        let back = self.place.inverse().ok_or(OFF)?;
        let stage = Area::around(&stage.transformed(&back));
        // With an empty edge all around, so that whatever gets out can be told from the rest.
        let whole = self.area().map_or(stage, |a| Area { left: a.left - 1, top: a.top - 1, right: a.right + 1, bottom: a.bottom + 1 }.union(&stage));
        let p = back.apply(at);
        let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
        let is_in = |a: &Area| x >= a.left && y >= a.top && x < a.right && y < a.bottom;
        if !p.is_finite() || !is_in(&whole) {
            return Err(OFF);
        }
        let try_in = |area: Area| {
            let from = self.copy(&area);
            let wide = area.size().0 as usize;
            let start = (y - area.top) as usize * wide + (x - area.left) as usize;
            let (new, gets_out) = fill(&from, wide, start, color, reach, self.crisp);
            (area, from, new, gets_out)
        };
        let (area, from, new, _) = match try_in(whole) {
            // It got around the end of a line that goes off the stage.
            (.., true) if whole != stage && is_in(&stage) => try_in(stage),
            found => found,
        };
        let mut out = self.clone();
        for spot in area.spots() {
            let mut changed = false;
            for_rows(spot, &area, |_, to, len| changed |= from[to..to + len] != new[to..to + len]);
            if changed {
                let mut block = self.tile(spot).map_or_else(blank, |t| t.block());
                for_rows(spot, &area, |at, to, len| block[at..at + len].copy_from_slice(&new[to..to + len]));
                out.put(spot, &block);
            }
        }
        Ok(out)
    }
}

/// The filled pixels, and whether it reached the edge of them.
fn fill(from: &[[u8; 4]], wide: usize, start: usize, color: Color, reach: &Reach, crisp: bool) -> (Vec<[u8; 4]>, bool) {
    let first = from[start];
    let most = (reach.range.clamp(0.0, 1.0) * 255.0) as u8;
    // How different each pixel is from the one that was clicked.
    let empty = first[3] <= most.min(127);
    let off = |p: &[u8; 4]| -> u8 {
        if empty {
            return p[3];
        }
        let apart = (0..4).map(|n| p[n].abs_diff(first[n])).max().unwrap_or(0);
        if p[3] == 0 { 255 } else { apart }
    };
    let far: Vec<u8> = from.iter().map(off).collect();
    let open: Vec<bool> = far.iter().map(|d| *d <= most.max(if empty { first[3] } else { 0 })).collect();
    let mut inside = closed(&open, wide, start, reach.gap);
    let last = from.len() - wide;
    let gets_out = inside[..wide].iter().chain(&inside[last..]).any(|i| *i) || inside.chunks_exact(wide).any(|row| row[0] || row[wide - 1]);
    let mut out = from.to_vec();
    let paint = |p: [u8; 4], share: f32| recolored(p, first, color, share, empty);
    for ((o, d), _) in out.iter_mut().zip(&far).zip(&inside).filter(|(_, i)| **i) {
        *o = paint(*o, if empty { 1.0 - f32::from(*d) / 255.0 } else { 1.0 });
    }
    if crisp {
        return (out, gets_out);
    }
    // In under smooth and soft edges, so no thin line of the old color is left along them.
    let tall = from.len() / wide;
    let mut edge: Vec<usize> = (0..from.len()).filter(|n| inside[*n] && next_to(*n, wide, tall).any(|m| !inside[m])).collect();
    for _ in 0..if empty { UNDER } else { EDGE } {
        let mut next = Vec::new();
        for n in edge {
            for m in next_to(n, wide, tall) {
                // Only while it gets denser. After that, it's the far side of a line.
                if inside[m] || far[m] < far[n] || (empty && (far[m] == far[n] || far[m] == 255)) {
                    continue;
                }
                inside[m] = true;
                let other = if empty { 255 } else { farthest(&far, wide, tall, m) };
                let share = 1.0 - f32::from(far[m]) / f32::from(other.max(1));
                if share > 0.0 {
                    out[m] = paint(from[m], share);
                    next.push(m);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        edge = next;
    }
    (out, gets_out)
}

/// A pixel that's partly the color that was clicked, with that part changed to the new color.
fn recolored(p: [u8; 4], old: [u8; 4], Color(new): Color, share: f32, empty: bool) -> [u8; 4] {
    let dimmed = |c: [u8; 4]| [c[0], c[1], c[2], 255].map(|v| f32::from(v) * f32::from(c[3]) / 255.0);
    let was = if empty { [0.0; 4] } else { dimmed(old) };
    let new = dimmed(new);
    let through = 1.0 - new[3] / 255.0;
    let p = dimmed(p);
    let out: [f32; 4] = std::array::from_fn(|n| (p[n] + share * (new[n] + was[n] * through - was[n])).clamp(0.0, 255.0));
    let a = out[3].round();
    if a < 1.0 {
        return [0; 4];
    }
    let c = |n: usize| (out[n] * 255.0 / out[3]).round().min(255.0) as u8;
    [c(0), c(1), c(2), a as u8]
}

/// The pixels beside, above and below one.
fn next_to(n: usize, wide: usize, tall: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (n % wide, n / wide);
    [(x > 0).then(|| n - 1), (x + 1 < wide).then(|| n + 1), (y > 0).then(|| n - wide), (y + 1 < tall).then(|| n + wide)].into_iter().flatten()
}

/// The most different color near a pixel.
fn farthest(far: &[u8], wide: usize, tall: usize, n: usize) -> u8 {
    let (x, y) = (n % wide, n / wide);
    let rows = y.saturating_sub(EDGE)..(y + EDGE + 1).min(tall);
    let (left, right) = (x.saturating_sub(EDGE), (x + EDGE + 1).min(wide));
    rows.flat_map(|y| &far[y * wide + left..y * wide + right]).copied().max().unwrap_or(0)
}

/// Everything open that can be reached from the start, with openings up to `gap` wide treated as closed.
fn closed(open: &[bool], wide: usize, start: usize, gap: f32) -> Vec<bool> {
    let whole = flood(open, wide, start);
    let mut near = (gap.clamp(0.0, 512.0) / 2.0).ceil() as usize;
    let walls: Vec<bool> = open.iter().map(|o| !o).collect();
    // Anywhere closer to a wall than this counts as wall too, which closes the openings.
    let clear = loop {
        if near == 0 {
            return whole;
        }
        let thick = grown(&walls, wide, near);
        if !thick[start] {
            break thick.into_iter().map(|t| !t).collect::<Vec<bool>>();
        }
        near /= 2;
    };
    let middle = flood(&clear, wide, start);
    let mut inside = grown(&middle, wide, near);
    inside.iter_mut().zip(&whole).for_each(|(i, w)| *i &= w);
    // Narrow corners were counted as wall. They belong to it, unless they lead somewhere wide.
    let left: Vec<bool> = whole.iter().zip(&inside).map(|(w, i)| *w && !i).collect();
    let mut seen = vec![false; open.len()];
    for n in 0..left.len() {
        if !left[n] || seen[n] {
            continue;
        }
        let (mut corner, mut found) = (true, vec![n]);
        seen[n] = true;
        let mut k = 0;
        while let Some(&n) = found.get(k) {
            k += 1;
            corner &= !clear[n];
            for m in next_to(n, wide, open.len() / wide) {
                if left[m] && !seen[m] {
                    seen[m] = true;
                    found.push(m);
                }
            }
        }
        if corner {
            found.into_iter().for_each(|n| inside[n] = true);
        }
    }
    inside
}

/// What can be reached from the start without crossing anything closed, a row at a time.
fn flood(open: &[bool], wide: usize, start: usize) -> Vec<bool> {
    let mut found = vec![false; open.len()];
    let mut waiting = vec![start];
    while let Some(n) = waiting.pop() {
        if found[n] || !open[n] {
            continue;
        }
        let row = n / wide * wide;
        let left = open[row..n].iter().rposition(|o| !o).map_or(row, |k| row + k + 1);
        let right = open[n..row + wide].iter().position(|o| !o).map_or(row + wide, |k| n + k);
        found[left..right].fill(true);
        for other in [row.checked_sub(wide), Some(row + wide).filter(|r| *r < open.len())].into_iter().flatten() {
            let shift = |n: usize| n - row + other;
            let mut before = false;
            for m in shift(left)..shift(right) {
                let here = open[m] && !found[m];
                if here && !before {
                    waiting.push(m);
                }
                before = here;
            }
        }
    }
    found
}

/// Makes everything marked wider by some pixels each way.
fn grown(marked: &[bool], wide: usize, by: usize) -> Vec<bool> {
    let mut across = vec![false; marked.len()];
    for (row, out) in marked.chunks_exact(wide).zip(across.chunks_exact_mut(wide)) {
        // The first place after the last mark that it doesn't reach.
        let mut until = 0;
        for (x, marked) in row.iter().enumerate() {
            if *marked {
                let from = until.max(x.saturating_sub(by));
                until = (x + by + 1).min(wide);
                out[from.min(until)..until].fill(true);
            }
        }
    }
    let tall = marked.len() / wide;
    let mut out = vec![false; marked.len()];
    // How many rows down each column is still marked, going down and then up.
    for down in [true, false] {
        let mut left = vec![0usize; wide];
        for k in 0..tall {
            let y = if down { k } else { tall - 1 - k };
            let rows = across[y * wide..][..wide].iter().zip(&mut out[y * wide..][..wide]);
            for ((a, o), left) in rows.zip(&mut left) {
                *left = if *a { by + 1 } else { left.saturating_sub(1) };
                *o |= *left > 0;
            }
        }
    }
    out
}
