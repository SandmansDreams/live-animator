//! Effects: changes to how an item, a layer or a whole timeline looks or sounds, which leave the
//! original alone. Each kind is declared once in [`ALL`], and the interface is built from that.

use crate::project::{Id, Item, Project, Timeline};
use crate::scene::Ease;
use crate::time::{Rate, Tick};
use crate::tone::Tone;
use geom::{Affine, Vec2, lerp};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Position,
    Opacity,
    Blur,
    Color,
    Tint,
    Channels,
    Glow,
    Shadow,
    InnerShade,
    ColoredGlow,
    Bevel,
    Grain,
    Vignette,
    Fade,
    Volume,
    Pan,
    Equalizer,
    Compressor,
    Reverb,
}

/// One effect on something. Effects are applied in the order they're listed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub id: Id,
    pub what: What,
    /// Turned off, but kept with its values.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// The values that aren't the usual ones, by the key of their [`Knob`].
    #[serde(default)]
    pub dials: BTreeMap<String, Dial>,
}

/// One of an effect's values, which can change over time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Dial {
    Still(f32),
    /// Keyframes, in order. There's always at least one.
    Moving(Vec<Mark>),
}

/// A value set at a moment. Counted from the start of the item, or of the timeline for a layer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub at: Tick,
    pub value: f32,
    #[serde(default)]
    pub ease: Ease,
}

/// What can have effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Item(Id),
    Layer(Id),
    /// Everything on the main timeline, or in a scene.
    Timeline(Option<Id>),
}

/// Which side of things an effect changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Picture,
    Sound,
    Both,
}

#[derive(Debug)]
pub struct About {
    pub what: What,
    pub name: &'static str,
    pub help: &'static str,
    pub side: Side,
    pub knobs: &'static [Knob],
}

