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
    Shape { path: geom::Path::rect(0.0, 0.0, 10.0, 10.0), paint: Paint::Color(Color([255, 0, 0, 255])) }
}
fn check(p: &Project) {
    for l in &p.main.layers {
        let mut free = Tick::ZERO;
        for i in &l.items {
            assert!(i.start >= free, "items overlap or are out of order: {:?}", spans(p, 0));
            assert!(i.len >= p.rate.frame(), "an item is shorter than a frame");
            assert!(p.rate.on_grid(i.start) && p.rate.on_grid(i.len), "a cel is off the grid");
            free = i.end();
            if let Kind::Group(cels) = &i.kind {
                let mut at = Tick::ZERO;
                assert!(!cels.is_empty(), "an empty group");
                for c in cels {
                    assert!(c.at >= at && c.len >= p.rate.frame(), "cels in a group overlap or vanish");
                    assert!(p.rate.on_grid(c.at) && p.rate.on_grid(c.len));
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
    assert_eq!(Rate::whole(11), None);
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
    let over = Command::MoveItems { items: vec![b], frames: -17, layers: 0, insert: false }.apply(e.project()).unwrap().project;
    assert_eq!(spans(&over, 0), [(0, 3), (3, 4), (7, 3)]);
    let ins = Command::MoveItems { items: vec![b], frames: -17, layers: 0, insert: true }.apply(e.project()).unwrap().project;
    assert_eq!(spans(&ins, 0), [(0, 3), (3, 4), (7, 7)]);
    let ids: std::collections::HashSet<_> = over.main.layers[0].items.iter().map(|i| i.id).collect();
    assert_eq!(ids.len(), 3, "both halves of a split cel kept the same id");
    // It can't leave the timeline.
    let start = Command::MoveItems { items: vec![b], frames: -500, layers: 9, insert: false }.apply(e.project()).unwrap().project;
    assert_eq!(spans(&start, 0), [(0, 4), (4, 6)]);
}

#[test]
fn holds_change_from_either_edge() {
    let mut e = editor();
    let a = new_cel(&mut e, 0, 5, 5);
    e.run(&Command::ResizeItem { item: a, edge: Edge::End, frames: 3 }).unwrap();
    e.run(&Command::ResizeItem { item: a, edge: Edge::Start, frames: -2 }).unwrap();
    assert_eq!(spans(e.project(), 0), [(3, 10)]);
    e.run(&Command::ResizeItem { item: a, edge: Edge::End, frames: -99 }).unwrap();
    assert_eq!(spans(e.project(), 0), [(3, 1)]);
    e.run(&Command::ResizeItem { item: a, edge: Edge::Start, frames: -99 }).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 4)]);
}

#[test]
fn grouping_and_ungrouping_give_back_the_same_cels() {
    let mut e = editor();
    let ids: Vec<Id> = [(0, 2), (2, 3), (8, 1)].map(|(f, h)| new_cel(&mut e, 0, f, h)).into();
    let g = e.run(&Command::Group(ids.clone())).unwrap().items;
    assert_eq!(spans(e.project(), 0), [(0, 9)]);
    e.run(&Command::MoveItems { items: g.clone(), frames: 4, layers: 0, insert: false }).unwrap();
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
    e.run(&Command::AddShape { layer: l, frame: 0, hold: 1, shape: square() }).unwrap();
    assert_eq!(evaluate(e.project(), Tick::ZERO).drawings.len(), 1);
    assert_eq!(evaluate(e.project(), rate().frames(1)).drawings.len(), 0);
    e.run(&Command::HideLayer { layer: l, hidden: true }).unwrap();
    assert_eq!(evaluate(e.project(), Tick::ZERO).drawings.len(), 0);
    assert!(e.run(&Command::AddShape { layer: l, frame: 0, hold: 1, shape: square() }).is_err());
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

/// Thousands of random commands: the timeline must stay valid, and undoing everything must lead
/// back to exactly where it began.
#[test]
fn random_editing_never_breaks_the_timeline() {
    for seed in 0..60 {
        let mut r = fastrand::Rng::with_seed(seed);
        let mut e = editor();
        let first = e.project().clone();
        let mut history = vec![first.clone()];
        for _ in 0..150 {
            let p = e.project().clone();
            let l = p.main.layers[r.usize(..p.main.layers.len())].id;
            let all: Vec<Id> = p.main.layers.iter().flat_map(|l| l.items.iter().map(|i| i.id)).collect();
            let some: Vec<Id> = all.iter().copied().filter(|_| r.u8(..4) == 0).collect();
            let one = if all.is_empty() { Id(0) } else { all[r.usize(..all.len())] };
            let c = match r.u8(..13) {
                0 => Command::AddLayer { above: Some(l) },
                1 if r.bool() => Command::DeleteLayer(l),
                2 => Command::MoveLayer { layer: l, to: r.usize(..5) },
                3..=5 => Command::NewCel { layer: l, frame: r.i64(0..40), hold: r.i64(1..6), copy: r.bool() },
                6 if r.u8(..4) == 0 => Command::DeleteItems(some),
                7 => Command::MoveItems { items: some, frames: r.i64(-20..20), layers: r.isize(-2..3), insert: r.bool() },
                8 => Command::ResizeItem { item: one, edge: if r.bool() { Edge::Start } else { Edge::End }, frames: r.i64(-9..9) },
                9 => Command::Group(some),
                10 => Command::Ungroup(some),
                11 => Command::AddShape { layer: l, frame: r.i64(0..40), hold: 1, shape: square() },
                _ => Command::SetRate(Rate::COMMON[r.usize(..9)]),
            };
            let _ = e.run(&c);
            check(e.project());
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
