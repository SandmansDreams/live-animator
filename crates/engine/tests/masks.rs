//! Mask layers: which layers they mask, and what a picture says about them.

use engine::Masking::{Mask, Masked, None as Plain};
use engine::*;
use geom::{Path, Vec2};
use std::sync::Arc;

const RATE: Rate = Rate::COMMON[2];

/// Layers called a, b, c and so on from the top. Each has a square, 100 apart.
struct T(Editor);

impl T {
    fn new(count: usize) -> T {
        let mut t = T(Editor::new(Project::new(RATE, (640, 360))));
        for _ in 1..count {
            t.run(Command::AddLayer { beside: None, below: false, guide: false });
        }
        for n in 0..count {
            let layer = t.id(n);
            t.run(Command::RenameLayer { layer, name: char::from(b'a' + n as u8).to_string() });
            t.square(n, n as f32 * 100.0);
        }
        t
    }
    fn square(&mut self, n: usize, x: f32) {
        let shape = Shape::fill(Path::rect(x, 0.0, 50.0, 50.0), Paint::Color(Color([200, 0, 0, 255])));
        self.run(Command::Draw { layer: self.id(n), frame: 0, hold: 1, shapes: vec![shape] });
    }
    fn run(&mut self, c: Command) -> editor::Changed {
        self.0.run(&c).unwrap()
    }
    fn main(&self) -> &Timeline {
        &self.0.project().main
    }
    fn id(&self, n: usize) -> Id {
        self.main().layers[n].id
    }
    fn set(&mut self, n: usize, masking: Masking) -> Result<editor::Changed, Refused> {
        self.0.run(&Command::SetMasking { layer: self.id(n), masking })
    }
    fn go(&mut self, n: usize, to: usize) {
        self.run(Command::MoveLayer { layer: self.id(n), to });
    }
    /// The layers from the top, masks in capitals and masked ones after a dot.
    fn layers(&self) -> String {
        let one = |l: &Arc<Layer>| match l.masking {
            Mask => l.name.to_uppercase(),
            Masked => format!(".{}", l.name),
            Plain => l.name.clone(),
        };
        self.main().layers.iter().map(one).collect::<Vec<_>>().join(" ")
    }
    fn picture(&self) -> Picture {
        evaluate(self.0.project(), Tick::ZERO)
    }
}

/// a, a mask for b and c, and d.
fn masked() -> T {
    let mut t = T::new(5);
    t.set(1, Mask).unwrap();
    t.set(3, Masked).unwrap();
    assert_eq!(t.layers(), "a B .c .d e");
    t
}

#[test]
fn a_new_mask_masks_the_layer_under_it() {
    let mut t = T::new(3);
    t.set(0, Mask).unwrap();
    assert_eq!(t.layers(), "A .b c");
    assert_eq!((t.main().mask_of(1), t.main().masked_by(0)), (Some(0), 1..2));
    t.set(0, Plain).unwrap();
    assert_eq!(t.layers(), "a b c");
    let made = t.run(Command::AddMask { over: t.id(2) }).layer.unwrap();
    assert_eq!((t.layers().as_str(), made), ("a b MASK 1 .c", t.id(2)));
    // One that's masked can't get another.
    assert!(t.0.run(&Command::AddMask { over: t.id(3) }).is_err());
    // There's nothing under the last one, and nothing over the first one.
    let mut t = T::new(2);
    assert!(t.set(1, Mask).is_err() && t.set(0, Masked).is_err() && t.set(1, Masked).is_err());
}

#[test]
fn layers_join_and_leave_a_mask_as_they_move() {
    let mut t = masked();
    t.go(0, 2);
    assert_eq!(t.layers(), "B .c .a .d e", "dropped in between");
    t.go(2, 0);
    assert_eq!(t.layers(), "a B .c .d e", "and out again");
    t.go(2, 3);
    assert_eq!(t.layers(), "a B .d .c e", "still at the end of it");
    t.go(3, 4);
    assert_eq!(t.layers(), "a B .d e c");
    t.go(0, 1);
    assert_eq!(t.layers(), "B .a .d e c", "right under the mask");
    t.go(4, 3);
    assert_eq!(t.layers(), "B .a .d c e", "under the last one it stays out");
}

#[test]
fn a_mask_takes_its_layers_along() {
    let mut t = masked();
    t.go(1, 0);
    assert_eq!(t.layers(), "B .c .d a e");
    t.go(0, 4);
    assert_eq!(t.layers(), "a e B .c .d");
    t.set(0, Mask).unwrap();
    // It doesn't fit inside another mask, so it goes to the nearest end of it.
    t.go(0, 1);
    assert_eq!(t.layers(), "A .e B .c .d");
    t.go(0, 2);
    assert_eq!(t.layers(), "B .c .d A .e");
    t.go(3, 1);
    assert_eq!(t.layers(), "A .e B .c .d");
}

