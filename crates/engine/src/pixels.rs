//! Drawings made of pixels. They're kept in small square tiles, and only where something is painted.
//! A tile never changes: painting makes new ones for the places it reaches, and every other tile is
//! shared with the drawing from before. That keeps undo, autosave and saving small.

use crate::project::{Color, Id};
use geom::{Affine, Rect, Vec2};
use rayon::prelude::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::sync::Arc;

/// How wide and tall a tile is.
pub const SIDE: usize = 64;
/// How many pixels are in one.
pub(crate) const COUNT: usize = SIDE * SIDE;

/// Every pixel of a tile, in rows. Colors aren't dimmed by how see-through they are.
pub type Block = [[u8; 4]; COUNT];

/// Which tile: how many of them it is from the left and from the top. Can be below zero.
pub type Spot = (i32, i32);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pixels {
    pub(crate) tiles: BTreeMap<Spot, Arc<Tile>>,
    /// Turns places among the pixels into places in the drawing.
    pub place: Affine,
    /// Everything in it was painted with hard edges, so it's kept hard when it's enlarged.
    pub crisp: bool,
}

#[derive(Debug)]
pub struct Tile {
    pub id: Id,
    /// The painted part, as the first and last column and row, and then all its pixels packed.
    pub(crate) bytes: Box<[u8]>,
}

/// The same id always means the same pixels.
impl PartialEq for Tile {
    fn eq(&self, o: &Tile) -> bool {
        self.id == o.id
    }
}

/// How many bytes say which part of a tile is painted.
const HEAD: usize = 4;

impl Tile {
    /// `None` if there's nothing on it.
    pub fn new(block: &Block) -> Option<Tile> {
        Tile::with(block, pack)
    }
    /// The same, but quicker and bigger, for while it's being painted. See `packed`.
    pub(crate) fn loose(block: &Block) -> Option<Tile> {
        Tile::with(block, |block, out| {
            for n in 0..4 {
                for some in block.chunks(usize::from(SHORT)) {
                    out.push((some.len() - 1) as u8);
                    out.extend(some.iter().map(|p| p[n]));
                }
            }
        })
    }
    /// The same tile, as small as it gets.
    pub(crate) fn packed(&self) -> Tile {
        Tile { id: self.id, bytes: Tile::new(&self.block()).map_or_else(|| self.bytes.clone(), |t| t.bytes) }
    }

    fn with(block: &Block, pack: impl Fn(&Block, &mut Vec<u8>)) -> Option<Tile> {
        let (mut left, mut top, mut right, mut bottom) = (SIDE, SIDE, 0, 0);
        for (y, row) in block.as_chunks::<SIDE>().0.iter().enumerate() {
            let Some(first) = row.iter().position(|p| p[3] > 0) else { continue };
            let last = row.iter().rposition(|p| p[3] > 0).unwrap_or(first);
            (left, right) = (left.min(first), right.max(last));
            (top, bottom) = (top.min(y), y);
        }
        if left == SIDE {
            return None;
        }
        let mut bytes = Vec::with_capacity(COUNT * 4 + 256);
        bytes.extend([left as u8, top as u8, right as u8, bottom as u8]);
        pack(block, &mut bytes);
        Some(Tile { id: Id::new(), bytes: bytes.into() })
    }

    /// One from a file. `None` if it's damaged.
    pub(crate) fn read(id: Id, bytes: Vec<u8>) -> Option<Tile> {
        let (head, packed) = bytes.split_first_chunk::<HEAD>()?;
        let sound = head.iter().all(|n| usize::from(*n) < SIDE) && head[0] <= head[2] && head[1] <= head[3];
        let long = runs(packed).try_fold(0, |all, r| Some(all + r?.len()))?;
        (sound && long == COUNT * 4).then(|| Tile { id, bytes: bytes.into() })
    }

