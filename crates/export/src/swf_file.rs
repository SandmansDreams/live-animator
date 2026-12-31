//! SWF, the old Flash format. Drawings stay drawings, and whatever SWF can't do becomes a picture.
//!
//! Each frame lists what's on the stage, bottom first, and only what changed since the frame before
//! is written. Scenes aren't kept apart: their drawings are placed where they end up.

use crate::reel::Reel;
use crate::{Progress, Stopped, failed, for_each_timeline, shown, unwritten};
use engine::palette::color_of;
use engine::pixels::Area;
use engine::picture::outermost;
use engine::{Blend, Color, Drawing, Effect, Gradient, Group, Id, Item, Look, Masking, MediaKind, Paint, Past, Picture, Pixels, Placed, Project, Rest, Shape, Still, Tick, Tone, What};
use geom::{Affine, PathCmd, Rect, Vec2};
use kurbo::{CubicBez, ParamCurve, Point as At, QuadBez};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use swf::write::write_tag;
use swf::{
    AudioCompression, BevelFilter, BevelFilterFlags, BitmapFormat, BlurFilter, BlurFilterFlags, ColorTransform, Compression, DefineBitsJpeg3, DefineBitsLossless, DropShadowFilter, DropShadowFilterFlags, FileAttributes, FillStyle, Filter, Fixed8, Fixed16, GradientInterpolation, GradientRecord, GradientSpread, Header, LineStyle, Matrix,
    PlaceObject, PlaceObjectAction, Point, PointDelta, Rectangle, RemoveObject, ShapeFlag, ShapeRecord, ShapeStyles, SoundFormat, SoundStreamHead, Sprite, StyleChangeData, Tag, Twips,
};

/// The version of Flash it's for.
const VERSION: u8 = 10;
const SOUND_RATE: u32 = 44_100;
const SOUND_KBPS: u32 = 192;
/// Samples in each piece of MP3.
const MP3_PIECE: i64 = 1152;
const MOST_FRAMES: i64 = u16::MAX as i64;
const FASTEST: f64 = 120.0;
/// Pictures being packed at once.
const PACKING: usize = 8;
/// Baked pictures to remember, in case the next frame needs the same one.
const REMEMBER: usize = 24;

/// What will be different in an SWF, in words for the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    /// Why it can't be made at all.
    pub stops: Option<String>,
    /// Whether there's video, which has to become pictures or be left out.
    pub video: bool,
    /// Videos whose pictures don't line up with the project's frames.
    pub uneven: Option<String>,
    /// What gets turned into pictures.
    pub baked: Option<String>,
}

/// What to tell the user before making an SWF of the main timeline.
pub fn limits(project: &Project, hidden: bool) -> Limits {
    let project = &project.finished(hidden);
    let mut l = Limits::default();
    if project.rate.fps() > FASTEST {
        l.stops = Some(format!("SWF can play up to {FASTEST} frames a second, and this project has {}.", project.rate));
    } else if project.rate.count(project.main.end()) > MOST_FRAMES {
        l.stops = Some(format!("SWF can have up to {MOST_FRAMES} frames, and this project has more."));
    }
    let (mut baked, mut uneven) = (BTreeSet::new(), BTreeSet::new());
    for_each_timeline(project, None, &mut |t| {
        let layers = t.layers.iter().filter(|l| !l.hidden);
        let effects = layers.flat_map(|l| l.effects.iter().chain(l.items.iter().flat_map(|i| &i.effects))).chain(&t.effects);
        let bakes = |e: &Effect| match e.what {
            What::Blur => e.get("edges", Tick::ZERO) > 0.5,
            What::Color | What::Glow | What::Grain | What::Vignette => true,
            _ => false,
        };
        for e in effects.filter(|e| !e.off && bakes(e)) {
            baked.insert(e.what.about().name.to_lowercase());
        }
        for l in t.layers.iter().filter(|l| !l.hidden && l.masking != Masking::Mask && own_blend(l.blend).is_none()) {
            baked.insert(format!("{} layers with everything under them", l.blend.name()));
        }
        for l in t.layers.iter().filter(|l| l.masking == Masking::Mask && !l.hidden) {
            let see_through = |i: &Item| i.cels().iter().any(|c| c.drawing.pixels().is_some() || c.drawing.shapes().iter().any(|s| !s.paint.is_solid(&project.palette)));
            let fades = |e: &Effect| !e.off && matches!(e.what, What::Opacity | What::Fade);
            if l.items.iter().any(|i| see_through(i) || i.clip().is_some_and(|_| i.motion().is_some()) || i.effects.iter().any(fades)) || l.effects.iter().any(fades) {
                baked.insert("masks with pictures or see-through parts in them".to_owned());
            }
        }
        // With the background in it, a blur of everything can't be SWF's own.
        if std::ptr::eq(t, Arc::as_ptr(&project.main)) && t.effects.iter().any(|e| !e.off && e.what == What::Blur) {
            baked.insert("blur".to_owned());
        }
        if shown(t).any(|i| i.into.is_some()) {
            baked.insert("crossfades".to_owned());
        }
        for clip in shown(t).filter(|i| i.motion().is_some()).filter_map(|i| i.clip()) {
            let Some(m) = project.media(clip.media).filter(|m| m.kind == MediaKind::Video) else { continue };
            l.video = true;
            if m.rate.is_some_and(|r| r != project.rate) || clip.speed != 1.0 {
                uneven.insert(m.name.clone());
            }
        }
    });
    let list = |all: BTreeSet<String>| (!all.is_empty()).then(|| all.into_iter().collect::<Vec<_>>().join(", "));
    (l.baked, l.uneven) = (list(baked), list(uneven));
    l
}

