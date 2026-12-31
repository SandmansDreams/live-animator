//! Timelines and scenes.
//!
//! In a `.fla`, one keyframe can hold any number of things. Here a layer shows one item at a time,
//! so each layer becomes as many as it needs. AniCraft works out where everything is on each frame,
//! and what can't be stored the way the file has it is stored as what that comes out as.

use crate::files::{self, Files};
use crate::moves::{self, Sample};
use crate::{Notes, art, filters, masks};
use anicraft_doc as ani;
use ani::{ElementKind, LayerKind, LoopMode, SymbolId, SymbolKind};
use engine::{Blend, Cel, Clip, Drawing, Effect, Id, Instance, Item, Kind, Layer, Masking, Media, Motion, Part, Project, Rate, Scene, Sound, Tick, Timeline, Title, Tone, What};
use geom::{Affine, Vec2};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

/// Dynamic text has a margin of this many pixels all around it. AniCraft's readers give one to other
/// text too, but there, Flash puts the letters right in the corner.
const MARGIN: f32 = 2.0;

/// A layer that would need more than this many gets a scene of its own instead.
const MOST_LAYERS: usize = 16;
/// A sound that repeats more often than this stops there.
const MOST_REPEATS: usize = 500;

type Element = Arc<ani::Element>;

/// `lines` has the gradients that some lines are painted with, by their paths.
pub fn project(doc: &ani::Document, lines: &[(Arc<anicraft_geom::Path>, ani::Paint)], folder: &Path) -> Result<(Project, Notes), String> {
    let fps = if doc.stage.fps.is_finite() { f64::from(doc.stage.fps).clamp(1.0, 240.0) } else { 24.0 };
    let common = Rate::COMMON.into_iter().find(|r| (r.fps() - fps).abs() < 0.005);
    let rate = common.or_else(|| Rate::new((fps * 100.0).round() as u32, 100)).unwrap_or(Rate::COMMON[2]);
    let mut project = Project::new(rate, (doc.stage.width.clamp(1, 16_384), doc.stage.height.clamp(1, 16_384)));
    project.background = art::color(doc.stage.background);

    let mut m = Maker {
        doc,
        rate,
        notes: Notes::default(),
        symbols: doc.library.iter().map(|s| (s.id, Symbol { scene: Id::new(), len: i64::from(s.timeline.frame_count()), kind: s.kind, stop: stop(s) })).collect(),
        stills: BTreeMap::new(),
        pictures: HashMap::new(),
        sounds: HashMap::new(),
        titles: HashMap::new(),
        extra: Vec::new(),
        groups: HashMap::new(),
        lines: lines.iter().map(|(path, paint)| (Arc::as_ptr(path), paint)).collect(),
    };
    project.media = m.media(folder).into_iter().map(Arc::new).collect();
    let mut scenes: Vec<Arc<Scene>> = Vec::new();
    for s in &doc.library {
        let id = m.symbols[&s.id].scene;
        scenes.push(Arc::new(Scene { id, name: s.name.clone(), timeline: Arc::new(m.timeline(&s.timeline, false)) }));
    }
    let mut main = Vec::new();
    for s in &doc.scenes {
        main.push((s.name.clone(), m.timeline(&s.timeline, true)));
    }
    scenes.append(&mut m.extra);
    let whole: HashMap<Id, Arc<Scene>> = scenes.iter().map(|s| (s.id, s.clone())).collect();
    for ((symbol, frame), id) in std::mem::take(&mut m.stills) {
        let from = &whole[&m.symbols[&symbol].scene];
        scenes.push(Arc::new(Scene { id, name: format!("{}, frame {}", from.name, frame + 1), timeline: Arc::new(frozen(&from.timeline, frame, rate)) }));
    }
    project.main = Arc::new(match main.len() {
        0 => Timeline { layers: vec![Arc::new(Layer::new("Layer 1"))], ..Timeline::default() },
        1 => main.remove(0).1,
        // One after another, as they play.
        _ => {
            let mut layer = Layer::new("Scenes");
            for (name, timeline) in main {
                let scene = Scene { id: Id::new(), name, timeline: Arc::new(timeline) };
                let middle = Vec2::new(project.stage.0 as f32 / 2.0, project.stage.1 as f32 / 2.0);
                let instance = Instance { looping: false, ..Instance::new(scene.id, middle, middle) };
                layer.items.push(Item::new(layer.end(), scene.timeline.end(), Kind::Instance(instance)));
                scenes.push(Arc::new(scene));
            }
            Timeline { layers: vec![Arc::new(layer)], ..Timeline::default() }
        }
    });
    project.scenes = scenes;
    if loops(&project) {
        return Err("This file is damaged and can't be opened. (A symbol contains itself.)".into());
    }
    masks::settle(&mut project);
    Ok((project, m.notes))
}

