//! Every change to a project. Menus, shortcuts, dragging and later scripting all use this list.
//!
//! A command never edits the project it is given. It returns a changed copy, so a drag can show
//! its result as it goes and only becomes an undo step when it ends.

use crate::arrange::{self, Around, open_gap, put, resize, set_rate, take};
use crate::art::{self, Grab};
use crate::corners::Curves;
use crate::groups;
use crate::blend::Blend;
use crate::masks::{self, Masking};
use crate::clip::{Clip, Level, Media, MediaKind, Part, Sound, Still};
use crate::effects::{Effect, KnobKind, Side, Target, Transition, TransitionKind, What, on_frame};
use crate::palette::{self, Swatch};
use crate::pixels::Pixels;
use crate::gradient::Gradient;
use crate::project::{Cel, Color, Drawing, Id, Item, Kind, Layer, Paint, Project, Shape, Timeline};
use crate::scene::{Bend, Ease, Instance, Key, Motion, Place, Scene};
use crate::settings::{self, Value};
use crate::time::{Rate, Tick};
use crate::title::{Title, Words};
use geom::{Affine, Path, Rect, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// Where new pixels came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brushed {
    Painted,
    Erased,
    Filled,
    Moved,
}

#[derive(Clone, Debug)]
pub enum Command {
    /// Several changes as one step, each made to what the one before it left.
    Together(Vec<Command>),
    /// Goes just above or below another layer, or on top of them all.
    AddLayer { beside: Option<Id>, below: bool, guide: bool },
    DeleteLayer(Id),
    RenameLayer { layer: Id, name: String },
    /// `to` is its place in the finished list, 0 being the top.
    MoveLayer { layer: Id, to: usize },
    HideLayer { layer: Id, hidden: bool },
    /// Stops everything else in this list from changing what's on a layer, or how it looks. Only what's
    /// about the whole project still does: the frame rate, and the colors of swatches.
    LockLayer { layer: Id, locked: bool },
    /// Adds a mask layer right over a layer, which it masks.
    AddMask { over: Id },
    /// Makes a layer a mask for the one under it, puts it in the mask above it, or makes it a normal
    /// layer again.
    SetMasking { layer: Id, masking: Masking },
    /// Makes a layer a guide, or a normal layer again.
    SetGuide { layer: Id, guide: bool },
    /// Changes how a layer mixes with what's under it.
    SetBlend { layer: Id, blend: Blend },
    /// Adds the next cel at `frame`. In empty space it goes there. Partway through a held cel
    /// it takes over the rest of the hold. On a cel's first frame it goes straight after it.
    NewCel { layer: Id, frame: i64, hold: i64, copy: bool },
    DeleteItems(Vec<Id>),
    /// Deletes what's in cels, groups and scenes, and leaves empty cels where they were. Clips and
    /// titles go.
    Empty(Vec<Id>),
    /// Overwrites whatever it lands on, or moves it later when `insert` is set.
    /// Whatever they're linked to moves in time with them. Rounds to whole frames unless only
    /// clips move.
    MoveItems { items: Vec<Id>, by: Tick, layers: isize, insert: bool },
    /// Holds a cel longer or shorter, or trims a clip.
    ResizeItem { item: Id, edge: Edge, by: Tick },
    /// Holds items a frame longer, and moves everything after them on their layers a frame later. The
    /// new frame goes in at `frame` for the ones showing there, and at the end of the others.
    Extend { items: Vec<Id>, frame: i64 },
    /// Holds items up to and including `frame`. Whatever is in the way moves later.
    ExtendTo { items: Vec<Id>, frame: i64 },
    /// Takes a frame away from items, and moves everything after them on their layers a frame earlier.
    /// It's the one at `frame` for those showing there, and the last of the others. An item with only
    /// one goes. On the layers in `gaps`, it's a frame of the empty space there.
    RemoveFrame { items: Vec<Id>, gaps: Vec<Id>, frame: i64 },
    /// Drags the edge of `item`, spreading out what's in it to fit, so a clip plays faster or slower.
    /// Every item in `items` gets longer or shorter by the same proportion, and the ones that touch
    /// stay touching. Whatever is in the way is pushed along.
    Stretch { items: Vec<Id>, item: Id, edge: Edge, by: Tick },
    SetSpeed { items: Vec<Id>, speed: f64 },
    /// Clips split at exactly this moment, and drawings at the nearest frame.
    Split { items: Vec<Id>, at: Tick },
    Link(Vec<Id>),
    Unlink(Vec<Id>),
    AddMedia(Vec<Media>),
    /// Changes what the project knows about a media file, such as where it is.
    ChangeMedia(Media),
    DeleteMedia(Id),
    /// Places media one after another, adding any that aren't in the library yet. A video's
    /// sounds go on layers of their own, linked to the picture. `skip` leaves out that much of the
    /// beginning.
    PlaceMedia { media: Vec<Media>, layer: Id, at: Tick, skip: Tick, onto: Onto },
    SetLevels { item: Id, levels: Vec<Level> },
    /// Goes last in each one's list.
    AddEffect { on: Vec<Target>, what: What },
    RemoveEffect { on: Target, effect: Id },
    /// `to` is its place in the finished list.
    MoveEffect { on: Target, effect: Id, to: usize },
    TurnEffect { on: Target, effect: Id, off: bool },
    /// Sets some of an effect's values. One with keyframes gets another at `frame`.
    SetKnob { on: Target, effect: Id, to: Vec<(String, f32)>, frame: i64 },
    /// Adds a keyframe to some values at `frame`, or removes the ones that are there.
    KeyKnob { on: Target, effect: Id, keys: Vec<String>, frame: i64, set: bool },
    /// How long an item takes to fade in or out, adding or removing the effect as needed.
    SetFade { item: Id, edge: Edge, len: Tick },
    /// How long the item before this one on its layer takes to turn into it. `None` for no
    /// transition. Sounds linked to them do the same.
    SetTransition { item: Id, len: Option<Tick> },
    /// Puts the middle of some text at `at`.
    PlaceTitle { layer: Id, frame: i64, at: Vec2, words: Words },
    SetTitle { item: Id, words: Words },
    /// Turns video clips and images into cels that can be drawn on, and titles into shapes.
    BreakIntoFrames(Vec<Id>),
    /// Makes frame groups, one on each layer.
    Group(Vec<Id>),
    Ungroup(Vec<Id>),
    /// Gives a frame group a name. An empty one takes it away.
    RenameGroup { item: Id, name: String },
    /// Adds to the drawing showing at `frame`, making a cel if there's none. The shapes merge
    /// with what's there and cover it.
    Draw { layer: Id, frame: i64, hold: i64, shapes: Vec<Shape> },
    /// Here and below, `inside` is the shape group that's being worked in, as all the groups on the way to it.
    Erase { layer: Id, frame: i64, along: Path, inside: Vec<Id> },
    /// Puts new pixels in place of the ones showing at `frame`, making a cel if there's none.
    Paint { layer: Id, frame: i64, hold: i64, pixels: Pixels, how: Brushed },
    /// The paint bucket. Crosses openings up to `gap` wide.
    Fill { layer: Id, frame: i64, at: Vec2, paint: Paint, gap: f32, inside: Vec<Id> },
    /// Changes some shapes of a drawing. `from` can be an earlier version of it, so shapes
    /// moved twice leave alone what they were only passing over.
    ChangeShapes { layer: Id, frame: i64, from: Arc<Drawing>, shapes: Vec<usize>, change: Change },
    /// Pulls on an edge or corner. A corner takes the points it's grouped with along.
    Reshape { layer: Id, frame: i64, grab: Grab, by: Vec2, curves: Curves, inside: Vec<Id> },
    /// Moves points of a drawing, and the ones they're grouped with.
    MovePoints { layer: Id, frame: i64, points: Vec<Vec2>, by: Vec2, curves: Curves, inside: Vec<Id> },
    /// Groups points so they move together, or takes them out of their groups.
    TiePoints { layer: Id, frame: i64, points: Vec<Vec2>, tie: bool, inside: Vec<Id> },
    /// Turns items into a scene, and puts an instance of it in their place.
    MakeScene(Vec<Id>),
    /// The same for some of a drawing's shapes.
    MakeSceneOf { layer: Id, frame: i64, from: Arc<Drawing>, shapes: Vec<usize> },
    PlaceScene { scene: Id, layer: Id, frame: i64, at: Vec2 },
    RenameScene { scene: Id, name: String },
    DeleteScene(Id),
    /// Moves instances. One with several keyframes gets another at `frame`.
    SetPlaces { places: Vec<(Id, Place)>, frame: i64 },
    /// Lets items move from their first frame to their last, with a keyframe on each. Cels on the
    /// same layer are grouped first, and one that lasts a single frame is held for a second.
    Tween(Vec<Id>),
    /// The same for some of a drawing's shapes, which move to a layer of their own.
    TweenShapes { layer: Id, frame: i64, from: Arc<Drawing>, shapes: Vec<usize> },
    /// Everything stays where it is at `frame`.
    RemoveTween { items: Vec<Id>, frame: i64 },
    /// Past its end, the item is held or looped up to `frame`.
    AddKey { item: Id, frame: i64 },
    DeleteKey { item: Id, frame: i64 },
    MoveKey { item: Id, frame: i64, to: i64 },
    /// Moves the point an item turns and scales around, which is among its own places. Everything stays
    /// where it is at each keyframe.
    SetPivot { item: Id, pivot: Vec2 },
    /// Bends the path from a keyframe to the next one, or makes it straight. The first is number 0.
    BendPath { item: Id, key: usize, bend: Option<Bend> },
    /// How the keyframe at or before `frame` moves on to the next one.
    SetEase { item: Id, frame: i64, ease: Ease },
    SetLooping { item: Id, looping: bool },
    /// Copies of items, each with how many layers down it goes. Their starts count from `frame`.
    Paste { layer: Id, frame: i64, items: Vec<CopiedItem> },
    AddSwatch(Swatch),
    ChangeSwatch(Swatch),
    DeleteSwatch(Id),
    /// Ties everything in the project that's exactly this color to a swatch, which gets added if it's
    /// new, and locked. Colors in gradients, effects and pixels can't be tied to one.
    TieColor { color: Color, to: Swatch },
    /// Everything stays at the same moment, and moves to the nearest new frame.
    SetRate(Rate),
    /// Everything stays on the same frame, so it plays faster or slower. Clips stay where they are
    /// at the speed they had, unless `clips` is set. Images aren't clips here: like drawings, they
    /// have no speed.
    SetRateKeepingFrames { rate: Rate, clips: bool },
    SetStage(u32, u32),
    SetBackground(Color),
    /// `None` goes back to the user's own setting.
    SetSetting { key: String, value: Option<Value> },
}