pub(crate) fn write(reel: &mut Reel, video: bool, count: i64, to: &Path, progress: &Progress) -> Result<(), Stopped> {
    if let Some(why) = limits(&reel.project, false).stops {
        return Err(failed(why));
    }
    progress.begin(count);
    let project = reel.project.clone();
    let mut sound = Sound::new(reel, count)?;
    let videos: HashSet<Id> = project.media.iter().filter(|m| m.kind == MediaKind::Video).map(|m| m.id).collect();
    let mut book = Book { reel, tags: vec![Vec::new()], packing: VecDeque::new(), last: 0, shapes: HashMap::new(), stills: HashMap::new(), painted: HashMap::new(), masks: HashMap::new(), baked: VecDeque::new(), sprites: HashMap::new(), showing: Vec::new() };
    book.put(&Tag::FileAttributes(FileAttributes::empty()))?;
    let Color([r, g, b, _]) = project.background;
    book.put(&Tag::SetBackgroundColor(swf::Color { r, g, b, a: 255 }))?;
    if let Some(s) = &sound {
        book.put(&Tag::SoundStreamHead2(s.head()))?;
    }
    let mut coming = book.reel.play(count);
    let mut n = 0;
    while let Some(mut picture) = coming.next(book.reel) {
        if !video {
            picture.retain(|p| p.drawing.still().is_none_or(|s| !videos.contains(&s.media)));
        }
        let now = book.things(&picture)?;
        book.show(now)?;
        if let Some(s) = &mut sound {
            let block = s.block(n);
            book.put(&Tag::SoundStreamBlock(&block))?;
        }
        book.put(&Tag::ShowFrame)?;
        n += 1;
        progress.step()?;
    }
    book.put(&Tag::End)?;
    while !book.packing.is_empty() {
        book.unpack()?;
    }
    // Pictures don't get any smaller, and trying takes long.
    let pictures: usize = book.tags.iter().skip(1).step_by(2).map(Vec::len).sum();
    let tags = book.tags.concat();
    let header = Header {
        compression: if pictures > tags.len() / 2 { Compression::None } else { Compression::Zlib },
        version: VERSION,
        stage_size: rectangle(&Rect::new(0.0, 0.0, project.stage.0 as f32, project.stage.1 as f32), 1.0),
        frame_rate: Fixed8::from_f64(project.rate.fps()),
        num_frames: count as u16,
    };
    let mut file = std::io::BufWriter::new(std::fs::File::create(to).map_err(unwritten)?);
    swf::write::write_swf_raw_tags(&header, &tags, &mut file).map_err(unwritten)?;
    file.flush().map_err(unwritten)
}

/// Something on the stage.
#[derive(Clone, Debug, PartialEq)]
struct Thing {
    /// What it is, by its number in the file.
    id: u16,
    at: Matrix,
    alpha: Fixed8,
    /// What's done to its colors: what they're multiplied by, and what's added.
    times: [Fixed8; 3],
    plus: [i16; 3],
    /// How many of the things right on top of it this is a mask for. If it's any, it isn't shown.
    masks: u16,
    blend: Blend,
    /// Shadows and such, the first one first. Flash does these before it changes the colors.
    filters: Vec<Filter>,
}

impl Thing {
    /// Whether nothing is done to it but moving it around.
    fn is_plain(&self) -> bool {
        self.masks == 0 && self.blend == Blend::Normal && self.alpha == Fixed8::ONE && self.times == [Fixed8::ONE; 3] && self.plus == [0; 3]
    }
}

/// What the groups around something do to it.
#[derive(Clone, Copy)]
struct Around {
    alpha: f32,
    tone: Tone,
    /// The background of the stage, where that's what's behind everything.
    background: Color,
}

impl Around {
    const NOTHING: Around = Around { alpha: 1.0, tone: Tone::SAME, background: Color([0; 4]) };

    fn thing(&self, id: u16, at: Matrix) -> Thing {
        let Tone { times, plus } = self.tone;
        Thing { id, at, alpha: Fixed8::from_f32(self.alpha), times: times.map(Fixed8::from_f32), plus: plus.map(|v| (v * 255.0).round() as i16), masks: 0, blend: Blend::Normal, filters: Vec::new() }
    }
}

/// The file so far.
struct Book<'a> {
    reel: &'a mut Reel,
    /// Every other one is a picture.
    tags: Vec<Vec<u8>>,
    /// Pictures that aren't ready yet, and which of the tags they are.
    packing: VecDeque<(usize, Packing)>,
    /// The last number given to something in the file.
    last: u16,
    /// Drawings that are in the file already, by how finely they were written.
    shapes: HashMap<(Id, u32), u16>,
    stills: HashMap<(Id, Tick, (u32, u32)), u16>,
    /// Painted drawings, and how much bigger each has to be shown.
    painted: HashMap<Id, (u16, f32)>,
    /// Masks that had to be put together from several drawings, or from lines.
    masks: HashMap<Vec<(Id, [u32; 6])>, Arc<Drawing>>,
    baked: VecDeque<(Picture, Option<Baked>)>,
    /// Things that were put together so they could be blended as one.
    sprites: HashMap<String, u16>,
    /// What's on the stage now, bottom first.
    showing: Vec<Thing>,
}

/// A picture being turned into tags.
type Packing = JoinHandle<Result<Vec<u8>, String>>;

/// A picture of part of the stage.
#[derive(Clone, Copy)]
struct Baked {
    id: u16,
    corner: (u32, u32),
}

