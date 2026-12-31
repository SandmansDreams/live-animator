//! Scenes, instances and motion tweens.

use engine::*;
use geom::{Path, Vec2};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
fn dot(x: f32, y: f32) -> Shape {
    Shape::fill(Path::rect(x - 5.0, y - 5.0, 10.0, 10.0), Paint::Color(Color([255, 0, 0, 255])))
}
struct T(Editor);
impl T {
    fn new() -> T {
        T(Editor::new(Project::new(Rate::whole(24).unwrap(), (640, 360))))
    }
    fn layer(&self, n: usize) -> Id {
        self.0.project().main.layers[n].id
    }
    fn run(&mut self, c: Command) -> Id {
        self.0.run(&c).unwrap().items.first().copied().unwrap_or(Id(0))
    }
    /// Draws a dot on some frames of a layer, one cel each.
    fn dots(&mut self, layer: Id, at: &[(i64, f32)]) -> Vec<Id> {
        at.iter()
            .map(|(f, x)| {
                self.run(Command::Draw { layer, frame: *f, hold: 1, shapes: vec![dot(*x, 50.0)] });
                let which = self.0.project().home(layer).unwrap();
                let l = self.0.project().timeline(which).unwrap().layer(layer).unwrap();
                l.item_at(self.0.project().rate.frames(*f)).unwrap().id
            })
            .collect()
    }
    /// The middle of each dot showing on a frame of the main timeline.
    fn seen(&self, frame: i64) -> Vec<(i32, i32)> {
        let p = self.0.project();
        let shown = evaluate(p, p.rate.frames(frame)).drawings;
        shown.iter().flat_map(|d| d.drawing.shapes().iter().map(|s| d.at.apply(s.bounds().center()))).map(|c| (c.x.round() as i32, c.y.round() as i32)).collect()
    }
}

#[test]
fn a_scene_shows_what_its_items_showed_and_loops() {
    let mut t = T::new();
    let l = t.layer(0);
    let items = t.dots(l, &[(4, 100.0), (5, 200.0), (6, 300.0)]);
    let before: Vec<_> = (0..9).map(|f| t.seen(f)).collect();
    let i = t.run(Command::MakeScene(items));
    assert_eq!((0..9).map(|f| t.seen(f)).collect::<Vec<_>>(), before);
    t.run(Command::ResizeItem { item: i, edge: Edge::End, by: Rate::whole(24).unwrap().frames(4) });
    assert_eq!((7..11).map(|f| t.seen(f)[0].0).collect::<Vec<_>>(), [100, 200, 300, 100]);
    // Trimming the front keeps the rest in time.
    t.run(Command::ResizeItem { item: i, edge: Edge::Start, by: Rate::whole(24).unwrap().frames(1) });
    assert_eq!(t.seen(4), []);
    assert_eq!((5..8).map(|f| t.seen(f)[0].0).collect::<Vec<_>>(), [200, 300, 100]);
    t.run(Command::SetLooping { item: i, looping: false });
    assert_eq!((5..9).map(|f| t.seen(f)[0].0).collect::<Vec<_>>(), [200, 300, 300, 300]);
}

#[test]
fn changing_a_scene_changes_every_instance_at_every_depth() {
    let mut t = T::new();
    let l = t.layer(0);
    let items = t.dots(l, &[(0, 100.0)]);
    let a = t.run(Command::MakeScene(items));
    let scene = t.0.project().scenes[0].id;
    t.run(Command::PlaceScene { scene, layer: l, frame: 0, at: v(400.0, 200.0) });
    assert_eq!(t.0.project().main.layers.len(), 2, "there was no room, so it needed a new layer");
    let outer = t.run(Command::MakeScene(vec![a]));
    t.run(Command::SetPlaces { places: vec![(outer, Place { scale: v(2.0, 2.0), ..Place::at(v(100.0, 50.0)) })], frame: 0 });
    let inner = t.0.project().scene(scene).unwrap().timeline.layers[0].id;
    t.run(Command::Draw { layer: inner, frame: 0, hold: 1, shapes: vec![dot(120.0, 50.0)] });
    let mut seen = t.seen(0);
    seen.sort_unstable();
    assert_eq!(seen, [(100, 50), (140, 50), (400, 200), (420, 200)]);
}

