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
    t.run(Command::ResizeItem { item: i, edge: Edge::End, frames: 4 });
    assert_eq!((7..11).map(|f| t.seen(f)[0].0).collect::<Vec<_>>(), [100, 200, 300, 100]);
    // Trimming the front keeps the rest in time.
    t.run(Command::ResizeItem { item: i, edge: Edge::Start, frames: 1 });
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
        let copy = Item { id: Id::new(), start: Tick::ZERO, len: p.rate.frame(), kind: Kind::Instance(Instance::new(scene, v(0.0, 0.0), v(0.0, 0.0))) };
        assert!(t.0.run(&Command::Paste { layer, frame: 5, items: vec![(0, copy)] }).is_err());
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
    t.run(Command::ResizeItem { item: cel, edge: Edge::End, frames: 20 });
    // A keyframe on a cel turns it into a scene first, in one step.
    let i = t.run(Command::AddKey { item: cel, frame: 10 });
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
    t.run(Command::ResizeItem { item: cel, edge: Edge::End, frames: 9 });
    let i = t.run(Command::AddKey { item: cel, frame: 8 });
    t.run(Command::SetPlaces { places: vec![(i, Place::at(v(180.0, 50.0)))], frame: 8 });
    assert!(t.0.run(&Command::Draw { layer: l, frame: 2, hold: 1, shapes: vec![dot(0.0, 0.0)] }).is_err());
    assert!(t.0.run(&Command::NewCel { layer: l, frame: 2, hold: 1, copy: false }).is_err());
    let before: Vec<_> = (0..10).map(|f| t.seen(f)).collect();
    // Something dropped in the middle cuts it in two, and both halves carry on as they were.
    t.run(Command::AddLayer { above: Some(l) });
    let top = t.layer(0);
    let other = t.dots(top, &[(4, 500.0)])[0];
    t.run(Command::MoveItems { items: vec![other], frames: 0, layers: 1, insert: false });
    for f in [0, 1, 2, 3, 5, 6, 7, 8, 9] {
        assert_eq!(t.seen(f), before[f as usize], "frame {f} moved");
    }
    assert_eq!(t.seen(4), [(500, 50)]);
}