#[test]
fn taking_one_out_of_the_middle_leaves_the_rest() {
    let mut t = masked();
    t.set(2, Plain).unwrap();
    assert_eq!(t.layers(), "a B .d c e");
    t.0.undo();
    t.run(Command::DeleteLayer(t.id(1)));
    assert_eq!(t.layers(), "a c d e", "nothing is masked without a mask");
    t.0.undo();
    let guide = t.id(1);
    t.run(Command::SetGuide { layer: guide, guide: true });
    assert_eq!(t.layers(), "a b c d e");
    t.set(1, Mask).unwrap();
    assert!(!t.main().layers[1].guide);
    // Deleting a mask that's right under another's layers doesn't hand them over.
    let mut t = T::new(4);
    t.set(0, Mask).unwrap();
    t.set(2, Mask).unwrap();
    assert_eq!(t.layers(), "A .b C .d");
    t.run(Command::DeleteLayer(t.id(2)));
    assert_eq!(t.layers(), "A .b d");
}

#[test]
fn new_layers_next_to_masked_ones_are_masked() {
    let mut t = masked();
    let add = |t: &mut T, n: usize, below: bool| {
        let id = t.run(Command::AddLayer { beside: Some(t.id(n)), below, guide: false }).layer.unwrap();
        let l = t.main().layer(id).unwrap().masking;
        t.0.undo();
        l
    };
    assert_eq!((add(&mut t, 1, false), add(&mut t, 1, true)), (Plain, Masked), "over and under the mask");
    assert_eq!((add(&mut t, 2, false), add(&mut t, 3, true)), (Masked, Masked), "first and last");
    assert_eq!(add(&mut t, 4, false), Plain, "over the one after it");
}

#[test]
fn a_picture_says_which_drawings_are_the_mask() {
    let mut t = masked();
    let p = t.picture();
    let names: Vec<f32> = p.drawings.iter().map(|d| d.drawing.shapes()[0].bounds().min.x / 100.0).collect();
    assert_eq!(names, [4.0, 3.0, 2.0, 1.0, 0.0], "bottom first");
    assert_eq!(p.groups, [Group { from: 1, to: 4, look: Look::Masked { by: 1 }, background: false }]);
    // Only what's inside the mask can be seen.
    let at = |x: f32| Vec2::new(x, 25.0);
    assert!(p.is_masked(3, at(125.0)) && p.is_masked(1, at(325.0)) && !p.is_masked(1, at(125.0)) && !p.is_masked(0, at(425.0)));

    // While it's being worked on, it's all there.
    let open = evaluate_open(t.0.project(), None, Tick::ZERO, Some(t.id(1)));
    assert_eq!(open.drawings, p.drawings);
    assert_eq!(open.groups, [Group { from: 3, to: 4, look: Look::Fade(0.5), background: false }]);

    // A hidden mask masks nothing, and an empty one hides everything.
    let layer = t.id(1);
    t.run(Command::HideLayer { layer, hidden: true });
    let p = t.picture();
    assert_eq!((p.drawings.len(), p.groups.len()), (4, 0));
    t.0.undo();
    let item = t.main().layers[1].items[0].id;
    t.run(Command::Empty(vec![item]));
    let p = t.picture();
    assert_eq!((p.drawings.len(), p.groups.len()), (2, 0));
    // A mask with nothing under it isn't seen.
    let mut t = T::new(2);
    t.set(0, Mask).unwrap();
    t.run(Command::DeleteLayer(t.id(1)));
    assert!(t.picture().drawings.is_empty());
}

#[test]
fn adding_to_a_picture_keeps_the_mask_right() {
    let t = masked();
    let new = || vec![Placed::new(Arc::new(Drawing::new(vec![])), geom::Affine::IDENTITY, Id(7))];
    let after = |n: usize, join: bool| {
        let mut p = t.picture();
        p.insert(n, new(), join);
        let g = &p.groups[0];
        (g.from, g.to, g.mask())
    };
    assert_eq!(after(0, false), (2, 5, 4..5));
    assert_eq!(after(2, false), (1, 5, 4..5));
    assert_eq!(after(3, true), (1, 5, 4..5), "on top of what's masked");
    assert_eq!(after(4, true), (1, 5, 3..5), "part of the mask");
    assert_eq!(after(4, false), (1, 4, 3..4));
    let mut p = t.picture();
    let first = p.drawings[1].item;
    p.retain(|d| d.item != first);
    assert_eq!((p.groups[0].from, p.groups[0].to, p.groups[0].mask()), (1, 3, 2..3));
}

