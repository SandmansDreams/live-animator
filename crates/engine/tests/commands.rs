use engine::project::{Kind, Paint};
use engine::*;
use std::sync::Arc;

fn rate() -> Rate {
    Rate::whole(24).unwrap()
}
fn editor() -> Editor {
    Editor::new(Project::new(rate(), (1920, 1080)))
}
fn layer(e: &Editor, n: usize) -> Id {
    e.project().main.layers[n].id
}
fn new_cel(e: &mut Editor, n: usize, frame: i64, hold: i64) -> Id {
    let layer = layer(e, n);
    e.run(&Command::NewCel { layer, frame, hold, copy: false }).unwrap().items[0]
}
/// Each item on a layer as (first frame, frames).
fn spans(p: &Project, n: usize) -> Vec<(i64, i64)> {
    p.main.layers[n].items.iter().map(|i| (p.rate.frame_at(i.start), p.rate.frame_at(i.len))).collect()
}
fn square() -> Shape {
    Shape::fill(geom::Path::rect(0.0, 0.0, 10.0, 10.0), Paint::Color(Color([255, 0, 0, 255])))
}
fn media(kind: MediaKind, seconds: f64, sounds: usize) -> Media {
    let size = if kind == MediaKind::Audio { (0, 0) } else { (320, 180) };
    let rate = (kind == MediaKind::Video).then(|| Rate::whole(30).unwrap());
    Media { id: Id::new(), name: "clip".into(), path: "clip".into(), kind, len: Tick::from_seconds(seconds), size, rate, sounds }
}
fn check(p: &Project) {
    for t in p.scenes.iter().map(|s| &s.timeline).chain([&p.main]) {
        let links: Vec<Id> = t.layers.iter().flat_map(|l| &l.items).filter_map(|i| i.link).collect();
        assert!(links.iter().all(|l| links.iter().filter(|m| *m == l).count() > 1), "something is linked to nothing");
    }
    let all = p.scenes.iter().map(|s| &s.timeline).chain([&p.main]);
    for s in &p.scenes {
        assert!(!s.timeline.layers.is_empty(), "a scene has no layers");
        for l in &s.timeline.layers {
            assert!(l.items.iter().filter_map(Item::instance).all(|i| !p.is_inside(s.id, i.scene)), "a scene is inside itself");
        }
    }
    for l in all.flat_map(|t| &t.layers) {
        let mut free = Tick::ZERO;
        for i in &l.items {
            assert!(i.start >= free, "items overlap or are out of order: {:?}", spans(p, 0));
            assert!(i.len > Tick::ZERO, "an item has no length");
            assert!(i.clip().is_some() || p.rate.on_grid(i.start), "a drawing starts off the grid");
            free = i.end();
            if let Some(c) = i.clip() {
                let m = p.media(c.media).expect("a clip of missing media");
                // Rounding a stretched clip can be out by a few ticks, which is under a microsecond.
                let reach = c.media_time(i.len);
                assert!(c.from >= Tick::ZERO && (m.kind == MediaKind::Image || reach.0 <= m.len.0 + 1000), "a clip plays more than there is: {} of {}", reach.0, m.len.0);
                assert!(c.speed.is_finite() && c.speed > 0.0);
            }
            if let Some(m) = i.motion() {
                assert!(!m.keys.is_empty() && m.keys.is_sorted_by(|a, b| a.at < b.at), "keyframes are missing or out of order");
                assert!(m.keys.iter().all(|k| k.place.is_finite()));
            }
            if let Kind::Instance(i) = &i.kind {
                assert!(p.scene(i.scene).is_some(), "an instance of a missing scene");
                assert!(i.motion.keys.iter().all(|k| p.rate.on_grid(k.at)), "a keyframe is off the grid");
            }
            if let Kind::Group(cels) = &i.kind {
                let mut at = Tick::ZERO;
                assert!(!cels.is_empty(), "an empty group");
                for (n, c) in cels.iter().enumerate() {
                    assert!(c.at >= at && c.len > Tick::ZERO, "cels in a group overlap or vanish");
                    // Only the last can be cut short, by a clip over the group's end.
                    assert!(p.rate.on_grid(c.at) && (p.rate.on_grid(c.len) || n + 1 == cels.len() || c.at + c.len < cels[n + 1].at));
                    at = c.at + c.len;
                }
                assert_eq!((cels[0].at, at), (Tick::ZERO, i.len), "a group doesn't fit its cels");
            }
        }
    }
}

