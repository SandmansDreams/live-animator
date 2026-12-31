//! Turns where something is on every frame into as few keyframes as say the same.

use crate::filters::{go_on, value};
use engine::effects::{Dial, Mark};
use engine::{Ease, Effect, Key, Motion, Place, Rate, Tick, Tone, What};
use geom::{Affine, Vec2, lerp};

/// Where something is on one frame.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// Frames since it appeared.
    pub at: i64,
    pub m: Affine,
    /// 1 is solid.
    pub alpha: f32,
    pub tone: Tone,
    /// There's a keyframe here in the file.
    pub key: bool,
    /// Stays like this until the next one.
    pub held: bool,
}

/// Something that keyframes can move between.
trait Moves: Copy {
    fn between(self, to: Self, t: f32) -> Self;
    /// Too close to tell apart.
    fn near(self, o: Self) -> bool;
}

impl Moves for f32 {
    fn between(self, to: f32, t: f32) -> f32 {
        lerp(self, to, t)
    }
    fn near(self, o: f32) -> bool {
        (self - o).abs() < 0.004
    }
}

impl Moves for Place {
    fn between(self, to: Place, t: f32) -> Place {
        Place { at: self.at.lerp(to.at, t), scale: self.scale.lerp(to.scale, t), turn: lerp(self.turn, to.turn, t), skew: lerp(self.skew, to.skew, t) }
    }
    fn near(self, o: Place) -> bool {
        self.at.distance(o.at) < 0.1 && self.scale.distance(o.scale) < 0.002 && (self.turn - o.turn).abs() < 0.1 && (self.skew - o.skew).abs() < 0.1
    }
}

impl Moves for Tone {
    fn between(self, to: Tone, t: f32) -> Tone {
        let mix = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|n| lerp(a[n], b[n], t));
        Tone { times: mix(self.times, to.times), plus: mix(self.plus, to.plus) }
    }
    fn near(self, o: Tone) -> bool {
        self.times.iter().chain(&self.plus).zip(o.times.iter().chain(&o.plus)).all(|(a, b)| a.near(*b))
    }
}

/// Which samples need a keyframe, and how each moves on to the next.
fn keys<T: Moves>(samples: &[Sample], values: &[T]) -> Vec<(usize, Ease)> {
    let mut keys = Vec::new();
    let mut n = 0;
    while n + 1 < values.len() {
        if samples[n].held {
            keys.push((n, Ease::Jump));
            n += 1;
            continue;
        }
        let end = (n + 1..values.len()).find(|k| samples[*k].key || *k + 1 == values.len()).unwrap_or(n + 1);
        between(samples, values, n, end, &mut keys);
        n = end;
    }
    keys.push((n, Ease::Even));
    // Keyframes that change nothing are left out.
    let mut kept: Vec<(usize, Ease)> = Vec::new();
    for (k, &(n, ease)) in keys.iter().enumerate() {
        let still = kept.last().is_some_and(|(before, _)| values[*before].near(values[n]));
        let stays = |ease: Ease, next: Option<&(usize, Ease)>| ease == Ease::Jump || next.is_none_or(|(next, _)| values[*next].near(values[n]));
        let quiet = kept.last().is_some_and(|(_, before)| stays(*before, Some(&(n, ease)))) && stays(ease, keys.get(k + 1));
        if !(still && quiet) {
            kept.push((n, ease));
        }
    }
    kept
}

/// The keyframes from one of the file's own up to the next.
fn between<T: Moves>(samples: &[Sample], values: &[T], from: usize, to: usize, keys: &mut Vec<(usize, Ease)>) {
    let fits = |a: usize, b: usize, ease: Ease| {
        let len = (samples[b].at - samples[a].at).max(1) as f32;
        (a + 1..b).all(|n| values[a].between(values[b], ease.apply((samples[n].at - samples[a].at) as f32 / len)).near(values[n]))
    };
    if let Some(ease) = [Ease::Even, Ease::SpeedUp, Ease::SlowDown, Ease::Both].into_iter().find(|e| fits(from, to, *e)) {
        return keys.push((from, ease));
    }
    // It moves in a way of its own, so it takes as many straight pieces as it needs.
    let mut at = from;
    while at < to {
        let mut end = at + 1;
        while end < to && fits(at, end + 1, Ease::Even) {
            end += 1;
        }
        keys.push((at, Ease::Even));
        at = end;
    }
}

