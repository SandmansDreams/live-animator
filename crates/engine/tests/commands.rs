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
        let good = |(n, l): (usize, &Arc<Layer>)| match l.masking {
            Masking::Mask => !l.guide,
            Masking::Masked => t.mask_of(n).is_some_and(|m| t.masked_by(m).contains(&n)),
            Masking::None => true,
        };
        assert!(t.layers.iter().enumerate().all(good), "a layer is masked by nothing");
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
fn a_locked_layer_only_changes_with_the_whole_project() {
    let mut e = editor();
    let l = layer(&e, 0);
    e.run(&Command::Draw { layer: l, frame: 0, hold: 4, shapes: vec![square()] }).unwrap();
    let cel = e.project().main.layers[0].items[0].id;
    e.run(&Command::AddLayer { beside: Some(l), below: false, guide: false }).unwrap();
    let above = layer(&e, 0);
    let other = new_cel(&mut e, 0, 0, 2);
    e.run(&Command::LockLayer { layer: l, locked: true }).unwrap();
    let locked = e.project().clone();
    let effect = Command::AddEffect { on: vec![Target::Layer(l)], what: What::Blur };
    for c in [
        Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] },
        Command::Draw { layer: l, frame: 9, hold: 1, shapes: vec![square()] },
        Command::DeleteItems(vec![cel]),
        // Not even as part of something bigger.
        Command::DeleteItems(vec![other, cel]),
        Command::Extend { items: vec![other, cel], frame: 0 },
        Command::MoveItems { items: vec![other], by: rate().frames(1), layers: 1, insert: false },
        Command::MoveItems { items: vec![other], by: rate().frames(1), layers: 1, insert: true },
        Command::Tween(vec![cel]),
        Command::DeleteLayer(l),
        Command::SetGuide { layer: l, guide: true },
        Command::SetBlend { layer: l, blend: Blend::Multiply },
        Command::SetMasking { layer: above, masking: Masking::Mask },
        effect.clone(),
        Command::Together(vec![Command::RenameLayer { layer: above, name: "Top".into() }, effect]),
    ] {
        assert!(e.run(&c).is_err(), "{c:?} got through");
        assert_eq!(*e.project(), locked, "{c:?}");
    }
    assert!(Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] }.draw_loosely(e.project()).is_err());
    // It still shows, and what's about the layer itself, or about everything, still works.
    assert_eq!(evaluate(e.project(), Tick::ZERO).drawings.len(), 1);
    e.run(&Command::DeleteItems(vec![other])).unwrap();
    e.run(&Command::RenameLayer { layer: l, name: "Done".into() }).unwrap();
    e.run(&Command::MoveLayer { layer: l, to: 0 }).unwrap();
    e.run(&Command::HideLayer { layer: l, hidden: true }).unwrap();
    e.run(&Command::SetRate(Rate::whole(12).unwrap())).unwrap();
    // What would go on it gets a layer of its own.
    e.run(&Command::HideLayer { layer: l, hidden: false }).unwrap();
    let layers = e.project().main.layers.len();
    e.run(&Command::PlaceMedia { media: vec![media(MediaKind::Image, 0.0, 0)], layer: l, at: Tick(Tick::PER_SECOND), skip: Tick::ZERO, onto: Onto::Overwrite }).unwrap();
    assert_eq!(e.project().main.layers.len(), layers + 1);
    e.run(&Command::LockLayer { layer: l, locked: false }).unwrap();
    e.run(&Command::DeleteItems(vec![cel])).unwrap();
    check(e.project());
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

#[test]
fn extending_a_cel_moves_the_rest_along() {
    let mut e = editor();
    let ids: Vec<Id> = [0, 2, 4, 9].into_iter().map(|f| new_cel(&mut e, 0, f, 2)).collect();
    e.run(&Command::Extend { items: vec![ids[1]], frame: 2 }).unwrap();
    // The space before the last one stays as wide as it was.
    assert_eq!(spans(e.project(), 0), [(0, 2), (2, 3), (5, 2), (10, 2)]);
    // Several at once each get a frame.
    e.run(&Command::Extend { items: ids.clone(), frame: 0 }).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 3), (3, 4), (7, 3), (13, 3)]);
    check(e.project());
    e.undo();
    e.undo();
    assert_eq!(spans(e.project(), 0), [(0, 2), (2, 2), (4, 2), (9, 2)]);
}