    pub fn block(&self) -> Box<Block> {
        let mut planes = vec![0u8; COUNT * 4];
        let mut left = planes.as_mut_slice();
        for r in runs(self.bytes.get(HEAD..).unwrap_or_default()).flatten() {
            let Some((here, after)) = left.split_at_mut_checked(r.len()) else { break };
            match r {
                Run::Same(value, _) => here.fill(value),
                Run::Each(values) => here.copy_from_slice(values),
            }
            left = after;
        }
        let mut block = blank();
        let (r, rest) = planes.split_at(COUNT);
        let (g, rest) = rest.split_at(COUNT);
        let (b, a) = rest.split_at(COUNT);
        for ((((p, r), g), b), a) in block.iter_mut().zip(r).zip(g).zip(b).zip(a) {
            *p = [*r, *g, *b, *a];
        }
        block
    }

    /// The painted part, in pixels from the corner of the tile.
    fn painted(&self) -> Rect {
        let [left, top, right, bottom] = self.bytes.first_chunk::<HEAD>().map_or([0.0; HEAD], |h| h.map(f32::from));
        Rect::new(left, top, right + 1.0, bottom + 1.0)
    }
}

pub(crate) fn blank() -> Box<Block> {
    Box::new([[0; 4]; COUNT])
}

// ----- packing ------------------------------------------------------------------------------------

/// Bytes that repeat, or bytes that don't.
enum Run<'a> {
    Same(u8, usize),
    Each(&'a [u8]),
}

impl Run<'_> {
    fn len(&self) -> usize {
        match self {
            Run::Same(_, n) => *n,
            Run::Each(v) => v.len(),
        }
    }
}

/// Fewer than this aren't worth a run of their own.
const LEAST: usize = 3;
/// The first byte of a run that repeats. Below it are the lengths of ones that don't.
const SHORT: u8 = 128;
const LONG: u8 = 192;

/// Packs a tile so that flat color takes next to nothing. Reds, greens, blues and see-through parts
/// each go together, because a soft stroke is all one color and only varies in the last of those.
fn pack(block: &Block, out: &mut Vec<u8>) {
    let mut planes = vec![0u8; COUNT * 4];
    for (n, plane) in planes.as_chunks_mut::<COUNT>().0.iter_mut().enumerate() {
        plane.iter_mut().zip(block).for_each(|(v, p)| *v = p[n]);
    }
    let mut each = 0;
    let mut n = 0;
    let write = |out: &mut Vec<u8>, bytes: &[u8]| {
        for some in bytes.chunks(usize::from(SHORT)) {
            out.push((some.len() - 1) as u8);
            out.extend_from_slice(some);
        }
    };
    while n < planes.len() {
        let value = planes[n];
        let same = planes[n..].iter().take_while(|v| **v == value).count();
        if same < LEAST {
            n += same;
            continue;
        }
        write(out, &planes[each..n]);
        let mut left = same;
        while left >= LEAST {
            // Two bytes hold more than a quarter of a tile.
            let some = left.min(LEAST + 0x3fff);
            let over = some - LEAST;
            if over < usize::from(LONG - SHORT) {
                out.extend([SHORT + over as u8, value]);
            } else {
                out.extend([LONG + (over >> 8) as u8, over as u8, value]);
            }
            left -= some;
        }
        n += same - left;
        each = n;
        n += left;
    }
    write(out, &planes[each..]);
}

/// The runs in packed bytes, with a `None` where they stop making sense.
fn runs(mut bytes: &[u8]) -> impl Iterator<Item = Option<Run<'_>>> {
    std::iter::from_fn(move || {
        let (first, rest) = bytes.split_first()?;
        let mut take = || -> Option<Run<'_>> {
            let (run, after) = if *first < SHORT {
                let (each, after) = rest.split_at_checked(usize::from(*first) + 1)?;
                (Run::Each(each), after)
            } else if *first < LONG {
                let (value, after) = rest.split_first()?;
                (Run::Same(*value, usize::from(first - SHORT) + LEAST), after)
            } else {
                let ([low, value], after) = rest.split_first_chunk::<2>()?;
                (Run::Same(*value, (usize::from(first - LONG) << 8 | usize::from(*low)) + LEAST), after)
            };
            bytes = after;
            Some(run)
        };
        let run = take();
        if run.is_none() {
            bytes = &[];
        }
        Some(run)
    })
}