pub fn motion(samples: &[Sample], pivot: Vec2, rate: Rate) -> Motion {
    let mut places: Vec<Place> = samples.iter().map(|s| Place::of(&s.m, pivot)).collect();
    // The short way round, from one frame to the next.
    for n in 1..places.len() {
        let before = places[n - 1].turn;
        places[n].turn = before + (places[n].turn - before + 180.0).rem_euclid(360.0) - 180.0;
    }
    let keys = keys(samples, &places).into_iter().map(|(n, ease)| Key { at: rate.frames(samples[n].at), place: places[n], ease, bend: None });
    Motion { pivot, keys: keys.collect() }
}

/// How see-through it is, if it ever is.
pub fn opacity(samples: &[Sample], rate: Rate) -> Option<Effect> {
    if samples.iter().all(|s| s.alpha > 0.996) {
        return None;
    }
    let values: Vec<f32> = samples.iter().map(|s| s.alpha).collect();
    let mut effect = Effect::new(What::Opacity);
    effect.dials.insert("amount".into(), dial(samples, &keys(samples, &values), rate, |n| values[n] * 100.0));
    Some(effect)
}

/// Reads one of an effect's values from a tone.
type Part<'a> = &'a dyn Fn(&Tone) -> f32;

/// What's done to its colors, if anything ever is.
pub fn tone(samples: &[Sample], rate: Rate) -> Option<Effect> {
    let values: Vec<Tone> = samples.iter().map(|s| s.tone).collect();
    if values.iter().all(|v| v.near(Tone::SAME)) {
        return None;
    }
    let keys = keys(samples, &values);
    let set = |what: What, dials: &[(&str, Part)]| {
        let mut effect = Effect::new(what);
        for (key, value) in dials {
            effect.dials.insert((*key).into(), dial(samples, &keys, rate, |n| value(&values[n])));
        }
        Some(effect)
    };
    // One color coming and going is a tint. With none of it mixed in, the color doesn't matter.
    let tints: Option<Vec<([f32; 3], f32)>> = values.iter().map(Tone::as_tint).collect();
    if let Some(tints) = tints
        && let Some((color, _)) = tints.iter().max_by(|a, b| a.1.total_cmp(&b.1))
        && tints.iter().all(|(c, amount)| c.iter().zip(color).all(|(a, b)| (a - b).abs() * amount < 0.004))
    {
        let amount = |t: &Tone| t.as_tint().map_or(0.0, |t| t.1) * 100.0;
        return set(What::Tint, &[("red", &|_| color[0] * 255.0), ("green", &|_| color[1] * 255.0), ("blue", &|_| color[2] * 255.0), ("amount", &amount)]);
    }
    set(
        What::Channels,
        &[
            ("red", &|t| t.times[0] * 100.0),
            ("green", &|t| t.times[1] * 100.0),
            ("blue", &|t| t.times[2] * 100.0),
            ("more_red", &|t| t.plus[0] * 255.0),
            ("more_green", &|t| t.plus[1] * 255.0),
            ("more_blue", &|t| t.plus[2] * 255.0),
        ],
    )
}

/// The effects that filters turned into, with keyframes for whatever changes. There's a list of them
/// for each sample.
pub fn filters(samples: &[Sample], mut looks: Vec<Vec<Effect>>, rate: Rate) -> Vec<Effect> {
    // One that comes in during a tween isn't there yet at the start of it, or not any more at the end.
    let Some(all) = looks.iter().max_by_key(|l| l.len()).cloned() else { return Vec::new() };
    let whole: Vec<usize> = (0..looks.len()).filter(|n| go_on(&looks[*n], &all)).collect();
    for n in 0..looks.len() {
        if let Some(near) = whole.iter().min_by_key(|k| k.abs_diff(n)).filter(|k| **k != n) {
            looks[n] = looks[*near].clone();
        }
    }
    let mut effects = Vec::new();
    for (n, first) in all.iter().enumerate() {
        let mut effect = Effect::new(first.what);
        for knob in first.what.about().knobs {
            let set: Vec<Option<f32>> = looks.iter().map(|l| l[n].dials.contains_key(knob.key).then(|| value(&l[n], knob.key))).collect();
            // Where it isn't said, it's what it was before, or else what it's about to be.
            let Some(mut now) = set.iter().flatten().next().copied() else { continue };
            let follow = |v: &Option<f32>| {
                now = v.unwrap_or(now);
                now
            };
            let values: Vec<f32> = set.iter().map(follow).collect();
            effect.dials.insert(knob.key.into(), dial(samples, &keys(samples, &values), rate, |n| values[n]));
        }
        effects.push(effect);
    }
    effects
}