#[test]
fn a_scene_cannot_go_inside_itself() {
    let mut t = T::new();
    let l = t.layer(0);
    let items = t.dots(l, &[(0, 100.0)]);
    let inner = t.run(Command::MakeScene(items));
    t.run(Command::MakeScene(vec![inner]));
    let p = t.0.project().clone();
    let (a, b) = (p.scenes[0].id, p.scenes[1].id);
    for (scene, inside) in [(a, a), (b, b), (b, a)] {
        let layer = p.scene(inside).unwrap().timeline.layers[0].id;
        assert!(t.0.run(&Command::PlaceScene { scene, layer, frame: 0, at: v(0.0, 0.0) }).is_err());
        let copy = Item::new(Tick::ZERO, p.rate.frame(), Kind::Instance(Instance::new(scene, v(0.0, 0.0), v(0.0, 0.0))));
        assert!(t.0.run(&Command::Paste { layer, frame: 5, items: vec![CopiedItem { down: 0, guide: false, item: copy }] }).is_err());
    }
    assert!(t.0.run(&Command::DeleteScene(a)).is_err(), "deleted a scene that's in use");
}

#[test]
fn a_scene_from_part_of_a_drawing_leaves_the_rest() {
    let mut t = T::new();
    let l = t.layer(0);
    t.run(Command::Draw { layer: l, frame: 0, hold: 3, shapes: vec![dot(100.0, 50.0), dot(200.0, 50.0)] });
    let from = t.0.project().drawings().next().unwrap().clone();
    let picked = art::hit(from.shapes(), v(200.0, 50.0), 0.0).unwrap();
    let i = t.run(Command::MakeSceneOf { layer: l, frame: 1, from, shapes: vec![picked] });
    let p = t.0.project();
    assert_eq!(p.main.item(i).map(|(n, i)| (n, p.rate.frame_at(i.start), p.rate.frame_at(i.len))), Some((0, 0, 3)));
    assert_eq!(t.seen(2), [(100, 50), (200, 50)]);
    assert_eq!(p.scenes[0].timeline.layers[0].items[0].cels()[0].drawing.shapes().len(), 1);
}

#[test]
fn motion_tweens_move_between_keyframes() {
    let mut t = T::new();
    let l = t.layer(0);
    let cel = t.dots(l, &[(0, 100.0)])[0];
    t.run(Command::ResizeItem { item: cel, edge: Edge::End, by: Rate::whole(24).unwrap().frames(20) });
    // The cel stays a cel.
    let i = t.run(Command::AddKey { item: cel, frame: 10 });
    assert_eq!((i, t.0.project().scenes.len()), (cel, 0));
    assert_eq!(t.0.can_undo(), Some("Add Keyframe"));
    t.run(Command::SetPlaces { places: vec![(i, Place::at(v(200.0, 50.0)))], frame: 10 });
    assert_eq!([0, 5, 10, 15].map(|f| t.seen(f)[0].0), [100, 150, 200, 200]);
    t.run(Command::SetEase { item: i, frame: 3, ease: Ease::SpeedUp });
    assert_eq!([0, 5, 10].map(|f| t.seen(f)[0].0), [100, 125, 200]);
    // Moving it between keyframes adds one.
    t.run(Command::SetPlaces { places: vec![(i, Place::at(v(100.0, 250.0)))], frame: 5 });
    assert_eq!(t.seen(5), [(100, 250)]);
    t.run(Command::MoveKey { item: i, frame: 5, to: 7 });
    assert_eq!(t.seen(7), [(100, 250)]);
    t.run(Command::DeleteKey { item: i, frame: 7 });
    assert_eq!([0, 5, 10].map(|f| t.seen(f)[0].0), [100, 125, 200]);
    // Changing the frame rate keeps the same moments.
    t.run(Command::SetRate(Rate::whole(48).unwrap()));
    assert_eq!([0, 10, 20].map(|f| t.seen(f)[0].0), [100, 125, 200]);
}