#[test]
fn every_common_rate_is_exact() {
    for r in Rate::COMMON {
        let (n, d): (u32, u32) = r.into();
        assert_eq!(Rate::new(n, d), Some(r));
        for f in [0, 1, 1000, 1_000_000] {
            assert_eq!(r.frame_at(r.frames(f)), f);
            assert_eq!(r.frame_at(Tick(r.frames(f + 1).0 - 1)), f);
        }
    }
    assert_eq!(Rate::new(0, 1), None);
    assert_eq!((Rate::whole(0), Rate::whole(241), Rate::new(1, 2)), (None, None, None));
    let day = Rate::whole(11).unwrap().frames(11 * 86_400).seconds();
    assert!((day - 86_400.0).abs() < 1e-4, "a day at 11 fps came out as {day}");
}

#[test]
fn new_cels_follow_the_playhead() {
    let mut e = editor();
    let l = layer(&e, 0);
    let mut at = 0;
    for _ in 0..3 {
        at = e.run(&Command::NewCel { layer: l, frame: at, hold: 2, copy: false }).unwrap().frame.unwrap();
    }
    assert_eq!(spans(e.project(), 0), [(0, 2), (2, 2), (4, 2)]);
    assert_eq!(at, 4);
    // Partway through a hold, it takes the rest.
    new_cel(&mut e, 0, 5, 9);
    assert_eq!(spans(e.project(), 0), [(0, 2), (2, 2), (4, 1), (5, 1)]);
    // On a first frame with a neighbor, the neighbor makes way.
    new_cel(&mut e, 0, 0, 1);
    assert_eq!(spans(e.project(), 0), [(0, 2), (2, 1), (3, 2), (5, 1), (6, 1)]);
}

#[test]
fn moving_overwrites_or_inserts() {
    let mut e = editor();
    new_cel(&mut e, 0, 0, 10);
    let b = new_cel(&mut e, 0, 20, 4);
    let over = Command::MoveItems { items: vec![b], by: rate().frames(-17), layers: 0, insert: false }.apply(e.project()).unwrap().project;
    assert_eq!(spans(&over, 0), [(0, 3), (3, 4), (7, 3)]);
    let ins = Command::MoveItems { items: vec![b], by: rate().frames(-17), layers: 0, insert: true }.apply(e.project()).unwrap().project;
    assert_eq!(spans(&ins, 0), [(0, 3), (3, 4), (7, 7)]);
    let ids: std::collections::HashSet<_> = over.main.layers[0].items.iter().map(|i| i.id).collect();
    assert_eq!(ids.len(), 3, "both halves of a split cel kept the same id");
    // It can't leave the timeline.
    let start = Command::MoveItems { items: vec![b], by: rate().frames(-500), layers: 9, insert: false }.apply(e.project()).unwrap().project;
    assert_eq!(spans(&start, 0), [(0, 4), (4, 6)]);
}

#[test]
fn holds_change_from_either_edge() {
    let mut e = editor();
    let a = new_cel(&mut e, 0, 5, 5);
    e.run(&Command::ResizeItem { item: a, edge: Edge::End, by: rate().frames(3) }).unwrap();
    e.run(&Command::ResizeItem { item: a, edge: Edge::Start, by: rate().frames(-2) }).unwrap();
    assert_eq!(spans(e.project(), 0), [(3, 10)]);
    e.run(&Command::ResizeItem { item: a, edge: Edge::End, by: rate().frames(-99) }).unwrap();
    assert_eq!(spans(e.project(), 0), [(3, 1)]);
    e.run(&Command::ResizeItem { item: a, edge: Edge::Start, by: rate().frames(-99) }).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 4)]);
}

#[test]
fn grouping_and_ungrouping_give_back_the_same_cels() {
    let mut e = editor();
    let ids: Vec<Id> = [(0, 2), (2, 3), (8, 1)].map(|(f, h)| new_cel(&mut e, 0, f, h)).into();
    let g = e.run(&Command::Group(ids.clone())).unwrap().items;
    assert_eq!(spans(e.project(), 0), [(0, 9)]);
    e.run(&Command::MoveItems { items: g.clone(), by: rate().frames(4), layers: 0, insert: false }).unwrap();
    e.run(&Command::Ungroup(g)).unwrap();
    assert_eq!(spans(e.project(), 0), [(4, 2), (6, 3), (12, 1)]);
    // Not across something that isn't selected.
    let first = e.project().main.layers[0].items[0].id;
    let last = e.project().main.layers[0].items[2].id;
    assert!(e.run(&Command::Group(vec![first, last])).is_err());
}