// ----- the whole drawing --------------------------------------------------------------------------

/// Whole pixels, from the first to just past the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    /// Every pixel that's at least partly in a box.
    pub fn around(r: &Rect) -> Area {
        Area { left: r.min.x.floor() as i32, top: r.min.y.floor() as i32, right: r.max.x.ceil() as i32, bottom: r.max.y.ceil() as i32 }
    }
    pub fn size(&self) -> (u32, u32) {
        ((self.right - self.left).max(0) as u32, (self.bottom - self.top).max(0) as u32)
    }
    pub fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }
    pub fn union(&self, o: &Area) -> Area {
        Area { left: self.left.min(o.left), top: self.top.min(o.top), right: self.right.max(o.right), bottom: self.bottom.max(o.bottom) }
    }
    pub fn intersect(&self, o: &Area) -> Area {
        Area { left: self.left.max(o.left), top: self.top.max(o.top), right: self.right.min(o.right), bottom: self.bottom.min(o.bottom) }
    }
    /// The tiles it touches.
    pub fn spots(&self) -> impl Iterator<Item = Spot> + use<> {
        let side = SIDE as i32;
        let (left, right) = (self.left.div_euclid(side), (self.right - 1).div_euclid(side));
        let (top, bottom) = (self.top.div_euclid(side), (self.bottom - 1).div_euclid(side));
        let any = !self.is_empty();
        (top..=bottom).filter(move |_| any).flat_map(move |y| (left..=right).map(move |x| (x, y)))
    }
}

/// Where a tile's first pixel is.
pub fn corner(spot: Spot) -> (i32, i32) {
    (spot.0 * SIDE as i32, spot.1 * SIDE as i32)
}

impl Pixels {
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }
    pub fn tiles(&self) -> impl Iterator<Item = (Spot, &Arc<Tile>)> {
        self.tiles.iter().map(|(s, t)| (*s, t))
    }
    pub fn tile(&self, spot: Spot) -> Option<&Arc<Tile>> {
        self.tiles.get(&spot)
    }
    pub(crate) fn put(&mut self, spot: Spot, block: &Block) {
        self.put_tile(spot, Tile::new(block));
    }
    /// One that looks just like the one that's there isn't put in, so it doesn't count as a change.
    pub(crate) fn put_tile(&mut self, spot: Spot, tile: Option<Tile>) {
        match tile {
            Some(t) if self.tile(spot).is_some_and(|was| was.bytes == t.bytes) => {}
            Some(t) => {
                self.tiles.insert(spot, Arc::new(t));
            }
            None => {
                self.tiles.remove(&spot);
            }
        }
    }

    /// The part of the pixels that's painted. `None` if nothing is.
    pub fn area(&self) -> Option<Area> {
        let each = self.tiles().map(|(spot, t)| {
            let (x, y) = corner(spot);
            let r = Area::around(&t.painted());
            Area { left: r.left + x, top: r.top + y, right: r.right + x, bottom: r.bottom + y }
        });
        each.reduce(|a, b| a.union(&b))
    }
    /// The same as a box in the drawing.
    pub fn bounds(&self) -> Rect {
        let Some(a) = self.area() else { return Rect::EMPTY };
        Rect::new(a.left as f32, a.top as f32, a.right as f32, a.bottom as f32).transformed(&self.place)
    }

    /// The color at a place in the drawing. `None` where there isn't any.
    pub fn color_at(&self, at: Vec2) -> Option<Color> {
        let p = self.place.inverse()?.apply(at);
        let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
        let side = SIDE as i32;
        let block = self.tile((x.div_euclid(side), y.div_euclid(side)))?.block();
        let color = block[y.rem_euclid(side) as usize * SIDE + x.rem_euclid(side) as usize];
        (color[3] > 0).then_some(Color(color))
    }

    /// The pixels in an area, in rows.
    pub fn copy(&self, area: &Area) -> Vec<[u8; 4]> {
        let (w, h) = area.size();
        let mut out = vec![[0; 4]; w as usize * h as usize];
        // Each row of tiles is its own part of the picture, so the processor's cores can share them out.
        let side = SIDE as i32;
        let mut bands = Vec::new();
        let (mut rest, mut top) = (out.as_mut_slice(), area.top);
        while top < area.bottom && w > 0 {
            let bottom = (top.div_euclid(side) + 1) * side;
            let band = Area { top, bottom: bottom.min(area.bottom), ..*area };
            let (here, after) = rest.split_at_mut(band.size().1 as usize * w as usize);
            bands.push((band, here));
            (rest, top) = (after, band.bottom);
        }
        bands.into_par_iter().for_each(|(band, here)| {
            for spot in band.spots() {
                let Some(tile) = self.tile(spot) else { continue };
                let block = tile.block();
                for_rows(spot, &band, |from, to, len| here[to..to + len].copy_from_slice(&block[from..from + len]));
            }
        });
        out
    }
}