/// What happens to anything already where something is being placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Onto {
    /// It stays, and a new layer is added if there's no room.
    FreeSpace,
    /// It always gets a new layer.
    NewLayer,
    /// New layers at the bottom, one for the picture and one for each sound.
    Bottom,
    Overwrite,
    Insert,
}

#[derive(Clone, Debug)]
pub enum Change {
    Move(Affine),
    /// Recolors the lines, or else the fills.
    /// A gradient is laid over each shape, unless there's already one there to take the place of.
    Paint { paint: Paint, lines: bool },
    /// Lays a gradient exactly where it's told to, on the shapes that have a certain color now.
    Regrade { from: Paint, to: Arc<Gradient>, lines: bool },
    Width(f32),
    /// Turns lines into fills of the same shape.
    Fill,
    /// Groups them, inside this many of the groups they're in already.
    Group(usize),
    /// Takes apart the groups that are inside that many others.
    Ungroup(usize),
    Delete,
}

/// Why a command did nothing, in words for the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused(pub &'static str);

/// What a command did.
#[derive(Debug)]
pub struct Done {
    pub project: Project,
    /// The items it made or changed, for selecting.
    pub items: Vec<Id>,
    /// Where the playhead should go, if it should move.
    pub frame: Option<i64>,
    /// Where the shapes it drew or changed are in their drawing.
    pub shapes: Vec<usize>,
    /// The layer it added, if adding one is what it's for.
    pub layer: Option<Id>,
}

/// An item that was copied, and what's known about where it was.
#[derive(Clone, Debug)]
pub struct CopiedItem {
    /// How many layers below the top one it was.
    pub down: usize,
    /// Whether it was on a guide layer, so one that's made for it is a guide too.
    pub guide: bool,
    /// Its start counts from the first one that was copied.
    pub item: Item,
}

type Outcome = Result<Done, Refused>;

const LOCKED: Refused = Refused("That would change a locked layer. Click its padlock to unlock it first.");
const EMPTY: Refused = Refused("There's no drawing here.");
pub(crate) const GONE: Refused = Refused("That isn't in the project any more.");