impl Book<'_> {
    fn put(&mut self, tag: &Tag) -> Result<(), Stopped> {
        // There's always at least one.
        let Some(last) = self.tags.last_mut() else { return Ok(()) };
        write_tag(tag, VERSION, last).map_err(failed)
    }

    /// Waits for the oldest picture.
    fn unpack(&mut self) -> Result<(), Stopped> {
        if let Some((n, work)) = self.packing.pop_front() {
            self.tags[n] = work.join().unwrap_or_else(|_| Err("A picture couldn't be packed.".into())).map_err(failed)?;
        }
        Ok(())
    }

    fn number(&mut self) -> Result<u16, Stopped> {
        self.last = self.last.checked_add(1).ok_or_else(|| failed("There are too many pictures for an SWF. Make it shorter, or leave out the video."))?;
        Ok(self.last)
    }

    /// Changes the stage from what it showed to this.
    fn show(&mut self, now: Vec<Thing>) -> Result<(), Stopped> {
        let before = std::mem::take(&mut self.showing);
        for n in 0..before.len().max(now.len()) {
            let depth = n as u16 + 1;
            let (old, new) = (before.get(n), now.get(n));
            if old == new {
                continue;
            }
            let same = matches!((old, new), (Some(a), Some(b)) if (a.id, a.masks, a.blend, a.filters.is_empty()) == (b.id, b.masks, b.blend, b.filters.is_empty()));
            if old.is_some() && !same {
                self.put(&Tag::RemoveObject(RemoveObject { depth, character_id: None }))?;
            }
            if let Some(t) = new {
                let action = if same { PlaceObjectAction::Modify } else { PlaceObjectAction::Place(t.id) };
                self.put(&Tag::PlaceObject(Box::new(place(action, depth, t))))?;
            }
        }
        self.showing = now;
        Ok(())
    }

    /// Everything in a picture, bottom first.
    fn things(&mut self, picture: &Picture) -> Result<Vec<Thing>, Stopped> {
        let mut out = Vec::new();
        if picture.groups.iter().any(|g| g.background) {
            // The background isn't a thing of its own, so an effect on it takes the whole stage.
            out.extend(self.bake(picture.clone(), &Around::NOTHING)?);
        } else {
            self.run(picture, (0, picture.drawings.len()), &picture.groups, &Around { background: picture.background, ..Around::NOTHING }, &mut out)?;
        }
        if out.len() >= usize::from(u16::MAX) {
            return Err(failed("There are too many drawings on one frame for an SWF."));
        }
        Ok(out)
    }

    /// Goes through some of the drawings and the groups they're in, as the painter does.
    fn run(&mut self, picture: &Picture, (from, to): (usize, usize), groups: &[Group], around: &Around, out: &mut Vec<Thing>) -> Result<(), Stopped> {
        let mut n = from;
        let mut groups = groups;
        // SWF doesn't have this way of blending, so what it goes on top of is in the picture too.
        if let Some(last) = outermost(groups).map(|(g, _)| g).filter(|g| matches!(g.look, Look::Blend(b) if own_blend(b).is_none())).last() {
            let whole = Group { from, to: last.to, look: Look::Whole, background: false };
            let (under, over) = groups.split_at(groups.partition_point(|g| g.from < last.to));
            out.extend(self.bake(Picture { background: around.background, ..part(picture, &whole, under) }, around)?);
            (n, groups) = (last.to, over);
        }
        for (g, inner) in outermost(groups) {
            for p in &picture.drawings[n..g.from.max(n)] {
                self.add(picture, p, around, out)?;
            }
            n = g.to;
            match g.look {
                // SWF fades each thing by itself, so whatever is behind another would show.
                Look::Fade(a) if apart(picture, (g.from, g.to), inner) => self.run(picture, (g.from, g.to), inner, &Around { alpha: around.alpha * a, ..*around }, out)?,
                Look::Tone(t) if !blends(inner) => self.run(picture, (g.from, g.to), inner, &Around { tone: t.then(&around.tone), ..*around }, out)?,
                Look::Masked { .. } => {
                    let mask = g.mask();
                    let (shown, masks) = inner.split_at(inner.partition_point(|h| h.from < mask.start));
                    let Some(p) = self.mask(picture, &picture.drawings[mask.clone()], masks) else {
                        out.extend(self.bake(part(picture, g, with(groups, g, inner)), around)?);
                        continue;
                    };
                    // SWF has a mask under what it masks.
                    let at = out.len();
                    self.add(picture, &p, &Around::NOTHING, out)?;
                    self.run(picture, (g.from, mask.start), shown, around, out)?;
                    let count = out.len() - at - 1;
                    out[at].masks = count.min(usize::from(u16::MAX)) as u16;
                    if count == 0 {
                        out.truncate(at);
                    }
                }
                Look::Blend(blend) => {
                    let mut things = Vec::new();
                    self.run(picture, (g.from, g.to), inner, &Around::NOTHING, &mut things)?;
                    out.extend(self.sprite(things)?.map(|t| Thing { blend, ..t }));
                }
                _ if let Some(filter) = filter(&g.look) => {
                    let mut things = Vec::new();
                    self.run(picture, (g.from, g.to), inner, &Around::NOTHING, &mut things)?;
                    // A filter only changes the colors of the thing it's on after that, so it can only be
                    // on the same one if it doesn't.
                    let sprite = match things.as_slice() {
                        [one] if !one.is_plain() => self.sprite_of(things)?,
                        // Another one of these can go on the same thing.
                        [one] if !one.filters.is_empty() => things.pop(),
                        _ => self.sprite(things)?,
                    };
                    if let Some(mut t) = sprite {
                        t.filters.push(filter);
                        let Tone { times, plus } = around.tone;
                        (t.alpha, t.times, t.plus) = (Fixed8::from_f32(around.alpha), times.map(Fixed8::from_f32), plus.map(|v| (v * 255.0).round() as i16));
                        out.push(t);
                    }
                }
                Look::Fade(a) => out.extend(self.bake(part(picture, g, inner), &Around { alpha: around.alpha * a, ..*around })?),
                _ => out.extend(self.bake(part(picture, g, with(groups, g, inner)), around)?),
            }
        }
        for p in &picture.drawings[n..to.max(n)] {
            self.add(picture, p, around, out)?;
        }
        Ok(())
    }

    /// A mask as a single drawing, which is all SWF can have. `None` if it can't be one.
    fn mask(&mut self, picture: &Picture, drawings: &[Placed], groups: &[Group]) -> Option<Placed> {
        let solid = |p: &Placed| p.drawing.still().is_none() && p.drawing.pixels().is_none() && p.alpha >= 1.0 && p.drawing.shapes().iter().all(|s| s.paint.is_solid(&picture.palette));
        if groups.iter().any(|g| !matches!(g.look, Look::Tone(_))) || !drawings.iter().all(solid) {
            return None;
        }
        // Lines don't count as part of a mask in Flash.
        if let [one] = drawings && one.drawing.shapes().iter().all(|s| s.width.is_none()) {
            return Some(one.clone());
        }
        let key = drawings.iter().map(|p| (p.drawing.id, p.at.m.map(f32::to_bits))).collect();
        let whole = match self.masks.get(&key) {
            Some(d) => d.clone(),
            None => {
                let fills = drawings.iter().flat_map(|p| p.drawing.shapes().iter().map(|s| Some(s.as_fill()?.transformed(&p.at))));
                let d = Arc::new(Drawing::new(fills.collect::<Option<Vec<Shape>>>()?));
                self.masks.insert(key, d.clone());
                d
            }
        };
        Some(Placed::new(whole, Affine::IDENTITY, drawings.first()?.item))
    }

    fn add(&mut self, picture: &Picture, p: &Placed, around: &Around, out: &mut Vec<Thing>) -> Result<(), Stopped> {
        let around = Around { alpha: around.alpha * p.alpha, ..*around };
        if let Some(still) = p.drawing.still() {
            let at = p.at.mul(&still.place);
            let size = self.size_of(still, &at);
            let id = self.still(still, size)?;
            let fit = Affine::scale(still.size.0 as f32 / size.0 as f32, still.size.1 as f32 / size.1 as f32);
            out.push(around.thing(id, matrix(&at.mul(&fit), 1)));
        }
        if let Some((pixels, area)) = p.drawing.pixels().and_then(|p| Some((p, p.area()?))) {
            let (id, by) = match self.painted.get(&p.drawing.id) {
                Some(had) => *had,
                None => {
                    let made = self.painted(&p.drawing, pixels, &area)?;
                    self.painted.insert(p.drawing.id, made);
                    made
                }
            };
            let fit = Affine::translate(area.left as f32, area.top as f32).mul(&Affine::scale(by, by));
            out.push(around.thing(id, matrix(&p.at.mul(&pixels.place).mul(&fit), 1)));
        }
        if !p.drawing.shapes().is_empty() {
            // Places are whole twentieths of a pixel, which shows once something is enlarged.
            let fine = match stretch(&p.at) {
                s if s <= 1.5 => 1,
                s if s <= 6.0 => 4,
                _ => 16,
            };
            let id = match self.shapes.get(&(p.drawing.id, fine)) {
                Some(id) => *id,
                None => {
                    let id = self.number()?;
                    let shape = shape(id, &p.drawing, picture, fine as f32);
                    self.put(&Tag::DefineShape(shape))?;
                    self.shapes.insert((p.drawing.id, fine), id);
                    id
                }
            };
            out.push(around.thing(id, matrix(&p.at, fine)));
        }
        Ok(())
    }

    /// Adds a painted drawing as a picture. The number that comes with it is how much bigger it has to
    /// be shown.
    fn painted(&mut self, drawing: &Arc<Drawing>, pixels: &Pixels, area: &Area) -> Result<(u16, f32), Stopped> {
        let size = area.size();
        let look = if pixels.crisp { Kept::Hard } else { Kept::Drawn };
        let by = size.0.max(size.1) as f32 / LARGEST_BITMAP;
        if by <= 1.0 {
            return Ok((self.bitmap(pixels.copy(area).into_flattened(), size, look)?, 1.0));
        }
        let small = ((size.0 as f32 / by).round().max(1.0) as u32, (size.1 as f32 / by).round().max(1.0) as u32);
        let to = Affine::scale(1.0 / by, 1.0 / by).mul(&Affine::translate(-area.left as f32, -area.top as f32)).mul(&pixels.place.inverse().unwrap_or(Affine::IDENTITY));
        let picture = Picture {
            stage: small,
            background: Color([0; 4]),
            palette: Arc::default(),
            drawings: vec![Placed::new(drawing.clone(), to, drawing.id)],
            groups: Vec::new(),
        };
        let rgba = self.reel.draw(&picture, small)?;
        Ok((self.bitmap(rgba, small, look)?, by))
    }

    /// How big to store a picture from a file: no bigger than it's shown, or than it is.
    fn size_of(&self, still: &Still, at: &Affine) -> (u32, u32) {
        let video = self.reel.project.media(still.media).is_some_and(|m| m.kind == MediaKind::Video);
        let largest = f64::from(still.size.0.max(still.size.1).max(1));
        let shown = f64::from(stretch(at));
        // Only in steps, so that one that's growing doesn't need another for every frame. Images
        // are stored once, at full size.
        let step = [0.125, 0.25, 0.5, 0.75].into_iter().find(|s| video && *s >= shown).unwrap_or(1.0);
        let scale = step.min(f64::from(LARGEST_BITMAP) / largest);
        let side = |n: u32| (f64::from(n) * scale).round().max(1.0) as u32;
        (side(still.size.0), side(still.size.1))
    }

    fn still(&mut self, still: &Still, size: (u32, u32)) -> Result<u16, Stopped> {
        let key = (still.media, still.at, size);
        if let Some(id) = self.stills.get(&key) {
            return Ok(*id);
        }
        let drawing = Drawing::of_still(Still { size, place: Affine::IDENTITY, ..*still });
        let id = drawing.id;
        let picture = Picture {
            stage: size,
            background: Color([0; 4]),
            palette: Arc::default(),
            drawings: vec![Placed::new(Arc::new(drawing), Affine::IDENTITY, id)],
            groups: Vec::new(),
        };
        let pixels = self.reel.draw(&picture, size)?;
        let video = self.reel.project.media(still.media).is_some_and(|m| m.kind == MediaKind::Video);
        let id = self.bitmap(pixels, size, if video { Kept::Video } else { Kept::Drawn })?;
        self.stills.insert(key, id);
        Ok(id)
    }

    /// Draws a picture and adds the part of it that isn't empty.
    fn bake(&mut self, picture: Picture, around: &Around) -> Result<Option<Thing>, Stopped> {
        let had = self.baked.iter().find(|(p, _)| *p == picture).map(|(_, b)| *b);
        let baked = match had {
            Some(b) => b,
            None => {
                let pixels = self.reel.draw(&picture, picture.stage)?;
                let baked = match crop(&pixels, picture.stage) {
                    Some(Cut { corner, size, pixels }) => Some(Baked { id: self.bitmap(pixels, size, Kept::Drawn)?, corner }),
                    None => None,
                };
                self.baked.truncate(REMEMBER - 1);
                self.baked.push_front((picture, baked));
                baked
            }
        };
        Ok(baked.map(|b| around.thing(b.id, matrix(&Affine::translate(b.corner.0 as f32, b.corner.1 as f32), 1))))
    }

    /// Puts things together as one. Blending is only for those: they'd each be blended with the ones
    /// under them otherwise, and Flash itself never blends a loose drawing. Filters are too.
    fn sprite(&mut self, mut things: Vec<Thing>) -> Result<Option<Thing>, Stopped> {
        // One thing can be moved around without a new sprite for every frame.
        if things.len() == 1
            && let Some(one) = things.pop()
        {
            let inner = Thing { blend: one.blend, ..Around::NOTHING.thing(one.id, matrix(&Affine::IDENTITY, 1)) };
            return Ok(self.sprite_of(vec![inner])?.map(|t| Thing { id: t.id, blend: Blend::Normal, ..one }));
        }
        self.sprite_of(things)
    }

    /// The same, with everything about the things kept inside it.
    fn sprite_of(&mut self, things: Vec<Thing>) -> Result<Option<Thing>, Stopped> {
        if things.is_empty() {
            return Ok(None);
        }
        let key = format!("{things:?}");
        let id = match self.sprites.get(&key) {
            Some(id) => *id,
            None => {
                let id = self.number()?;
                let placed = things.iter().enumerate().map(|(n, t)| Tag::PlaceObject(Box::new(place(PlaceObjectAction::Place(t.id), n as u16 + 1, t))));
                let tags = placed.chain([Tag::ShowFrame]).collect();
                self.put(&Tag::DefineSprite(Sprite { id, num_frames: 1, tags }))?;
                self.sprites.insert(key, id);
                id
            }
        };
        Ok(Some(Around::NOTHING.thing(id, matrix(&Affine::IDENTITY, 1))))
    }

    /// Adds a picture, and a rectangle filled with it to put on the stage.
    fn bitmap(&mut self, rgba: Vec<u8>, size: (u32, u32), kept: Kept) -> Result<u16, Stopped> {
        let (picture, rectangle) = (self.number()?, self.number()?);
        if self.packing.len() >= PACKING {
            self.unpack()?;
        }
        let work = std::thread::spawn(move || pack(picture, rectangle, rgba, size, kept));
        self.packing.push_back((self.tags.len(), work));
        // One for the picture, and one for whatever comes next.
        self.tags.extend([Vec::new(), Vec::new()]);
        Ok(rectangle)
    }
}