#[test]
fn extending_inside_a_group_holds_the_cel_that_shows() {
    let mut e = editor();
    let ids: Vec<Id> = [0, 1, 2].into_iter().map(|f| new_cel(&mut e, 0, f, 1)).collect();
    new_cel(&mut e, 0, 3, 1);
    let group = e.run(&Command::Group(ids)).unwrap().items[0];
    let cels = |e: &Editor| e.project().main.layers[0].items[0].cels().iter().map(|c| (e.project().rate.frame_at(c.at), e.project().rate.frame_at(c.len))).collect::<Vec<_>>();
    e.run(&Command::Extend { items: vec![group], frame: 1 }).unwrap();
    assert_eq!((cels(&e), spans(e.project(), 0)), (vec![(0, 1), (1, 2), (3, 1)], vec![(0, 4), (4, 1)]));
    // Away from the playhead, it's the last one.
    e.run(&Command::Extend { items: vec![group], frame: 30 }).unwrap();
    assert_eq!(cels(&e), [(0, 1), (1, 2), (3, 2)]);
    check(e.project());
}

#[test]
fn extending_a_tween_moves_the_keyframes_after_the_playhead() {
    let mut e = editor();
    let l = layer(&e, 0);
    let id = new_cel(&mut e, 0, 0, 10);
    e.run(&Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] }).unwrap();
    e.run(&Command::Tween(vec![id])).unwrap();
    e.run(&Command::AddKey { item: id, frame: 5 }).unwrap();
    let keys = |e: &Editor| e.project().main.layers[0].items[0].motion().unwrap().keys.iter().map(|k| e.project().rate.frame_at(k.at)).collect::<Vec<_>>();
    assert_eq!(keys(&e), [0, 5, 9]);
    e.run(&Command::Extend { items: vec![id], frame: 2 }).unwrap();
    assert_eq!(keys(&e), [0, 6, 10]);
    e.run(&Command::Extend { items: vec![id], frame: 8 }).unwrap();
    assert_eq!(keys(&e), [0, 6, 11]);
    e.run(&Command::ExtendTo { items: vec![id], frame: 19 }).unwrap();
    assert_eq!((keys(&e), spans(e.project(), 0)), (vec![0, 6, 19], vec![(0, 20)]));
}

#[test]
fn extending_to_the_playhead_only_moves_what_is_in_the_way() {
    let mut e = editor();
    let ids: Vec<Id> = [0, 5, 20].into_iter().map(|f| new_cel(&mut e, 0, f, 2)).collect();
    e.run(&Command::ExtendTo { items: vec![ids[0]], frame: 4 }).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 5), (5, 2), (20, 2)]);
    assert!(e.run(&Command::ExtendTo { items: vec![ids[0]], frame: 3 }).is_err());
    e.run(&Command::ExtendTo { items: vec![ids[0]], frame: 7 }).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 8), (8, 2), (23, 2)]);
    check(e.project());
}

#[test]
fn stretching_several_cels_keeps_them_even_and_pushes_the_rest() {
    let mut e = editor();
    let ids: Vec<Id> = (0..4).map(|f| new_cel(&mut e, 0, f, 1)).collect();
    new_cel(&mut e, 0, 4, 2);
    let stretch = |items: &[Id], item: Id, edge: Edge, by: i64| Command::Stretch { items: items.to_vec(), item, edge, by: rate().frames(by) };
    // From ones to twos, by the end of the last or of any other.
    for (item, by) in [(ids[3], 4), (ids[1], 2)] {
        let done = e.run(&stretch(&ids, item, Edge::End, by)).unwrap();
        assert_eq!(done.items, ids);
        assert_eq!(spans(e.project(), 0), [(0, 2), (2, 2), (4, 2), (6, 2), (8, 2)]);
        e.undo();
    }
    e.run(&stretch(&ids, ids[3], Edge::End, 8)).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 3), (3, 3), (6, 3), (9, 3), (12, 2)]);
    // Shorter again, they still touch. The one that wasn't selected stays.
    e.run(&stretch(&ids, ids[3], Edge::End, -8)).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 1), (1, 1), (2, 1), (3, 1), (12, 2)]);
    // Only some of them.
    e.run(&stretch(&[ids[0], ids[2]], ids[2], Edge::End, 2)).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 2), (2, 1), (3, 2), (5, 1), (14, 2)]);
    check(e.project());
}

