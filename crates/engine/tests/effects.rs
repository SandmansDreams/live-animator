//! Effects, fades, crossfades and titles.

use engine::effects::{Dial, Mark, TransitionKind};
use engine::title::{Align, Words};
use engine::*;
use geom::{Path, Vec2};

fn rate() -> Rate {
    Rate::whole(24).unwrap()
}
fn f(n: i64) -> Tick {
    rate().frames(n)
}
fn square(x: f32) -> Shape {
    Shape::fill(Path::rect(x, 0.0, 10.0, 10.0), Paint::Color(Color([255, 0, 0, 255])))
}

/// A project with cels of `lens` frames one after another on its only layer.
struct T {
    e: Editor,
    layer: Id,
    ids: Vec<Id>,
}

impl T {
    fn new(lens: &[i64]) -> T {
        let mut e = Editor::new(Project::new(rate(), (200, 100)));
        let layer = e.project().main.layers[0].id;
        let mut at = 0;
        for (n, len) in lens.iter().enumerate() {
            e.run(&Command::Draw { layer, frame: at, hold: *len, shapes: vec![square(n as f32 * 20.0)] }).unwrap();
            at += len;
        }
        let ids = e.project().main.layers[0].items.iter().map(|i| i.id).collect();
        T { e, layer, ids }
    }
    fn run(&mut self, c: Command) -> Vec<Id> {
        self.e.run(&c).unwrap().items
    }
    fn add(&mut self, on: Target, what: What) -> Id {
        self.run(Command::AddEffect { on: vec![on], what });
        self.e.project().effects(on).unwrap().last().unwrap().id
    }
    fn set(&mut self, on: Target, effect: Id, key: &str, value: f32, frame: i64) {
        self.run(Command::SetKnob { on, effect, to: vec![(key.into(), value)], frame });
    }
    fn at(&self, frame: i64) -> Picture {
        evaluate(self.e.project(), f(frame))
    }
    fn items(&self) -> &[Item] {
        &self.e.project().main.layers[0].items
    }
}

#[test]
fn effects_nest_the_way_things_do() {
    let mut t = T::new(&[10]);
    let item = Target::Item(t.ids[0]);
    let (blur, layer) = (t.add(item, What::Blur), Target::Layer(t.layer));
    t.set(item, blur, "size", 4.0, 0);
    let fade = t.add(layer, What::Opacity);
    t.set(layer, fade, "amount", 50.0, 0);
    let size = t.add(layer, What::Position);
    t.set(layer, size, "size", 200.0, 0);
    t.set(layer, size, "x", 30.0, 0);
    t.add(Target::Timeline(None), What::Vignette);
    let p = t.at(3);
    let looks: Vec<(usize, usize, bool)> = p.groups.iter().map(|g| (g.from, g.to, g.background)).collect();
    assert_eq!(looks, [(0, 1, true), (0, 1, false), (0, 1, false)]);
    assert!(matches!(p.groups[0].look, Look::Vignette { .. }));
    assert_eq!(p.groups[1].look, Look::Fade(0.5));
    // Doubling the layer's size doubles the blur in it.
    assert_eq!(p.groups[2].look, Look::Blur { size: geom::Vec2::new(8.0, 8.0), edges: false });
    // Around the middle of the stage, then across.
    assert_eq!(p.drawings[0].at.apply(Vec2::new(100.0, 50.0)), Vec2::new(130.0, 50.0));
    assert_eq!(p.drawings[0].at.apply(Vec2::new(0.0, 0.0)), Vec2::new(-70.0, -50.0));
    // Where there's nothing to change, only the background's effects are left.
    assert_eq!(t.at(50).groups.len(), 1);
    t.run(Command::TurnEffect { on: item, effect: blur, off: true });
    assert_eq!(t.at(3).groups.len(), 2);
    t.run(Command::RemoveEffect { on: layer, effect: fade });
    assert_eq!(t.at(3).groups.len(), 1);
    t.e.undo();
    assert_eq!(t.at(3).groups.len(), 2);
}