/// Whether any scene is somewhere inside itself, which would never finish drawing.
fn loops(p: &Project) -> bool {
    let inside = |s: &Scene| -> Vec<Id> { s.timeline.layers.iter().flat_map(|l| &l.items).filter_map(|i| i.instance()).map(|i| i.scene).collect() };
    let holds: HashMap<Id, Vec<Id>> = p.scenes.iter().map(|s| (s.id, inside(s))).collect();
    let mut holders: HashMap<Id, usize> = holds.keys().map(|id| (*id, 0)).collect();
    holds.values().flatten().for_each(|id| *holders.entry(*id).or_default() += 1);
    // Taking away scenes that nothing left holds, until there are none or only loops.
    let mut free: Vec<Id> = holders.iter().filter(|(_, n)| **n == 0).map(|(id, _)| *id).collect();
    let mut gone = 0;
    while let Some(id) = free.pop() {
        gone += 1;
        for inner in holds.get(&id).into_iter().flatten() {
            let n = holders.entry(*inner).or_default();
            *n -= 1;
            if *n == 0 {
                free.push(*inner);
            }
        }
    }
    gone < holders.len()
}

/// One frame of a timeline, as a timeline of its own.
fn frozen(t: &Timeline, frame: i64, rate: Rate) -> Timeline {
    let (from, to) = (rate.frames(frame), rate.frames(frame + 1));
    let mut layers = Vec::new();
    for l in &t.layers {
        let shown = l.item_at(from).filter(|i| i.sound().is_none()).and_then(|i| i.part(from, to, rate));
        if let Some(i) = shown {
            layers.push(Arc::new(Layer { id: Id::new(), items: vec![Item { id: Id::new(), start: Tick::ZERO, ..i }], ..(**l).clone() }));
        }
    }
    if layers.is_empty() {
        layers.push(Arc::new(Layer::new("Layer 1")));
    }
    Timeline { layers, ..Timeline::default() }
}

/// The frame where a script stops a symbol, if one does.
fn stop(s: &ani::Symbol) -> Option<i64> {
    let stops = |k: &ani::Keyframe| match &k.script {
        Some(ani::FrameScript::Source(s)) => s.text.lines().any(|l| matches!(l.trim().trim_end_matches(';').trim_end(), "stop()" | "this.stop()")),
        _ => false,
    };
    s.timeline.layers.iter().flat_map(|l| &l.keyframes).filter(|k| stops(k)).map(|k| i64::from(k.start)).min()
}

struct Symbol {
    scene: Id,
    /// In frames.
    len: i64,
    kind: SymbolKind,
    stop: Option<i64>,
}

/// Some text, and the title it became if it could be one.
type KnownText = (Arc<ani::TextBlock>, Option<(Title, Affine)>);

struct Maker<'a> {
    doc: &'a ani::Document,
    rate: Rate,
    notes: Notes,
    symbols: HashMap<SymbolId, Symbol>,
    /// Single frames of symbols, each of which gets a scene.
    stills: BTreeMap<(SymbolId, i64), Id>,
    pictures: HashMap<ani::BitmapId, Media>,
    sounds: HashMap<ani::SoundId, Media>,
    /// By where the text is in memory, which is why it's kept.
    titles: HashMap<usize, KnownText>,
    /// The shape groups that Flash's groups turn into.
    groups: HashMap<ani::ElementId, Id>,
    /// Scenes for layers that needed one.
    extra: Vec<Arc<Scene>>,
    lines: art::Lines<'a>,
}

/// What a thing is, for telling whether the next keyframe has the same one.
#[derive(Clone, Debug, PartialEq)]
enum Same {
    Art,
    Scene(Id),
    Text(usize),
    Picture(Id),
}

/// What part of its scene an instance shows. In frames.
#[derive(Clone, Copy, Debug)]
struct Time {
    offset: i64,
    looping: bool,
    len: i64,
    /// Plays by itself, whatever the keyframes say.
    free: bool,
}

/// Something in a keyframe that isn't a drawing.
#[derive(Clone)]
struct Piece {
    same: Same,
    m: Affine,
    alpha: f32,
    tone: Tone,
    pivot: Vec2,
    time: Time,
    /// What its filters do.
    looks: Vec<Effect>,
    blend: Blend,
    kind: Kind,
}

enum Thing {
    /// Shapes that are next to each other, all in one drawing.
    Art(Vec<Drawn>),
    Piece(Box<Piece>),
}

impl Thing {
    fn same(&self) -> Same {
        match self {
            Thing::Art(_) => Same::Art,
            Thing::Piece(p) => p.same.clone(),
        }
    }
    fn blended(mut self, blend: Blend) -> Thing {
        if let Thing::Piece(p) = &mut self {
            p.blend = blend;
        }
        self
    }
}

/// A shape, and the shape groups it's in from the outside in.
type Drawn = (Vec<Id>, Element);