#[test]
fn drawing_over_a_scene_is_refused_and_it_can_be_split() {
    let mut t = T::new();
    let l = t.layer(0);
    let cel = t.dots(l, &[(0, 100.0)])[0];
    t.run(Command::ResizeItem { item: cel, edge: Edge::End, by: Rate::whole(24).unwrap().frames(9) });
    let i = t.run(Command::MakeScene(vec![cel]));
    t.run(Command::AddKey { item: i, frame: 8 });
    t.run(Command::SetPlaces { places: vec![(i, Place::at(v(180.0, 50.0)))], frame: 8 });
    assert!(t.0.run(&Command::Draw { layer: l, frame: 2, hold: 1, shapes: vec![dot(0.0, 0.0)] }).is_err());
    assert!(t.0.run(&Command::NewCel { layer: l, frame: 2, hold: 1, copy: false }).is_err());
    let before: Vec<_> = (0..10).map(|f| t.seen(f)).collect();
    // Something dropped in the middle cuts it in two, and both halves carry on as they were.
    t.run(Command::AddLayer { beside: Some(l), below: false, guide: false });
    let top = t.layer(0);
    let other = t.dots(top, &[(4, 500.0)])[0];
    t.run(Command::MoveItems { items: vec![other], by: Rate::whole(24).unwrap().frames(0), layers: 1, insert: false });
    for f in [0, 1, 2, 3, 5, 6, 7, 8, 9] {
        assert_eq!(t.seen(f), before[f as usize], "frame {f} moved");
    }
    assert_eq!(t.seen(4), [(500, 50)]);
}

fn frames(n: i64) -> Tick {
    Rate::whole(24).unwrap().frames(n)
}
fn go(item: Id, frame: i64, x: f32) -> Command {
    Command::SetPlaces { places: vec![(item, Place::at(v(x, 50.0)))], frame }
}

#[test]
fn a_drawing_can_be_tweened_and_stays_a_drawing() {
    let mut t = T::new();
    let l = t.layer(0);
    let cel = t.dots(l, &[(0, 100.0)])[0];
    let done = t.0.run(&Command::Tween(vec![cel])).unwrap();
    // One frame becomes a second, and the playhead goes where the move ends.
    assert_eq!((done.items, done.frame), (vec![cel], Some(23)));
    assert_eq!(t.0.project().scenes.len(), 0);
    t.run(go(cel, 23, 330.0));
    assert_eq!([0, 10, 23].map(|f| t.seen(f)), [[(100, 50)], [(200, 50)], [(330, 50)]]);
    // It can still be drawn on, in its own space.
    t.run(Command::Draw { layer: l, frame: 10, hold: 1, shapes: vec![dot(100.0, 90.0)] });
    assert_eq!(t.seen(10), [(200, 50), (200, 90)]);
    assert!(t.0.run(&Command::Tween(vec![cel])).is_err(), "it was tweened twice");

    // Splitting it, or covering its middle, leaves the rest where it was.
    let before: Vec<_> = (0..24).map(|f| t.seen(f)).collect();
    t.run(Command::Split { items: vec![cel], at: frames(9) });
    assert_eq!((0..24).map(|f| t.seen(f)).collect::<Vec<_>>(), before);
    t.0.undo();

    // A copy carries on, and a new cel starts afresh.
    t.run(Command::NewCel { layer: l, frame: 12, hold: 1, copy: true });
    assert_eq!((0..24).map(|f| t.seen(f)).collect::<Vec<_>>(), before);
    t.0.undo();
    t.run(Command::NewCel { layer: l, frame: 12, hold: 1, copy: false });
    assert_eq!((t.seen(11), t.seen(12)), (before[11].clone(), vec![]));
    t.0.undo();

    // Taking the tween away leaves it where it is.
    t.run(Command::RemoveTween { items: vec![cel], frame: 10 });
    assert_eq!([0, 10, 23].map(|f| t.seen(f)), [&before[10], &before[10], &before[10]].map(Vec::clone));
    assert!(t.0.project().main.item(cel).unwrap().1.motion().is_none());
}

#[test]
fn a_tween_keeps_filling_an_item_that_changes_length() {
    let mut t = T::new();
    let l = t.layer(0);
    let cel = t.dots(l, &[(5, 100.0)])[0];
    t.run(Command::Tween(vec![cel]));
    t.run(go(cel, 28, 330.0));
    t.run(Command::ResizeItem { item: cel, edge: Edge::End, by: frames(23) });
    assert_eq!([5, 28, 51].map(|f| t.seen(f)[0].0), [100, 215, 330]);
    t.run(Command::ResizeItem { item: cel, edge: Edge::Start, by: frames(23) });
    assert_eq!([28, 51].map(|f| t.seen(f)[0].0), [100, 330]);
    // A keyframe past the end makes it longer without moving the others.
    t.run(Command::AddKey { item: cel, frame: 60 });
    assert_eq!([28, 51, 60].map(|f| t.seen(f)[0].0), [100, 330, 330]);
    // Drawings don't need keyframes, so the last one can go.
    for frame in [60, 51, 28] {
        t.run(Command::DeleteKey { item: cel, frame });
    }
    assert!(t.0.project().main.item(cel).unwrap().1.motion().is_none());
}