#[test]
fn values_can_have_keyframes_which_stay_with_the_item() {
    let mut t = T::new(&[10, 11]);
    let on = Target::Item(t.ids[1]);
    let e = t.add(on, What::Opacity);
    let shown = |t: &T, frame: i64| match t.at(frame).groups.as_slice() {
        [] => 1.0,
        [g] => match g.look {
            Look::Fade(a) => a,
            _ => panic!(),
        },
        _ => panic!(),
    };
    t.run(Command::KeyKnob { on, effect: e, keys: vec!["amount".into()], frame: 10, set: true });
    t.set(on, e, "amount", 0.0, 20);
    assert_eq!((shown(&t, 10), shown(&t, 15), shown(&t, 20)), (1.0, 0.5, 0.0));
    // Trimming and splitting leave every frame as it was.
    t.run(Command::ResizeItem { item: t.ids[1], edge: Edge::Start, by: f(2) });
    assert!((shown(&t, 15) - 0.5).abs() < 1e-4);
    let later = t.run(Command::Split { items: vec![t.ids[1]], at: f(15) })[0];
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(near(shown(&t, 15), 0.5) && near(shown(&t, 16), 0.4) && near(shown(&t, 13), 0.7));
    t.run(Command::MoveItems { items: vec![later], by: f(10), layers: 0, insert: false });
    assert!(near(shown(&t, 26), 0.4));
    // And they keep their moments when the frame rate changes.
    t.run(Command::SetRate(Rate::whole(48).unwrap()));
    let p = evaluate(t.e.project(), Rate::whole(48).unwrap().frames(52));
    assert!(matches!(p.groups[0].look, Look::Fade(a) if near(a, 0.4)));
}

#[test]
fn effects_only_go_where_they_work() {
    let mut t = T::new(&[10]);
    let on = Target::Item(t.ids[0]);
    assert!(t.e.run(&Command::AddEffect { on: vec![on], what: What::Reverb }).is_err());
    assert!(t.e.run(&Command::AddEffect { on: vec![Target::Layer(t.layer)], what: What::Reverb }).is_ok());
    assert!(t.at(0).groups.is_empty());
    let fade = t.add(on, What::Fade);
    assert!(t.e.run(&Command::KeyKnob { on, effect: fade, keys: vec!["start".into()], frame: 0, set: true }).is_err());
    assert!(t.e.run(&Command::MoveEffect { on, effect: fade, to: 9 }).is_ok());
}

#[test]
fn fades_belong_to_the_ends() {
    let mut t = T::new(&[48]);
    let item = t.ids[0];
    t.run(Command::SetFade { item, edge: Edge::Start, len: f(12) });
    t.run(Command::SetFade { item, edge: Edge::End, len: f(24) });
    assert_eq!(t.items()[0].effects.len(), 1);
    let shown = |t: &T, n: i64| match t.at(n).groups.first().map(|g| g.look) {
        Some(Look::Fade(a)) => a,
        None => 1.0,
        _ => panic!(),
    };
    assert_eq!((shown(&t, 0), shown(&t, 6), shown(&t, 12), shown(&t, 24), shown(&t, 36)), (0.0, 0.5, 1.0, 1.0, 0.5));
    // Cut in half, neither side fades at the cut.
    t.run(Command::Split { items: vec![item], at: f(20) });
    assert_eq!((shown(&t, 6), shown(&t, 19), shown(&t, 20), shown(&t, 36)), (0.5, 1.0, 1.0, 0.5));
    t.run(Command::SetFade { item, edge: Edge::Start, len: Tick::ZERO });
    assert!(t.items()[0].effects.is_empty());
}