#[derive(Debug)]
pub struct Knob {
    pub key: &'static str,
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub usual: f32,
    pub unit: &'static str,
    pub kind: KnobKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnobKind {
    Number,
    /// A number that can't have keyframes.
    Fixed,
    /// 0 or 1.
    Switch,
    /// The red, green or blue of a color, from 0 to 255. They come three in a row, and are shown as
    /// one color with the name of the first.
    Mixed,
}

const fn knob(key: &'static str, name: &'static str, (min, max): (f32, f32), usual: f32, unit: &'static str) -> Knob {
    Knob { key, name, min, max, usual, unit, kind: KnobKind::Number }
}

const fn switch(key: &'static str, name: &'static str, usual: f32) -> Knob {
    Knob { key, name, min: 0.0, max: 1.0, usual, unit: "", kind: KnobKind::Switch }
}

const fn mixed(key: &'static str, name: &'static str, usual: f32) -> Knob {
    Knob { key, name, min: 0.0, max: 255.0, usual, unit: "", kind: KnobKind::Mixed }
}

/// More than 100 % makes something soft harder, and closer to its edges.
const STRENGTH: Knob = knob("strength", "Strength", (0.0, 10_000.0), 100.0, " %");
/// How much of a blur there is in each direction. One of them at 0 looks like something moving fast.
const WIDE: Knob = knob("wide", "Sideways", (0.0, 100.0), 100.0, " %");
const TALL: Knob = knob("tall", "Up and down", (0.0, 100.0), 100.0, " %");
const CUT: Knob = switch("cut", "Cut out the artwork", 0.0);

pub const ALL: &[About] = &[
    About {
        what: What::Position,
        name: "Position",
        help: "Move, resize or turn everything, around the middle of the stage.",
        side: Side::Picture,
        knobs: &[
            knob("x", "Across", (-20_000.0, 20_000.0), 0.0, " px"),
            knob("y", "Down", (-20_000.0, 20_000.0), 0.0, " px"),
            knob("size", "Size", (1.0, 2_000.0), 100.0, " %"),
            knob("turn", "Rotation", (-3_600.0, 3_600.0), 0.0, "°"),
        ],
    },
    About {
        what: What::Opacity,
        name: "Opacity",
        help: "Make it see-through.",
        side: Side::Picture,
        knobs: &[knob("amount", "Opacity", (0.0, 100.0), 100.0, " %")],
    },
    About {
        what: What::Fade,
        name: "Fade",
        help: "Come in and go out gradually, picture and sound.",
        side: Side::Both,
        knobs: &[
            Knob { key: "start", name: "Fade in", min: 0.0, max: 60.0, usual: 0.5, unit: " s", kind: KnobKind::Fixed },
            Knob { key: "end", name: "Fade out", min: 0.0, max: 60.0, usual: 0.5, unit: " s", kind: KnobKind::Fixed },
        ],
    },
    About {
        what: What::Blur,
        name: "Blur",
        help: "Soften the picture.",
        side: Side::Picture,
        knobs: &[
            knob("size", "Size", (0.0, 500.0), 10.0, " px"),
            WIDE,
            TALL,
            switch("edges", "Keep edges sharp", 0.0),
        ],
    },
    About {
        what: What::Color,
        name: "Color",
        help: "Change the brightness, contrast and color.",
        side: Side::Picture,
        knobs: &[
            knob("brightness", "Brightness", (-100.0, 100.0), 0.0, ""),
            knob("contrast", "Contrast", (-100.0, 100.0), 0.0, ""),
            knob("saturation", "Saturation", (-100.0, 100.0), 0.0, ""),
            knob("warmth", "Warmth", (-100.0, 100.0), 0.0, ""),
            knob("hue", "Hue", (-180.0, 180.0), 0.0, "°"),
        ],
    },
    About {
        what: What::Tint,
        name: "Tint",
        help: "Mix a color into everything. At 100 %, it's all that color.",
        side: Side::Picture,
        knobs: &[mixed("red", "Color", 255.0), mixed("green", "Color", 128.0), mixed("blue", "Color", 0.0), knob("amount", "Amount", (0.0, 100.0), 50.0, " %")],
    },
    About {
        what: What::Channels,
        name: "Red, Green and Blue",
        help: "Change how much red, green and blue there is, each by itself.",
        side: Side::Picture,
        knobs: &[
            knob("red", "Red", (-100.0, 100.0), 100.0, " %"),
            knob("green", "Green", (-100.0, 100.0), 100.0, " %"),
            knob("blue", "Blue", (-100.0, 100.0), 100.0, " %"),
            knob("more_red", "Add red", (-255.0, 255.0), 0.0, ""),
            knob("more_green", "Add green", (-255.0, 255.0), 0.0, ""),
            knob("more_blue", "Add blue", (-255.0, 255.0), 0.0, ""),
        ],
    },
    About {
        what: What::Glow,
        name: "Glow",
        help: "Let light spill out of the brightest parts.",
        side: Side::Picture,
        knobs: &[
            knob("size", "Size", (0.0, 500.0), 40.0, " px"),
            knob("strength", "Strength", (0.0, 300.0), 80.0, " %"),
            knob("least", "Only brighter than", (0.0, 100.0), 50.0, " %"),
        ],
    },
    About {
        what: What::Shadow,
        name: "Drop Shadow",
        help: "A shadow on whatever is behind it.",
        side: Side::Picture,
        knobs: &[
            mixed("red", "Color", 0.0),
            mixed("green", "Color", 0.0),
            mixed("blue", "Color", 0.0),
            knob("opacity", "Opacity", (0.0, 100.0), 50.0, " %"),
            knob("size", "Softness", (0.0, 500.0), 12.0, " px"),
            WIDE,
            TALL,
            knob("distance", "Distance", (0.0, 2_000.0), 12.0, " px"),
            knob("angle", "Angle", (-3_600.0, 3_600.0), 45.0, "°"),
            STRENGTH,
            CUT,
            switch("alone", "Only the shadow", 0.0),
        ],
    },
    About {
        what: What::InnerShade,
        name: "Inner Shade",
        help: "Shade along the inside of its edges, for quick shading on a character.",
        side: Side::Picture,
        knobs: &[
            mixed("red", "Color", 0.0),
            mixed("green", "Color", 0.0),
            mixed("blue", "Color", 0.0),
            knob("opacity", "Opacity", (0.0, 100.0), 40.0, " %"),
            knob("size", "Softness", (0.0, 500.0), 12.0, " px"),
            WIDE,
            TALL,
            knob("distance", "Distance", (0.0, 2_000.0), 16.0, " px"),
            knob("angle", "Angle", (-3_600.0, 3_600.0), 45.0, "°"),
            STRENGTH,
            CUT,
        ],
    },
    About {
        what: What::ColoredGlow,
        name: "Colored Glow",
        help: "Light of any color around its edges, or an outline if it isn't soft.",
        side: Side::Picture,
        knobs: &[
            mixed("red", "Color", 255.0),
            mixed("green", "Color", 220.0),
            mixed("blue", "Color", 90.0),
            knob("opacity", "Opacity", (0.0, 100.0), 100.0, " %"),
            knob("size", "Size", (0.0, 500.0), 20.0, " px"),
            WIDE,
            TALL,
            Knob { usual: 200.0, ..STRENGTH },
            switch("inside", "Inside the edges", 0.0),
            CUT,
        ],
    },
    About {
        what: What::Bevel,
        name: "Bevel",
        help: "Make it look raised, with light on one side and shade on the other.",
        side: Side::Picture,
        knobs: &[
            mixed("red", "Light", 255.0),
            mixed("green", "Light", 255.0),
            mixed("blue", "Light", 255.0),
            knob("opacity", "Light opacity", (0.0, 100.0), 70.0, " %"),
            mixed("dark_red", "Shade", 0.0),
            mixed("dark_green", "Shade", 0.0),
            mixed("dark_blue", "Shade", 0.0),
            knob("dark_opacity", "Shade opacity", (0.0, 100.0), 50.0, " %"),
            knob("size", "Softness", (0.0, 500.0), 8.0, " px"),
            WIDE,
            TALL,
            knob("distance", "Distance", (0.0, 2_000.0), 6.0, " px"),
            knob("angle", "Angle", (-3_600.0, 3_600.0), 45.0, "°"),
            STRENGTH,
            switch("inside", "Inside the edges", 1.0),
            switch("outside", "Outside the edges", 0.0),
            CUT,
        ],
    },
    About {
        what: What::Grain,
        name: "Grain",
        help: "Add moving specks, like film.",
        side: Side::Picture,
        knobs: &[knob("strength", "Strength", (0.0, 100.0), 25.0, " %"), knob("size", "Size", (1.0, 20.0), 2.0, " px")],
    },
    About {
        what: What::Vignette,
        name: "Vignette",
        help: "Darken the corners of the stage.",
        side: Side::Picture,
        knobs: &[
            knob("strength", "Strength", (0.0, 100.0), 60.0, " %"),
            knob("size", "Clear middle", (0.0, 100.0), 40.0, " %"),
            knob("softness", "Softness", (1.0, 100.0), 60.0, " %"),
        ],
    },
    About {
        what: What::Volume,
        name: "Volume",
        help: "Make it louder or quieter.",
        side: Side::Sound,
        knobs: &[knob("level", "Volume", (-60.0, 24.0), 0.0, " dB")],
    },
    About {
        what: What::Pan,
        name: "Pan",
        help: "Move the sound to the left or right.",
        side: Side::Sound,
        knobs: &[knob("place", "Left to right", (-100.0, 100.0), 0.0, "")],
    },
    About {
        what: What::Equalizer,
        name: "Equalizer",
        help: "Make low, middle or high sounds louder or quieter.",
        side: Side::Sound,
        knobs: &[knob("low", "Low", (-24.0, 24.0), 0.0, " dB"), knob("mid", "Middle", (-24.0, 24.0), 0.0, " dB"), knob("high", "High", (-24.0, 24.0), 0.0, " dB")],
    },
    About {
        what: What::Compressor,
        name: "Compressor",
        help: "Even out the volume, by turning down the loudest parts.",
        side: Side::Sound,
        knobs: &[
            knob("threshold", "Louder than", (-60.0, 0.0), -20.0, " dB"),
            knob("ratio", "Ratio", (1.0, 20.0), 4.0, " : 1"),
            knob("attack", "Attack", (0.1, 300.0), 10.0, " ms"),
            knob("release", "Release", (5.0, 3_000.0), 100.0, " ms"),
            knob("makeup", "Turn it all up", (0.0, 24.0), 0.0, " dB"),
        ],
    },
    About {
        what: What::Reverb,
        name: "Reverb",
        help: "Make it sound like it's in a room. On a layer, it carries on after each sound ends.",
        side: Side::Sound,
        knobs: &[
            knob("strength", "Strength", (0.0, 100.0), 25.0, " %"),
            knob("length", "Length", (0.1, 20.0), 2.0, " s"),
            knob("room", "Room size", (0.0, 100.0), 50.0, " %"),
        ],
    },
];

impl What {
    pub fn about(self) -> &'static About {
        // Every kind is in the list, which a test checks.
        ALL.iter().find(|a| a.what == self).unwrap_or(&ALL[0])
    }
}