#[test]
fn removing_a_frame_closes_up_after_it() {
    let mut e = editor();
    let l = layer(&e, 0);
    let a = new_cel(&mut e, 0, 0, 2);
    let b = new_cel(&mut e, 0, 2, 3);
    new_cel(&mut e, 0, 8, 1);
    let remove = |items: &[Id], frame: i64| Command::RemoveFrame { items: items.to_vec(), gaps: vec![], frame };
    e.run(&remove(&[a], 1)).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 1), (1, 3), (7, 1)]);
    // Both at once, and the one that had a single frame goes.
    e.run(&remove(&[a, b], 20)).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 2), (5, 1)]);
    // Empty space closes up until there's none.
    for want in [4, 3, 2] {
        e.run(&Command::RemoveFrame { items: vec![], gaps: vec![l], frame: 2 }).unwrap();
        assert_eq!(spans(e.project(), 0), [(0, 2), (want, 1)]);
    }
    assert!(e.run(&Command::RemoveFrame { items: vec![], gaps: vec![l], frame: 9 }).is_err());
    check(e.project());
}

#[test]
fn removing_a_frame_undoes_extending() {
    let mut e = editor();
    let ids: Vec<Id> = [(0, 1), (1, 3), (4, 2)].into_iter().map(|(f, n)| new_cel(&mut e, 0, f, n)).collect();
    let l = layer(&e, 0);
    e.run(&Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] }).unwrap();
    let group = e.run(&Command::Group(ids)).unwrap().items[0];
    e.run(&Command::Tween(vec![group])).unwrap();
    e.run(&Command::AddKey { item: group, frame: 4 }).unwrap();
    new_cel(&mut e, 0, 6, 1);
    let was = e.project().main.clone();
    for frame in 0..6 {
        e.run(&Command::Extend { items: vec![group], frame }).unwrap();
        e.run(&Command::RemoveFrame { items: vec![group], gaps: vec![], frame }).unwrap();
        assert_eq!(e.project().main, was, "frame {frame}");
    }
    // A cel in the group that has only that frame goes.
    e.run(&Command::RemoveFrame { items: vec![group], gaps: vec![], frame: 0 }).unwrap();
    assert_eq!((spans(e.project(), 0), e.project().main.layers[0].items[0].cels().len()), (vec![(0, 5), (5, 1)], 2));
    check(e.project());
}

#[test]
fn emptying_keeps_the_frames() {
    let mut e = editor();
    let l = layer(&e, 0);
    let a = new_cel(&mut e, 0, 0, 2);
    e.run(&Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] }).unwrap();
    let (b, c) = (new_cel(&mut e, 0, 2, 2), new_cel(&mut e, 0, 4, 1));
    e.run(&Command::Draw { layer: l, frame: 2, hold: 1, shapes: vec![square()] }).unwrap();
    let group = e.run(&Command::Group(vec![b, c])).unwrap().items[0];
    let instance = e.run(&Command::MakeScene(vec![a])).unwrap().items[0];
    e.run(&Command::Empty(vec![instance, group])).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 2), (2, 3)]);
    let items = &e.project().main.layers[0].items;
    assert_eq!(items[1].cels().len(), 2);
    assert!(items.iter().flat_map(|i| i.cels()).all(|c| c.drawing.is_empty()));
    // A scene goes into an empty frame, and not on a layer of its own.
    let scene = e.project().scenes[0].id;
    e.run(&Command::PlaceScene { scene, layer: l, frame: 0, at: geom::Vec2::ZERO }).unwrap();
    assert_eq!((e.project().main.layers.len(), spans(e.project(), 0)), (1, vec![(0, 2), (2, 3)]));
    check(e.project());
}