#[test]
fn a_new_cel_in_a_group_makes_the_group_longer() {
    let mut e = editor();
    let ids: Vec<Id> = [(0, 1), (1, 1)].map(|(f, h)| new_cel(&mut e, 0, f, h)).into();
    new_cel(&mut e, 0, 2, 1);
    e.run(&Command::Group(ids)).unwrap();
    let l = layer(&e, 0);
    let to = e.run(&Command::NewCel { layer: l, frame: 0, hold: 2, copy: false }).unwrap().frame;
    assert_eq!(to, Some(1));
    assert_eq!(spans(e.project(), 0), [(0, 4), (4, 1)]);
    check(e.project());
}

#[test]
fn hidden_layers_are_not_in_the_picture() {
    let mut e = editor();
    let l = layer(&e, 0);
    e.run(&Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] }).unwrap();
    assert_eq!(evaluate(e.project(), Tick::ZERO).drawings.len(), 1);
    assert_eq!(evaluate(e.project(), rate().frames(1)).drawings.len(), 0);
    e.run(&Command::HideLayer { layer: l, hidden: true }).unwrap();
    assert_eq!(evaluate(e.project(), Tick::ZERO).drawings.len(), 0);
    assert!(e.run(&Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] }).is_err());
}

#[test]
fn changing_the_rate_keeps_the_moment_and_every_drawing() {
    let mut e = editor();
    new_cel(&mut e, 0, 24, 24);
    e.run(&Command::SetRate(Rate::whole(30).unwrap())).unwrap();
    assert_eq!(spans(e.project(), 0), [(30, 30)]);
    e.undo();
    for f in 0..10 {
        new_cel(&mut e, 0, f, 1);
    }
    let before = e.project().drawings().count();
    e.run(&Command::SetRate(Rate::whole(12).unwrap())).unwrap();
    assert_eq!(e.project().drawings().count(), before);
    check(e.project());
}

#[test]
fn a_change_that_alters_nothing_is_not_an_undo_step() {
    let mut e = editor();
    let l = layer(&e, 0);
    e.run(&Command::HideLayer { layer: l, hidden: false }).unwrap();
    assert_eq!(e.can_undo(), None);
    assert!(!e.unsaved());
}