/// The widest and tallest picture that every player can show.
const LARGEST_BITMAP: f32 = 4096.0;

/// How a picture is kept in the file.
#[derive(Clone, Copy, PartialEq)]
enum Kept {
    /// Always as a JPEG.
    Video,
    /// Exactly, if it's mostly flat colors.
    Drawn,
    /// Exactly, and not smoothed when it's enlarged.
    Hard,
}

/// The tags for a picture and for the rectangle it fills.
fn pack(id: u16, rectangle: u16, mut rgba: Vec<u8>, (w, h): (u32, u32), kept: Kept) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut put = |tag: &Tag| write_tag(tag, VERSION, &mut out).map_err(|e| e.to_string());
    let see_through: Vec<u8> = rgba.iter().skip(3).step_by(4).copied().collect();
    let solid = see_through.iter().all(|a| *a == 255);
    // SWF keeps colors dimmed by how see-through they are.
    if !solid {
        for p in rgba.as_chunks_mut::<4>().0 {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
    if kept == Kept::Hard || (kept == Kept::Drawn && is_flat(&rgba, w)) {
        // Flat colors are smaller this way, and stay exact.
        let data = squeeze(&rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect::<Vec<u8>>());
        let version = if solid { 1 } else { 2 };
        put(&Tag::DefineBitsLossless(DefineBitsLossless { version, id, format: BitmapFormat::Rgb32, width: w as u16, height: h as u16, data: &data }))?;
    } else {
        let jpeg = crate::jpeg(&rgba, (w, h), if solid { 82 } else { 90 }).map_err(|e| e.to_string())?;
        if solid {
            put(&Tag::DefineBitsJpeg2 { id, jpeg_data: &jpeg })?;
        } else {
            put(&Tag::DefineBitsJpeg3(DefineBitsJpeg3 { id, version: 3, deblocking: Fixed8::ZERO, data: &jpeg, alpha_data: &squeeze(&see_through) }))?;
        }
    }
    let area = Rect::new(0.0, 0.0, w as f32, h as f32);
    let per_pixel = Fixed16::from_f32(20.0);
    let fill = FillStyle::Bitmap { id, matrix: Matrix::scale(per_pixel, per_pixel), is_smoothed: kept != Kept::Hard, is_repeating: false };
    let mut lines = Lines::new(1.0);
    lines.style(Some(fill), None);
    lines.go(Vec2::ZERO);
    for p in [Vec2::new(area.max.x, 0.0), area.max, Vec2::new(0.0, area.max.y), Vec2::ZERO] {
        lines.line(p);
    }
    put(&Tag::DefineShape(lines.finish(rectangle, &area)))?;
    Ok(out)
}

/// Whether most pixels are the same as the one before, as in drawings and not in photos.
fn is_flat(rgba: &[u8], w: u32) -> bool {
    let rows = rgba.as_chunks::<4>().0.chunks(w as usize).step_by(8);
    let (mut same, mut all) = (0_usize, 0_usize);
    for row in rows {
        same += row.windows(2).filter(|p| p[0] == p[1]).count();
        all += row.len();
    }
    same * 10 > all * 8
}

/// A group, together with the ones inside it that come right after it.
fn with<'a>(groups: &'a [Group], g: &Group, inner: &[Group]) -> &'a [Group] {
    &groups[groups.iter().position(|h| std::ptr::eq(h, g)).unwrap_or(0)..][..=inner.len()]
}