#[test]
fn loose_cels_are_grouped_to_tween_them() {
    let mut t = T::new();
    let l = t.layer(0);
    let cels = t.dots(l, &[(0, 100.0), (1, 110.0), (2, 100.0), (3, 110.0)]);
    let group = t.run(Command::Tween(cels));
    assert_eq!(t.0.can_undo(), Some("Create Motion Tween"));
    t.run(Command::SetPlaces { places: vec![(group, Place::at(v(135.0, 50.0)))], frame: 3 });
    // The pivot is in the middle of them all, at 105.
    assert_eq!([0, 1, 2, 3].map(|f| t.seen(f)[0].0), [100, 120, 120, 140]);
    let before: Vec<_> = (0..4).map(|f| t.seen(f)).collect();
    let after = |t: &T| (0..4).map(|f| t.seen(f)).collect::<Vec<_>>();
    t.run(Command::Ungroup(vec![group]));
    assert_eq!(after(&t), before);
    assert_eq!(t.0.project().main.layers[0].items.len(), 4);
    t.0.undo();
    // Making a scene of it moves the scene, not what's in it.
    let i = t.run(Command::MakeScene(vec![group]));
    assert_eq!(after(&t), before);
    let p = t.0.project();
    assert_eq!(p.main.item(i).unwrap().1.motion().unwrap().keys.len(), 2);
    assert!(p.scenes[0].timeline.layers[0].items[0].motion().is_none());
}

#[test]
fn some_shapes_of_a_drawing_can_be_tweened() {
    let mut t = T::new();
    let l = t.layer(0);
    t.run(Command::Draw { layer: l, frame: 0, hold: 1, shapes: vec![dot(100.0, 50.0), dot(200.0, 90.0)] });
    let from = t.0.project().main.layers[0].items[0].cels()[0].drawing.clone();
    let ball = from.shapes().iter().position(|s| s.bounds().center().x < 150.0).unwrap();
    let i = t.run(Command::TweenShapes { layer: l, frame: 0, from: from.clone(), shapes: vec![ball] });
    let p = t.0.project();
    assert_eq!((p.main.layers.len(), p.scenes.len()), (2, 0));
    assert_eq!(p.main.item(i).unwrap().0, 0);
    t.run(go(i, 23, 330.0));
    // What was left behind is there the whole time.
    assert_eq!([0, 10, 23].map(|f| t.seen(f)), [[(200, 90), (100, 50)], [(200, 90), (200, 50)], [(200, 90), (330, 50)]]);
    while t.0.can_undo() != Some("Draw") {
        t.0.undo();
    }
    // All of them is the same as the cel itself.
    t.run(Command::TweenShapes { layer: l, frame: 0, from, shapes: vec![0, 1] });
    assert_eq!(t.0.project().main.layers.len(), 1);
}

#[test]
fn what_cant_be_tweened_says_why() {
    let mut t = T::new();
    let l = t.layer(0);
    let cels = t.dots(l, &[(0, 100.0), (1, 110.0)]);
    // Nothing is overwritten to make time for it.
    assert!(t.0.run(&Command::Tween(vec![cels[0]])).is_err());
    let blank = t.run(Command::NewCel { layer: l, frame: 1, hold: 4, copy: false });
    assert!(t.0.run(&Command::Tween(vec![blank])).is_err());
    assert!(t.0.run(&Command::RemoveTween { items: vec![cels[0]], frame: 0 }).is_err());
    assert_eq!(t.0.can_undo(), Some("New Cel"));
}

#[test]
fn tweened_drawings_are_saved_and_keep_their_moments_at_another_frame_rate() {
    let path = std::env::temp_dir().join(format!("live-animator-tween-{:x}.live", fastrand::u64(..)));
    let mut t = T::new();
    let l = t.layer(0);
    let cel = t.dots(l, &[(3, 100.0)])[0];
    t.run(Command::Tween(vec![cel]));
    t.run(go(cel, 26, 330.0));
    file::save(t.0.project(), &path).unwrap();
    let opened = file::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(opened, **t.0.project());
    t.run(Command::SetRate(Rate::whole(48).unwrap()));
    assert_eq!([6, 26, 52].map(|f| t.seen(f)[0].0), [100, 200, 330]);
}