#[test]
fn a_moved_pivot_leaves_it_where_it_is_at_every_keyframe() {
    let mut e = editor();
    let l = layer(&e, 0);
    let id = new_cel(&mut e, 0, 0, 25);
    e.run(&Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] }).unwrap();
    e.run(&Command::Tween(vec![id])).unwrap();
    let motion = |e: &Editor| e.project().main.layers[0].items[0].motion().unwrap().clone();
    let old = motion(&e);
    let place = scene::Place { turn: 180.0, scale: geom::Vec2::new(2.0, 1.0), skew: 10.0, at: old.keys[0].place.at + geom::Vec2::new(300.0, 0.0) };
    e.run(&Command::SetPlaces { places: vec![(id, place)], frame: 24 }).unwrap();
    let old = motion(&e);
    let corner = old.pivot - geom::Vec2::new(40.0, 25.0);
    e.run(&Command::SetPivot { item: id, pivot: corner }).unwrap();
    let new = motion(&e);
    assert_eq!(new.pivot, corner);
    let apart = |frame: i64, p: geom::Vec2| new.matrix_at(rate().frames(frame)).apply(p).distance(old.matrix_at(rate().frames(frame)).apply(p));
    for p in [geom::Vec2::ZERO, geom::Vec2::new(90.0, 0.0), geom::Vec2::new(0.0, 90.0)] {
        assert!(apart(0, p) < 0.01 && apart(24, p) < 0.01, "it moved on a keyframe");
    }
    // In between, it's the new pivot that goes straight.
    let halfway = (new.keys[0].place.at + new.keys[1].place.at) * 0.5;
    assert!(new.matrix_at(rate().frames(12)).apply(corner).distance(halfway) < 0.01);
    assert!(apart(12, corner) > 20.0);
    e.undo();
    assert_eq!(motion(&e), old);
    assert!(e.run(&Command::SetPivot { item: id, pivot: geom::Vec2::new(f32::NAN, 0.0) }).is_err());
    check(e.project());
}

#[test]
fn a_bent_path_is_followed_evenly_and_survives_its_keyframes_changing() {
    let mut e = editor();
    let l = layer(&e, 0);
    let id = new_cel(&mut e, 0, 0, 25);
    e.run(&Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] }).unwrap();
    e.run(&Command::Tween(vec![id])).unwrap();
    let start = e.project().main.layers[0].items[0].motion().unwrap().keys[0].place;
    let end = scene::Place { at: start.at + geom::Vec2::new(300.0, 0.0), ..start };
    e.run(&Command::SetPlaces { places: vec![(id, end)], frame: 24 }).unwrap();
    let path = |e: &Editor| {
        let m = e.project().main.layers[0].items[0].motion().unwrap().clone();
        (0..25).map(|f| m.place_at(rate().frames(f)).at).collect::<Vec<_>>()
    };
    let straight = path(&e);
    // Longer at one end, so its middle isn't halfway along.
    let bend = Some(scene::Bend { leave: geom::Vec2::new(0.0, -300.0), arrive: geom::Vec2::new(-50.0, -60.0) });
    e.run(&Command::BendPath { item: id, key: 0, bend }).unwrap();
    let bent = path(&e);
    assert_eq!((bent[0], bent[24]), (straight[0], straight[24]));
    assert!(bent.iter().any(|p| p.y < start.at.y - 100.0));
    let steps: Vec<f32> = bent.windows(2).map(|w| w[0].distance(w[1])).collect();
    let (least, most) = steps.iter().fold((f32::MAX, 0.0f32), |(a, b), s| (a.min(*s), b.max(*s)));
    assert!(most < least * 1.05, "it speeds up and slows down: {least} to {most}");
    let near = |a: &[geom::Vec2], b: &[geom::Vec2], by: f32| a.iter().zip(b).all(|(a, b)| a.distance(*b) < by);
    // A new keyframe changes nothing, and neither does taking it away again.
    e.run(&Command::AddKey { item: id, frame: 9 }).unwrap();
    assert!(near(&path(&e), &bent, 1.0), "adding a keyframe moved it");
    e.run(&Command::DeleteKey { item: id, frame: 9 }).unwrap();
    assert!(near(&path(&e), &bent, 6.0), "deleting a keyframe lost the curve");
    e.run(&Command::BendPath { item: id, key: 0, bend: None }).unwrap();
    assert_eq!(path(&e), straight);
    assert!(e.run(&Command::BendPath { item: id, key: 1, bend }).is_err());
    check(e.project());
}

#[test]
fn squeezing_a_tween_keeps_its_keyframes_in_order() {
    let mut e = editor();
    let l = layer(&e, 0);
    let id = new_cel(&mut e, 0, 0, 7);
    e.run(&Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![square()] }).unwrap();
    e.run(&Command::Tween(vec![id])).unwrap();
    e.run(&Command::AddKey { item: id, frame: 4 }).unwrap();
    e.run(&Command::Stretch { items: vec![id], item: id, edge: Edge::End, by: rate().frames(-6) }).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 1)]);
    check(e.project());
}