/// A group's drawings by themselves, with nothing behind them.
fn part(picture: &Picture, g: &Group, groups: &[Group]) -> Picture {
    Picture {
        stage: picture.stage,
        background: Color([0; 4]),
        palette: picture.palette.clone(),
        drawings: picture.drawings[g.from..g.to].to_vec(),
        groups: groups.iter().map(|h| Group { from: h.from - g.from, to: h.to - g.from, ..*h }).collect(),
    }
}

/// The same way of blending in SWF, if it has it.
fn own_blend(b: Blend) -> Option<swf::BlendMode> {
    Some(match b {
        Blend::Normal => swf::BlendMode::Normal,
        Blend::Darken => swf::BlendMode::Darken,
        Blend::Multiply => swf::BlendMode::Multiply,
        Blend::Lighten => swf::BlendMode::Lighten,
        Blend::Screen => swf::BlendMode::Screen,
        Blend::Add => swf::BlendMode::Add,
        Blend::Overlay => swf::BlendMode::Overlay,
        Blend::HardLight => swf::BlendMode::HardLight,
        Blend::Difference => swf::BlendMode::Difference,
        Blend::ColorBurn | Blend::ColorDodge | Blend::SoftLight | Blend::Exclusion | Blend::Hue | Blend::Saturation | Blend::Color | Blend::Luminosity => return None,
    })
}
/// The same thing as one of SWF's filters, if it has it. Three rounds of its blur look just like ours.
fn filter(look: &Look) -> Option<Filter> {
    const ROUNDS: u8 = 3;
    let part = |v: f32| Fixed16::from_f32(v);
    // The most it can hold.
    let strong = |v: f32| Fixed8::from_f32(v.min(127.0));
    let (angle, far) = match look {
        Look::Shadow { by, .. } | Look::Bevel { by, .. } => (part(by.y.atan2(by.x)), part(by.length())),
        _ => (Fixed16::ZERO, Fixed16::ZERO),
    };
    Some(match *look {
        Look::Blur { size, edges: false } => Filter::BlurFilter(Box::new(BlurFilter { blur_x: part(size.x), blur_y: part(size.y), flags: BlurFilterFlags::from_passes(ROUNDS) })),
        Look::Shadow { color: c, size, strength, inside, rest, .. } => {
            let mut flags = DropShadowFilterFlags::from_passes(ROUNDS);
            flags.set(DropShadowFilterFlags::INNER_SHADOW, inside);
            flags.set(DropShadowFilterFlags::KNOCKOUT, rest == Rest::Cut);
            flags.set(DropShadowFilterFlags::COMPOSITE_SOURCE, rest != Rest::Hidden);
            Filter::DropShadowFilter(Box::new(DropShadowFilter { color: color(c), blur_x: part(size.x), blur_y: part(size.y), angle, distance: far, strength: strong(strength), flags }))
        }
        Look::Bevel { light, dark, size, strength, inside, outside, rest, .. } => {
            let mut flags = BevelFilterFlags::from_passes(ROUNDS) | BevelFilterFlags::COMPOSITE_SOURCE;
            flags.set(BevelFilterFlags::INNER_SHADOW, inside && !outside);
            flags.set(BevelFilterFlags::ON_TOP, inside && outside);
            flags.set(BevelFilterFlags::KNOCKOUT, rest == Rest::Cut);
            let (highlight_color, shadow_color) = (color(light), color(dark));
            Filter::BevelFilter(Box::new(BevelFilter { shadow_color, highlight_color, blur_x: part(size.x), blur_y: part(size.y), angle, distance: far, strength: strong(strength), flags }))
        }
        _ => return None,
    })
}