#[test]
fn stretching_a_scene_changes_its_speed() {
    let mut t = T::new();
    let rate = Rate::whole(24).unwrap();
    let l = t.layer(0);
    let items = t.dots(l, &[(0, 100.0), (1, 200.0), (2, 300.0)]);
    let i = t.run(Command::MakeScene(items));
    let xs = |t: &T, to: i64| (0..to).map(|f| t.seen(f).first().map_or(0, |p| p.0)).collect::<Vec<_>>();
    // Half as fast, so each drawing stays twice as long.
    t.run(Command::Stretch { items: vec![], item: i, edge: Edge::End, by: rate.frames(3) });
    assert_eq!(xs(&t, 7), [100, 100, 200, 200, 300, 300, 0]);
    let speed = |t: &T| t.0.project().main.item(i).unwrap().1.instance().unwrap().speed;
    assert_eq!(speed(&t), 0.5);
    // Any other speed still shows every drawing, without slipping to the one before.
    t.run(Command::Stretch { items: vec![], item: i, edge: Edge::End, by: rate.frames(3) });
    assert_eq!(xs(&t, 10), [100, 100, 100, 200, 200, 200, 300, 300, 300, 0]);
    // Longer without a stretch goes around again, at the same speed.
    t.run(Command::ResizeItem { item: i, edge: Edge::End, by: rate.frames(4) });
    assert_eq!(xs(&t, 14)[8..], [300, 100, 100, 100, 200, 0]);
    // Trimming the front keeps the rest in time.
    t.run(Command::ResizeItem { item: i, edge: Edge::Start, by: rate.frames(4) });
    assert_eq!(xs(&t, 14), [0, 0, 0, 0, 200, 200, 300, 300, 300, 100, 100, 100, 200, 0]);
    // And typed.
    t.run(Command::SetSpeed { items: vec![i], speed: 1.0 });
    assert_eq!((speed(&t), xs(&t, 8)), (1.0, vec![0, 0, 0, 0, 200, 300, 100, 0]));
}

#[test]
fn stretching_drawings_spreads_them_out() {
    let mut t = T::new();
    let rate = Rate::whole(24).unwrap();
    let l = t.layer(0);
    let items = t.dots(l, &[(2, 100.0), (3, 200.0), (4, 300.0)]);
    let g = t.run(Command::Group(items));
    let lens = |t: &T| t.0.project().main.item(g).unwrap().1.cels().iter().map(|c| rate.count(c.len)).collect::<Vec<_>>();
    t.run(Command::Stretch { items: vec![], item: g, edge: Edge::End, by: rate.frames(3) });
    assert_eq!(lens(&t), [2, 2, 2]);
    t.run(Command::Stretch { items: vec![], item: g, edge: Edge::End, by: rate.frames(1) });
    assert_eq!((lens(&t).iter().sum::<i64>(), lens(&t).len()), (7, 3));
    // Every drawing keeps at least a frame.
    t.run(Command::Stretch { items: vec![], item: g, edge: Edge::End, by: rate.frames(-20) });
    assert_eq!(lens(&t), [1, 1, 1]);
    // From the front, the end stays.
    t.run(Command::Stretch { items: vec![], item: g, edge: Edge::Start, by: rate.frames(-2) });
    let (_, i) = t.0.project().main.item(g).unwrap();
    assert_eq!((rate.frame_at(i.start), rate.frame_at(i.end())), (0, 5));

    // A tween takes longer, and still ends on the last frame.
    let mut t = T::new();
    let l = t.layer(0);
    t.run(Command::Draw { layer: l, frame: 0, hold: 5, shapes: vec![dot(100.0, 50.0)] });
    let i = t.0.project().main.layers[0].items[0].id;
    t.run(Command::Tween(vec![i]));
    t.run(Command::SetPlaces { places: vec![(i, Place::at(v(180.0, 50.0)))], frame: 4 });
    assert_eq!(t.seen(2), [(140, 50)]);
    t.run(Command::Stretch { items: vec![], item: i, edge: Edge::End, by: rate.frames(4) });
    assert_eq!((t.seen(0), t.seen(4), t.seen(8), t.seen(9)), (vec![(100, 50)], vec![(140, 50)], vec![(180, 50)], vec![]));
}