impl What {
    /// Whether it's only about the edges of something.
    pub fn needs_edges(self) -> bool {
        matches!(self, What::Shadow | What::InnerShade | What::ColoredGlow | What::Bevel)
    }
}

impl Knob {
    pub(crate) fn fit(&self, v: f32) -> f32 {
        if v.is_finite() { v.clamp(self.min, self.max) } else { self.usual }
    }
}

impl About {
    pub fn knob(&self, key: &str) -> Option<&'static Knob> {
        self.knobs.iter().find(|k| k.key == key)
    }
}

impl Dial {
    pub fn at(&self, t: Tick) -> f32 {
        let marks = match self {
            Dial::Still(v) => return *v,
            Dial::Moving(marks) => marks,
        };
        let after = marks.partition_point(|m| m.at <= t);
        match (after.checked_sub(1).and_then(|n| marks.get(n)), marks.get(after)) {
            (Some(a), Some(b)) => {
                let passed = (t - a.at).0 as f64 / (b.at - a.at).0.max(1) as f64;
                lerp(a.value, b.value, a.ease.apply(passed as f32))
            }
            (Some(m), None) | (None, Some(m)) => m.value,
            (None, None) => 0.0,
        }
    }
    pub fn marks(&self) -> &[Mark] {
        if let Dial::Moving(marks) = self { marks } else { &[] }
    }
}