#[test]
fn stretching_to_the_left_pushes_until_there_is_no_room() {
    let mut e = editor();
    let ids: Vec<Id> = [3, 5, 6].into_iter().map(|f| new_cel(&mut e, 0, f, 1)).collect();
    let stretch = |items: &[Id], item: Id, by: i64| Command::Stretch { items: items.to_vec(), item, edge: Edge::Start, by: rate().frames(by) };
    e.run(&stretch(&[], ids[1], -2)).unwrap();
    assert_eq!(spans(e.project(), 0), [(2, 1), (3, 3), (6, 1)]);
    e.run(&stretch(&[], ids[1], -9)).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 1), (1, 5), (6, 1)]);
    assert!(e.run(&stretch(&[], ids[1], -1)).is_err());
    e.run(&stretch(&ids[1..], ids[1], 3)).unwrap();
    assert_eq!(spans(e.project(), 0), [(0, 1), (3, 3), (6, 1)]);
    check(e.project());
}

#[test]
fn linked_clips_after_what_is_extended_stay_together() {
    let mut e = editor();
    let a = new_cel(&mut e, 0, 0, 2);
    let l = layer(&e, 0);
    e.run(&Command::AddLayer { beside: Some(l), below: true, guide: false }).unwrap();
    let b = new_cel(&mut e, 1, 0, 2);
    let film = media(MediaKind::Video, 1.0, 1);
    e.run(&Command::PlaceMedia { media: vec![film.clone()], layer: l, at: rate().frames(4), skip: Tick::ZERO, onto: Onto::Overwrite }).unwrap();
    let parts = |e: &Editor| e.project().main.layers.iter().flat_map(|l| &l.items).filter(|i| i.clip().is_some()).map(|i| (i.id, e.project().rate.frame_at(i.start))).collect::<Vec<_>>();
    assert_eq!(parts(&e).iter().map(|p| p.1).collect::<Vec<_>>(), [4, 4]);
    // One layer or both, the picture and its sound move by a single frame.
    e.run(&Command::Extend { items: vec![a], frame: 0 }).unwrap();
    assert_eq!(parts(&e).iter().map(|p| p.1).collect::<Vec<_>>(), [5, 5]);
    e.run(&Command::Extend { items: vec![a, b], frame: 0 }).unwrap();
    assert_eq!(parts(&e).iter().map(|p| p.1).collect::<Vec<_>>(), [6, 6]);
    // A clip that already plays to its end has nothing more to show.
    let clip = parts(&e)[0].0;
    assert!(e.run(&Command::Extend { items: vec![clip], frame: 7 }).is_err());
    e.run(&Command::ResizeItem { item: clip, edge: Edge::End, by: rate().frames(-5) }).unwrap();
    e.run(&Command::Extend { items: vec![clip], frame: 7 }).unwrap();
    assert_eq!(e.project().main.layers.iter().flat_map(|l| &l.items).filter(|i| i.clip().is_some()).map(|i| rate().frame_at(i.len)).collect::<Vec<_>>(), [20, 20]);
    check(e.project());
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
            let c = match r.u8(..50) {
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
                28 | 29 => Command::Stretch { items: some, item: one, edge, by: ticks(&mut r) },
                30 => Command::SetSpeed { items: some, speed: [0.5, 1.0, 2.0, 3.7][r.usize(..4)] },
                31 => Command::Link(some),
                32 => Command::Unlink(some),
                33 => Command::BreakIntoFrames(vec![one]),
                34 => Command::SetLevels { item: one, levels: vec![Level { at: ticks(&mut r), db: -6.0 }, Level { at: ticks(&mut r), db: 3.0 }] },
                35 => Command::SetRateKeepingFrames { rate: Rate::COMMON[r.usize(..9)], clips: r.bool() },
                36 => Command::SetGuide { layer: l, guide: r.bool() },
                38 => Command::Extend { items: some, frame },
                39 => Command::ExtendTo { items: some, frame },
                40 => Command::Empty(some),
                41 => Command::RemoveFrame { items: some, gaps: vec![l], frame },
                42 => {
                    let mut at = || geom::Vec2::new(r.i64(-200..200) as f32, r.i64(-200..200) as f32);
                    let bend = Some(scene::Bend { leave: at(), arrive: at() });
                    Command::BendPath { item: one, key: r.usize(..3), bend }
                }
                43 => Command::AddMask { over: l },
                45 | 46 => {
                    let how = [Brushed::Painted, Brushed::Erased, Brushed::Filled, Brushed::Moved][r.usize(..4)];
                    let mut stroke = Painting::new(Pixels::default(), PixelTip { size: 9.0, softness: 0.5, opacity: 1.0, crisp: false, press_size: false, press_opacity: false, smoothing: 0.0, ..Default::default() }, Ink::Color(Color::WHITE));
                    stroke.go(&geom::brush::Sample::new(place.at, 1.0));
                    let pixels = if r.u8(..4) == 0 { Pixels::default() } else { stroke.shown().clone() };
                    Command::Paint { layer: l, frame, hold: r.i64(1..4), pixels, how }
                }
                44 => Command::SetMasking { layer: l, masking: [Masking::Mask, Masking::Masked, Masking::None][r.usize(..3)] },
                48 => Command::SetPivot { item: one, pivot: place.at },
                // Unlocked more often, or soon nothing could be changed any more.
                49 => Command::LockLayer { layer: l, locked: r.u8(..3) == 0 },
                47 => Command::SetBlend { layer: l, blend: [Blend::Multiply, Blend::Add, Blend::Normal][r.usize(..3)] },
                37 => Command::RenameGroup { item: one, name: "Walk".into() },
                _ => Command::SetRate(Rate::COMMON[r.usize(..9)]),
            };
            let worked = e.run(&c).is_ok();
            if !matches!(c, Command::SetRate(_) | Command::SetRateKeepingFrames { .. }) {
                let on = |p: &Project, id: Id| p.timeline(p.home(id)?)?.layer(id).map(|l| l.items.iter().map(|i| (i.id, i.start, i.len, i.kind.clone())).collect::<Vec<_>>());
                for l in p.scenes.iter().map(|s| &s.timeline).chain([&p.main]).flat_map(|t| &t.layers).filter(|l| l.locked) {
                    let scene_went = matches!(c, Command::DeleteScene(_)) && p.home(l.id) != Some(None);
                    assert!(scene_went || on(&p, l.id) == on(e.project(), l.id), "seed {seed}: {c:?} changed a locked layer");
                }
            }
            // These push things along, and never cover any of them.
            if worked && matches!(c, Command::Extend { .. } | Command::ExtendTo { .. } | Command::Stretch { .. } | Command::SetSpeed { .. }) {
                let now: Vec<Id> = e.project().timeline(which).unwrap().layers.iter().flat_map(|l| l.items.iter().map(|i| i.id)).collect();
                assert_eq!(now.iter().collect::<std::collections::BTreeSet<_>>(), all.iter().collect(), "seed {seed}: {c:?} lost or split something");
            }
            if std::panic::catch_unwind(|| check(e.project())).is_err() {
                panic!("seed {seed}: broken by {c:?}\nbefore: {:#?}", p.timeline(which).map(|t| t.layers.iter().map(|l| l.items.iter().map(|i| (i.id, i.start, i.len, i.link)).collect::<Vec<_>>()).collect::<Vec<_>>()));
            }
            heard(e.project(), None, Tick::ZERO, Tick(3 * Tick::PER_SECOND));
            let shown = evaluate(e.project(), e.project().rate.frames(frame));
            for (n, a) in shown.groups.iter().enumerate() {
                let nested = |b: &Group| b.from >= a.to || (b.to <= a.to && (b.to <= a.mask().start || b.from >= a.mask().start));
                assert!(a.to <= shown.drawings.len() && a.from < a.mask().start && shown.groups[n + 1..].iter().all(nested), "seed {seed}: {c:?} mixed up {:?}", shown.groups);
            }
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

#[test]
fn changes_made_together_are_one_step_or_none() {
    let mut e = Editor::new(Project::new(Rate::whole(24).unwrap(), (100, 100)));
    let layer = e.project().main.layers[0].id;
    let cel = |frame| Command::NewCel { layer, frame, hold: 1, copy: false };
    e.run(&Command::Together(vec![cel(0), cel(5)])).unwrap();
    assert_eq!(e.project().main.layers[0].items.len(), 2);
    let before = e.project().clone();
    assert!(e.run(&Command::Together(vec![cel(9), Command::DeleteLayer(layer)])).is_err());
    assert_eq!(*e.project(), before);
    e.undo();
    assert!(e.project().main.layers[0].items.is_empty() && e.can_undo().is_none());
}