#[test]
fn a_layer_can_be_looked_at_alone() {
    let mut t = T::new();
    let l = t.layer(0);
    let items = t.dots(l, &[(0, 100.0), (1, 200.0)]);
    t.run(Command::MakeScene(items));
    t.run(Command::AddLayer { beside: None, below: false, guide: false });
    let other = t.0.project().main.layers.iter().find(|x| x.id != l).unwrap().id;
    t.dots(other, &[(0, 400.0)]);
    let p = t.0.project();
    let home = p.main.layers.iter().find(|x| x.items.iter().any(|i| i.instance().is_some())).unwrap().id;
    let there = |f: i64| evaluate_layer(p, None, home, p.rate.frames(f)).iter().map(|d| d.at.apply(d.drawing.shapes()[0].bounds().center()).x.round()).collect::<Vec<_>>();
    assert_eq!((there(0), there(1), there(2)), (vec![100.0], vec![200.0], vec![]));
}

#[test]
fn guides_show_while_working_on_them_and_nowhere_else() {
    let mut t = T::new();
    let l = t.layer(0);
    let art = t.dots(l, &[(0, 100.0)])[0];
    t.run(Command::AddLayer { beside: Some(l), below: true, guide: true });
    let guide = t.layer(1);
    // Twice as long, and far off to one side.
    let long = t.dots(guide, &[(0, 500.0), (1, 500.0)]);
    let rate = Rate::whole(24).unwrap();
    assert_eq!(t.seen(0), [(500, 50), (100, 50)]);
    assert_eq!((t.0.project().main.end(), t.0.project().main.last_end()), (rate.frames(1), rate.frames(2)));

    // Inside a scene it stays a guide, and the scene ends without it.
    let i = t.run(Command::MakeScene(vec![art, long[0], long[1]]));
    let p = t.0.project().clone();
    assert_eq!(t.seen(0), [(100, 50)]);
    let (at, item) = p.main.item(i).unwrap();
    assert!(!p.main.layers[at].guide, "the scene went on the guide layer");
    let scene = item.instance().unwrap().scene;
    assert_eq!(p.scene_len(scene), rate.frames(1));
    assert_eq!(evaluate_in(&p, Some(scene), Tick::ZERO).drawings.len(), 2);
    assert_eq!(p.scene_bounds(scene, Tick::ZERO).center().x.round(), 100.0);

    // One made only from guides is a normal scene that stands on a guide layer.
    t.0.undo();
    let i = t.run(Command::MakeScene(long));
    let p = t.0.project();
    assert!(p.main.layers[p.main.item(i).unwrap().0].guide);
    assert!(p.scenes[0].timeline.layers.iter().all(|l| !l.guide));
}

#[test]
fn keeping_the_frames_keeps_what_every_frame_shows() {
    let mut t = T::new();
    let l = t.layer(0);
    let cels = t.dots(l, &[(0, 100.0), (1, 200.0), (2, 300.0)]);
    let i = t.run(Command::MakeScene(cels));
    let rate = Rate::whole(24).unwrap();
    t.run(Command::ResizeItem { item: i, edge: Edge::End, by: rate.frames(9) });
    t.run(Command::AddKey { item: i, frame: 11 });
    t.run(Command::SetPlaces { places: vec![(i, Place::at(v(400.0, 250.0)))], frame: 11 });
    let before: Vec<_> = (0..13).map(|f| t.seen(f)).collect();
    for r in [Rate::whole(12).unwrap(), Rate::COMMON[4], Rate::whole(60).unwrap()] {
        t.run(Command::SetRateKeepingFrames { rate: r, clips: false });
        assert_eq!((0..13).map(|f| t.seen(f)).collect::<Vec<_>>(), before, "at {r}");
    }
}

#[test]
fn a_long_guide_never_makes_the_film_longer() {
    let mut t = T::new();
    let l = t.layer(0);
    let art = t.dots(l, &[(0, 100.0)])[0];
    t.run(Command::AddLayer { beside: Some(l), below: true, guide: true });
    let guide = t.layer(1);
    let long = t.dots(guide, &[(0, 500.0), (1, 500.0), (2, 500.0)]);
    let before = t.0.project().main.end();
    let i = t.run(Command::MakeScene([vec![art], long].concat()));
    let p = t.0.project();
    assert_eq!((p.main.end(), p.main.item(i).unwrap().1.len), (before, before));
}