impl Command {
    /// For the Edit menu, as in "Undo Move".
    pub fn name(&self) -> &'static str {
        match self {
            Command::AddLayer { .. } => "Add Layer",
            Command::DeleteLayer(_) => "Delete Layer",
            Command::RenameLayer { .. } => "Rename Layer",
            Command::MoveLayer { .. } => "Reorder Layers",
            Command::HideLayer { hidden: true, .. } => "Hide Layer",
            Command::HideLayer { .. } => "Show Layer",
            Command::LockLayer { locked: true, .. } => "Lock Layer",
            Command::LockLayer { .. } => "Unlock Layer",
            Command::SetGuide { guide: true, .. } => "Turn into Guide Layer",
            Command::SetGuide { .. } | Command::SetMasking { masking: Masking::None, .. } => "Turn into Normal Layer",
            Command::SetBlend { .. } => "Change Blend Mode",
            Command::AddMask { .. } => "Add Mask Layer",
            Command::SetMasking { masking: Masking::Mask, .. } => "Turn into Mask Layer",
            Command::SetMasking { masking: Masking::Masked, .. } => "Put in Mask",
            Command::NewCel { copy: true, .. } => "Duplicate Cel",
            Command::NewCel { .. } => "New Cel",
            Command::DeleteItems(_) | Command::Empty(_) => "Delete",
            Command::RemoveFrame { .. } => "Remove Frame",
            Command::MoveItems { .. } => "Move",
            Command::ResizeItem { .. } => "Change Length",
            Command::Extend { .. } | Command::ExtendTo { .. } => "Extend",
            Command::Together(all) => all.first().map_or("Change", |c| c.name()),
            Command::Stretch { .. } | Command::SetSpeed { .. } => "Change Speed",
            Command::Split { .. } => "Split",
            Command::Link(_) => "Link",
            Command::Unlink(_) => "Unlink",
            Command::AddMedia(_) => "Import",
            Command::ChangeMedia(_) => "Find File",
            Command::DeleteMedia(_) => "Remove File",
            Command::PlaceMedia { .. } => "Place Clip",
            Command::SetLevels { .. } => "Change Volume",
            Command::AddEffect { .. } => "Add Effect",
            Command::RemoveEffect { .. } => "Remove Effect",
            Command::MoveEffect { .. } => "Reorder Effects",
            Command::TurnEffect { off: true, .. } => "Turn Off Effect",
            Command::TurnEffect { .. } => "Turn On Effect",
            Command::SetKnob { .. } => "Change Effect",
            Command::KeyKnob { set: true, .. } => "Add Keyframe",
            Command::KeyKnob { .. } => "Delete Keyframe",
            Command::SetFade { .. } => "Fade",
            Command::SetTransition { len: Some(_), .. } => "Crossfade",
            Command::SetTransition { .. } => "Remove Crossfade",
            Command::PlaceTitle { .. } => "Add Title",
            Command::SetTitle { .. } => "Change Title",
            Command::BreakIntoFrames(_) => "Break Apart",
            Command::Group(_) => "Group",
            Command::Ungroup(_) => "Ungroup",
            Command::RenameGroup { .. } => "Rename Group",
            Command::Draw { .. } => "Draw",
            Command::Erase { .. } => "Erase",
            Command::Fill { .. } | Command::Paint { how: Brushed::Filled, .. } => "Fill",
            Command::Paint { how: Brushed::Painted, .. } => "Paint",
            Command::Paint { how: Brushed::Erased, .. } => "Erase",
            Command::Paint { how: Brushed::Moved, .. } => "Move",
            Command::ChangeShapes { change, .. } => match change {
                Change::Move(_) => "Move",
                Change::Paint { .. } => "Change Color",
                Change::Regrade { .. } => "Place Gradient",
                Change::Width(_) => "Change Line Width",
                Change::Fill => "Convert Lines to Fills",
                Change::Group(_) => "Group",
                Change::Ungroup(_) => "Ungroup",
                Change::Delete => "Delete",
            },
            Command::Reshape { .. } => "Reshape",
            Command::MovePoints { .. } => "Move Points",
            Command::TiePoints { tie: true, .. } => "Group Points",
            Command::TiePoints { .. } => "Ungroup Points",
            Command::MakeScene(_) | Command::MakeSceneOf { .. } => "Make Scene",
            Command::PlaceScene { .. } => "Place Scene",
            Command::RenameScene { .. } => "Rename Scene",
            Command::DeleteScene(_) => "Delete Scene",
            Command::SetPlaces { .. } => "Move",
            Command::Tween(_) | Command::TweenShapes { .. } => "Create Motion Tween",
            Command::RemoveTween { .. } => "Remove Tween",
            Command::AddKey { .. } => "Add Keyframe",
            Command::DeleteKey { .. } => "Delete Keyframe",
            Command::MoveKey { .. } => "Move Keyframe",
            Command::SetPivot { .. } => "Move Pivot",
            Command::BendPath { bend: None, .. } => "Straighten Path",
            Command::BendPath { .. } => "Bend Path",
            Command::SetEase { .. } => "Change Easing",
            Command::SetLooping { .. } => "Change Looping",
            Command::Paste { .. } => "Paste",
            Command::AddSwatch(_) => "Add Swatch",
            Command::ChangeSwatch(_) => "Change Swatch",
            Command::DeleteSwatch(_) => "Delete Swatch",
            Command::TieColor { .. } => "Tie Color to Swatch",
            Command::SetRate(_) | Command::SetRateKeepingFrames { .. } => "Change Frame Rate",
            Command::SetStage(..) => "Change Stage Size",
            Command::SetBackground(_) => "Change Background",
            Command::SetSetting { .. } => "Change Project Setting",
        }
    }

    /// What drawing will look like, without working out how the shapes merge. Looks the same but
    /// is quick enough to do on every movement of the pen. `items` has the cel it's in, if there
    /// was nothing to draw on before.
    pub fn draw_loosely(&self, project: &Project) -> Outcome {
        let Command::Draw { layer, frame, hold, shapes } = self else { return self.apply(project) };
        let mut p = project.clone();
        let rate = p.rate;
        let home = p.home(*layer).ok_or(GONE)?;
        let layer = layer_mut(p.timeline_mut(home).ok_or(GONE)?, *layer)?;
        let mut items = Vec::new();
        if can_draw(layer, rate, *frame)? {
            items.push(cel_in_space(layer, rate, *frame, *hold, None)?);
        }
        let d = shapes_mut(layer, rate, *frame)?;
        *d = Arc::new(d.with(art::lay(d.shapes(), shapes)));
        Ok(Done { project: p, items, frame: None, shapes: Vec::new(), layer: None })
    }

    /// The same as `apply`, for a stroke already shown by `draw_loosely`. A cel it makes is the
    /// cel that was shown, so it's still the same one to whoever has clicked on it since.
    pub fn apply_as(&self, project: &Project, cel: Option<Id>) -> Outcome {
        let mut done = self.apply(project)?;
        if let (Command::Draw { layer, frame, .. }, Some(cel)) = (self, cel) {
            let t = done.project.rate.frames((*frame).max(0));
            let home = done.project.home(*layer).ok_or(GONE)?;
            let is_new = |id: Id| project.timeline(home).is_none_or(|t| t.item(id).is_none());
            let layer = layer_mut(done.project.timeline_mut(home).ok_or(GONE)?, *layer)?;
            if let Some(item) = layer.items.iter_mut().find(|i| i.contains(t) && is_new(i.id)) {
                item.id = cel;
            }
        }
        Ok(done)
    }

    /// The layer or item it changes, which says which timeline it's for.
    fn subject(&self) -> Option<Id> {
        match self {
            Command::AddLayer { beside, .. } => *beside,
            Command::DeleteLayer(layer)
            | Command::RenameLayer { layer, .. }
            | Command::MoveLayer { layer, .. }
            | Command::HideLayer { layer, .. }
            | Command::LockLayer { layer, .. }
            | Command::SetGuide { layer, .. }
            | Command::SetBlend { layer, .. }
            | Command::AddMask { over: layer }
            | Command::SetMasking { layer, .. }
            | Command::NewCel { layer, .. }
            | Command::Draw { layer, .. }
            | Command::Erase { layer, .. }
            | Command::Paint { layer, .. }
            | Command::Fill { layer, .. }
            | Command::ChangeShapes { layer, .. }
            | Command::Reshape { layer, .. }
            | Command::MovePoints { layer, .. }
            | Command::TiePoints { layer, .. }
            | Command::MakeSceneOf { layer, .. }
            | Command::TweenShapes { layer, .. }
            | Command::PlaceScene { layer, .. }
            | Command::PlaceMedia { layer, .. }
            | Command::PlaceTitle { layer, .. }
            | Command::Paste { layer, .. } => Some(*layer),
            Command::RemoveFrame { items, gaps, .. } => items.first().or(gaps.first()).copied(),
            Command::DeleteItems(items) | Command::Empty(items) | Command::MoveItems { items, .. } | Command::Group(items) | Command::Ungroup(items) | Command::MakeScene(items) => {
                items.first().copied()
            }
            Command::Tween(items) | Command::RemoveTween { items, .. } | Command::Extend { items, .. } | Command::ExtendTo { items, .. } => items.first().copied(),
            Command::SetSpeed { items, .. } | Command::Split { items, .. } | Command::Link(items) | Command::Unlink(items) | Command::BreakIntoFrames(items) => {
                items.first().copied()
            }
            Command::ResizeItem { item, .. }
            | Command::Stretch { item, .. }
            | Command::SetLevels { item, .. }
            | Command::SetFade { item, .. }
            | Command::SetTransition { item, .. }
            | Command::SetTitle { item, .. }
            | Command::AddKey { item, .. }
            | Command::DeleteKey { item, .. }
            | Command::MoveKey { item, .. }
            | Command::SetPivot { item, .. }
            | Command::BendPath { item, .. }
            | Command::SetEase { item, .. }
            | Command::RenameGroup { item, .. }
            | Command::SetLooping { item, .. } => Some(*item),
            Command::SetPlaces { places, .. } => places.first().map(|p| p.0),
            _ => None,
        }
    }

    pub fn apply(&self, project: &Project) -> Outcome {
        if let Command::Together(all) = self {
            let nothing = Done { project: project.clone(), items: Vec::new(), frame: None, shapes: Vec::new(), layer: None };
            // Which items and shapes changed only means something for one change at a time.
            return all.iter().try_fold(nothing, |done, c| Ok(Done { project: c.apply(&done.project)?.project, ..done }));
        }
        let mut p = project.clone();
        let rate = p.rate;
        let home = match self.subject() {
            Some(id) => p.home(id).ok_or(GONE)?,
            None => None,
        };
        let mut done = Changes::default();
        match self {
            Command::SetRate(rate) => set_rate(&mut p, *rate),
            Command::SetRateKeepingFrames { rate, clips } => arrange::set_rate_keeping_frames(&mut p, *rate, *clips)?,
            Command::SetStage(w, h) => {
                if !(1..=16_384).contains(w) || !(1..=16_384).contains(h) {
                    return Err(Refused("The stage has to be between 1 and 16,384 pixels each way."));
                }
                p.stage = (*w, *h);
            }
            Command::SetBackground(c) => p.background = *c,
            Command::SetSetting { key, value } => {
                let known = settings::find(key).filter(|s| s.per_project).ok_or(Refused("Projects can't change that setting."))?;
                match value {
                    Some(v) if !known.accepts(v) => return Err(Refused("That value isn't allowed.")),
                    Some(v) => p.settings.insert(key.clone(), v.clone()),
                    None => p.settings.remove(key),
                };
            }
            Command::AddSwatch(s) => Arc::make_mut(&mut p.palette).push(s.clone()),
            Command::ChangeSwatch(new) => {
                let old = p.palette.iter().find(|s| s.id == new.id).cloned().ok_or(GONE)?;
                if old.locked && !new.locked {
                    palette::untie(&mut p, old.id, old.color);
                }
                for s in Arc::make_mut(&mut p.palette).iter_mut().filter(|s| s.id == new.id) {
                    s.clone_from(new);
                }
            }
            Command::DeleteSwatch(id) => {
                let old = p.palette.iter().find(|s| s.id == *id).cloned().ok_or(GONE)?;
                palette::untie(&mut p, *id, old.color);
                Arc::make_mut(&mut p.palette).retain(|s| s.id != *id);
            }
            Command::TieColor { color, to } => {
                let plain = Paint::Color(*color);
                if palette::count(&p, std::slice::from_ref(&plain)) == 0 {
                    return Err(Refused("Nothing in the project is painted with exactly that color, or all of it is tied to a swatch already."));
                }
                let to = Swatch { locked: true, ..to.clone() };
                palette::repaint(&mut p, &plain, &Paint::Swatch(to.id));
                let all = Arc::make_mut(&mut p.palette);
                match all.iter_mut().find(|s| s.id == to.id) {
                    Some(s) => *s = to,
                    None => all.push(to),
                }
            }
            Command::RenameScene { scene, name } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Refused("A scene needs a name."));
                }
                let s = p.scenes.iter_mut().find(|s| s.id == *scene).ok_or(GONE)?;
                Arc::make_mut(s).name = name.to_owned();
            }
            Command::DeleteScene(id) => {
                if p.uses(*id) > 0 {
                    return Err(Refused("That scene is in use. Delete its instances first."));
                }
                p.scenes.retain(|s| s.id != *id);
            }
            Command::MakeScene(items) => done.items.push(make_scene(&mut p, home, items)?),
            Command::MakeSceneOf { layer, frame, from, shapes } => done.items.push(make_scene_of(&mut p, home, *layer, *frame, from, shapes)?),
            Command::PlaceScene { scene, layer, frame, at } => {
                fits(&p, home, *scene)?;
                let (start, len) = (rate.frames((*frame).max(0)), p.scene_len(*scene));
                let bounds = p.scene_bounds(*scene, Tick::ZERO);
                let pivot = if bounds.is_empty() { *at } else { bounds.center() };
                let kind = Kind::Instance(Instance::new(*scene, pivot, *at));
                let item = Item::new(start, len, kind);
                done.items.push(item.id);
                put_free(p.timeline_mut(home).ok_or(GONE)?, rate, *layer, item)?;
            }
            Command::Paste { layer, frame, items } => {
                for scene in items.iter().filter_map(|c| c.item.instance()).map(|i| i.scene) {
                    fits(&p, home, scene)?;
                }
                if items.iter().filter_map(|c| c.item.clip()).any(|c| p.media(c.media).is_none()) {
                    return Err(Refused("The file that uses has been removed from the library."));
                }
                done.items = paste(p.timeline_mut(home).ok_or(GONE)?, rate, *layer, *frame, items)?;
            }
            Command::AddMedia(media) => add_media(&mut p, media),
            Command::ChangeMedia(new) => {
                let m = p.media.iter_mut().find(|m| m.id == new.id).ok_or(GONE)?;
                *m = Arc::new(new.clone());
            }
            Command::DeleteMedia(id) => {
                if p.media_uses(*id) > 0 {
                    return Err(Refused("That file is in use. Delete its clips first."));
                }
                p.media.retain(|m| m.id != *id);
            }
            Command::PlaceMedia { media, layer, at, skip, onto } => {
                add_media(&mut p, media);
                done.items = place_media(&mut p, home, media, *layer, (*at, *skip), *onto)?;
            }
            Command::AddEffect { on, what } => {
                let mut put = false;
                for on in on {
                    if p.takes(*on, *what) {
                        let mut new = Effect::new(*what);
                        if *what == What::Blur && let Target::Item(id) = on && p.items().any(|i| i.id == *id && i.clip().is_some()) {
                            // Or a video that fills the stage would fade away at its edges.
                            new.set("edges", 1.0, Tick::ZERO, |_| true);
                        }
                        effects_mut(&mut p, *on)?.push(new);
                        put = true;
                    }
                }
                if !put {
                    let side = what.about().side;
                    return Err(Refused(if side == Side::Sound { "That effect only works on sounds." } else { "That effect only works on pictures." }));
                }
            }
            Command::RemoveEffect { on, effect } => {
                let all = effects_mut(&mut p, *on)?;
                let n = nth_effect(all, *effect)?;
                all.remove(n);
            }
            Command::MoveEffect { on, effect, to } => {
                let all = effects_mut(&mut p, *on)?;
                let e = all.remove(nth_effect(all, *effect)?);
                all.insert((*to).min(all.len()), e);
            }
            Command::TurnEffect { on, effect, off } => effect_mut(&mut p, *on, *effect)?.off = *off,
            Command::SetKnob { on, effect, to, frame } => {
                let start = p.effects_start(*on);
                let e = effect_mut(&mut p, *on, *effect)?;
                for (key, value) in to {
                    e.set(key, *value, (rate.frames(*frame) - start).max(Tick::ZERO), on_frame(rate, start, *frame));
                }
            }
            Command::KeyKnob { on, effect, keys, frame, set } => {
                let start = p.effects_start(*on);
                let e = effect_mut(&mut p, *on, *effect)?;
                if keys.iter().any(|key| e.what.about().knob(key).is_none_or(|k| !matches!(k.kind, KnobKind::Number | KnobKind::Mixed))) {
                    return Err(Refused("That can't have keyframes."));
                }
                for key in keys {
                    e.mark(key, *set, (rate.frames(*frame) - start).max(Tick::ZERO), on_frame(rate, start, *frame));
                }
            }
            Command::BreakIntoFrames(ids) => {
                let media = p.media.clone();
                done.items = break_into_frames(p.timeline_mut(home).ok_or(GONE)?, rate, &media, ids)?;
            }
            _ => {
                let around = around(&p);
                self.apply_to(p.timeline_mut(home).ok_or(GONE)?, &around, &mut done)?;
            }
        }
        if !self.reaches_everything() && !keeps_locked(project, &p) {
            return Err(LOCKED);
        }
        p.timelines_mut().for_each(masks::tidy);
        arrange::tidy_links(&mut p);
        arrange::tidy_transitions(&mut p);
        Ok(Done { project: p, items: done.items, frame: done.frame, shapes: done.shapes, layer: done.layer })
    }

    /// Whether it's about the whole project, so locked layers go along with it.
    fn reaches_everything(&self) -> bool {
        matches!(
            self,
            Command::SetRate(_) | Command::SetRateKeepingFrames { .. } | Command::ChangeSwatch(_) | Command::DeleteSwatch(_) | Command::TieColor { .. } | Command::DeleteScene(_)
        )
    }

    /// The commands that only change one timeline.
    fn apply_to(&self, t: &mut Timeline, around: &Around, done: &mut Changes) -> Result<(), Refused> {
        let rate = around.rate;
        match self {
            Command::AddLayer { beside, below, guide } => done.layer = Some(add_layer(t, *beside, *below, *guide)),
            Command::DeleteLayer(id) => {
                let n = place(t, *id)?;
                if t.layers.len() == 1 {
                    return Err(Refused("A timeline needs at least one layer."));
                }
                masks::remove(t, n);
            }
            Command::RenameLayer { layer, name } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Refused("A layer needs a name."));
                }
                layer_mut(t, *layer)?.name = name.to_owned();
            }
            Command::MoveLayer { layer, to } => {
                let n = place(t, *layer)?;
                masks::move_layer(t, n, *to);
            }
            Command::HideLayer { layer, hidden } => layer_mut(t, *layer)?.hidden = *hidden,
            Command::LockLayer { layer, locked } => layer_mut(t, *layer)?.locked = *locked,
            Command::SetGuide { layer, guide } => {
                let n = place(t, *layer)?;
                if *guide && t.layers[n].masking == Masking::Mask {
                    masks::change(t, n, Masking::None)?;
                }
                layer_mut(t, *layer)?.guide = *guide;
            }
            Command::SetBlend { layer, blend } => layer_mut(t, *layer)?.blend = *blend,
            Command::AddMask { over } => {
                let (n, name) = (place(t, *over)?, new_name(t, "Mask"));
                done.layer = Some(masks::add(t, n, name)?.id);
            }
            Command::SetMasking { layer, masking } => {
                let n = place(t, *layer)?;
                masks::change(t, n, *masking)?;
            }
            Command::RenameGroup { item, name } => {
                let item = item_mut(t, *item)?;
                if !matches!(item.kind, Kind::Group(_)) {
                    return Err(Refused("Only frame groups can be given a name here."));
                }
                item.name = name.trim().to_owned();
            }
            Command::NewCel { layer, frame, hold, copy } => {
                let (id, to) = new_cel(t, *layer, rate, *frame, *hold, *copy)?;
                done.items.push(id);
                done.frame = Some(to);
            }
            Command::DeleteItems(ids) => {
                take(t, ids)?;
            }
            Command::Empty(ids) => arrange::empty(t, ids)?,
            Command::MoveItems { items, by, layers, insert } => done.items = arrange::move_items(t, rate, items, *by, *layers, *insert)?,
            Command::ResizeItem { item, edge, by } => {
                let ends = t.item(*item).ok_or(GONE)?.1.key_ends(rate);
                resize(t, around, *item, *edge, *by)?;
                item_mut(t, *item)?.keep_key_ends(rate, *edge, ends);
                done.items.push(*item);
            }
            // These leave the selection alone, since they can be for whatever is at the playhead.
            Command::Extend { items, frame } => arrange::extend(t, around, items, rate.frames(*frame), rate.frame())?,
            Command::RemoveFrame { items, gaps, frame } => arrange::remove_frame(t, rate, items, gaps, rate.frames(*frame))?,
            Command::ExtendTo { items, frame } => arrange::extend_to(t, around, items, rate.frames(*frame + 1))?,
            Command::Stretch { items, item, edge, by } => {
                arrange::stretch(t, around, items, *item, *edge, *by)?;
                done.items = if items.contains(item) { items.clone() } else { vec![*item] };
            }
            Command::SetSpeed { items, speed } => {
                arrange::set_speed(t, around, items, *speed)?;
                done.items.clone_from(items);
            }
            Command::Split { items, at } => {
                done.items = arrange::split(t, rate, items, *at, true);
                if done.items.is_empty() {
                    return Err(Refused("There's nothing here to split. Move the playhead inside an item first."));
                }
            }
            Command::Link(ids) => done.items = arrange::link(t, ids)?,
            Command::Unlink(ids) => done.items = arrange::unlink(t, ids)?,
            Command::SetLevels { item, levels } => {
                let (n, _) = t.item(*item).ok_or(GONE)?;
                let i = Arc::make_mut(&mut t.layers[n]).items.iter_mut().find(|i| i.id == *item).ok_or(GONE)?;
                let Kind::Clip(Clip { part: Part::Sound(s), .. }) = &mut i.kind else { return Err(Refused("Only sounds have a volume.")) };
                s.levels = levels.iter().filter(|l| l.db.is_finite()).map(|l| Level { db: l.db.clamp(Level::SILENT, Level::LOUDEST), ..*l }).collect();
                s.levels.sort_by_key(|l| l.at);
                s.levels.dedup_by_key(|l| l.at);
                done.items.push(*item);
            }
            Command::SetFade { item, edge, len } => {
                set_fade(item_mut(t, *item)?, *edge, *len);
                done.items.push(*item);
            }
            Command::SetTransition { item, len } => {
                set_transition(t, *item, *len)?;
                done.items.push(*item);
            }
            Command::PlaceTitle { layer, frame, at, words } => {
                let len = rate.frames(rate.nearest(Tick(STILL_SECONDS * Tick::PER_SECOND)).max(1));
                let item = Item::new(rate.frames((*frame).max(0)), len, Kind::Title(Title::new(words, *at)));
                done.items.push(item.id);
                put_free(t, rate, *layer, item)?;
            }
            Command::SetTitle { item, words } => {
                let Kind::Title(title) = &mut item_mut(t, *item)?.kind else { return Err(Refused("That isn't a title.")) };
                title.rewrite(words);
                done.items.push(*item);
            }
            Command::Group(ids) => done.items = arrange::group(t, ids)?,
            Command::Ungroup(ids) => done.items = arrange::ungroup(t, ids)?,
            Command::Draw { layer, frame, hold, shapes } => {
                let layer = layer_mut(t, *layer)?;
                if can_draw(layer, rate, *frame)? {
                    cel_in_space(layer, rate, *frame, *hold, None)?;
                }
                let d = shapes_mut(layer, rate, *frame)?;
                let (all, new) = art::add(d.shapes(), shapes);
                *d = Arc::new(d.with(all));
                done.shapes = new;
            }
            Command::Erase { layer, frame, along, inside } => {
                let layer = layer_mut(t, *layer)?;
                if !can_draw(layer, rate, *frame)? {
                    let d = shapes_mut(layer, rate, *frame)?;
                    let left = art::erase(d.shapes(), along, inside)?;
                    if left != d.shapes() {
                        *d = Arc::new(d.with(left));
                    }
                }
            }
            Command::Paint { layer, frame, hold, pixels, how } => {
                let layer = layer_mut(t, *layer)?;
                if can_draw(layer, rate, *frame)? {
                    if *how != Brushed::Painted && *how != Brushed::Filled {
                        return Ok(());
                    }
                    cel_in_space(layer, rate, *frame, *hold, None)?;
                }
                let d = drawing_mut(layer, rate, *frame)?;
                if d.pixels().is_none() && !d.is_empty() {
                    return Err(Refused("This drawing is made of shapes. Use the Brush on it, or start a new cel for pixels."));
                }
                if d.pixels() != Some(pixels) {
                    *d = Arc::new(Drawing::of_pixels(pixels.clone()));
                }
            }
            Command::Fill { layer, frame, at, paint, gap, inside } => {
                let layer = layer_mut(t, *layer)?;
                if can_draw(layer, rate, *frame)? {
                    return Err(EMPTY);
                }
                let d = shapes_mut(layer, rate, *frame)?;
                *d = Arc::new(d.with(art::fill(d.shapes(), *at, paint, *gap, inside)?));
            }
            Command::ChangeShapes { layer, frame, from, shapes, change } => {
                let layer = layer_mut(t, *layer)?;
                can_draw(layer, rate, *frame)?;
                let d = drawing_mut(layer, rate, *frame)?;
                if let Change::Group(depth) | Change::Ungroup(depth) = change {
                    let regroup = if matches!(change, Change::Group(_)) { groups::group } else { groups::ungroup };
                    let (all, new) = regroup(from.shapes(), shapes, *depth)?;
                    *d = Arc::new(d.with(all));
                    done.shapes = new;
                    return Ok(());
                }
                let picked = shapes.iter().filter_map(|n| from.shapes().get(*n)).cloned();
                let new: Vec<Shape> = match change {
                    Change::Group(_) | Change::Ungroup(_) => Vec::new(),
                    Change::Delete => Vec::new(),
                    Change::Move(by) if !by.is_finite() || by.determinant().abs() < 1e-6 => return Err(Refused("That would leave nothing to see.")),
                    Change::Move(by) => picked.map(|s| s.moved(by)).collect(),
                    Change::Paint { paint, lines } => {
                        let changed = |s: Shape| match (paint, &s.paint) {
                            _ if s.width.is_some() != *lines => s,
                            // One gradient takes the place of another.
                            (Paint::Gradient(new), Paint::Gradient(old)) => Shape { paint: Paint::Gradient(Arc::new(new.placed(old.place))), ..s },
                            _ => s.painted(paint),
                        };
                        picked.map(changed).collect()
                    }
                    Change::Regrade { to, .. } if !to.has_room() => return Err(Refused("That would leave no room between the colors.")),
                    Change::Regrade { from, to, lines } => {
                        picked.map(|s| if s.width.is_some() == *lines && s.paint == *from { Shape { paint: Paint::Gradient(to.clone()), ..s } } else { s }).collect()
                    }
                    Change::Fill => picked.map(|s| s.as_fill()).collect::<Option<_>>().ok_or(Refused("Those lines are too tangled to turn into fills. Try fewer at once."))?,
                    Change::Width(w) => picked.map(|s| Shape { width: s.width.map(|_| w.max(0.1)), ..s }).collect(),
                };
                let (all, new) = art::replace(from.shapes(), shapes, &new, matches!(change, Change::Move(_)));
                *d = Arc::new(d.with(all));
                done.shapes = new;
            }
            Command::Reshape { layer, frame, grab, by, curves, inside } => {
                let layer = layer_mut(t, *layer)?;
                can_draw(layer, rate, *frame)?;
                let d = drawing_mut(layer, rate, *frame)?;
                *d = Arc::new(d.with(art::reshape(d.shapes(), *grab, *by, *curves, inside).ok_or(GONE)?));
            }
            Command::MovePoints { layer, frame, points, by, curves, inside } => {
                let layer = layer_mut(t, *layer)?;
                can_draw(layer, rate, *frame)?;
                let d = drawing_mut(layer, rate, *frame)?;
                *d = Arc::new(d.with(art::move_points(d.shapes(), points, *by, *curves, inside).ok_or(GONE)?));
            }
            Command::TiePoints { layer, frame, points, tie, inside } => {
                let layer = layer_mut(t, *layer)?;
                can_draw(layer, rate, *frame)?;
                let d = drawing_mut(layer, rate, *frame)?;
                *d = Arc::new(d.with(groups::tie(d.shapes(), points, *tie, inside)?));
            }
            Command::SetPlaces { places, frame } => {
                for (id, place) in places {
                    if !place.is_finite() {
                        return Err(Refused("That isn't a place on the stage."));
                    }
                    let (i, at) = motion_at(t, rate, *id, *frame)?;
                    let n = if i.keys.len() == 1 { 0 } else { i.key_at(at) };
                    i.keys[n].place = *place;
                    done.items.push(*id);
                }
            }
            Command::Tween(ids) => {
                let (items, last) = tween(t, around, ids)?;
                (done.items, done.frame) = (items, Some(last));
            }
            Command::TweenShapes { layer, frame, from, shapes } => {
                let (item, last) = tween_shapes(t, around, *layer, *frame, from, shapes)?;
                done.items.push(item);
                done.frame = last;
            }
            Command::RemoveTween { items, frame } => {
                for id in items {
                    if remove_tween(item_mut(t, *id)?, rate, *frame) {
                        done.items.push(*id);
                    }
                }
                if done.items.is_empty() {
                    return Err(Refused("There's no tween here to remove."));
                }
            }
            Command::AddKey { item, frame } => {
                start_tween(item_mut(t, *item)?)?;
                add_key(t, around, *item, *frame)?;
                done.items.push(*item);
            }
            Command::DeleteKey { item, frame } => {
                let i = item_mut(t, *item)?;
                if i.tween.as_ref().is_some_and(|m| m.keys.len() == 1) {
                    // A drawing doesn't need any.
                    remove_tween(i, rate, *frame);
                    return Ok(());
                }
                let (i, at) = motion_at(t, rate, *item, *frame)?;
                if i.keys.len() == 1 {
                    return Err(Refused("It needs at least one keyframe."));
                }
                let n = i.keys.iter().position(|k| k.at == at).ok_or(Refused("There's no keyframe here."))?;
                i.remove_key(n);
                straighten_last(i);
            }
            Command::SetPivot { item, pivot } => {
                if !pivot.is_finite() {
                    return Err(Refused("The pivot has to be somewhere."));
                }
                item_mut(t, *item)?.motion_mut().ok_or(GONE)?.set_pivot(*pivot);
            }
            Command::BendPath { item, key, bend } => {
                let i = item_mut(t, *item)?.motion_mut().ok_or(GONE)?;
                if key + 1 >= i.keys.len() || bend.is_some_and(|b| !b.leave.is_finite() || !b.arrive.is_finite()) {
                    return Err(Refused("There's no path there to bend."));
                }
                i.keys[*key].bend = *bend;
                done.items.push(*item);
            }
            Command::MoveKey { item, frame, to } => {
                let (i, at) = motion_at(t, rate, *item, *frame)?;
                let n = i.keys.iter().position(|k| k.at == at).ok_or(Refused("There's no keyframe here."))?;
                let to = at + rate.frames(to - frame);
                let between = |k: &Key| k.at != at && (k.at == to || (k.at > at) == (k.at < to));
                if i.keys.iter().any(between) {
                    // It's somewhere else in the order now, so its curve doesn't lead anywhere.
                    let key = i.remove_key(n);
                    i.keys.retain(|k| k.at != to);
                    i.keys.insert(i.keys.partition_point(|k| k.at < to), Key { at: to, bend: None, ..key });
                } else {
                    i.keys[n].at = to;
                }
                straighten_last(i);
            }
            Command::SetEase { item, frame, ease } => {
                let (i, at) = motion_at(t, rate, *item, *frame)?;
                let n = i.keys.partition_point(|k| k.at <= at).max(1) - 1;
                i.keys[n].ease = *ease;
            }
            Command::SetLooping { item, looping } => instance_mut(t, *item)?.1.looping = *looping,
            // Handled before this, because they change more than one timeline.
            _ => {}
        }
        Ok(())
    }
}