/// One of an effect's values at the keyframes, or just the one if it never changes.
fn dial(samples: &[Sample], keys: &[(usize, Ease)], rate: Rate, value: impl Fn(usize) -> f32) -> Dial {
    let marks: Vec<Mark> = keys.iter().map(|(n, ease)| Mark { at: rate.frames(samples[*n].at), value: value(*n), ease: *ease }).collect();
    if marks.iter().all(|m| m.value == marks[0].value) { Dial::Still(marks[0].value) } else { Dial::Moving(marks) }
}

/// The level of a sound at moments given in seconds, each 0 to 1.
pub fn levels(points: &[(f64, f32)], from: Tick) -> Vec<engine::Level> {
    let db = |v: f32| if v <= 0.001 { engine::Level::SILENT } else { 20.0 * v.log10() };
    points.iter().map(|(at, v)| engine::Level { at: Tick::from_seconds(*at) - from, db: db(*v) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(n: i64, m: impl Fn(f32) -> Affine) -> Vec<Sample> {
        (0..=n).map(|k| Sample { at: k, m: m(k as f32 / n as f32), alpha: 1.0, tone: Tone::SAME, key: k == 0, held: false }).collect()
    }
    fn rate() -> Rate {
        Rate::whole(24).unwrap()
    }

    #[test]
    fn ordinary_tweens_need_two_keyframes() {
        for (ease, name) in Ease::ALL.into_iter().filter(|(e, _)| *e != Ease::Jump) {
            let m = motion(&samples(20, |t| Affine::translate(ease.apply(t) * 300.0, 0.0)), Vec2::ZERO, rate());
            assert_eq!((m.keys.len(), m.keys[0].ease), (2, ease), "{name}");
        }
    }

    #[test]
    fn a_whole_turn_goes_all_the_way_round() {
        let m = motion(&samples(24, |t| Affine::rotate(t * std::f32::consts::TAU)), Vec2::ZERO, rate());
        assert_eq!(m.keys.len(), 2);
        assert!((m.keys[1].place.turn - 360.0).abs() < 0.1);
    }

    #[test]
    fn any_movement_is_followed_closely() {
        let path = |t: f32| Affine::translate((t * 9.0).sin() * 200.0, t * t * t * 100.0).mul(&Affine { m: [1.0, t, -0.3 * t, 1.0 + t, 0.0, 0.0] });
        let (all, pivot) = (samples(60, path), Vec2::new(30.0, 10.0));
        let m = motion(&all, pivot, rate());
        assert!(m.keys.len() < 60);
        for s in &all {
            let (a, b) = (m.matrix_at(rate().frames(s.at)).apply(Vec2::new(60.0, 0.0)), s.m.apply(Vec2::new(60.0, 0.0)));
            assert!(a.distance(b) < 0.5, "frame {} is out by {}", s.at, a.distance(b));
        }
    }

    #[test]
    fn things_that_stay_put_have_one_keyframe() {
        let hold = |at: i64, x: f32| Sample { at, m: Affine::translate(x, 0.0), alpha: 1.0, tone: Tone::SAME, key: true, held: true };
        assert_eq!(motion(&[hold(0, 5.0), hold(3, 5.0), hold(9, 5.0)], Vec2::ZERO, rate()).keys.len(), 1);
        let m = motion(&[hold(0, 5.0), hold(3, 80.0), hold(9, 80.0), hold(12, 5.0)], Vec2::ZERO, rate());
        assert_eq!(m.keys.iter().map(|k| (rate().frame_at(k.at), k.place.at.x)).collect::<Vec<_>>(), [(0, 5.0), (3, 80.0), (12, 5.0)]);
        assert!((m.matrix_at(rate().frames(2)).apply(Vec2::ZERO).x - 5.0).abs() < 1e-3, "it should wait, then jump");
    }

    #[test]
    fn a_filter_that_changes_gets_keyframes() {
        use crate::filters::with;
        let all = samples(10, |_| Affine::IDENTITY);
        let blur = |size: f32, wide: Option<f32>| {
            let mut e = with(What::Blur, &[("size", size)]);
            e.dials.extend(wide.map(|w| ("wide".to_owned(), Dial::Still(w))));
            e
        };
        // It isn't there on the first frame, and isn't blurred any more on the last one.
        let mut looks: Vec<Vec<Effect>> = (0..=10).map(|n| vec![blur(100.0 - n as f32 * 10.0, (n < 10).then_some(20.0))]).collect();
        looks[0].clear();
        let [e] = filters(&all, looks, rate()).try_into().unwrap();
        assert_eq!(e.dials["wide"], Dial::Still(20.0));
        assert!((e.get("size", rate().frames(5)) - 50.0).abs() < 0.1 && e.get("size", rate().frames(10)) == 0.0);
        assert!(e.marks("size").len() <= 3, "{:?}", e.marks("size"));
    }
}