#[test]
fn a_scene_made_of_a_mask_and_what_it_masks_works_the_same() {
    let mut t = masked();
    let items: Vec<Id> = (1..4).map(|n| t.main().layers[n].items[0].id).collect();
    t.run(Command::MakeScene(items.clone()));
    // It's on a layer of its own over the mask, not in it.
    assert_eq!(t.layers(), "a layer 1 B .c .d e".replace("layer 1", &t.main().layers[1].name));
    let p = t.picture();
    assert_eq!((p.drawings.len(), p.groups.len()), (5, 1));
    assert_eq!(p.groups[0].look, Look::Masked { by: 1 });
    let inside: Vec<Masking> = t.0.project().scenes[0].timeline.layers.iter().map(|l| l.masking).collect();
    assert_eq!(inside, [Mask, Masked, Masked]);
    t.0.undo();
    // Without the mask, the scene goes where its artwork was and is masked there.
    t.run(Command::MakeScene(items[1..].to_vec()));
    assert_eq!(t.layers(), "a B .c .d e");
    assert!(t.0.project().scenes[0].timeline.layers.iter().all(|l| l.masking == Plain));
    assert_eq!(t.picture().groups, [Group { from: 1, to: 4, look: Look::Masked { by: 1 }, background: false }]);
    // The mask by itself is just a drawing.
    t.run(Command::MakeScene(vec![items[0]]));
    assert_eq!(t.0.project().scenes[1].timeline.layers[0].masking, Plain);
    assert_eq!(t.layers(), "a B .c .d e");
}

#[test]
fn a_blended_layer_mixes_with_everything_under_the_mask_too() {
    let mut t = masked();
    let layer = t.id(2);
    t.run(Command::SetBlend { layer, blend: Blend::Multiply });
    // The mask is there once for each: c by itself, and then b, which is blended.
    let p = t.picture();
    let names: Vec<f32> = p.drawings.iter().map(|d| d.drawing.shapes()[0].bounds().min.x / 100.0).collect();
    assert_eq!(names, [4.0, 3.0, 1.0, 2.0, 1.0, 0.0]);
    let group = |from, to, look| Group { from, to, look, background: false };
    let (mask, blend) = (Look::Masked { by: 1 }, Look::Blend(Blend::Multiply));
    assert_eq!(p.groups, [group(1, 3, mask), group(3, 5, blend), group(3, 5, mask)]);
    let at = |x: f32| Vec2::new(x, 25.0);
    assert!(p.is_masked(3, at(225.0)) && !p.is_masked(3, at(125.0)) && p.is_masked(2, at(125.0)));
    // The same goes for one in a scene that's masked.
    let item = t.main().layers[2].items[0].id;
    t.run(Command::AddLayer { beside: Some(layer), below: false, guide: false });
    let extra = t.id(2);
    let shape = Shape::fill(Path::rect(500.0, 0.0, 50.0, 50.0), Paint::Color(Color([0, 200, 0, 255])));
    t.run(Command::Draw { layer: extra, frame: 0, hold: 1, shapes: vec![shape] });
    let other = t.main().layers[2].items[0].id;
    t.run(Command::MakeScene(vec![item, other]));
    let scene = &t.0.project().scenes[0].timeline;
    assert_eq!(scene.layers.iter().map(|l| l.blend).collect::<Vec<_>>(), [Blend::Normal, Blend::Multiply]);
    let looks: Vec<Look> = t.picture().groups.iter().map(|g| g.look).collect();
    assert_eq!(looks, [mask, blend, mask, mask]);
}

#[test]
fn a_scene_goes_where_it_is_not_blended_twice() {
    let mut t = T::new(3);
    let (a, b) = (t.id(0), t.id(1));
    for layer in [a, b] {
        t.run(Command::SetBlend { layer, blend: Blend::Screen });
    }
    let item = |t: &T, n: usize| t.main().layers[n].items[0].id;
    // One item: its layer is still the one that's blended.
    let one = item(&t, 1);
    t.run(Command::MakeScene(vec![one]));
    assert_eq!((t.main().layers.len(), t.main().layers[1].blend, t.0.project().scenes[0].timeline.layers[0].blend), (3, Blend::Screen, Blend::Normal));
    // Two: they're blended in the scene, which goes on a normal layer.
    let both = vec![item(&t, 0), item(&t, 1)];
    t.run(Command::MakeScene(both));
    let home = t.main().layers.iter().find(|l| !l.items.is_empty()).unwrap();
    assert_eq!((home.blend, t.0.project().scenes[1].timeline.layers.iter().filter(|l| l.blend == Blend::Screen).count()), (Blend::Normal, 2));
    assert_eq!(t.picture().groups.iter().filter(|g| g.look == Look::Blend(Blend::Screen)).count(), 2);
    // A mask itself is never blended, as nobody sees it.
    let mut t = masked();
    let layer = t.id(1);
    t.run(Command::SetBlend { layer, blend: Blend::Screen });
    assert_eq!(t.picture().groups.len(), 1);
}