/// Whether something in there is blended with the rest of it. What's around it has to wait for that.
fn blends(groups: &[Group]) -> bool {
    groups.iter().any(|g| matches!(g.look, Look::Blend(_)))
}

/// Whether nothing in a group is on top of anything else in it.
fn apart(picture: &Picture, (from, to): (usize, usize), groups: &[Group]) -> bool {
    if blends(groups) {
        return false;
    }
    // An effect can reach anywhere, so it has to be alone.
    if let Some(g) = groups.iter().find(|g| !matches!(g.look, Look::Fade(_) | Look::Tone(_) | Look::Masked { .. })) {
        return (g.from, g.to) == (from, to);
    }
    let mut boxes: Vec<Rect> = Vec::new();
    let unseen = |n: &usize| groups.iter().any(|g| g.mask().contains(n));
    for p in (from..to).filter(|n| !unseen(n)).map(|n| &picture.drawings[n]) {
        for b in p.drawing.bounds() {
            let b = b.transformed(&p.at);
            if boxes.len() > 200 || boxes.iter().any(|o| o.min.x < b.max.x && b.min.x < o.max.x && o.min.y < b.max.y && b.min.y < o.max.y) {
                return false;
            }
            boxes.push(b);
        }
    }
    true
}

/// How much bigger something gets, in the direction where that's the most.
fn stretch(at: &Affine) -> f32 {
    let [a, b, c, d, ..] = at.m;
    a.hypot(b).max(c.hypot(d))
}

/// Part of a bigger picture.
struct Cut {
    corner: (u32, u32),
    size: (u32, u32),
    pixels: Vec<u8>,
}

/// The part of a picture that isn't empty.
fn crop(rgba: &[u8], (w, _): (u32, u32)) -> Option<Cut> {
    let rows: Vec<&[[u8; 4]]> = rgba.as_chunks::<4>().0.chunks(w as usize).collect();
    let filled = |r: &&[[u8; 4]]| r.iter().any(|p| p[3] > 0);
    let (top, bottom) = (rows.iter().position(filled)?, rows.iter().rposition(filled)? + 1);
    let left = rows[top..bottom].iter().filter_map(|r| r.iter().position(|p| p[3] > 0)).min()?;
    let right = rows[top..bottom].iter().filter_map(|r| r.iter().rposition(|p| p[3] > 0)).max()? + 1;
    let pixels = rows[top..bottom].iter().flat_map(|r| r[left..right].as_flattened()).copied().collect();
    Some(Cut { corner: (left as u32, top as u32), size: ((right - left) as u32, (bottom - top) as u32), pixels })
}

fn squeeze(bytes: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    // Writing to memory can't fail.
    let _ = z.write_all(bytes);
    z.finish().unwrap_or_default()
}