/// Goes through the rows of a tile that are in an area: where each starts in the tile, where it starts
/// in the area, and how long it is.
pub(crate) fn for_rows(spot: Spot, area: &Area, mut row: impl FnMut(usize, usize, usize)) {
    let (x, y) = corner(spot);
    let side = SIDE as i32;
    let here = area.intersect(&Area { left: x, top: y, right: x + side, bottom: y + side });
    let wide = area.size().0 as usize;
    for line in here.top..here.bottom {
        let from = (line - y) as usize * SIDE + (here.left - x) as usize;
        let to = (line - area.top) as usize * wide + (here.left - area.left) as usize;
        row(from, to, (here.right - here.left) as usize);
    }
}

// ----- in a file ----------------------------------------------------------------------------------

/// In a drawing's own text a tile is only its place and its id. Its pixels are stored separately, so
/// tiles that two drawings share are only there once.
#[derive(Serialize, Deserialize)]
struct Listed {
    place: Affine,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    crisp: bool,
    tiles: Vec<(i32, i32, Id)>,
}

impl Serialize for Pixels {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Listed { place: self.place, crisp: self.crisp, tiles: self.tiles().map(|((x, y), t)| (x, y, t.id)).collect() }.serialize(s)
    }
}

/// The tiles are empty until the file puts their pixels in.
impl<'de> Deserialize<'de> for Pixels {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Pixels, D::Error> {
        let l = Listed::deserialize(d)?;
        let tiles = l.tiles.into_iter().map(|(x, y, id)| ((x, y), Arc::new(Tile { id, bytes: Box::default() }))).collect();
        Ok(Pixels { tiles, place: l.place, crisp: l.crisp })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tile_unpacks_to_what_it_was() {
        let mut r = fastrand::Rng::with_seed(4);
        for n in 0..400 {
            let mut block = blank();
            let (colors, longest) = (r.u8(1..5), [1, 3, 70, 300, 20_000][n % 5]);
            let mut k = 0;
            while k < COUNT {
                let color = [r.u8(0..colors) * 60, r.u8(0..colors), 9, r.u8(..)];
                let len = r.usize(1..=longest).min(COUNT - k);
                block[k..k + len].fill(color);
                k += len;
            }
            let Some(tile) = Tile::new(&block) else { continue };
            assert!(tile.block() == block, "tile {n}");
            let again = Tile::read(tile.id, tile.bytes.to_vec()).expect("a good tile was called damaged");
            assert!(again.block() == block);
            // Cut short, or with a piece missing, it's damaged and not a crash.
            let cut = r.usize(0..tile.bytes.len());
            assert!(Tile::read(tile.id, tile.bytes[..cut].to_vec()).is_none());
        }
        assert!(Tile::new(&blank()).is_none());
        let flat = Tile::new(&[[200, 10, 30, 255]; COUNT]).unwrap();
        assert!(flat.bytes.len() < 20, "{} bytes for one color", flat.bytes.len());
        assert!((0..2000).all(|_| Tile::read(Id(1), (0..r.usize(0..60)).map(|_| r.u8(..)).collect()).is_none()));
    }
}