#[derive(Default)]
struct Changes {
    items: Vec<Id>,
    frame: Option<i64>,
    shapes: Vec<usize>,
    layer: Option<Id>,
}

// ----- layers -------------------------------------------------------------------------------------

fn place(t: &Timeline, layer: Id) -> Result<usize, Refused> {
    t.layers.iter().position(|l| l.id == layer).ok_or(GONE)
}

fn layer_mut(t: &mut Timeline, layer: Id) -> Result<&mut Layer, Refused> {
    let n = place(t, layer)?;
    Ok(Arc::make_mut(&mut t.layers[n]))
}

fn add_layer(t: &mut Timeline, beside: Option<Id>, below: bool, guide: bool) -> Id {
    let at = beside.and_then(|id| place(t, id).ok()).map_or(0, |n| n + usize::from(below));
    let name = if guide { new_name(t, "Guide") } else { layer_name(t) };
    // Under the last masked layer, it's masked too.
    let after = below && at > 0 && t.layers[at - 1].masking == Masking::Masked;
    let masking = if after || masks::joins(t, at) { Masking::Masked } else { Masking::None };
    let new = Layer { guide, masking, ..Layer::new(name) };
    let id = new.id;
    t.layers.insert(at, Arc::new(new));
    id
}

/// Adds a layer just above the one at `n`, which takes its place. What comes from a guide stays a
/// guide.
fn add_layer_over(t: &mut Timeline, n: usize) {
    let (beside, guide) = (t.layers[n].id, t.layers[n].guide);
    add_layer(t, Some(beside), false, guide);
}