fn place(action: PlaceObjectAction, depth: u16, t: &Thing) -> PlaceObject<'static> {
    PlaceObject {
        version: if t.blend == Blend::Normal && t.filters.is_empty() { 2 } else { 3 },
        action,
        depth,
        matrix: Some(t.at),
        color_transform: Some(ColorTransform {
            r_multiply: t.times[0],
            g_multiply: t.times[1],
            b_multiply: t.times[2],
            a_multiply: t.alpha,
            r_add: t.plus[0],
            g_add: t.plus[1],
            b_add: t.plus[2],
            a_add: 0,
        }),
        ratio: None,
        name: None,
        clip_depth: (t.masks > 0).then(|| depth.saturating_add(t.masks)),
        class_name: None,
        filters: (!t.filters.is_empty()).then(|| t.filters.clone()),
        background_color: None,
        blend_mode: own_blend(t.blend).filter(|b| *b != swf::BlendMode::Normal),
        clip_actions: None,
        has_image: false,
        is_bitmap_cached: None,
        is_visible: None,
        amf_data: None,
    }
}

/// For something that was written `fine` times bigger than it is.
fn matrix(at: &Affine, fine: u32) -> Matrix {
    let [a, b, c, d, x, y] = at.m.map(f64::from);
    let part = |v: f64| Fixed16::from_f64(v / f64::from(fine));
    Matrix { a: part(a), b: part(b), c: part(c), d: part(d), tx: Twips::from_pixels(x), ty: Twips::from_pixels(y) }
}

fn rectangle(r: &Rect, fine: f32) -> Rectangle<Twips> {
    let twips = |v: f32| Twips::from_pixels(f64::from(v * fine));
    Rectangle { x_min: twips(r.min.x), x_max: twips(r.max.x), y_min: twips(r.min.y), y_max: twips(r.max.y) }
}

fn color(Color([r, g, b, a]): Color) -> swf::Color {
    swf::Color { r, g, b, a }
}

/// SWF gradients are drawn on a square that goes this far each way, in twentieths of a pixel.
const GRADIENT_SQUARE: f32 = 16_384.0;

fn gradient(g: &Gradient, fine: f32) -> FillStyle {
    let size = fine * 20.0 / GRADIENT_SQUARE;
    let [a, b, c, d, x, y] = g.place.m;
    let twips = |v: f32| Twips::from_pixels(f64::from(v * fine));
    let part = |v: f32| Fixed16::from_f32(v * size);
    let gradient = swf::Gradient {
        matrix: Matrix { a: part(a), b: part(b), c: part(c), d: part(d), tx: twips(x), ty: twips(y) },
        spread: match g.past {
            Past::Hold => GradientSpread::Pad,
            Past::Repeat => GradientSpread::Repeat,
            Past::Mirror => GradientSpread::Reflect,
        },
        interpolation: GradientInterpolation::Rgb,
        records: g.stops.iter().map(|s| GradientRecord { ratio: (s.at * 255.0).round() as u8, color: color(s.color) }).collect(),
    };
    match g.focus {
        _ if !g.round => FillStyle::LinearGradient(gradient),
        0.0 => FillStyle::RadialGradient(gradient),
        focus => FillStyle::FocalGradient { gradient, focal_point: Fixed8::from_f32(focus) },
    }
}

/// A whole drawing. Every shape gets styles of its own, which keeps them in order.
fn shape(id: u16, drawing: &Drawing, picture: &Picture, fine: f32) -> Box<swf::Shape> {
    let mut lines = Lines::new(fine);
    let mut area = Rect::EMPTY;
    for s in drawing.shapes() {
        area = area.union(&s.bounds());
        let paint = match &s.paint {
            Paint::Gradient(g) if g.has_room() => {
                lines.version = 4;
                gradient(g, fine)
            }
            p => FillStyle::Color(color(color_of(&picture.palette, p))),
        };
        match s.width {
            Some(w) => lines.style(None, Some(LineStyle::new().with_width(Twips::from_pixels(f64::from(w * fine)).max(Twips::new(1))).with_fill_style(paint))),
            None => lines.style(Some(paint), None),
        }
        lines.path(s);
    }
    lines.finish(id, &area)
}

/// Writes outlines the way SWF has them: each piece as the distance from the last, in twentieths of
/// a pixel.
struct Lines {
    fine: f32,
    /// Which kind of shape SWF needs for it. Only the newest can have gradients along lines, or ones
    /// with many colors.
    version: u8,
    records: Vec<ShapeRecord>,
    first: Option<ShapeStyles>,
    now: Point<Twips>,
}

/// The farthest one piece can go.
const FARTHEST: i32 = 60_000;

impl Lines {
    fn new(fine: f32) -> Lines {
        Lines { fine, version: 3, records: Vec::new(), first: None, now: Point::new(Twips::ZERO, Twips::ZERO) }
    }

    /// Everything after this is filled or drawn this way, on top of what came before.
    fn style(&mut self, fill: Option<FillStyle>, line: Option<LineStyle>) {
        let (filled, drawn) = (u32::from(fill.is_some()), u32::from(line.is_some()));
        let styles = ShapeStyles { fill_styles: fill.into_iter().collect(), line_styles: line.into_iter().collect() };
        let mut change = |change: StyleChangeData| self.records.push(ShapeRecord::StyleChange(Box::new(change)));
        let none = StyleChangeData { move_to: None, fill_style_0: None, fill_style_1: None, line_style: None, new_styles: None };
        if self.first.is_none() {
            self.first = Some(styles);
        } else {
            change(StyleChangeData { new_styles: Some(styles), ..none.clone() });
        }
        // Not at the same time. Styles are picked by number, written with only as many bits as the
        // styles before these needed. After a list without lines that's none, and the line is lost.
        change(StyleChangeData { fill_style_0: Some(0), fill_style_1: Some(filled), line_style: Some(drawn), ..none });
    }

    fn at(&self, p: At) -> Point<Twips> {
        let twips = |v: f64| Twips::from_pixels(v * f64::from(self.fine));
        Point::new(twips(p.x), twips(p.y))
    }

    fn go(&mut self, p: Vec2) {
        self.now = self.at(point(p));
        let change = StyleChangeData { move_to: Some(self.now), fill_style_0: None, fill_style_1: None, line_style: None, new_styles: None };
        self.records.push(ShapeRecord::StyleChange(Box::new(change)));
    }