#[test]
fn a_crossfade_shows_both_items() {
    let mut t = T::new(&[10, 10]);
    let set = |item, n: i64| Command::SetTransition { item, len: (n > 0).then(|| f(n)) };
    assert!(t.e.run(&set(t.ids[0], 4)).is_err(), "nothing comes before it");
    t.run(set(t.ids[1], 4));
    let shown = |t: &T, n: i64| -> Vec<(Id, f32)> {
        let p = t.at(n);
        let alpha = |d: usize| {
            p.groups.iter().filter(|g| g.from <= d && d < g.to).fold(1.0, |a, g| match g.look {
                Look::Fade(x) | Look::Arrive(x) => a * x,
                _ => a,
            })
        };
        p.drawings.iter().enumerate().map(|(n, d)| (d.item, alpha(n))).collect()
    };
    let (a, b) = (t.ids[0], t.ids[1]);
    assert_eq!(shown(&t, 7), [(a, 1.0)]);
    assert_eq!(shown(&t, 8), [(a, 0.875), (b, 0.125)]);
    assert_eq!(shown(&t, 11), [(a, 0.125), (b, 0.875)]);
    assert_eq!(shown(&t, 12), [(b, 1.0)]);
    let p = t.at(9);
    assert_eq!(p.groups[0], Group { from: 0, to: 2, look: Look::Whole, background: false });
    // It can't take longer than the items last.
    t.run(set(b, 500));
    assert_eq!((shown(&t, 4).len(), shown(&t, 5).len(), shown(&t, 14).len(), shown(&t, 15).len()), (1, 2, 2, 1));
    // Pulled apart, it's gone.
    t.run(Command::MoveItems { items: vec![b], by: f(1), layers: 0, insert: false });
    assert!(t.items()[1].into.is_none());
    t.e.undo();
    assert_eq!(t.items()[1].into, Some(Transition { what: TransitionKind::Crossfade, len: f(500) }));
    t.run(set(b, 0));
    assert_eq!(shown(&t, 9).len(), 1);
}

fn sound(name: &str, seconds: i64) -> Media {
    Media { id: Id::new(), name: name.into(), path: name.into(), kind: MediaKind::Audio, len: Tick(seconds * Tick::PER_SECOND), size: (0, 0), rate: None, sounds: 1 }
}

#[test]
fn sounds_go_through_what_they_are_in() {
    let mut e = Editor::new(Project::new(rate(), (200, 100)));
    let layer = e.project().main.layers[0].id;
    let s = |n: f64| Tick::from_seconds(n);
    let m = sound("a", 4);
    // Two pieces of the same sound, with something left over at the ends that meet.
    let place = |media: Vec<Media>, at, skip| Command::PlaceMedia { media, layer, at, skip, onto: Onto::Overwrite };
    let a = e.run(&place(vec![m.clone()], s(0.0), s(0.0))).unwrap().items[0];
    e.run(&Command::ResizeItem { item: a, edge: Edge::End, by: s(-1.0) }).unwrap();
    let b = e.run(&place(vec![m], s(3.0), s(0.1))).unwrap().items[0];
    e.run(&Command::SetTransition { item: b, len: Some(s(1.0)) }).unwrap();
    e.run(&Command::AddEffect { on: vec![Target::Layer(layer)], what: What::Reverb }).unwrap();
    e.run(&Command::AddEffect { on: vec![Target::Item(a)], what: What::Pan }).unwrap();
    let h = heard(e.project(), None, s(2.95), s(3.05));
    assert_eq!((h.sounds.len(), h.buses.len()), (2, 3));
    assert_eq!((h.buses[0].into, h.buses[1].into, h.buses[2].into), (None, Some(0), Some(0)));
    let span = |n: usize| (h.sounds[n].start.seconds(), h.sounds[n].end.seconds());
    // The second one only has a tenth of a second before its start.
    assert_eq!((span(0), span(1)), ((0.0, 3.5), (2.9, 6.9)));
    assert!(h.sounds[1].from.seconds().abs() < 1e-9);
    let (out, into) = (h.buses[1].crossfade(s(3.0)), h.buses[2].crossfade(s(3.0)));
    assert!((out * out + into * into - 1.0).abs() < 1e-5 && (out - into).abs() < 1e-5);
    // The layer goes on after everything has ended, so its reverb can ring out.
    let h = heard(e.project(), None, s(20.0), s(20.1));
    assert_eq!((h.sounds.len(), h.buses.len()), (0, 1));
}

#[test]
fn a_scene_carries_its_effects_with_it() {
    let mut t = T::new(&[10]);
    let on = Target::Item(t.ids[0]);
    let e = t.add(on, What::Position);
    t.set(on, e, "x", 50.0, 0);
    let before = t.at(5).drawings[0].at;
    let i = t.run(Command::MakeScene(vec![t.ids[0]]))[0];
    assert_eq!(t.at(5).drawings[0].at.apply(Vec2::ZERO), before.apply(Vec2::ZERO));
    t.add(Target::Item(i), What::Blur);
    assert_eq!(t.at(5).groups.len(), 1);
}