fn layer_name(t: &Timeline) -> String {
    new_name(t, "Layer")
}
fn sound_name(t: &Timeline) -> String {
    new_name(t, "Sound")
}
fn new_name(t: &Timeline, kind: &str) -> String {
    let taken: HashSet<&str> = t.layers.iter().map(|l| l.name.as_str()).collect();
    (1..).map(|n| format!("{kind} {n}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default()
}

// ----- items --------------------------------------------------------------------------------------

pub(crate) fn blank() -> Arc<Drawing> {
    Arc::new(Drawing::new(Vec::new()))
}

/// Adds a cel where there isn't one yet: in empty space or in a gap in a group.
fn cel_in_space(layer: &mut Layer, rate: Rate, frame: i64, hold: i64, drawing: Option<Arc<Drawing>>) -> Result<Id, Refused> {
    let t = rate.frames(frame.max(0));
    let hold = rate.frames(hold.max(1));
    let drawing = drawing.unwrap_or_else(blank);
    if let Some(item) = layer.items.iter_mut().find(|i| i.contains(t)) {
        let at = t - item.start;
        let Kind::Group(cels) = &mut item.kind else { return Err(GONE) };
        let next = cels.iter().map(|c| c.at).find(|s| *s > at).unwrap_or(at + hold);
        let j = cels.partition_point(|c| c.at < at);
        cels.insert(j, Cel { at, len: hold.min(next - at), drawing });
        return Ok(item.id);
    }
    // Up to the next item at most.
    let next = layer.items.iter().map(|i| i.start).find(|s| *s > t);
    let len = next.map_or(hold, |s| hold.min(s - t));
    let item = Item::new(t, len, Kind::Cel(drawing));
    let id = item.id;
    put(layer, item, rate);
    Ok(id)
}

fn new_cel(timeline: &mut Timeline, layer: Id, rate: Rate, frame: i64, hold: i64, copy: bool) -> Result<(Id, i64), Refused> {
    const NOTHING: Refused = Refused("There's no cel here to duplicate.");
    let row = place(timeline, layer)?;
    let t = rate.frames(frame.max(0));
    let long = rate.frames(hold.max(1));
    let layer = Arc::make_mut(&mut timeline.layers[row]);
    let Some(n) = layer.items.iter().position(|i| i.contains(t)) else {
        let drawing = if copy {
            let before = layer.items.iter().rfind(|i| i.end() <= t).ok_or(NOTHING)?;
            Some(before.cels().last().map(|c| c.drawing.clone()).ok_or(NOTHING)?)
        } else {
            None
        };
        return Ok((cel_in_space(layer, rate, frame, hold, drawing)?, rate.frame_at(t)));
    };
    refuse_undrawable(&layer.items[n])?;
    let (start, end, id) = (layer.items[n].start, layer.items[n].end(), layer.items[n].id);
    let showing = layer.items[n].drawing_at(t).cloned();
    let drawing = if copy { showing.clone().ok_or(NOTHING)? } else { blank() };
    // One that's straight after pushes the next one along if it's in the way.
    let blocked = layer.items.get(n + 1).is_some_and(|i| i.start < rate.round_up(end) + long);

    if let Kind::Group(cels) = &mut layer.items[n].kind {
        let at = t - start;
        let Some(k) = cels.iter().position(|c| c.at <= at && at < c.at + c.len) else {
            return Ok((cel_in_space(layer, rate, frame, hold, Some(drawing))?, rate.frame_at(t)));
        };
        if at > cels[k].at {
            let rest = cels[k].at + cels[k].len - at;
            cels[k].len = at - cels[k].at;
            cels.insert(k + 1, Cel { at, len: rest, drawing });
            return Ok((id, rate.frame_at(t)));
        }
        // The last cel can have been cut short between frames.
        let at = rate.round_up(cels[k].at + cels[k].len);
        for c in &mut cels[k + 1..] {
            c.at = c.at + long;
        }
        cels.insert(k + 1, Cel { at, len: long, drawing });
        let len = cels.last().map_or(long, |c| c.at + c.len);
        if blocked {
            // A little more than the new cel's length, if the last one had been cut short.
            open_gap(timeline, rate, &[row], end, start + len - end);
        }
        if let Some(i) = Arc::make_mut(&mut timeline.layers[row]).items.iter_mut().find(|i| i.id == id) {
            i.len = len;
        }
        return Ok((id, rate.frame_at(start + at)));
    }
    let (at, len) = if t > start { (t, end - t) } else { (rate.round_up(end), long) };
    // A copy carries on from where the first one is by then.
    let mut tween = layer.items[n].tween.clone().filter(|_| copy);
    if let Some(m) = &mut tween {
        m.start_later(at - start);
    }
    let old = &layer.items[n];
    let effects = if copy { old.effects.iter().map(|e| e.part(at - start, old.len, old.len)).collect() } else { Vec::new() };
    let new = Item { tween, effects, ..Item::new(at, len, Kind::Cel(drawing)) };
    let id = new.id;
    if t == start && blocked {
        open_gap(timeline, rate, &[row], end, long);
    }
    put(Arc::make_mut(&mut timeline.layers[row]), new, rate);
    Ok((id, rate.frame_at(at)))
}

// ----- drawings -----------------------------------------------------------------------------------

/// Whether every locked layer is still there, with the same things on it.
fn keeps_locked(was: &Project, now: &Project) -> bool {
    let same = |was: &Timeline, now: Option<&Timeline>| {
        was.layers.iter().filter(|l| l.locked).all(|l| now.and_then(|t| t.layers.iter().find(|n| n.id == l.id)).is_some_and(|n| Arc::ptr_eq(l, n) || n.is_as_locked(l)))
    };
    same(&was.main, Some(&now.main)) && was.scenes.iter().all(|s| same(&s.timeline, now.scene(s.id).map(|s| &*s.timeline)))
}

const SCENE_HERE: Refused = Refused("There's a scene here. Draw on another layer, or double-click the scene to draw inside it.");

const CLIP_HERE: Refused = Refused("There's a clip here. Draw on another layer, or break the clip into frames to draw on it.");

const TITLE_HERE: Refused = Refused("There's a title here. Draw on another layer, or break the title apart to draw on it.");

fn refuse_undrawable(item: &Item) -> Result<(), Refused> {
    match item.kind {
        Kind::Instance(_) => Err(SCENE_HERE),
        Kind::Clip(_) => Err(CLIP_HERE),
        Kind::Title(_) => Err(TITLE_HERE),
        Kind::Cel(_) | Kind::Group(_) => Ok(()),
    }
}

/// Whether a cel is needed before drawing at a frame.
fn can_draw(layer: &Layer, rate: Rate, frame: i64) -> Result<bool, Refused> {
    if layer.hidden {
        return Err(Refused("That layer is hidden. Show it before drawing on it."));
    }
    if layer.locked {
        return Err(LOCKED);
    }
    let t = rate.frames(frame.max(0));
    match layer.item_at(t) {
        Some(i) => refuse_undrawable(i).map(|()| i.drawing_at(t).is_none()),
        None => Ok(true),
    }
}

fn drawing_mut(layer: &mut Layer, rate: Rate, frame: i64) -> Result<&mut Arc<Drawing>, Refused> {
    let t = rate.frames(frame.max(0));
    let item = layer.items.iter_mut().find(|i| i.contains(t)).ok_or(EMPTY)?;
    let local = t - item.start;
    match &mut item.kind {
        Kind::Cel(d) => Ok(d),
        Kind::Group(cels) => cels.iter_mut().find(|c| c.at <= local && local < c.at + c.len).map(|c| &mut c.drawing).ok_or(EMPTY),
        Kind::Instance(_) => Err(SCENE_HERE),
        Kind::Clip(_) => Err(CLIP_HERE),
        Kind::Title(_) => Err(TITLE_HERE),
    }
}

/// The same, if it can have shapes in it.
fn shapes_mut(layer: &mut Layer, rate: Rate, frame: i64) -> Result<&mut Arc<Drawing>, Refused> {
    let d = drawing_mut(layer, rate, frame)?;
    if d.pixels().is_some() {
        return Err(Refused("This drawing is made of pixels. Use the Pixel Brush on it, or start a new cel for shapes."));
    }
    Ok(d)
}

// ----- scenes -------------------------------------------------------------------------------------

/// Whether a scene can go on a timeline.
fn fits(p: &Project, home: Option<Id>, scene: Id) -> Result<(), Refused> {
    if p.scene(scene).is_none() {
        return Err(GONE);
    }
    match home {
        Some(outer) if p.is_inside(outer, scene) => Err(Refused("A scene can't go inside itself.")),
        _ => Ok(()),
    }
}

/// Puts an item on a layer if there's room, or else on a new layer just above it. If it starts in an
/// empty cel, that's where it goes.
fn put_free(t: &mut Timeline, rate: Rate, layer: Id, item: Item) -> Result<(), Refused> {
    let n = place(t, layer)?;
    let fills = |i: &Item| i.contains(item.start) && matches!(&i.kind, Kind::Cel(d) if d.is_empty());
    let taken = t.layers[n].items.iter().any(|i| i.start < item.end() && item.start < i.end() && !fills(i));
    if taken || !t.layers[n].in_reach() {
        add_layer_over(t, n);
    }
    put(Arc::make_mut(&mut t.layers[n]), item, rate);
    Ok(())
}

fn new_scene(p: &mut Project, timeline: Timeline) -> Id {
    let name = (1..).map(|n| format!("Scene {n}")).find(|n| p.scenes.iter().all(|s| s.name != *n)).unwrap_or_default();
    let scene = Scene { id: Id::new(), name, timeline: Arc::new(timeline) };
    let id = scene.id;
    p.scenes.push(Arc::new(scene));
    id
}

/// An instance showing a new scene exactly where its contents already were.
fn in_place(p: &Project, scene: Id, tween: Option<Motion>) -> Kind {
    if let Some(motion) = tween {
        return Kind::Instance(Instance { motion, ..Instance::new(scene, Vec2::ZERO, Vec2::ZERO) });
    }
    let bounds = p.scene_bounds(scene, Tick::ZERO);
    let pivot = if bounds.is_empty() { Vec2::new(p.stage.0 as f32 / 2.0, p.stage.1 as f32 / 2.0) } else { bounds.center() };
    Kind::Instance(Instance::new(scene, pivot, pivot))
}

fn make_scene(p: &mut Project, home: Option<Id>, ids: &[Id]) -> Result<Id, Refused> {
    let rate = p.rate;
    let t = p.timeline_mut(home).ok_or(GONE)?;
    let mut taken = take(t, ids)?;
    // A tween moves the whole scene, so the artwork in it holds still.
    let tween = if let [(_, one)] = taken.as_mut_slice() { one.tween.take() } else { None };
    let start = rate.frames(rate.frame_at(taken.iter().map(|(_, i)| i.start).min().unwrap_or_default()));
    // Guides stay guides inside the scene, but it goes on a normal layer if any of it was on one.
    let mixed = taken.iter().any(|(n, _)| !t.layers[*n].guide);
    // It's as long as the scene, which guides don't add to. Any longer and it would start again.
    let end = taken.iter().filter(|(n, _)| !mixed || !t.layers[*n].guide).map(|(_, i)| i.end()).max().unwrap_or_default();
    let top = taken.iter().map(|(n, _)| *n).filter(|n| !mixed || !t.layers[*n].guide).min().unwrap_or(0);
    // A mask still masks what comes along with it.
    let went: HashSet<usize> = taken.iter().map(|(n, _)| *n).collect();
    let masking = |t: &Timeline, n: usize| match t.layers[n].masking {
        Masking::Mask if t.masked_by(n).any(|n| went.contains(&n)) => Masking::Mask,
        Masking::Masked if t.mask_of(n).is_some_and(|n| went.contains(&n)) => Masking::Masked,
        _ => Masking::None,
    };
    // One layer's blend mode stays on that layer, as the scene goes there. Several keep theirs in the
    // scene, where they still mix with everything under it.
    let several = went.len() > 1;
    let mut layers: Vec<(usize, Layer)> = Vec::new();
    for (n, item) in taken {
        if layers.last().is_none_or(|(m, _)| *m != n) {
            layers.push((n, Layer { hidden: t.layers[n].hidden, guide: mixed && t.layers[n].guide, masking: masking(t, n), blend: if several { t.layers[n].blend } else { Blend::Normal }, ..Layer::new(t.layers[n].name.clone()) }));
        }
        if let Some((_, l)) = layers.last_mut() {
            l.items.push(Item { start: item.start - start, ..item });
        }
    }
    // On its layer, the scene would be a mask itself, or all of it would be blended.
    let above = if masking(t, top) == Masking::Mask || (several && t.layers[top].blend != Blend::Normal) { add_layer(t, Some(t.layers[top].id), false, false) } else { t.layers[top].id };
    let scene = new_scene(p, Timeline { layers: layers.into_iter().map(|(_, l)| Arc::new(l)).collect(), ..Timeline::default() });
    let item = Item::new(start, end - start, in_place(p, scene, tween));
    let id = item.id;
    put_free(p.timeline_mut(home).ok_or(GONE)?, rate, above, item)?;
    Ok(id)
}

/// Some shapes taken out of a drawing, and what's known about the cel they came from.
struct Lifted {
    drawing: Arc<Drawing>,
    start: Tick,
    len: Tick,
    tween: Option<Motion>,
    effects: Vec<Effect>,
}

/// Takes shapes out of a drawing. A cel with nothing left in it goes too.
fn lift(l: &mut Layer, rate: Rate, frame: i64, from: &Arc<Drawing>, shapes: &[usize]) -> Result<Lifted, Refused> {
    let picked: Vec<Shape> = shapes.iter().filter_map(|n| from.shapes().get(*n)).cloned().collect();
    if picked.is_empty() {
        return Err(Refused("Select some artwork first."));
    }
    let rest = art::without(from.shapes(), shapes);
    let picked = groups::out_of(&rest, picked);
    let t = rate.frames(frame.max(0));
    let item = l.item_at(t).ok_or(EMPTY)?;
    // The cel it came from, which can be one of a group.
    let cel = item.cels().into_iter().find(|c| item.start + c.at <= t && t < item.start + c.at + c.len).ok_or(EMPTY)?;
    let mut tween = item.tween.clone();
    if let Some(m) = &mut tween {
        m.start_later(cel.at);
    }
    let effects = item.effects.iter().map(|e| e.part(cel.at, cel.at + cel.len, item.len)).collect();
    let lifted = Lifted { drawing: Arc::new(Drawing::new(picked)), start: item.start + cel.at, len: cel.len, tween, effects };
    if rest.is_empty() && from.still().is_none() && matches!(item.kind, Kind::Cel(_)) {
        let old = item.id;
        l.items.retain(|i| i.id != old);
    } else {
        let d = drawing_mut(l, rate, frame)?;
        *d = Arc::new(d.with(rest));
    }
    Ok(lifted)
}

fn make_scene_of(p: &mut Project, home: Option<Id>, layer: Id, frame: i64, from: &Arc<Drawing>, shapes: &[usize]) -> Result<Id, Refused> {
    let rate = p.rate;
    let l = lift(layer_mut(p.timeline_mut(home).ok_or(GONE)?, layer)?, rate, frame, from, shapes)?;
    let mut inner = Layer::new("Layer 1");
    inner.items.push(Item::new(Tick::ZERO, rate.frame(), Kind::Cel(l.drawing)));
    let scene = new_scene(p, Timeline { layers: vec![Arc::new(inner)], ..Timeline::default() });
    let item = Item { effects: l.effects, ..Item::new(l.start, l.len, in_place(p, scene, l.tween)) };
    let id = item.id;
    put_free(p.timeline_mut(home).ok_or(GONE)?, rate, layer, item)?;
    Ok(id)
}

fn paste(t: &mut Timeline, rate: Rate, layer: Id, frame: i64, items: &[CopiedItem]) -> Result<Vec<Id>, Refused> {
    let first = place(t, layer)?;
    let mut made = Vec::new();
    let mut links: HashMap<Id, Id> = HashMap::new();
    for CopiedItem { down, guide, item } in items {
        while t.layers.len() <= first + down {
            let last = t.layers.last().map(|l| l.id);
            // Only the one it goes on. There can be others in between.
            let guide = *guide && t.layers.len() == first + down;
            add_layer(t, last, true, guide);
        }
        let link = item.link.map(|l| *links.entry(l).or_insert_with(Id::new));
        let start = if item.clip().is_some() { item.start } else { rate.snap(item.start) };
        let item = Item { id: Id::new(), start: start + rate.frames(frame.max(0)), link, ..item.clone() };
        made.push(item.id);
        put(Arc::make_mut(&mut t.layers[first + down]), item, rate);
    }
    Ok(made)
}

// ----- tweens and keyframes -----------------------------------------------------------------------

/// How long something that lasts a single frame is held when it's tweened.
const TWEEN_SECONDS: i64 = 1;

const NO_ROOM: Refused = Refused("There's no time for it to move. Make it last longer first.");

fn item_mut(t: &mut Timeline, id: Id) -> Result<&mut Item, Refused> {
    let (n, _) = t.item(id).ok_or(GONE)?;
    Arc::make_mut(&mut t.layers[n]).items.iter_mut().find(|i| i.id == id).ok_or(GONE)
}

impl Item {
    /// Its last frame, counted from its start.
    pub(crate) fn last_frame(&self, rate: Rate) -> Tick {
        rate.frames(rate.frame_at(self.end() - Tick(1))) - self.start
    }
    /// Makes it last longer by adding time at `at`, which counts from its start. In a group, the cel
    /// there is held. Whatever happens after that happens later, except in a clip, which only plays
    /// on for longer.
    pub(crate) fn hold_longer(&mut self, at: Tick, by: Tick, rate: Rate) {
        let ends = self.key_ends(rate);
        // Keyframes left over past a trimmed end stay where they are, ready to show again.
        let inside = at < self.last_frame(rate);
        self.len = self.len + by;
        let later = |t: Tick| if t > at { t + by } else { t };
        if let Kind::Group(cels) = &mut self.kind {
            let held = cels.iter().rposition(|c| c.at <= at).unwrap_or(0);
            cels[held].len = cels[held].len + by;
            cels[held + 1..].iter_mut().for_each(|c| c.at = c.at + by);
        }
        if inside && !matches!(self.kind, Kind::Clip(_)) {
            self.move_times(later);
        }
        self.keep_key_ends(rate, Edge::End, ends);
    }
    /// The opposite: takes away the frame at `at`, which leaves nothing if it was the only one.
    /// Returns how much shorter it got.
    pub(crate) fn drop_frame(&mut self, at: Tick, rate: Rate) -> Tick {
        let (was, one) = (self.len, rate.frame());
        if was <= one {
            self.len = Tick::ZERO;
            return was;
        }
        let (ends, inside) = (self.key_ends(rate), at < self.last_frame(rate));
        let earlier = |t: Tick| if t > at { at.max(t - one) } else { t };
        self.len = self.len - one;
        if let Kind::Group(cels) = &mut self.kind {
            let held = cels.iter().rposition(|c| c.at <= at).unwrap_or(0);
            // In a gap after it, the gap closes instead.
            if at < cels[held].at + cels[held].len {
                cels[held].len = cels[held].len - one;
            }
            cels[held + 1..].iter_mut().for_each(|c| c.at = c.at - one);
            cels.retain(|c| c.len > Tick::ZERO);
            // The first or last can have gone, and it starts and ends with its cels.
            let first = cels.first().map_or(Tick::ZERO, |c| c.at);
            cels.iter_mut().for_each(|c| c.at = c.at - first);
            self.len = cels.last().map_or(Tick::ZERO, |c| c.at + c.len);
        }
        if inside && !matches!(self.kind, Kind::Clip(_)) {
            self.move_times(earlier);
        }
        self.keep_key_ends(rate, Edge::End, ends);
        was - self.len
    }
    /// Whether a tween's first and last keyframes are right at its start and end.
    fn key_ends(&self, rate: Rate) -> (bool, bool) {
        let Some(m) = self.motion().filter(|m| m.keys.len() > 1) else { return (false, false) };
        (m.keys.first().is_some_and(|k| k.at == Tick::ZERO), m.keys.last().is_some_and(|k| k.at == self.last_frame(rate)))
    }
    /// Keyframes that were at the ends stay there after an edge has moved, so the movement still
    /// takes all of its time.
    fn keep_key_ends(&mut self, rate: Rate, edge: Edge, (first, last): (bool, bool)) {
        let end = self.last_frame(rate);
        let Some(keys) = self.motion_mut().map(|m| &mut m.keys) else { return };
        match (edge, keys.as_mut_slice()) {
            (Edge::Start, [a, b, ..]) if first && b.at > Tick::ZERO => a.at = Tick::ZERO,
            (Edge::End, [.., a, b]) if last && a.at < end => b.at = end,
            _ => {}
        }
    }
}

/// Gives a drawing a place on the stage of its own, which every other kind of item has already.
fn start_tween(item: &mut Item) -> Result<(), Refused> {
    if item.sound().is_some() {
        return Err(Refused("A sound has no place on the stage, so it can't move around it."));
    }
    if item.motion().is_none() {
        let area = item.cels().iter().flat_map(|c| c.drawing.bounds().collect::<Vec<_>>()).fold(Rect::EMPTY, |a, b| a.union(&b));
        if area.is_empty() {
            return Err(Refused("There's nothing here to move yet. Draw something first."));
        }
        item.tween = Some(Motion::new(area.center(), area.center()));
    }
    Ok(())
}

/// Returns what now has a tween, and the last frame of it.
fn tween(t: &mut Timeline, around: &Around, ids: &[Id]) -> Result<(Vec<Id>, i64), Refused> {
    let rate = around.rate;
    let still = |i: &Item| i.sound().is_none() && i.motion().is_none_or(|m| m.keys.len() < 2);
    let found: Vec<Id> = ids.iter().copied().filter(|id| t.item(*id).is_some_and(|(_, i)| still(i))).collect();
    if found.is_empty() {
        let sounds = ids.iter().filter_map(|id| t.item(*id)).any(|(_, i)| i.sound().is_some());
        return Err(Refused(if sounds {
            "A sound has no place on the stage, so it can't move around it."
        } else {
            "That already has a motion tween. Go to another frame and move it there."
        }));
    }
    let (found, _) = arrange::group_loose(t, found)?;
    let mut last = 0;
    for id in &found {
        start_tween(item_mut(t, *id)?)?;
        let item = t.item(*id).ok_or(GONE)?.1;
        if rate.count(item.len) < 2 {
            let more = rate.snap(Tick(TWEEN_SECONDS * Tick::PER_SECOND)) - item.len;
            let more = more.min(arrange::room_after(t, *id));
            resize(t, around, *id, Edge::End, more)?;
        }
        let item = item_mut(t, *id)?;
        let end = item.last_frame(rate);
        last = last.max(rate.frame_at(item.start + end));
        let motion = item.motion_mut().ok_or(GONE)?;
        if motion.keys.last().is_none_or(|k| k.at >= end) {
            return Err(NO_ROOM);
        }
        motion.key_at(end);
    }
    Ok((found, last))
}

fn tween_shapes(t: &mut Timeline, around: &Around, layer: Id, frame: i64, from: &Arc<Drawing>, shapes: &[usize]) -> Result<(Id, Option<i64>), Refused> {
    let rate = around.rate;
    let source = t.layer(layer).and_then(|l| l.item_at(rate.frames(frame.max(0)))).map(|i| (i.id, i.len)).ok_or(EMPTY)?;
    if from.still().is_none() && art::without(from.shapes(), shapes).is_empty() {
        let (made, last) = tween(t, around, &[source.0])?;
        return Ok((made.first().copied().unwrap_or(source.0), Some(last)));
    }
    let l = lift(layer_mut(t, layer)?, rate, frame, from, shapes)?;
    let moves = l.tween.as_ref().is_some_and(|m| m.keys.len() > 1);
    let item = Item { tween: l.tween, effects: l.effects, ..Item::new(l.start, l.len, Kind::Cel(l.drawing)) };
    let (id, end) = (item.id, item.end());
    put_free(t, rate, layer, item)?;
    if moves {
        // It came out of a drawing that was moving, and carries on the same way.
        return Ok((id, None));
    }
    let (_, last) = tween(t, around, &[id])?;
    // What was left behind stays on screen for as long.
    let longer = t.item(id).ok_or(GONE)?.1.end() - end;
    if longer > Tick::ZERO && t.item(source.0).is_some_and(|(_, i)| i.end() == end) {
        let longer = longer.min(arrange::room_after(t, source.0));
        resize(t, around, source.0, Edge::End, longer)?;
    }
    Ok((id, Some(last)))
}

/// Leaves an item where it is at a frame. `false` if it wasn't moving.
fn remove_tween(item: &mut Item, rate: Rate, frame: i64) -> bool {
    let at = (rate.frames(frame) - item.start).min(item.last_frame(rate)).max(Tick::ZERO);
    if let Some(m) = item.tween.take() {
        let by = m.matrix_at(at);
        let move_to = |d: &mut Arc<Drawing>| *d = Arc::new(d.transformed(&by));
        match &mut item.kind {
            Kind::Cel(d) => move_to(d),
            Kind::Group(cels) => cels.iter_mut().for_each(|c| move_to(&mut c.drawing)),
            Kind::Instance(_) | Kind::Clip(_) | Kind::Title(_) => {}
        }
        return true;
    }
    let Some(m) = item.motion_mut().filter(|m| m.keys.len() > 1) else { return false };
    m.keys = vec![Key { at: Tick::ZERO, place: m.place_at(at), ease: Ease::Even, bend: None }];
    true
}

/// An instance, and when it starts.
fn instance_mut(t: &mut Timeline, id: Id) -> Result<(Tick, &mut Instance), Refused> {
    let (n, _) = t.item(id).ok_or(GONE)?;
    let item = Arc::make_mut(&mut t.layers[n]).items.iter_mut().find(|i| i.id == id).ok_or(GONE)?;
    match &mut item.kind {
        Kind::Instance(i) => Ok((item.start, i)),
        _ => Err(Refused("Only scenes can loop.")),
    }
}

/// How something moves, and the moment of a frame counted from its start.
fn motion_at(t: &mut Timeline, rate: Rate, id: Id, frame: i64) -> Result<(&mut Motion, Tick), Refused> {
    let at = rate.frames(frame);
    let (n, item) = t.item(id).ok_or(GONE)?;
    if !item.contains(at) {
        return Err(Refused("Move the playhead onto it first."));
    }
    let start = item.start;
    let item = Arc::make_mut(&mut t.layers[n]).items.iter_mut().find(|i| i.id == id).ok_or(GONE)?;
    let motion = item.motion_mut().filter(|m| !m.keys.is_empty()).ok_or(Refused("That has no keyframes yet."))?;
    Ok((motion, at - start))
}

/// The last keyframe has nowhere to go, and one added after it later shouldn't start out bent.
fn straighten_last(i: &mut Motion) {
    if let Some(k) = i.keys.last_mut() {
        k.bend = None;
    }
}

fn add_key(t: &mut Timeline, around: &Around, id: Id, frame: i64) -> Result<(), Refused> {
    let rate = around.rate;
    let (n, item) = t.item(id).ok_or(GONE)?;
    let (end, now) = (item.end(), rate.frames(frame));
    if now >= end {
        if t.layers[n].items.iter().any(|i| i.start >= end && i.start <= now) {
            return Err(Refused("Something else is in the way on this layer."));
        }
        resize(t, around, id, Edge::End, rate.frames(frame + 1) - end)?;
        if !t.item(id).ok_or(GONE)?.1.contains(now) {
            return Err(Refused("The video doesn't go on for that long."));
        }
    }
    let (i, at) = motion_at(t, rate, id, frame)?;
    if i.keys.iter().any(|k| k.at == at) && at > Tick::ZERO {
        return Err(Refused("There's already a keyframe here."));
    }
    i.key_at(at);
    Ok(())
}

// ----- effects and transitions --------------------------------------------------------------------

fn effects_mut(p: &mut Project, on: Target) -> Result<&mut Vec<Effect>, Refused> {
    let id = match on {
        Target::Timeline(which) => return Ok(&mut p.timeline_mut(which).ok_or(GONE)?.effects),
        Target::Item(id) | Target::Layer(id) => id,
    };
    let home = p.home(id).ok_or(GONE)?;
    let t = p.timeline_mut(home).ok_or(GONE)?;
    if matches!(on, Target::Item(_)) { Ok(&mut item_mut(t, id)?.effects) } else { Ok(&mut layer_mut(t, id)?.effects) }
}

fn nth_effect(all: &[Effect], id: Id) -> Result<usize, Refused> {
    all.iter().position(|e| e.id == id).ok_or(GONE)
}

fn effect_mut(p: &mut Project, on: Target, id: Id) -> Result<&mut Effect, Refused> {
    let all = effects_mut(p, on)?;
    let n = nth_effect(all, id)?;
    Ok(&mut all[n])
}

/// Whether an effect can do anything to something. Layers can hold anything, so they take them all.
fn set_fade(item: &mut Item, edge: Edge, len: Tick) {
    let len = len.min(item.len).max(Tick::ZERO).seconds() as f32;
    let (this, other) = if edge == Edge::Start { ("start", "end") } else { ("end", "start") };
    let any = |_: Tick| true;
    let n = item.effects.iter().position(|e| e.what == What::Fade && !e.off).unwrap_or_else(|| {
        let mut e = Effect::new(What::Fade);
        e.set(other, 0.0, Tick::ZERO, any);
        item.effects.push(e);
        item.effects.len() - 1
    });
    let e = &mut item.effects[n];
    e.set(this, len, Tick::ZERO, any);
    if e.get("start", Tick::ZERO) <= 0.0 && e.get("end", Tick::ZERO) <= 0.0 {
        item.effects.remove(n);
    }
}

fn set_transition(t: &mut Timeline, id: Id, len: Option<Tick>) -> Result<(), Refused> {
    let start = t.item(id).ok_or(GONE)?.1.start;
    let touches = |t: &Timeline, id: Id| {
        t.item(id).is_some_and(|(n, i)| i.start == start && t.layers[n].items.iter().any(|b| b.end() == i.start))
    };
    if len.is_some() && !touches(t, id) {
        return Err(Refused("Put two items right next to each other first, so that one can fade into the other."));
    }
    let into = len.filter(|l| *l > Tick::ZERO).map(|len| Transition { what: TransitionKind::Crossfade, len });
    for other in arrange::linked(t, &[id]) {
        if touches(t, other) {
            item_mut(t, other)?.into = into;
        }
    }
    Ok(())
}

// ----- media --------------------------------------------------------------------------------------

fn around(p: &Project) -> Around {
    Around { rate: p.rate, media: p.media.clone() }
}

fn add_media(p: &mut Project, media: &[Media]) {
    for m in media {
        if p.media(m.id).is_none() {
            p.media.push(Arc::new(m.clone()));
        }
    }
}

/// How long an image or a title lasts when it's first placed.
const STILL_SECONDS: i64 = 5;

fn place_media(p: &mut Project, home: Option<Id>, media: &[Media], layer: Id, (at, skip): (Tick, Tick), onto: Onto) -> Result<Vec<Id>, Refused> {
    let rate = p.rate;
    let mut at = at.max(Tick::ZERO);
    let mut layer = layer;
    let mut made = Vec::new();
    let mut bottom = Bottom::default();
    for m in media {
        let len = if m.kind == MediaKind::Image { rate.frames(rate.nearest(Tick(STILL_SECONDS * Tick::PER_SECOND)).max(1)) } else { m.len - skip };
        if len < Clip::SHORTEST {
            return Err(Refused("There's nothing in that file to play."));
        }
        let mut parts = Vec::new();
        if m.kind != MediaKind::Audio {
            parts.push(Part::Picture(p.fitted(m)));
        }
        parts.extend((0..m.sounds).map(|stream| Part::Sound(Sound { stream, levels: Vec::new() })));
        let link = (parts.len() > 1).then(Id::new);
        let t = p.timeline_mut(home).ok_or(GONE)?;
        // Whatever these replace. Their sounds can be replaced too.
        let mut going: HashSet<Id> = HashSet::new();
        for (n, part) in parts.into_iter().enumerate() {
            let clip = Clip { media: m.id, from: if m.kind == MediaKind::Image { Tick::ZERO } else { skip }, speed: 1.0, part };
            let item = Item { link, ..Item::new(at, len, Kind::Clip(clip)) };
            made.push(item.id);
            let first = n == 0;
            let row = if onto == Onto::Bottom {
                bottom.row(t, item.sound().map(|s| s.stream))
            } else if first {
                if onto == Onto::Insert {
                    open_gap(t, rate, &[place(t, layer)?], at, len);
                }
                let row = place(t, layer)?;
                let taken: Vec<&Item> = overlapping(&t.layers[row], at, at + len).collect();
                if !t.layers[row].in_reach() || onto == Onto::NewLayer || (onto == Onto::FreeSpace && !taken.is_empty()) {
                    add_layer_over(t, row);
                    layer = t.layers[row].id;
                    if m.kind == MediaKind::Audio {
                        let name = sound_name(t);
                        Arc::make_mut(&mut t.layers[row]).name = name;
                    }
                } else {
                    going.extend(taken.iter().filter_map(|i| i.link));
                }
                row
            } else {
                row_for_sound(t, layer, n, at, at + len, &going)
            };
            put(Arc::make_mut(&mut t.layers[row]), item, rate);
        }
        at = at + len;
    }
    Ok(made)
}

/// The layers made for things dropped under all the others, which files dropped together share.
#[derive(Default)]
struct Bottom {
    picture: Option<Id>,
    sounds: Vec<Id>,
}

impl Bottom {
    /// The row for a picture, or for a file's nth sound.
    fn row(&mut self, t: &mut Timeline, sound: Option<usize>) -> usize {
        let had = if let Some(n) = sound { self.sounds.get(n) } else { self.picture.as_ref() };
        if let Some(row) = had.and_then(|id| t.layers.iter().position(|l| l.id == *id)) {
            return row;
        }
        let name = if sound.is_some() { sound_name(t) } else { layer_name(t) };
        let layer = Layer::new(name);
        // The picture goes above any sounds that came before it.
        let row = if sound.is_some() { t.layers.len() } else { t.layers.len() - self.sounds.len() };
        if sound.is_some() { self.sounds.push(layer.id) } else { self.picture = Some(layer.id) }
        t.layers.insert(row, Arc::new(layer));
        row
    }
}

fn overlapping(layer: &Layer, from: Tick, to: Tick) -> impl Iterator<Item = &Item> {
    layer.items.iter().filter(move |i| i.start < to && from < i.end())
}

/// The closest layer below for one of a video's sounds. It only shares a layer with other sounds,
/// and only replaces the ones belonging to a picture that's being replaced too.
fn row_for_sound(t: &mut Timeline, picture: Id, nth: usize, from: Tick, to: Tick, going: &HashSet<Id>) -> usize {
    let top = place(t, picture).unwrap_or(0);
    let guide = t.layers.get(top).is_some_and(|l| l.guide);
    let good = |l: &Layer| {
        l.in_reach() && l.guide == guide && !l.items.is_empty() && l.items.iter().all(|i| i.sound().is_some()) && overlapping(l, from, to).all(|i| i.link.is_some_and(|k| going.contains(&k)))
    };
    if let Some(n) = (top + 1..t.layers.len()).find(|n| good(&t.layers[*n])) {
        return n;
    }
    let name = sound_name(t);
    let row = (top + nth).min(t.layers.len());
    t.layers.insert(row, Arc::new(Layer { guide, ..Layer::new(name) }));
    row
}

fn break_into_frames(t: &mut Timeline, rate: Rate, media: &[Arc<Media>], ids: &[Id]) -> Result<Vec<Id>, Refused> {
    let mut made = Vec::new();
    for layer in &mut t.layers {
        let breaks = |i: &Item| ids.contains(&i.id) && (i.title().is_some() || (i.clip().is_some() && i.motion().is_some()));
        if !layer.items.iter().any(breaks) {
            continue;
        }
        for item in Arc::make_mut(layer).items.iter_mut().filter(|i| breaks(i)) {
            if let Kind::Title(title) = &item.kind {
                let motion = &title.motion;
                let (drawing, tween) = if motion.keys.len() > 1 {
                    (title.drawing().clone(), Some(motion.clone()))
                } else {
                    (Arc::new(title.drawing().transformed(&motion.matrix_at(Tick::ZERO))), None)
                };
                (item.kind, item.tween) = (Kind::Cel(drawing), tween);
                made.push(item.id);
                continue;
            }
            let (Some(c), Some(motion)) = (item.clip(), item.motion()) else { continue };
            let Some(m) = media.iter().find(|m| m.id == c.media) else { continue };
            let start = rate.round_up(item.start);
            let still = |t: Tick| {
                let at = m.inside_picture(c.media_time(t - item.start));
                Arc::new(Drawing::of_still(Still { media: m.id, at, size: m.size, place: motion.matrix_at(t - item.start) }))
            };
            let holds_still = m.kind == MediaKind::Image && motion.keys.len() == 1;
            let frames = if holds_still { 1 } else { rate.count(item.end() - start) };
            if start >= item.end() {
                return Err(Refused("That clip is too short to have a frame in it."));
            }
            let kind = if frames == 1 {
                Kind::Cel(still(start))
            } else {
                let cel = |n| {
                    let at = rate.frames(n);
                    // The last one can be cut short, if the clip ends between frames.
                    Cel { at, len: rate.frame().min(item.end() - start - at), drawing: still(start + at) }
                };
                Kind::Group((0..frames).map(cel).collect())
            };
            let effects = item.effects.iter().map(|e| e.part(start - item.start, item.len, item.len)).collect();
            *item = Item { link: item.link, into: item.into, effects, ..Item::new(start, item.end() - start, kind) };
            made.push(item.id);
        }
    }
    if made.is_empty() { Err(Refused("Select a video, image or title to break it apart. Sounds can only be split.")) } else { Ok(made) }
}