/// A stretch of a layer that holds the same things all the way through.
struct Span {
    start: i64,
    len: i64,
    /// What it holds on each frame, or only once if nothing changes.
    steps: Vec<Vec<Thing>>,
    /// Where a tween ends up.
    end: Option<Vec<Thing>>,
}

/// An item that the next keyframe might carry on with.
struct Open {
    piece: Piece,
    start: i64,
    end: i64,
    samples: Vec<Sample>,
    /// What its filters do at each of those.
    looks: Vec<Vec<Effect>>,
}

/// One of the layers that a layer turns into.
#[derive(Default)]
struct Slot {
    /// With how each was blended, which is up to the layer here.
    items: Vec<(Blend, Item)>,
    open: Option<Open>,
    last: Option<Same>,
    end: i64,
}

impl Maker<'_> {
    fn media(&mut self, folder: &Path) -> Vec<Media> {
        let mut files = Files::new(folder.to_owned());
        let doc = self.doc;
        if doc.bitmaps.is_empty() && doc.sounds.is_empty() {
            return Vec::new();
        }
        if let Err(why) = files.ready() {
            self.notes.failed.push(format!("Its pictures and sounds are missing, because there was nowhere to put them: {} can't be made. ({why})", folder.display()));
            return Vec::new();
        }
        for b in &doc.bitmaps {
            match files.add(&b.name, "png", &b.png) {
                Ok(m) => drop(self.pictures.insert(b.id, m)),
                Err(why) => self.notes.failed.push(format!("The picture {} couldn't be brought over: {why}", b.name)),
            }
        }
        for s in &doc.sounds {
            let kind = match s.format {
                ani::SoundFormat::Wav => "wav",
                ani::SoundFormat::Ogg => "ogg",
                ani::SoundFormat::Mp3 => "mp3",
            };
            let added = files.add(&s.name, kind, &s.data).or_else(|why| {
                let Some(d) = s.decoded() else { return Err(why) };
                files.add(&s.name, "wav", &files::wav(d.pcm.rate, d.pcm.channels, &d.pcm.samples))
            });
            match added {
                Ok(m) => drop(self.sounds.insert(s.id, m)),
                Err(why) => self.notes.failed.push(format!("The sound {} couldn't be brought over: {why}", s.name)),
            }
        }
        self.notes.written = files.media.len();
        files.media
    }

    fn timeline(&mut self, tl: &ani::Timeline, main: bool) -> Timeline {
        let frames = i64::from(tl.frame_count());
        let mut layers: Vec<Layer> = Vec::new();
        for (n, l) in tl.layers.iter().enumerate() {
            match l.kind {
                LayerKind::Folder => continue,
                LayerKind::Camera => {
                    self.notes.count("camera layers (left out)");
                    continue;
                }
                LayerKind::Normal | LayerKind::Mask | LayerKind::Guide | LayerKind::Armature => {}
            }
            let guide = l.parent.and_then(|p| tl.layer(p)).filter(|g| g.kind == LayerKind::Guide);
            // Hiding a layer inside a symbol only hides it while working on that symbol. Flash still
            // shows it wherever the symbol is used, and in the SWF.
            let hidden = main && (!l.visible || tl.hidden_by_folder(n));
            if hidden && l.kind != LayerKind::Guide {
                self.notes.count("hidden layers (still hidden, but Flash would put them in a SWF)");
            }
            let masking = match l.parent.and_then(|p| tl.layer(p)).map(|p| p.kind) {
                _ if l.kind == LayerKind::Mask => Masking::Mask,
                Some(LayerKind::Mask) => Masking::Masked,
                _ => Masking::None,
            };
            let is_guide = l.kind == LayerKind::Guide;
            let mut effects = filters::effects(&l.effects.filters, &mut self.notes);
            let still = Sample { at: 0, m: Affine::IDENTITY, alpha: 1.0, tone: art::tone(&l.effects.color.transform()), key: true, held: true };
            effects.extend(moves::tone(&[still], self.rate));
            let solid = tl.layer_opacity(n) * l.effects.color.transform().opacity();
            if solid < 0.996 {
                effects.push(filters::with(What::Opacity, &[("amount", solid * 100.0)]));
            }
            for (k, mut layer) in self.layer(l, guide).into_iter().enumerate() {
                layer.name = if k == 0 { l.name.clone() } else { format!("{} ({})", l.name, k + 1) };
                (layer.hidden, layer.locked, layer.guide, layer.masking, layer.effects) = (hidden, l.locked, is_guide, masking, effects.clone());
                layers.push(layer);
            }
            for items in self.heard(l, frames) {
                let masking = if masking == Masking::Masked { masking } else { Masking::None };
                layers.push(Layer { hidden: main && !l.visible, locked: l.locked, guide: is_guide, masking, items, ..Layer::new(format!("{} sound", l.name)) });
            }
        }
        // Empty frames at the end count too: a scene that loops has to wait for them.
        let end = self.rate.frames(frames);
        if layers.iter().all(|l| l.guide || l.end() < end) {
            let n = layers.iter().position(|l| !l.guide).unwrap_or_else(|| {
                layers.push(Layer::new("Layer 1"));
                layers.len() - 1
            });
            let from = self.rate.round_up(layers[n].end());
            layers[n].items.push(Item::new(from, end - from, Kind::Cel(Arc::new(Drawing::new(Vec::new())))));
        }
        let mut timeline = Timeline { layers: layers.into_iter().map(Arc::new).collect(), ..Timeline::default() };
        engine::masks::tidy(&mut timeline);
        timeline
    }

    // ----- what's in a keyframe -------------------------------------------------------------------

    /// Splits what's on a frame into drawings and everything else, bottom first.
    fn sort(&mut self, elements: &[Element]) -> Vec<Thing> {
        let mut things = Vec::new();
        let draw = |e: Drawn, things: &mut Vec<Thing>| match things.last_mut() {
            Some(Thing::Art(all)) => all.push(e),
            _ => things.push(Thing::Art(vec![e])),
        };
        let mut paths = Vec::new();
        self.group_paths(elements, &mut Vec::new(), &mut paths);
        let mut apart = HashSet::new();
        for (e, path) in ani::expand_groups(elements).iter().zip(paths) {
            if !matches!(e.kind, ElementKind::Shape(_))
                && let Some(g) = path.first()
                && apart.insert(*g)
            {
                self.notes.count("groups with symbols, pictures or text in them (only their shapes are still grouped)");
            }
            match &e.kind {
                ElementKind::Shape(s) => match art::picture(self.doc, s).and_then(|(id, at)| Some((self.pictures.get(&id)?.clone(), at))) {
                    Some((media, at)) => {
                        let middle = Vec2::new(media.size.0 as f32 / 2.0, media.size.1 as f32 / 2.0);
                        let clip = Clip { media: media.id, from: Tick::ZERO, speed: 1.0, part: Part::Picture(Motion::new(middle, middle)) };
                        let place = art::affine(&e.transform).mul(&at);
                        things.push(self.piece(e, Same::Picture(media.id), place, middle, Time::NONE, &[], Kind::Clip(clip)));
                    }
                    None => {
                        // One that doesn't merge with others is like a group with only itself in it.
                        let own = (!s.merge).then(|| self.group_of(e.id));
                        draw((path.into_iter().chain(own).collect(), e.clone()), &mut things);
                    }
                },
                ElementKind::Text(t) => {
                    let mut e = (**e).clone();
                    if t.field.is_none() {
                        e.transform = e.transform.mul(&anicraft_geom::Affine::translate(-MARGIN, -MARGIN));
                    }
                    let e = &Arc::new(e);
                    let key = Arc::as_ptr(t) as usize;
                    let (_, title) = self.titles.entry(key).or_insert_with(|| (t.clone(), art::title(t)));
                    match title.clone() {
                        Some((title, moved)) => {
                            let place = art::affine(&e.transform).mul(&moved);
                            things.push(self.piece(e, Same::Text(key), place, title.motion.pivot, Time::NONE, &t.filters, Kind::Title(title)));
                        }
                        None => {
                            let path: Vec<Id> = path.into_iter().chain([self.group_of(e.id)]).collect();
                            art::letters(t, e).into_iter().for_each(|e| draw((path.clone(), Arc::new(e)), &mut things));
                        }
                    }
                }
                ElementKind::Symbol { symbol, loop_mode, first_frame, blend, filters, .. } => {
                    let Some((scene, time)) = self.shown(*symbol, *loop_mode, i64::from(*first_frame)) else {
                        self.notes.count("missing symbols (left out)");
                        continue;
                    };
                    let blend = self.blend(*blend);
                    let pivot = e.pivot().map_or(Vec2::ZERO, art::vec);
                    let instance = Instance { offset: self.rate.frames(time.offset), looping: time.looping, ..Instance::new(scene, pivot, pivot) };
                    things.push(self.piece(e, Same::Scene(scene), art::affine(&e.transform), pivot, time, filters, Kind::Instance(instance)).blended(blend));
                }
                ElementKind::Camera | ElementKind::Group { .. } => {}
            }
        }
        things
    }

    fn blend(&mut self, mode: ani::BlendMode) -> Blend {
        match mode {
            // Layer only puts something together before it goes on, which happens here anyway.
            ani::BlendMode::Normal | ani::BlendMode::Layer => Blend::Normal,
            ani::BlendMode::Darken => Blend::Darken,
            ani::BlendMode::Multiply => Blend::Multiply,
            ani::BlendMode::Lighten => Blend::Lighten,
            ani::BlendMode::Screen => Blend::Screen,
            ani::BlendMode::Overlay => Blend::Overlay,
            ani::BlendMode::HardLight => Blend::HardLight,
            ani::BlendMode::Add => Blend::Add,
            ani::BlendMode::Difference => Blend::Difference,
            ani::BlendMode::Subtract | ani::BlendMode::Invert | ani::BlendMode::Alpha | ani::BlendMode::Erase => {
                self.notes.count("Subtract, Invert, Alpha and Erase blend modes (now normal)");
                Blend::Normal
            }
        }
    }

    fn group_of(&mut self, id: ani::ElementId) -> Id {
        *self.groups.entry(id).or_insert_with(Id::new)
    }

    /// The groups around everything that isn't a group itself, in the order that `expand_groups` lists
    /// them.
    fn group_paths(&mut self, elements: &[Element], around: &mut Vec<Id>, paths: &mut Vec<Vec<Id>>) {
        for e in elements {
            match &e.kind {
                ElementKind::Group { .. } if around.len() < ani::MAX_GROUP_DEPTH => {
                    around.push(self.group_of(e.id));
                    self.group_paths(&e.kind.group_members(), around, paths);
                    around.pop();
                }
                ElementKind::Group { .. } => {}
                _ => paths.push(around.clone()),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn piece(&mut self, e: &ani::Element, same: Same, m: Affine, pivot: Vec2, time: Time, filters: &[ani::FilterEntry], kind: Kind) -> Thing {
        let m = if m.is_finite() { m } else { Affine::IDENTITY };
        let looks = filters::effects(filters, &mut self.notes);
        Thing::Piece(Box::new(Piece { same, m, alpha: e.color.transform().opacity(), tone: art::tone(&e.color.transform()), pivot, time, looks, blend: Blend::Normal, kind }))
    }

    /// The scene that an instance of a symbol shows, and what part of it.
    fn shown(&mut self, id: SymbolId, how: LoopMode, first: i64) -> Option<(Id, Time)> {
        let s = self.symbols.get(&id)?;
        let time = |offset: i64, looping: bool, free: bool| Time { offset, looping, len: s.len, free };
        let one = |frame: i64| if s.len == 1 { None } else { Some(frame.clamp(0, s.len - 1)) };
        let still = match (s.kind, how, s.stop) {
            (SymbolKind::Button, ..) | (SymbolKind::MovieClip, _, Some(0)) => one(0),
            (SymbolKind::Graphic, LoopMode::SingleFrame, _) => one(first),
            (SymbolKind::MovieClip, _, stop) => return Some((s.scene, time(0, stop != Some(s.len - 1), true))),
            (SymbolKind::Graphic, LoopMode::Loop, _) => return Some((s.scene, time(first.rem_euclid(s.len), true, false))),
            (SymbolKind::Graphic, LoopMode::PlayOnce, _) => return Some((s.scene, time(first.min(s.len - 1), false, false))),
        };
        Some(match still {
            None => (s.scene, time(0, true, true)),
            Some(frame) => (*self.stills.entry((id, frame)).or_insert_with(Id::new), Time::NONE),
        })
    }

    // ----- layers ---------------------------------------------------------------------------------

    fn spans(&mut self, l: &ani::Layer, guide: Option<&ani::Layer>) -> Vec<Span> {
        let mut spans = Vec::new();
        for (n, k) in l.keyframes.iter().enumerate() {
            if k.elements.is_empty() || k.duration == 0 {
                continue;
            }
            if !k.effects.is_none() {
                self.notes.count("effects on single keyframes (left out)");
            }
            let (start, len) = (i64::from(k.start), i64::from(k.duration));
            let next = l.keyframes.get(n + 1).filter(|next| k.tween.is_some() && next.start == k.end());
            let moves = len > 1 && (next.is_some() || k.motion.is_some() || l.kind == LayerKind::Armature);
            let mut steps: Vec<Vec<Element>> = Vec::new();
            for f in k.start..if moves { k.end() } else { k.start + 1 } {
                let walk = guide.and_then(|g| ani::guide_walk(g, f));
                let shown = ani::evaluate_shown(l, f, walk.as_ref(), self.doc.stage.fps);
                steps.push(shown.map_or_else(Vec::new, |(_, e)| e.into_owned()));
            }
            if steps.iter().all(|s| *s == steps[0]) {
                steps.truncate(1);
            }
            let mut sorted = Vec::new();
            for s in &steps {
                sorted.push(self.sort(s));
                // The same things again, only somewhere else.
                self.notes.quiet = true;
            }
            let end = next.filter(|_| k.motion.is_none() && steps.len() > 1).map(|next| self.sort(&next.elements));
            self.notes.quiet = false;
            let kinds = |s: &[Thing]| s.iter().map(Thing::same).collect::<Vec<_>>();
            let first = kinds(&sorted[0]);
            if sorted.iter().all(|s| kinds(s) == first) {
                let end = end.filter(|e| kinds(e) == first);
                spans.push(Span { start, len, steps: sorted, end });
            } else {
                spans.extend(sorted.into_iter().enumerate().map(|(n, s)| Span { start: start + n as i64, len: 1, steps: vec![s], end: None }));
            }
        }
        spans
    }

    /// The layers a layer turns into, top first.
    fn layer(&mut self, l: &ani::Layer, guide: Option<&ani::Layer>) -> Vec<Layer> {
        // Bottom first, as keyframes list what's in them.
        let mut slots: Vec<Slot> = Vec::new();
        for span in self.spans(l, guide) {
            let homes = homes(&mut slots, &span);
            for (n, home) in homes.into_iter().enumerate() {
                let slot = &mut slots[home];
                if span.start < slot.end {
                    continue;
                }
                let steps: Vec<&Thing> = span.steps.iter().map(|s| &s[n]).collect();
                self.fill(slot, &span, &steps, span.end.as_ref().map(|e| &e[n]));
                (slot.end, slot.last) = (span.start + span.len, Some(steps[0].same()));
            }
        }
        let mut layers = Vec::new();
        for mut s in slots.into_iter().rev() {
            self.close(&mut s);
            // They're never there at the same time, so it doesn't matter which layer is on top.
            let blends: BTreeSet<Blend> = s.items.iter().map(|(b, _)| *b).collect();
            for blend in blends.iter().copied().filter(|_| l.kind != LayerKind::Mask) {
                layers.push(Layer { blend, items: s.items.iter().filter(|(b, _)| *b == blend).map(|(_, i)| i.clone()).collect(), ..Layer::new("") });
            }
            if blends.is_empty() || l.kind == LayerKind::Mask {
                layers.push(Layer { items: s.items.into_iter().map(|(_, i)| i).collect(), ..Layer::new("") });
            }
        }
        // A mask is always a single layer, even with nothing on it.
        let most = if l.kind == LayerKind::Mask { 1 } else { MOST_LAYERS };
        if layers.is_empty() && l.kind == LayerKind::Mask {
            layers.push(Layer::new(""));
        }
        // The whole of it is blended at once, so it has to be one layer then.
        let blend = if l.kind == LayerKind::Mask { Blend::Normal } else { self.blend(l.effects.blend) };
        let apart = layers.len() > 1 || layers.iter().any(|l| l.blend != Blend::Normal);
        if layers.len() > most || (apart && blend != Blend::Normal) {
            let count = layers.len();
            for (n, l) in layers.iter_mut().enumerate() {
                l.name = format!("Layer {}", count - n);
            }
            let scene = Scene { id: Id::new(), name: l.name.clone(), timeline: Arc::new(Timeline { layers: layers.into_iter().map(Arc::new).collect(), ..Timeline::default() }) };
            let instance = Instance { looping: false, ..Instance::new(scene.id, Vec2::ZERO, Vec2::ZERO) };
            let item = Item::new(Tick::ZERO, scene.timeline.end(), Kind::Instance(instance));
            self.extra.push(Arc::new(scene));
            return vec![Layer { blend, items: vec![item], ..Layer::new("") }];
        }
        if blend != Blend::Normal {
            layers.iter_mut().for_each(|l| l.blend = blend);
        }
        layers
    }

    /// Puts one thing on a layer for as long as its keyframe lasts.
    fn fill(&mut self, slot: &mut Slot, span: &Span, steps: &[&Thing], end: Option<&Thing>) {
        let first = match steps[0] {
            Thing::Art(_) => {
                self.close(slot);
                let art = |t: &&Thing| if let Thing::Art(e) = t { e.clone() } else { Vec::new() };
                let steps: Vec<Vec<Drawn>> = steps.iter().map(art).collect();
                slot.items.extend(self.drawing(span, &steps, end.map(|e| art(&e))).map(|i| (Blend::Normal, i)));
                return;
            }
            Thing::Piece(p) => p,
        };
        let same = |o: &Open| {
            o.end == span.start && o.piece.same == first.same && filters::go_on(&o.piece.looks, &first.looks) && o.piece.blend == first.blend && o.piece.time.goes_on(&first.time, span.start - o.start)
        };
        if !slot.open.as_ref().is_some_and(same) {
            self.close(slot);
        }
        let open = slot.open.get_or_insert_with(|| Open { piece: (**first).clone(), start: span.start, end: span.start, samples: Vec::new(), looks: Vec::new() });
        let from = span.start - open.start;
        // The place that a tween was heading for is where this starts.
        open.samples.retain(|s| s.at < from);
        open.looks.truncate(open.samples.len());
        let looks = |t: &Thing| if let Thing::Piece(p) = t { p.looks.clone() } else { Vec::new() };
        let place = |t: &Thing| if let Thing::Piece(p) = t { (p.m, p.alpha, p.tone) } else { (Affine::IDENTITY, 1.0, Tone::SAME) };
        for (n, t) in steps.iter().enumerate() {
            let (m, alpha, tone) = place(t);
            open.samples.push(Sample { at: from + n as i64, m, alpha, tone, key: n == 0, held: steps.len() == 1 });
            open.looks.push(looks(t));
        }
        if let Some(t) = end {
            let (m, alpha, tone) = place(t);
            open.samples.push(Sample { at: from + span.len, m, alpha, tone, key: true, held: true });
            open.looks.push(looks(t));
        }
        open.end = span.start + span.len;
    }

    /// Finishes the item that was still going.
    fn close(&mut self, slot: &mut Slot) {
        let Some(Open { piece, start, end, samples, looks }) = slot.open.take() else { return };
        let motion = moves::motion(&samples, piece.pivot, self.rate);
        let mut item = Item::new(self.rate.frames(start), self.rate.frames(end - start), piece.kind);
        match &mut item.kind {
            Kind::Instance(i) => i.motion = motion,
            Kind::Title(t) => t.motion = motion,
            Kind::Clip(c) => c.part = Part::Picture(motion),
            Kind::Cel(_) | Kind::Group(_) => {}
        }
        item.effects = moves::filters(&samples, looks, self.rate);
        item.effects.extend(moves::tone(&samples, self.rate));
        item.effects.extend(moves::opacity(&samples, self.rate));
        slot.items.push((piece.blend, item));
    }

    // ----- drawings -------------------------------------------------------------------------------

    fn draw(&mut self, drawn: &[Drawn]) -> Arc<Drawing> {
        let mut shapes: Vec<engine::Shape> = Vec::new();
        let mut raised: Option<(&[Id], Id)> = None;
        for (groups, e) in drawn {
            let from = shapes.len();
            art::shapes(self.doc, &self.lines, e, &mut self.notes, &mut shapes);
            // What's loose is always under the groups with it, so what's on top of one is grouped too.
            let above = shapes[..from].iter().any(|s| s.groups.len() > groups.len() && s.groups.starts_with(groups));
            let own = above.then(|| raised.filter(|(g, _)| g == groups).map_or_else(|| self.group_of(e.id), |(_, id)| id));
            raised = own.map(|id| (groups.as_slice(), id));
            for s in &mut shapes[from..] {
                s.groups = groups.iter().copied().chain(own).collect();
            }
        }
        Arc::new(Drawing::new(shapes))
    }

    /// A drawing that stays as it is, is tweened, or is different on every frame.
    fn drawing(&mut self, span: &Span, steps: &[Vec<Drawn>], end: Option<Vec<Drawn>>) -> Option<Item> {
        let rate = self.rate;
        let first = self.draw(&steps[0]);
        let item = |kind: Kind| Some(Item::new(rate.frames(span.start), rate.frames(span.len), kind));
        if steps.len() == 1 {
            return item(Kind::Cel(first));
        }
        if let Some(moved) = steps.iter().map(|s| moved(&steps[0], s)).collect::<Option<Vec<Affine>>>() {
            let area = first.bounds().fold(geom::Rect::EMPTY, |a, b| a.union(&b));
            let pivot = if area.is_empty() { Vec2::ZERO } else { area.center() };
            let sample = |(n, m): (usize, Affine)| Sample { at: n as i64, m, alpha: 1.0, tone: Tone::SAME, key: n == 0, held: false };
            let mut samples: Vec<Sample> = moved.into_iter().enumerate().map(sample).collect();
            if let Some(m) = end.and_then(|end| self::moved(&steps[0], &end)) {
                samples.push(Sample { at: span.len, m, alpha: 1.0, tone: Tone::SAME, key: true, held: true });
            }
            let mut item = item(Kind::Cel(first))?;
            item.tween = Some(moves::motion(&samples, pivot, rate));
            return Some(item);
        }
        self.notes.count("shape tweens (now a drawing for each frame)");
        self.notes.quiet = true;
        let mut cels = vec![Cel { at: Tick::ZERO, len: rate.frame(), drawing: first }];
        for n in 1..steps.len() {
            if steps[n] == steps[n - 1] {
                if let Some(c) = cels.last_mut() {
                    c.len = c.len + rate.frame();
                }
            } else {
                cels.push(Cel { at: rate.frames(n as i64), len: rate.frame(), drawing: self.draw(&steps[n]) });
            }
        }
        self.notes.quiet = false;
        item(Kind::Group(cels))
    }

    // ----- sounds ---------------------------------------------------------------------------------

    /// The sounds a layer starts, on as few layers as they fit on.
    fn heard(&mut self, l: &ani::Layer, frames: i64) -> Vec<Vec<Item>> {
        let mut layers: Vec<Vec<Item>> = Vec::new();
        let mut add = |item: Item| match layers.iter_mut().find(|l| l.last().is_none_or(|i| i.end() <= item.start)) {
            Some(l) => l.push(item),
            None => layers.push(vec![item]),
        };
        let keys: Vec<(&ani::Keyframe, &ani::FrameSound)> = l.keyframes.iter().filter_map(|k| Some((&**k, k.sound.as_ref()?))).collect();
        for (n, (k, heard)) in keys.iter().enumerate() {
            let start = i64::from(k.start);
            if heard.sync == ani::SoundSync::Stop || start >= frames {
                continue;
            }
            let (Some(media), Some(sound)) = (self.sounds.get(&heard.sound), self.doc.sound(heard.sound)) else {
                self.notes.count("sounds that couldn't be found (left out)");
                continue;
            };
            let rest = (frames - start) as u32;
            let seconds = heard.heard_seconds(sound, k.duration, rest, self.doc.stage.fps);
            // Another keyframe can stop it, and so does the end.
            let stopped = keys[n + 1..].iter().find(|(_, s)| s.sound == heard.sound && s.sync == ani::SoundSync::Stop).map_or(frames, |(k, _)| i64::from(k.start));
            let len = Tick::from_seconds(seconds).min(self.rate.frames(stopped.min(frames) - start));
            let per = f64::from(sound.rate.max(1));
            let (from, once) = heard.window(sound.frames);
            let from = Tick::from_seconds(from as f64 / per);
            let once = Tick::from_seconds(once as f64 / per).min(media.len - from);
            if once < Clip::SHORTEST {
                continue;
            }
            let curve: Vec<(f64, f32)> = if heard.effect.is_none() { Vec::new() } else { heard.effect.points(seconds).iter().map(|p| (p.at, p.left.max(p.right))).collect() };
            if heard.effect.points(seconds).iter().any(|p| (p.left - p.right).abs() > 0.01) {
                self.notes.count("sounds that move between left and right (now in the middle)");
            }
            // The first time can start partway through.
            let mut skip = Tick::from_seconds(heard.offset(sound.frames) as f64 / per);
            let mut at = Tick::ZERO;
            for _ in 0..MOST_REPEATS {
                let part = (once - skip).min(len - at);
                if part < Clip::SHORTEST {
                    break;
                }
                let clip = Clip { media: media.id, from: from + skip, speed: 1.0, part: Part::Sound(Sound { stream: 0, levels: moves::levels(&curve, at) }) };
                add(Item::new(self.rate.frames(start) + at, part, Kind::Clip(clip)));
                (at, skip) = (at + part, Tick::ZERO);
            }
        }
        layers
    }
}

impl Time {
    const NONE: Time = Time { offset: 0, looping: true, len: 1, free: true };

    /// Whether `next` shows what this would have, this many frames later.
    fn goes_on(&self, next: &Time, later: i64) -> bool {
        let by_then = self.offset + later;
        self.len == next.len
            && self.looping == next.looping
            && (self.len <= 1 || (self.free && next.free) || if self.looping { by_then % self.len == next.offset } else { by_then.min(self.len - 1) == next.offset })
    }
}

/// How the first shapes were moved to get the second, if that's all that happened.
fn moved(from: &[Drawn], to: &[Drawn]) -> Option<Affine> {
    let whole = |a: &Element, b: &Element| a.kind == b.kind && a.color == b.color;
    if from.len() != to.len() || !from.iter().zip(to).all(|(a, b)| whole(&a.1, &b.1)) {
        return None;
    }
    let by = |a: &Element, b: &Element| Some(art::affine(&b.transform).mul(&art::affine(&a.transform).inverse()?));
    let first = by(&from.first()?.1, &to.first()?.1)?;
    let same = |m: Affine| m.m.iter().zip(first.m).enumerate().all(|(n, (a, b))| (a - b).abs() < if n < 4 { 0.0005 } else { 0.05 });
    from.iter().zip(to).all(|(a, b)| by(&a.1, &b.1).is_some_and(same)).then_some(first)
}

/// Which layer each thing goes on, in order from the bottom. Something that was there just before
/// stays on its layer, and new layers are made for what doesn't fit.
fn homes(slots: &mut Vec<Slot>, span: &Span) -> Vec<usize> {
    let things = &span.steps[0];
    let mut homes: Vec<Option<usize>> = Vec::new();
    let mut from = 0;
    for t in things {
        let same = t.same();
        let stays = |s: &Slot| s.last.as_ref() == Some(&same) && (same == Same::Art || s.end == span.start);
        let home = (from..slots.len()).find(|n| stays(&slots[*n]));
        from = home.map_or(from, |n| n + 1);
        homes.push(home);
    }
    let mut from = 0;
    for n in 0..homes.len() {
        let home = homes[n].unwrap_or_else(|| {
            let next = homes[n..].iter().flatten().next().copied().unwrap_or(slots.len());
            if from >= next {
                slots.insert(next, Slot::default());
                homes[n..].iter_mut().flatten().for_each(|h| *h += 1);
                next
            } else {
                from
            }
        });
        homes[n] = Some(home);
        from = home + 1;
    }
    homes.into_iter().flatten().collect()
}