impl Effect {
    pub fn new(what: What) -> Effect {
        Effect { id: Id::new(), what, off: false, dials: BTreeMap::new() }
    }

    /// One of its values at a moment.
    pub fn get(&self, key: &str, t: Tick) -> f32 {
        let Some(knob) = self.what.about().knob(key) else { return 0.0 };
        self.dials.get(key).map_or(knob.usual, |d| knob.fit(d.at(t)))
    }

    /// The keyframes of one of its values.
    pub fn marks(&self, key: &str) -> &[Mark] {
        self.dials.get(key).map_or(&[], Dial::marks)
    }

    /// Sets a value. One with keyframes gets another at `t`, or the one on that frame changes.
    pub(crate) fn set(&mut self, key: &str, value: f32, t: Tick, same: impl Fn(Tick) -> bool) {
        let Some(knob) = self.what.about().knob(key) else { return };
        let value = knob.fit(value);
        match self.dials.get_mut(key) {
            Some(Dial::Moving(marks)) => put_mark(marks, t, value, same),
            _ => drop(self.dials.insert(key.to_owned(), Dial::Still(value))),
        }
    }

    /// Adds a keyframe that changes nothing, or takes away the one on this frame.
    pub(crate) fn mark(&mut self, key: &str, on: bool, t: Tick, same: impl Fn(Tick) -> bool) {
        let now = self.get(key, t);
        let dial = self.dials.entry(key.to_owned()).or_insert(Dial::Still(now));
        if on {
            match dial {
                Dial::Still(_) => *dial = Dial::Moving(vec![Mark { at: t, value: now, ease: Ease::Even }]),
                Dial::Moving(marks) => put_mark(marks, t, now, same),
            }
        } else if let Dial::Moving(marks) = dial {
            marks.retain(|m| !same(m.at));
            if marks.is_empty() {
                *dial = Dial::Still(now);
            }
        }
    }

    pub(crate) fn times(&mut self, mut change: impl FnMut(Tick) -> Tick) {
        for d in self.dials.values_mut() {
            if let Dial::Moving(marks) = d {
                marks.iter_mut().for_each(|m| m.at = change(m.at));
                marks.dedup_by_key(|m| m.at);
            }
        }
    }

    /// Everything it does takes `by` times as long.
    pub(crate) fn slow_down(&mut self, by: f64) {
        self.pace(by, |at| Tick((at.0 as f64 * by).round() as i64));
    }
    /// The same, with an exact way to work out each moment.
    pub(crate) fn pace(&mut self, by: f64, scale: impl FnMut(Tick) -> Tick) {
        self.times(scale);
        self.fade_over(by);
    }
    /// A fade takes `by` times as long. It's a length and not a moment, so [`Effect::times`]
    /// leaves it alone.
    pub(crate) fn fade_over(&mut self, by: f64) {
        if self.what == What::Fade {
            for key in ["start", "end"] {
                let over = self.get(key, Tick::ZERO);
                self.dials.insert(key.to_owned(), Dial::Still((f64::from(over) * by) as f32));
            }
        }
    }