#[test]
fn titles_are_drawings_made_of_letters() {
    let mut t = T::new(&[10]);
    let words = Words::new("Hi there", 40.0);
    let id = t.run(Command::PlaceTitle { layer: t.layer, frame: 5, at: Vec2::new(100.0, 50.0), words: words.clone() })[0];
    assert_eq!(t.e.project().main.layers.len(), 2, "the drawing keeps its place");
    let shown = |t: &T| t.at(20).drawings.clone();
    let area = |t: &T| scene::bounds_of(&shown(t));
    assert_eq!(shown(&t)[0].drawing.shapes().len(), 7, "one for each letter");
    let b = area(&t);
    assert!((b.center().x - 100.0).abs() < 0.1 && (b.center().y - 50.0).abs() < 0.1);
    assert!(b.height() > 20.0 && b.height() < 45.0);
    // Written differently, it stays centered, and aligned left its left side stays put.
    t.run(Command::SetTitle { item: id, words: Words { text: "Hi there, you".into(), ..words.clone() } });
    assert!((area(&t).center().x - 100.0).abs() < 2.0 && area(&t).width() > b.width() * 1.3);
    let left = Words { align: Align::Left, ..words.clone() };
    t.run(Command::SetTitle { item: id, words: left.clone() });
    let x = area(&t).min.x;
    t.run(Command::SetTitle { item: id, words: Words { text: "Hi there\nand you".into(), bold: true, ..left } });
    assert!((area(&t).min.x - x).abs() < 2.0);
    // It can be drawn on once it's broken apart, and looks the same.
    let b = area(&t);
    t.run(Command::BreakIntoFrames(vec![id]));
    assert!(matches!(t.e.project().main.layers[0].items[0].kind, Kind::Cel(_)));
    assert!((area(&t).min.x - b.min.x).abs() < 0.01 && (area(&t).max.y - b.max.y).abs() < 0.01);
    assert!(!title::font_names().is_empty());
}