fn seeds() -> std::ops::Range<u64> {
    0..std::env::var("SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(120)
}

/// Thousands of random commands: the timeline must stay valid, and undoing everything must lead
/// back to exactly where it began.
#[test]
fn random_editing_never_breaks_the_timeline() {
    let files = [media(MediaKind::Video, 1.3, 2), media(MediaKind::Audio, 0.77, 1), media(MediaKind::Image, 0.0, 0)];
    for seed in seeds() {
        let mut r = fastrand::Rng::with_seed(seed);
        let mut e = editor();
        let first = e.project().clone();
        let mut history = vec![first.clone()];
        for _ in 0..150 {
            let p = e.project().clone();
            // On the main timeline or inside any scene.
            let which = p.scenes.get(r.usize(..p.scenes.len() * 2 + 1)).map(|s| s.id);
            let t = p.timeline(which).unwrap();
            let l = t.layers[r.usize(..t.layers.len())].id;
            let all: Vec<Id> = t.layers.iter().flat_map(|l| l.items.iter().map(|i| i.id)).collect();
            let some: Vec<Id> = all.iter().copied().filter(|_| r.u8(..4) == 0).collect();
            let one = if all.is_empty() { Id(0) } else { all[r.usize(..all.len())] };
            let frame = r.i64(0..40);
            let place = Place { at: geom::Vec2::new(r.f32() * 500.0, r.f32() * 500.0), scale: geom::Vec2::new(1.5, 0.5), turn: r.f32() * 360.0, skew: r.f32() * 60.0 };
            let instances = |ids: &[Id]| -> Vec<Item> { ids.iter().filter_map(|i| t.item(*i)).map(|(_, i)| i.clone()).collect() };
            let ticks = |r: &mut fastrand::Rng| if r.bool() { p.rate.frames(r.i64(-20..20)) } else { Tick(r.i64(-Tick::PER_SECOND..Tick::PER_SECOND)) };
            let edge = if r.bool() { Edge::Start } else { Edge::End };
            let c = match r.u8(..39) {
                0 => Command::AddLayer { beside: Some(l), below: r.bool(), guide: r.bool() },
                1 if r.bool() => Command::DeleteLayer(l),
                2 => Command::MoveLayer { layer: l, to: r.usize(..5) },
                3..=5 => Command::NewCel { layer: l, frame: r.i64(0..40), hold: r.i64(1..6), copy: r.bool() },
                6 if r.u8(..4) == 0 => Command::DeleteItems(some),
                7 => Command::MoveItems { items: some, by: ticks(&mut r), layers: r.isize(-2..3), insert: r.bool() },
                8 => Command::ResizeItem { item: one, edge, by: ticks(&mut r) },
                9 => Command::Group(some),
                10 => Command::Ungroup(some),
                11 => Command::Draw { layer: l, frame: r.i64(0..40), hold: 1, shapes: vec![square()] },
                12 if !some.is_empty() => Command::MakeScene(some),
                13 if !p.scenes.is_empty() => Command::PlaceScene { scene: p.scenes[r.usize(..p.scenes.len())].id, layer: l, frame, at: place.at },
                14 | 15 => Command::AddKey { item: one, frame },
                16 => Command::SetPlaces { places: vec![(one, place)], frame },
                17 => Command::DeleteKey { item: one, frame },
                18 => Command::MoveKey { item: one, frame, to: r.i64(0..40) },
                19 => Command::SetLooping { item: one, looping: r.bool() },
                20 => Command::Paste { layer: l, frame, items: instances(&some).into_iter().map(|item| CopiedItem { down: r.usize(..3), guide: r.bool(), item }).collect() },
                21 if !p.scenes.is_empty() => Command::DeleteScene(p.scenes[r.usize(..p.scenes.len())].id),
                22 => match t.layer(l).and_then(|l| l.item_at(p.rate.frames(frame))?.drawing_at(p.rate.frames(frame)).cloned()) {
                    Some(from) if !from.is_empty() => Command::MakeSceneOf { layer: l, frame, from, shapes: vec![0] },
                    _ => continue,
                },
                23..=25 => {
                    let m = &files[r.usize(..files.len())];
                    let onto = [Onto::FreeSpace, Onto::Overwrite, Onto::Insert][r.usize(..3)];
                    Command::PlaceMedia { media: vec![m.clone()], layer: l, at: Tick(r.i64(0..2 * Tick::PER_SECOND)), skip: Tick::ZERO, onto }
                }
                26 | 27 => Command::Split { items: some, at: Tick(r.i64(0..2 * Tick::PER_SECOND)) },
                28 | 29 => Command::Stretch { item: one, edge, by: ticks(&mut r) },
                30 => Command::SetSpeed { items: some, speed: [0.5, 1.0, 2.0, 3.7][r.usize(..4)] },
                31 => Command::Link(some),
                32 => Command::Unlink(some),
                33 => Command::BreakIntoFrames(vec![one]),
                34 => Command::SetLevels { item: one, levels: vec![Level { at: ticks(&mut r), db: -6.0 }, Level { at: ticks(&mut r), db: 3.0 }] },
                35 => Command::SetRateKeepingFrames { rate: Rate::COMMON[r.usize(..9)], clips: r.bool() },
                36 => Command::SetGuide { layer: l, guide: r.bool() },
                37 => Command::RenameGroup { item: one, name: "Walk".into() },
                _ => Command::SetRate(Rate::COMMON[r.usize(..9)]),
            };
            let _ = e.run(&c);
            if std::panic::catch_unwind(|| check(e.project())).is_err() {
                panic!("seed {seed}: broken by {c:?}\nbefore: {:#?}", p.timeline(which).map(|t| t.layers.iter().map(|l| l.items.iter().map(|i| (i.id, i.start, i.len, i.link)).collect::<Vec<_>>()).collect::<Vec<_>>()));
            }
            heard(e.project(), None, Tick::ZERO, Tick(3 * Tick::PER_SECOND));
            evaluate(e.project(), e.project().rate.frames(frame));
            if !Arc::ptr_eq(&p, e.project()) {
                history.push(e.project().clone());
            }
        }
        for want in history.iter().rev() {
            assert_eq!(e.project(), want);
            e.undo();
        }
        assert_eq!(e.project(), &first);
        while e.redo() {}
        assert_eq!(e.project(), history.last().unwrap());
    }
}

#[test]
fn frame_rates_can_be_typed() {
    let read = |s: &str| s.parse::<Rate>().ok();
    for r in Rate::COMMON {
        assert_eq!(read(&r.to_string()), Some(r), "{r}");
    }
    assert_eq!((read("23.98"), read("23.976 fps"), read("24000/1001")), (Some(Rate::COMMON[1]), Some(Rate::COMMON[1]), Some(Rate::COMMON[1])));
    assert_eq!((read(" 15 "), read("12.5"), read("12,5")), (Rate::whole(15), Rate::new(25, 2), Rate::new(25, 2)));
    assert_eq!(read("12.5").unwrap().to_string(), "12.5");
    for bad in ["", "fps", "0", "-3", "999", "nan", "inf", "5/0", "fast"] {
        assert_eq!(read(bad), None, "{bad}");
    }
}

#[test]
fn uneven_rates_settle_on_normal_ones() {
    let usual = |fps: f64| Rate::new((fps * 1000.0).round() as u32, 1000).unwrap().usual().to_string();
    for (fps, want) in [(27.279, "30"), (29.6, "30"), (29.98, "29.97"), (30.004, "30"), (23.976, "23.976"), (24.3, "25"), (59.2, "60"), (48.0, "48"), (120.0, "120"), (119.2, "119.2")] {
        assert_eq!(usual(fps), want, "{fps}");
    }
}

#[test]
fn keeping_the_frames_speeds_everything_up_and_comes_back_exactly() {
    let mut e = editor();
    new_cel(&mut e, 0, 3, 5);
    let b = new_cel(&mut e, 0, 8, 2);
    let c = new_cel(&mut e, 0, 10, 1);
    e.run(&Command::Group(vec![b, c])).unwrap();
    let before = (spans(e.project(), 0), e.project().main.clone());
    // 23.976 doesn't divide evenly by 60, so any rounding would show.
    for r in [Rate::whole(12).unwrap(), Rate::whole(60).unwrap(), Rate::COMMON[1], Rate::new(70, 3).unwrap(), rate()] {
        e.run(&Command::SetRateKeepingFrames { rate: r, clips: false }).unwrap();
        assert_eq!((spans(e.project(), 0), e.project().rate), (before.0.clone(), r));
        check(e.project());
    }
    assert_eq!(e.project().main, before.1);
}

#[test]
fn layers_can_go_above_or_below() {
    let mut e = editor();
    let first = layer(&e, 0);
    e.run(&Command::AddLayer { beside: Some(first), below: true, guide: true }).unwrap();
    e.run(&Command::AddLayer { beside: Some(first), below: false, guide: false }).unwrap();
    let all: Vec<_> = e.project().main.layers.iter().map(|l| (l.name.as_str(), l.guide)).collect();
    assert_eq!(all, [("Layer 2", false), ("Layer 1", false), ("Guide 1", true)]);
}

#[test]
fn groups_keep_their_names() {
    let mut e = editor();
    let a = new_cel(&mut e, 0, 0, 4);
    let b = new_cel(&mut e, 0, 4, 4);
    assert!(e.run(&Command::RenameGroup { item: a, name: "Walk".into() }).is_err());
    let g = e.run(&Command::Group(vec![a, b])).unwrap().items[0];
    e.run(&Command::RenameGroup { item: g, name: " Walk ".into() }).unwrap();
    // Adding another cel to it doesn't lose the name.
    let c = new_cel(&mut e, 0, 8, 4);
    let g = e.run(&Command::Group(vec![g, c])).unwrap().items[0];
    assert_eq!(e.project().main.item(g).unwrap().1.name, "Walk");
    e.run(&Command::Split { items: vec![g], at: rate().frames(2) }).unwrap();
    assert!(e.project().main.layers[0].items.iter().all(|i| i.name == "Walk"));
    let path = std::env::temp_dir().join(format!("names-{}.live", Id::new().0));
    engine::file::save(e.project(), &path).unwrap();
    let read = engine::file::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(read, **e.project());
}

#[test]
fn what_was_on_a_guide_is_pasted_onto_a_new_guide() {
    let mut e = editor();
    let first = layer(&e, 0);
    let art = new_cel(&mut e, 0, 0, 4);
    e.run(&Command::AddLayer { beside: Some(first), below: true, guide: true }).unwrap();
    let guide = new_cel(&mut e, 1, 0, 4);
    let item = |id| e.project().main.item(id).unwrap().1.clone();
    let items = vec![CopiedItem { down: 0, guide: false, item: item(art) }, CopiedItem { down: 2, guide: true, item: item(guide) }];
    // Onto the bottom layer, so there's nowhere for the second one yet.
    let bottom = layer(&e, 1);
    e.run(&Command::Paste { layer: bottom, frame: 10, items }).unwrap();
    let all: Vec<_> = e.project().main.layers.iter().map(|l| (l.guide, l.items.len())).collect();
    assert_eq!(all, [(false, 1), (true, 2), (false, 0), (true, 1)]);
}