    /// What's left of it when only `from` to `to` of an item `len` long is kept. An end that was
    /// cut off doesn't fade any more.
    pub(crate) fn part(&self, from: Tick, to: Tick, len: Tick) -> Effect {
        let mut new = self.clone();
        new.times(|at| at - from);
        if new.what == What::Fade {
            for (key, cut) in [("start", from > Tick::ZERO), ("end", to < len)] {
                if cut {
                    new.dials.insert(key.to_owned(), Dial::Still(0.0));
                }
            }
        }
        new
    }

    /// What a tint does to colors, or anything else that changes them all in the same way.
    pub fn tone(&self, t: Tick) -> Option<Tone> {
        let three = |keys: [&str; 3], of: f32| keys.map(|k| self.get(k, t) / of);
        match self.what {
            What::Tint => Some(Tone::tint(three(["red", "green", "blue"], 255.0), self.get("amount", t) / 100.0)),
            What::Channels => Some(Tone { times: three(["red", "green", "blue"], 100.0), plus: three(["more_red", "more_green", "more_blue"], 255.0) }),
            _ => None,
        }
    }

    /// How far it blurs sideways and up and down.
    pub(crate) fn softness(&self, t: Tick) -> Vec2 {
        Vec2::new(self.get("wide", t), self.get("tall", t)) * (self.get("size", t) / 100.0)
    }

    /// Whether it has anything to do with how something sounds.
    pub fn is_heard(&self) -> bool {
        !self.off && self.what.about().side != Side::Picture
    }

    /// How far through a fade it is: 0 at the ends, 1 once it's all there.
    pub fn faded(&self, t: Tick, len: Tick) -> f32 {
        let (start, end) = (f64::from(self.get("start", t)), f64::from(self.get("end", t)));
        let so_far = |t: Tick, over: f64| if over <= 0.0 { 1.0 } else { (t.seconds() / over).clamp(0.0, 1.0) };
        (so_far(t, start) * so_far(len - t, end)) as f32
    }

    /// Where the Position effect puts things.
    pub(crate) fn matrix(&self, t: Tick, stage: (u32, u32)) -> Affine {
        let middle = Vec2::new(stage.0 as f32 / 2.0, stage.1 as f32 / 2.0);
        let size = self.get("size", t) / 100.0;
        Affine::translate(middle.x + self.get("x", t), middle.y + self.get("y", t))
            .mul(&Affine::rotate(self.get("turn", t).to_radians()))
            .mul(&Affine::scale(size, size))
            .mul(&Affine::translate(-middle.x, -middle.y))
    }
}

fn put_mark(marks: &mut Vec<Mark>, t: Tick, value: f32, same: impl Fn(Tick) -> bool) {
    if let Some(m) = marks.iter_mut().find(|m| same(m.at)) {
        m.value = value;
        return;
    }
    let n = marks.partition_point(|m| m.at < t);
    let ease = n.checked_sub(1).map_or(Ease::Even, |b| marks[b].ease);
    marks.insert(n, Mark { at: t, value, ease });
}

/// How a list of effects moves things around the stage.
pub fn moved(effects: &[Effect], t: Tick, stage: (u32, u32)) -> Affine {
    let all = effects.iter().rev().filter(|e| !e.off && e.what == What::Position);
    all.fold(Affine::IDENTITY, |at, e| at.mul(&e.matrix(t, stage)))
}

impl Timeline {
    /// How the Position effects on an item, its layer and its timeline move it.
    pub fn moved_by_effects(&self, item: &Item, t: Tick, stage: (u32, u32)) -> Affine {
        let layer = self.layers.iter().find(|l| l.items.iter().any(|i| i.id == item.id));
        let outer = moved(&self.effects, t, stage).mul(&layer.map_or(Affine::IDENTITY, |l| moved(&l.effects, t, stage)));
        outer.mul(&moved(&item.effects, t - item.start, stage))
    }
}