#[test]
fn effects_and_titles_survive_saving() {
    let dir = std::env::temp_dir().join(format!("live-animator-effects-{}", Id::new().0));
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = T::new(&[10, 10]);
    t.run(Command::SetTransition { item: t.ids[1], len: Some(f(4)) });
    for on in [Target::Item(t.ids[0]), Target::Layer(t.layer), Target::Timeline(None)] {
        let e = t.add(on, What::Glow);
        t.run(Command::KeyKnob { on, effect: e, keys: vec!["size".into()], frame: 2, set: true });
        t.set(on, e, "size", 90.0, 6);
    }
    t.run(Command::PlaceTitle { layer: t.layer, frame: 0, at: Vec2::new(50.0, 50.0), words: Words::new("Saved", 30.0) });
    let path = dir.join("Effects.live");
    file::save(t.e.project(), &path).unwrap();
    let p = file::open(&path).unwrap();
    assert_eq!(p.main, t.e.project().main);
    let marks = vec![Mark { at: f(2), value: 40.0, ease: Ease::Even }, Mark { at: f(6), value: 90.0, ease: Ease::Even }];
    assert_eq!(p.main.effects[0].dials["size"], Dial::Moving(marks));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn drawings_can_be_added_around_groups() {
    let mut t = T::new(&[10, 10]);
    t.run(Command::SetTransition { item: t.ids[1], len: Some(f(4)) });
    t.add(Target::Timeline(None), What::Grain);
    let ends = |p: &Picture| p.groups.iter().map(|g| (g.from, g.to)).collect::<Vec<_>>();
    let p = t.at(10);
    assert_eq!(ends(&p), [(0, 2), (0, 2), (0, 1), (1, 2)]);
    let extra = || vec![Placed::new(p.drawings[0].drawing.clone(), geom::Affine::IDENTITY, Id(5))];
    let with = |n: usize, join: bool| {
        let mut p = p.clone();
        p.insert(n, extra(), join);
        ends(&p)
    };
    assert_eq!(with(0, false), [(0, 3), (1, 3), (1, 2), (2, 3)]);
    assert_eq!(with(2, false), [(0, 3), (0, 2), (0, 1), (1, 2)]);
    assert_eq!(with(2, true), [(0, 3), (0, 3), (0, 1), (1, 3)]);
    let mut q = p.clone();
    q.retain(|d| d.item != t.ids[0]);
    assert_eq!(ends(&q), [(0, 1), (0, 1), (0, 1)]);
}

#[test]
fn tints_mix_a_color_in_and_can_change_over_time() {
    let mut t = T::new(&[24]);
    let on = Target::Item(t.ids[0]);
    let e = t.add(on, What::Tint);
    let color = |t: &mut T, c: [f32; 3], frame| {
        let to = ["red", "green", "blue"].iter().zip(c).map(|(k, v)| ((*k).to_owned(), v)).collect();
        t.run(Command::SetKnob { on, effect: e, to, frame });
    };
    let looks = |t: &T, frame| match t.at(frame).groups.as_slice() {
        [Group { look: Look::Tone(tone), .. }] => Some(tone.on(Color([255, 0, 0, 77]))),
        [] => None,
        more => panic!("{more:?}"),
    };
    // A new one shows straight away.
    assert_ne!(looks(&t, 0), Some(Color([255, 0, 0, 77])));
    t.set(on, e, "amount", 100.0, 0);
    let keys = || ["red", "green", "blue"].map(str::to_owned).to_vec();
    color(&mut t, [0.0, 0.0, 200.0], 0);
    t.run(Command::KeyKnob { on, effect: e, keys: keys(), frame: 0, set: true });
    color(&mut t, [200.0, 100.0, 0.0], 20);
    // All three keyframes are one step to undo.
    assert_eq!(looks(&t, 10), Some(Color([100, 50, 100, 77])));
    t.e.undo();
    assert_eq!(looks(&t, 10), Some(Color([0, 0, 200, 77])));
    t.set(on, e, "amount", 0.0, 0);
    assert_eq!(looks(&t, 10), None);

    let mut t = T::new(&[24]);
    let on = Target::Item(t.ids[0]);
    let e = t.add(on, What::Channels);
    assert!(t.at(0).groups.is_empty());
    t.set(on, e, "red", -100.0, 0);
    t.set(on, e, "more_red", 255.0, 0);
    t.set(on, e, "more_blue", 51.0, 0);
    let p = t.at(0);
    let Look::Tone(tone) = p.groups[0].look else { panic!() };
    assert_eq!(tone.on(Color([200, 10, 0, 255])), Color([55, 10, 51, 255]));
}

#[test]
fn shadows_glows_and_bevels() {
    let mut t = T::new(&[24]);
    let on = Target::Item(t.ids[0]);
    let e = t.add(on, What::Shadow);
    let Look::Shadow { color, size, by, inside: false, rest: Rest::Shown, .. } = t.at(0).groups[0].look else { panic!() };
    assert_eq!((color, size), (Color([0, 0, 0, 128]), geom::Vec2::new(12.0, 12.0)));
    assert!(by.x > 0.0 && (by.x - by.y).abs() < 1e-3, "down and to the right");
    t.set(on, e, "tall", 0.0, 0);
    t.set(on, e, "angle", 180.0, 0);
    t.set(on, e, "alone", 1.0, 0);
    let Look::Shadow { size, by, rest: Rest::Hidden, .. } = t.at(0).groups[0].look else { panic!() };
    assert!(size == geom::Vec2::new(12.0, 0.0) && by.distance(geom::Vec2::new(-12.0, 0.0)) < 1e-3);
    // Without any color it does nothing, unless what it's on is hidden.
    t.set(on, e, "opacity", 0.0, 0);
    assert_eq!(t.at(0).groups.len(), 1);
    t.set(on, e, "alone", 0.0, 0);
    assert!(t.at(0).groups.is_empty());

    for (what, inside) in [(What::InnerShade, true), (What::ColoredGlow, false)] {
        t.add(on, what);
        let look = t.at(0).groups[0].look;
        assert!(matches!(look, Look::Shadow { inside: i, .. } if i == inside), "{look:?}");
    }
    t.add(on, What::Bevel);
    assert!(matches!(t.at(0).groups[0].look, Look::Bevel { inside: true, outside: false, .. }));
    // The whole film has no edges to put one on, but a scene does.
    for what in [What::Shadow, What::InnerShade, What::ColoredGlow, What::Bevel] {
        assert!(!t.e.project().takes(Target::Timeline(None), what) && t.e.project().takes(Target::Timeline(Some(Id(1))), what));
    }
}