    fn line(&mut self, p: Vec2) {
        let to = self.at(point(p));
        let (dx, dy) = ((to.x - self.now.x).get(), (to.y - self.now.y).get());
        let pieces = dx.abs().max(dy.abs()) / FARTHEST + 1;
        let from = self.now;
        for n in 1..=pieces {
            let part = |d: i32| Twips::new((i64::from(d) * i64::from(n) / i64::from(pieces)) as i32);
            let next = Point::new(from.x + part(dx), from.y + part(dy));
            let delta = PointDelta::new(next.x - self.now.x, next.y - self.now.y);
            if delta.dx != Twips::ZERO || delta.dy != Twips::ZERO {
                self.records.push(ShapeRecord::StraightEdge { delta });
            }
            self.now = next;
        }
    }

    fn curve(&mut self, q: QuadBez) {
        let (mid, end) = (self.at(q.p1), self.at(q.p2));
        let first = PointDelta::new(mid.x - self.now.x, mid.y - self.now.y);
        let second = PointDelta::new(end.x - mid.x, end.y - mid.y);
        let farthest = [first.dx, first.dy, second.dx, second.dy].into_iter().map(|d| d.get().abs()).max().unwrap_or(0);
        if farthest > FARTHEST {
            self.curve(q.subsegment(0.0..0.5));
            self.curve(q.subsegment(0.5..1.0));
            return;
        }
        if farthest > 0 {
            self.records.push(ShapeRecord::CurvedEdge { control_delta: first, anchor_delta: second });
        }
        self.now = end;
    }

    fn path(&mut self, s: &Shape) {
        let fill = s.width.is_none();
        let (mut start, mut last) = (Vec2::ZERO, Vec2::ZERO);
        let mut length = self.records.len();
        for cmd in &s.path.cmds {
            match *cmd {
                PathCmd::MoveTo(p) => {
                    self.end(fill, start, length);
                    self.go(p);
                    length = self.records.len();
                    (start, last) = (p, p);
                }
                PathCmd::LineTo(p) => {
                    self.line(p);
                    last = p;
                }
                PathCmd::QuadTo(a, p) => {
                    self.curve(QuadBez::new(point(last), point(a), point(p)));
                    last = p;
                }
                PathCmd::CubicTo(a, b, p) => {
                    let c = CubicBez::new(point(last), point(a), point(b), point(p));
                    for (_, _, q) in c.to_quads(0.05 / f64::from(self.fine)) {
                        self.curve(q);
                    }
                    last = p;
                }
                PathCmd::Close => {
                    self.line(start);
                    last = start;
                }
            }
        }
        self.end(fill, start, length);
    }

    /// Finishes an outline that began at `start`, where there were `length` records.
    fn end(&mut self, fill: bool, start: Vec2, length: usize) {
        if fill {
            self.line(start);
        } else if self.records.len() == length && matches!(self.records.last(), Some(ShapeRecord::StyleChange(c)) if c.move_to.is_some()) {
            // A dot, which needs some length to show.
            self.records.push(ShapeRecord::StraightEdge { delta: PointDelta::new(Twips::new(1), Twips::ZERO) });
        }
    }

    fn finish(self, id: u16, area: &Rect) -> Box<swf::Shape> {
        let bounds = rectangle(area, self.fine);
        let styles = self.first.unwrap_or(ShapeStyles { fill_styles: Vec::new(), line_styles: Vec::new() });
        Box::new(swf::Shape { version: self.version, id, shape_bounds: bounds, edge_bounds: bounds, flags: ShapeFlag::empty(), styles, shape: self.records })
    }
}

fn point(v: Vec2) -> At {
    At::new(v.x.into(), v.y.into())
}

/// The sound, as pieces of MP3 spread over the frames.
struct Sound {
    /// Where each piece starts and ends in `bytes`.
    pieces: VecDeque<Vec<u8>>,
    /// How many pieces have been used.
    used: i64,
    /// Samples of silence at the start that come from encoding.
    delay: i64,
    per_frame: f64,
}

impl Sound {
    fn new(reel: &Reel, count: i64) -> Result<Option<Sound>, Stopped> {
        let Some(mut track) = reel.sound(SOUND_RATE) else { return Ok(None) };
        let mut encoder = craft_audio::mp3::Encoder::new(craft_audio::mp3::Config::cbr(SOUND_RATE, 2, SOUND_KBPS)).map_err(failed)?;
        let delay = encoder.delay().into();
        let [left, right] = track.up_to(reel.project.rate.frames(count));
        let mut bytes = encoder.encode(&[&left, &right]);
        bytes.extend(encoder.flush());
        let mut pieces = VecDeque::new();
        let mut rest = bytes.as_slice();
        while rest.len() >= 4 {
            // Some are a byte longer, to come out at the right number of bits per second.
            let len = (144 * SOUND_KBPS * 1000 / SOUND_RATE) as usize + usize::from(rest[2] >> 1 & 1);
            let (piece, after) = rest.split_at(len.min(rest.len()));
            pieces.push_back(piece.to_vec());
            rest = after;
        }
        Ok(Some(Sound { pieces, used: 0, delay, per_frame: f64::from(SOUND_RATE) / reel.project.rate.fps() }))
    }

    fn head(&self) -> SoundStreamHead {
        let format = SoundFormat { compression: AudioCompression::Mp3, sample_rate: SOUND_RATE as u16, is_stereo: true, is_16_bit: true };
        SoundStreamHead { stream_format: format.clone(), playback_format: format, num_samples_per_block: self.per_frame.round() as u16, latency_seek: self.delay as i16 }
    }

    /// The pieces that start playing during a frame.
    fn block(&mut self, frame: i64) -> Vec<u8> {
        let (from, to) = ((frame as f64 * self.per_frame) as i64, ((frame + 1) as f64 * self.per_frame) as i64);
        let seek = from + self.delay - self.used * MP3_PIECE;
        let mut data = Vec::new();
        let mut samples = 0;
        while self.used * MP3_PIECE < to + self.delay
            && let Some(piece) = self.pieces.pop_front()
        {
            data.extend(piece);
            samples += MP3_PIECE;
            self.used += 1;
        }
        let mut out = Vec::with_capacity(data.len() + 4);
        out.extend((samples as u16).to_le_bytes());
        out.extend((seek.clamp(-32_768, 32_767) as i16).to_le_bytes());
        out.extend(data);
        out
    }
}