impl Project {
    pub fn effects(&self, on: Target) -> Option<&[Effect]> {
        let timelines = || std::iter::once(&self.main).chain(self.scenes.iter().map(|s| &s.timeline));
        match on {
            Target::Item(id) => timelines().find_map(|t| t.item(id)).map(|(_, i)| i.effects.as_slice()),
            Target::Layer(id) => timelines().find_map(|t| t.layer(id)).map(|l| l.effects.as_slice()),
            Target::Timeline(which) => self.timeline(which).map(|t| t.effects.as_slice()),
        }
    }
    /// Whether an effect would do anything there. Pictures can't be heard, and sounds can't be seen.
    pub fn takes(&self, on: Target, what: What) -> bool {
        let id = match on {
            Target::Item(id) => id,
            Target::Layer(_) | Target::Timeline(Some(_)) => return true,
            // It takes in the background, so it doesn't have any edges.
            Target::Timeline(None) => return !what.needs_edges(),
        };
        self.items().find(|i| i.id == id).is_some_and(|item| match what.about().side {
            Side::Both => true,
            Side::Picture => item.sound().is_none(),
            Side::Sound => item.sound().is_some() || item.instance().is_some(),
        })
    }
    /// The moment an effect's keyframes count from.
    pub fn effects_start(&self, on: Target) -> Tick {
        let Target::Item(id) = on else { return Tick::ZERO };
        self.home(id).and_then(|w| self.timeline(w)).and_then(|t| t.item(id)).map_or(Tick::ZERO, |(_, i)| i.start)
    }
}

/// Whether a keyframe counted from `start` is on a frame.
pub fn on_frame(rate: Rate, start: Tick, frame: i64) -> impl Fn(Tick) -> bool {
    move |at| rate.frame_at(start + at) == frame
}

// ----- transitions --------------------------------------------------------------------------------

/// How one item turns into the next on its layer. It belongs to the later one, and does nothing
/// unless the two touch. Both carry on for half of it past the place where they meet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub what: TransitionKind,
    pub len: Tick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    Crossfade,
}

/// How far to each side of the place where two items meet their transition reaches.
pub fn reach(before: Option<&Item>, after: &Item) -> Tick {
    match (before, after.into) {
        (Some(b), Some(t)) if b.end() == after.start => Tick(t.len.min(b.len).min(after.len).max(Tick::ZERO).0 / 2),
        _ => Tick::ZERO,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_described_once() {
        use What::*;
        for w in [Position, Opacity, Blur, Color, Tint, Channels, Glow, Shadow, InnerShade, ColoredGlow, Bevel, Grain, Vignette, Fade, Volume, Pan, Equalizer, Compressor, Reverb] {
            assert_eq!(ALL.iter().filter(|a| a.what == w).count(), 1, "{w:?}");
            assert_eq!(w.about().what, w);
        }
        for k in ALL.iter().flat_map(|a| a.knobs) {
            assert!(k.min <= k.usual && k.usual <= k.max, "{}", k.name);
        }
        for a in ALL {
            assert!(a.knobs.chunk_by(|a, b| (a.kind == KnobKind::Mixed) == (b.kind == KnobKind::Mixed)).all(|c| c[0].kind != KnobKind::Mixed || c.len() == 3), "{}", a.name);
        }
    }

    #[test]
    fn values_move_between_their_keyframes() {
        let mut e = Effect::new(What::Blur);
        let t = |n: i64| Tick(n * 1000);
        let same = |n: i64| move |at: Tick| at == t(n);
        assert_eq!(e.get("size", t(3)), 10.0);
        e.set("size", 4.0, t(3), same(3));
        assert_eq!((e.get("size", t(0)), e.marks("size").len()), (4.0, 0));
        e.mark("size", true, t(0), same(0));
        e.set("size", 24.0, t(10), same(10));
        assert_eq!((e.get("size", t(5)), e.get("size", t(99)), e.marks("size").len()), (14.0, 24.0, 2));
        e.set("size", 9999.0, t(10), same(10));
        assert_eq!(e.get("size", t(10)), 500.0);
        e.mark("size", false, t(0), same(0));
        e.mark("size", false, t(10), same(10));
        assert_eq!(e.dials["size"], Dial::Still(500.0));
        // A saved value is a plain number unless it moves.
        assert_eq!(serde_json::to_string(&e.dials).unwrap(), r#"{"size":500.0}"#);
    }
}
