//! What Flash does differently in a mask: only fills count, and they're always solid.

use engine::{Color, Drawing, Id, Item, Kind, Layer, Masking, Paint, Project, Scene, Timeline, palette::color_of, project::Art};
use std::collections::HashMap;
use std::sync::Arc;

/// Makes every mask let through what it did in Flash. Scenes that are used in one and also somewhere
/// else are copied for it.
pub fn settle(p: &mut Project) {
    let mut m = Maker { project: p, made: HashMap::new(), scenes: Vec::new() };
    let all: Vec<Option<Id>> = p.scenes.iter().map(|s| Some(s.id)).chain([None]).collect();
    let mut changed = Vec::new();
    for which in all {
        let Some(t) = p.timeline(which).filter(|t| t.layers.iter().any(|l| l.masking == Masking::Mask)) else { continue };
        let layers = t.layers.iter().map(|l| Some(l).filter(|l| l.masking == Masking::Mask).and_then(|l| m.layer(l)).map_or_else(|| l.clone(), Arc::new)).collect();
        changed.push((which, Arc::new(Timeline { layers, ..(**t).clone() })));
    }
    let (made, mut scenes) = (m.made, m.scenes);
    for (which, t) in changed {
        match which {
            None => p.main = t,
            Some(id) => {
                for s in p.scenes.iter_mut().filter(|s| s.id == id) {
                    *s = Arc::new(Scene { timeline: t.clone(), ..(**s).clone() });
                }
            }
        }
    }
    p.scenes.append(&mut scenes);
    // One that was only here for a mask isn't any more. The copy takes its place.
    let mut copied: Vec<(Id, Id)> = made.into_iter().filter_map(|(from, to)| Some((from, to?))).collect();
    while let Some(n) = copied.iter().position(|(from, _)| p.uses(*from) == 0) {
        let (from, to) = copied.swap_remove(n);
        let Some(at) = p.scenes.iter().position(|s| s.id == from) else { continue };
        let name = p.scenes.remove(at).name.clone();
        if let Some(s) = p.scenes.iter_mut().find(|s| s.id == to) {
            Arc::make_mut(s).name = name;
        }
    }
}

struct Maker<'a> {
    project: &'a Project,
    /// The solid copy of each scene that has been looked at, if it needed one.
    made: HashMap<Id, Option<Id>>,
    scenes: Vec<Arc<Scene>>,
}

impl Maker<'_> {
    fn scene(&mut self, id: Id) -> Option<Id> {
        if let Some(done) = self.made.get(&id) {
            return *done;
        }
        let project = self.project;
        let copy = project.scene(id).and_then(|s| {
            let new: Vec<Option<Layer>> = s.timeline.layers.iter().map(|l| self.layer(l)).collect();
            if new.iter().all(Option::is_none) {
                return None;
            }
            let layers = s.timeline.layers.iter().zip(new).map(|(old, new)| Arc::new(Layer { id: Id::new(), ..new.unwrap_or_else(|| (**old).clone()) })).collect();
            let scene = Scene { id: Id::new(), name: format!("{} (as a mask)", s.name), timeline: Arc::new(Timeline { layers, effects: Vec::new() }) };
            let id = scene.id;
            self.scenes.push(Arc::new(scene));
            Some(id)
        });
        self.made.insert(id, copy);
        copy
    }

    /// `None` if it's right as it is.
    fn layer(&mut self, l: &Layer) -> Option<Layer> {
        let new: Vec<Option<Item>> = l.items.iter().map(|i| self.item(i)).collect();
        if l.effects.is_empty() && new.iter().all(Option::is_none) {
            return None;
        }
        let items = l.items.iter().zip(new).map(|(old, new)| new.unwrap_or_else(|| old.clone())).collect();
        Some(Layer { items, effects: Vec::new(), ..l.clone() })
    }

    fn item(&mut self, i: &Item) -> Option<Item> {
        let kind = match &i.kind {
            Kind::Cel(d) => self.drawing(d).map(Kind::Cel),
            Kind::Group(cels) => {
                let new: Vec<_> = cels.iter().map(|c| self.drawing(&c.drawing)).collect();
                let put = |(c, d): (&engine::Cel, Option<Arc<Drawing>>)| engine::Cel { drawing: d.unwrap_or_else(|| c.drawing.clone()), ..c.clone() };
                new.iter().any(Option::is_some).then(|| Kind::Group(cels.iter().zip(new).map(put).collect()))
            }
            Kind::Instance(n) => self.scene(n.scene).map(|scene| Kind::Instance(engine::Instance { scene, ..n.clone() })),
            Kind::Title(_) | Kind::Clip(_) => None,
        };
        if kind.is_none() && i.effects.is_empty() {
            return None;
        }
        Some(Item { kind: kind.unwrap_or_else(|| i.kind.clone()), effects: Vec::new(), ..i.clone() })
    }

    fn drawing(&self, d: &Drawing) -> Option<Arc<Drawing>> {
        let Art::Vector(shapes) = &d.art else { return None };
        let solid = |p: &Paint| p.is_solid(&self.project.palette);
        if shapes.iter().all(|s| s.width.is_none() && solid(&s.paint)) {
            return None;
        }
        let opaque = |p: &Paint| {
            let Color([r, g, b, _]) = color_of(&self.project.palette, p);
            Paint::Color(Color([r, g, b, 255]))
        };
        let fills = shapes.iter().filter(|s| s.width.is_none());
        Some(Arc::new(Drawing::new(fills.map(|s| engine::Shape { paint: if solid(&s.paint) { s.paint.clone() } else { opaque(&s.paint) }, ..s.clone() }).collect())))
    }
}
