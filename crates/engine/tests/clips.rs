//! Video, sound and images on the timeline: linking, trimming, stretching, splitting.

use engine::clip::{gain, level_at};
use engine::*;

const SECOND: i64 = Tick::PER_SECOND;

fn s(seconds: f64) -> Tick {
    Tick::from_seconds(seconds)
}
fn media(kind: MediaKind, seconds: f64, fps: u32, sounds: usize) -> Media {
    let size = if kind == MediaKind::Audio { (0, 0) } else { (640, 360) };
    let rate = (kind == MediaKind::Video).then(|| Rate::whole(fps).unwrap());
    Media { id: Id::new(), name: "clip".into(), path: "clip".into(), kind, len: s(seconds), size, rate, sounds }
}
struct T(Editor);
impl T {
    fn new() -> T {
        T(Editor::new(Project::new(Rate::whole(24).unwrap(), (1280, 720))))
    }
    fn run(&mut self, c: Command) -> Vec<Id> {
        self.0.run(&c).unwrap().items
    }
    fn layer(&self, n: usize) -> Id {
        self.0.project().main.layers[n].id
    }
    fn place(&mut self, m: &Media, n: usize, at: f64, onto: Onto) -> Vec<Id> {
        let layer = self.layer(n);
        self.run(Command::PlaceMedia { media: vec![m.clone()], layer, at: s(at), skip: Tick::ZERO, onto })
    }
    fn item(&self, id: Id) -> Item {
        self.0.project().main.item(id).unwrap().1.clone()
    }
    /// Each item on each layer as (start, end) in seconds.
    fn spans(&self) -> Vec<Vec<(f64, f64)>> {
        let round = |t: Tick| (t.seconds() * 1000.0).round() / 1000.0;
        self.0.project().main.layers.iter().map(|l| l.items.iter().map(|i| (round(i.start), round(i.end()))).collect()).collect()
    }
    /// Which moment of which media shows on a frame.
    fn shown(&self, frame: i64) -> Option<f64> {
        let p = self.0.project();
        let d = evaluate(p, p.rate.frames(frame)).drawings;
        d.last().and_then(|d| d.drawing.still()).map(|s| s.at.seconds())
    }
}

#[test]
fn a_video_arrives_linked_to_its_sounds() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 4.0, 24, 2);
    let made = t.place(&v, 0, 0.0, Onto::FreeSpace);
    assert_eq!(made.len(), 3);
    assert_eq!(t.spans(), [[(0.0, 4.0)], [(0.0, 4.0)], [(0.0, 4.0)]]);
    let names: Vec<_> = t.0.project().main.layers.iter().map(|l| l.name.clone()).collect();
    assert_eq!(names, ["Layer 1", "Sound 1", "Sound 2"]);
    // Moving any of them moves them all, to between frames too.
    t.run(Command::MoveItems { items: vec![made[1]], by: s(0.51), layers: 0, insert: false });
    assert_eq!(t.spans(), [[(0.51, 4.51)], [(0.51, 4.51)], [(0.51, 4.51)]]);
    // Unlinked, each goes its own way.
    t.run(Command::Unlink(vec![made[0]]));
    t.run(Command::MoveItems { items: vec![made[2]], by: s(1.0), layers: 0, insert: false });
    assert_eq!(t.spans()[2], [(1.51, 5.51)]);
    assert_eq!(t.spans()[1], [(0.51, 4.51)]);
    // Another video finds the sound layers it can use.
    t.place(&v, 0, 6.0, Onto::FreeSpace);
    assert_eq!(t.0.project().main.layers.len(), 3);
    // One undo step puts back the import and the placing.
    t.0.undo();
    t.0.undo();
    t.0.undo();
    t.0.undo();
    t.0.undo();
    assert!(t.0.project().media.is_empty() && t.0.project().main.layers.len() == 1);
}

#[test]
fn under_the_last_layer_everything_gets_a_new_one() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 4.0, 24, 2);
    let a = media(MediaKind::Audio, 1.0, 0, 1);
    let names = |t: &T| t.0.project().main.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    t.place(&v, 0, 0.0, Onto::FreeSpace);
    // There's room on the layers it has, but it makes three more under them.
    let made = t.place(&v, 0, 6.0, Onto::Bottom);
    assert_eq!(names(&t), ["Layer 1", "Sound 1", "Sound 2", "Layer 2", "Sound 3", "Sound 4"]);
    assert_eq!(t.spans()[3..], [[(6.0, 10.0)], [(6.0, 10.0)], [(6.0, 10.0)]]);
    assert!(t.item(made[0]).link.is_some() && t.item(made[0]).link == t.item(made[2]).link);
    t.0.undo();
    assert_eq!(names(&t).len(), 3);
    // Several at once share the new layers, with the picture above the sounds.
    let layer = t.layer(0);
    t.run(Command::PlaceMedia { media: vec![a, v.clone(), v], layer, at: Tick::ZERO, skip: Tick::ZERO, onto: Onto::Bottom });
    assert_eq!(names(&t)[3..], ["Layer 2", "Sound 3", "Sound 4"]);
    assert_eq!(t.spans()[3..], [vec![(1.0, 5.0), (5.0, 9.0)], vec![(0.0, 1.0), (1.0, 5.0), (5.0, 9.0)], vec![(1.0, 5.0), (5.0, 9.0)]]);
}

#[test]
fn clips_show_the_right_moment_and_drop_frames_to_fit() {
    let mut t = T::new();
    // 48 frames a second in a project with 24, so every other one shows.
    let v = media(MediaKind::Video, 2.0, 48, 0);
    let id = t.place(&v, 0, 0.0, Onto::FreeSpace)[0];
    // Just inside each picture, not on its very edge.
    let inside = 0.001;
    for f in 0..48 {
        assert!((t.shown(f).unwrap() - f as f64 / 24.0 - inside).abs() < 1e-6, "frame {f}");
    }
    assert_eq!(t.shown(48), None);
    // It fills the stage.
    let p = t.0.project();
    let b = engine::scene::bounds_of(&evaluate(p, Tick::ZERO).drawings);
    assert_eq!((b.min.x, b.min.y, b.max.x, b.max.y), (0.0, 0.0, 1280.0, 720.0));
    // Twice as fast: the frame a inside of the way in was a half.
    t.run(Command::SetSpeed { items: vec![id], speed: 2.0 });
    assert_eq!(t.item(id).len, s(1.0));
    assert!((t.shown(12).unwrap() - 1.0 - inside).abs() < 1e-6);
    // And back again exactly.
    t.run(Command::Stretch { items: vec![], item: id, edge: Edge::End, by: s(1.0) });
    assert_eq!((t.item(id).len, t.item(id).clip().unwrap().speed), (s(2.0), 1.0));
}

#[test]
fn trimming_stops_at_the_ends_of_the_media() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 4.0, 24, 1);
    let made = t.place(&v, 0, 2.0, Onto::FreeSpace);
    t.run(Command::ResizeItem { item: made[0], edge: Edge::End, by: s(9.0) });
    assert_eq!(t.spans(), [[(2.0, 6.0)], [(2.0, 6.0)]]);
    t.run(Command::ResizeItem { item: made[0], edge: Edge::Start, by: s(1.25) });
    assert_eq!(t.spans(), [[(3.25, 6.0)], [(3.25, 6.0)]]);
    assert_eq!(t.item(made[1]).clip().unwrap().from, s(1.25));
    t.run(Command::ResizeItem { item: made[1], edge: Edge::Start, by: s(-9.0) });
    assert_eq!(t.spans(), [[(2.0, 6.0)], [(2.0, 6.0)]]);
    // After unlinking, only the one that's dragged changes.
    t.run(Command::Unlink(vec![made[0]]));
    t.run(Command::ResizeItem { item: made[1], edge: Edge::End, by: s(-1.0) });
    assert_eq!(t.spans(), [[(2.0, 6.0)], [(2.0, 5.0)]]);
}

#[test]
fn splitting_cuts_linked_items_and_keeps_each_half_linked() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 4.0, 24, 1);
    let made = t.place(&v, 0, 0.0, Onto::FreeSpace);
    // Between two frames.
    let halves = t.run(Command::Split { items: vec![made[0]], at: s(1.51) });
    assert_eq!(t.spans(), [[(0.0, 1.51), (1.51, 4.0)], [(0.0, 1.51), (1.51, 4.0)]]);
    assert_eq!(halves.len(), 2);
    assert_eq!(t.item(halves[1]).clip().unwrap().from, s(1.51));
    t.run(Command::MoveItems { items: vec![halves[0]], by: s(1.0), layers: 0, insert: false });
    assert_eq!(t.spans(), [[(0.0, 1.51), (2.51, 5.0)], [(0.0, 1.51), (2.51, 5.0)]]);
    assert!(t.0.run(&Command::Split { items: vec![made[0]], at: s(9.0) }).is_err());
}

#[test]
fn inserting_keeps_everything_later_in_step() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 2.0, 24, 1);
    let music = media(MediaKind::Audio, 10.0, 0, 1);
    t.place(&v, 0, 0.0, Onto::Overwrite);
    t.place(&v, 0, 2.0, Onto::Overwrite);
    let l = t.layer(1);
    t.run(Command::AddLayer { beside: Some(l), below: false, guide: false });
    t.run(Command::MoveLayer { layer: t.layer(1), to: 2 });
    t.place(&music, 2, 0.0, Onto::Overwrite);
    // In the middle of the first: it splits, and its sound does too. The music stays.
    t.place(&v, 0, 1.0, Onto::Insert);
    let expect = vec![(0.0, 1.0), (1.0, 3.0), (3.0, 4.0), (4.0, 6.0)];
    assert_eq!(t.spans(), [expect.clone(), expect, vec![(0.0, 10.0)]]);
}

#[test]
fn a_picture_can_change_layer_without_its_sound() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 2.0, 24, 1);
    let made = t.place(&v, 0, 0.0, Onto::Overwrite);
    t.run(Command::AddLayer { beside: None, below: false, guide: false });
    t.run(Command::MoveItems { items: vec![made[0]], by: Tick::ZERO, layers: -1, insert: false });
    assert_eq!(t.spans(), [vec![(0.0, 2.0)], vec![], vec![(0.0, 2.0)]]);
    // It can't land on its own sound.
    t.run(Command::MoveItems { items: vec![made[0]], by: s(1.0), layers: 2, insert: false });
    assert_eq!(t.spans(), [vec![(1.0, 3.0)], vec![], vec![(1.0, 3.0)]]);
}

#[test]
fn drawings_stay_on_frames_when_moved_with_clips() {
    let mut t = T::new();
    let sound = media(MediaKind::Audio, 1.0, 0, 1);
    let id = t.place(&sound, 0, 0.31, Onto::Overwrite)[0];
    t.run(Command::AddLayer { beside: None, below: false, guide: false });
    let layer = t.layer(0);
    let cel = t.run(Command::NewCel { layer, frame: 5, hold: 3, copy: false })[0];
    t.run(Command::Link(vec![id, cel]));
    t.run(Command::MoveItems { items: vec![id], by: s(1.01), layers: 0, insert: false });
    let rate = t.0.project().rate;
    assert_eq!(t.item(cel).start, rate.frames(5 + 24));
    // The clip keeps the same distance from it.
    assert_eq!(t.item(id).start, s(0.31) + rate.frames(24));
}

#[test]
fn a_clip_between_frames_leaves_no_blank_frame() {
    let mut t = T::new();
    let layer = t.layer(0);
    let red = Paint::Color(Color([255, 0, 0, 255]));
    let square = Shape::fill(geom::Path::rect(0.0, 0.0, 10.0, 10.0), red);
    t.run(Command::Draw { layer, frame: 0, hold: 24, shapes: vec![square] });
    let v = media(MediaKind::Video, 0.25, 24, 0);
    // Starts a third of the way into frame 8.
    t.place(&v, 0, 8.33 / 24.0, Onto::Overwrite);
    let p = t.0.project();
    for f in 0..24 {
        let d = evaluate(p, p.rate.frames(f)).drawings;
        assert_eq!(d.len(), 1, "frame {f}");
        assert_eq!(d[0].drawing.still().is_some(), (9..15).contains(&f), "frame {f}");
    }
}

#[test]
fn breaking_into_frames_shows_the_same_pictures() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 2.0, 30, 1);
    let made = t.place(&v, 0, 0.51, Onto::Overwrite);
    t.run(Command::AddKey { item: made[0], frame: 30 });
    let place = Place { at: geom::Vec2::new(100.0, 100.0), scale: geom::Vec2::new(0.5, 0.5), turn: 10.0, skew: 0.0 };
    t.run(Command::SetPlaces { places: vec![(made[0], place)], frame: 30 });
    let seen = |t: &T| -> Vec<_> {
        let p = t.0.project();
        (0..70)
            .map(|f| evaluate(p, p.rate.frames(f)).drawings.first().map(|d| {
                let still = d.drawing.still().unwrap();
                (still.at, d.at.mul(&still.place).apply(geom::Vec2::new(10.0, 10.0)))
            }))
            .collect()
    };
    let before = seen(&t);
    let g = t.run(Command::BreakIntoFrames(vec![made[0]]))[0];
    assert_eq!(seen(&t), before);
    assert!(matches!(&t.item(g).kind, Kind::Group(c) if c.len() == 48));
    // Still linked to its sound, and now it can be drawn on.
    assert_eq!(t.item(g).link, t.item(made[1]).link);
    let layer = t.layer(0);
    let ink = Shape::fill(geom::Path::rect(0.0, 0.0, 10.0, 10.0), Paint::Color(Color([255, 0, 0, 255])));
    t.run(Command::Draw { layer, frame: 20, hold: 1, shapes: vec![ink] });
    let p = t.0.project();
    let d = &evaluate(p, p.rate.frames(20)).drawings[0].drawing;
    assert!(d.still().is_some() && d.shapes().len() == 1);
    assert!(t.0.run(&Command::BreakIntoFrames(vec![made[1]])).is_err(), "a sound has no frames");
}

#[test]
fn hidden_layers_are_silent_and_scenes_are_heard() {
    let mut t = T::new();
    let beep = media(MediaKind::Audio, 1.0, 0, 1);
    let id = t.place(&beep, 0, 0.5, Onto::Overwrite)[0];
    let all = |t: &T, a: f64, b: f64| -> Vec<(f64, f64, f64)> {
        heard(t.0.project(), None, s(a), s(b)).sounds.iter().map(|h| (h.start.seconds(), h.end.seconds(), h.from.seconds())).collect()
    };
    assert_eq!(all(&t, 0.0, 9.0), [(0.5, 1.5, 0.0)]);
    assert_eq!(all(&t, 0.0, 0.5), []);
    t.run(Command::HideLayer { layer: t.layer(0), hidden: true });
    assert_eq!(all(&t, 0.0, 9.0), []);
    t.run(Command::HideLayer { layer: t.layer(0), hidden: false });
    // In a scene that loops, it plays every time around and stops where the instance does.
    let i = t.run(Command::MakeScene(vec![id]))[0];
    assert_eq!(all(&t, 0.0, 9.0), [(0.5, 1.5, 0.0)]);
    t.run(Command::ResizeItem { item: i, edge: Edge::End, by: s(1.5) });
    assert_eq!(all(&t, 0.0, 9.0), [(0.5, 1.5, 0.0), (1.5, 2.5, 0.0), (2.5, 3.0, 0.0)]);
    assert_eq!(all(&t, 1.6, 1.7), [(1.5, 2.5, 0.0)]);
    t.run(Command::ResizeItem { item: i, edge: Edge::Start, by: s(0.25) });
    assert_eq!(all(&t, 0.0, 1.0), [(0.75, 1.5, 0.25)]);
    t.run(Command::SetLooping { item: i, looping: false });
    assert_eq!(all(&t, 0.0, 9.0), [(0.75, 1.5, 0.25)]);
}

#[test]
fn volume_follows_its_curve_and_survives_cutting() {
    let levels = [Level { at: s(1.0), db: 0.0 }, Level { at: s(2.0), db: -20.0 }];
    assert_eq!(level_at(&levels, s(0.0)), 0.0);
    assert!((level_at(&levels, s(1.5)) + 10.0).abs() < 1e-3);
    assert_eq!((level_at(&levels, s(5.0)), level_at(&[], s(5.0))), (-20.0, 0.0));
    assert_eq!((gain(0.0), gain(-60.0)), (1.0, 0.0));
    assert!((gain(-20.0) - 0.1).abs() < 1e-6);

    let mut t = T::new();
    let id = t.place(&media(MediaKind::Audio, 4.0, 0, 1), 0, 0.0, Onto::Overwrite)[0];
    t.run(Command::SetLevels { item: id, levels: levels.to_vec() });
    let loud = |t: &T, at: f64| heard(t.0.project(), None, s(at), Tick(s(at).0 + 1)).sounds.first().map(|h| h.gain_at(s(at)));
    let before: Vec<_> = (0..40).map(|n| loud(&t, n as f64 / 10.0)).collect();
    t.run(Command::Split { items: vec![id], at: s(1.55) });
    let after: Vec<_> = (0..40).map(|n| loud(&t, n as f64 / 10.0)).collect();
    for (a, b) in before.iter().zip(&after) {
        assert!((a.unwrap() - b.unwrap()).abs() < 1e-4);
    }
}

#[test]
fn copies_link_to_each_other_and_not_to_the_originals() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 1.0, 24, 1);
    let made = t.place(&v, 0, 0.0, Onto::Overwrite);
    let items = made.iter().enumerate().map(|(down, id)| CopiedItem { down, guide: false, item: t.item(*id) }).collect();
    let copies = t.run(Command::Paste { layer: t.layer(0), frame: 48, items });
    assert_eq!(t.item(copies[0]).link, t.item(copies[1]).link);
    assert_ne!(t.item(copies[0]).link, t.item(made[0]).link);
    t.run(Command::DeleteItems(vec![copies[0]]));
    assert_eq!(t.spans(), [[(0.0, 1.0)], [(0.0, 1.0)]]);
    let m = t.0.project().media[0].id;
    assert!(t.0.run(&Command::DeleteMedia(m)).is_err(), "removed a file that's in use");
    t.run(Command::DeleteItems(vec![made[0]]));
    t.run(Command::DeleteMedia(m));
    assert!(t.0.project().media.is_empty());
}

#[test]
fn changing_the_frame_rate_leaves_clips_where_they_are() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 2.0, 30, 1);
    t.place(&v, 0, 0.123, Onto::Overwrite);
    let before = t.spans();
    t.run(Command::SetRate(Rate::whole(30).unwrap()));
    assert_eq!(t.spans(), before);
    assert_eq!(t.0.project().main.layers[0].items[0].start, Tick((0.123 * SECOND as f64).round() as i64));
}

#[test]
fn a_recording_gets_its_own_layer_and_can_start_late() {
    let p = Project::new(Rate::whole(24).unwrap(), (100, 100));
    let layer = p.main.layers[0].id;
    let m = Media { id: Id::new(), name: "Voice.wav".into(), path: "Voice.wav".into(), kind: MediaKind::Audio, len: Tick::from_seconds(5.0), size: (0, 0), rate: None, sounds: 1 };
    let (at, skip) = (Tick::from_seconds(1.01), Tick::from_seconds(0.25));
    let done = Command::PlaceMedia { media: vec![m], layer, at, skip, onto: Onto::NewLayer }.apply(&p).unwrap().project;
    let names: Vec<&str> = done.main.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Sound 1", "Layer 1"]);
    let i = &done.main.layers[0].items[0];
    assert_eq!((i.start, i.len, i.clip().unwrap().from), (at, Tick::from_seconds(4.75), skip));
}

#[test]
fn sounds_in_a_slower_scene_play_slower() {
    let mut t = T::new();
    let id = t.place(&media(MediaKind::Audio, 4.0, 0, 1), 0, 1.0, Onto::Overwrite)[0];
    t.run(Command::SetLevels { item: id, levels: vec![Level { at: s(1.0), db: 0.0 }, Level { at: s(2.0), db: -20.0 }] });
    let i = t.run(Command::MakeScene(vec![id]))[0];
    t.run(Command::SetSpeed { items: vec![i], speed: 0.5 });
    let heard_in = |t: &T, a: f64, b: f64| heard(t.0.project(), None, s(a), s(b)).sounds;
    let all = heard_in(&t, 0.0, 20.0);
    let near = |a: Tick, b: f64| (a.seconds() - b).abs() < 1e-6;
    assert_eq!(all.len(), 1);
    assert!(near(all[0].start, 1.0) && near(all[0].end, 9.0) && near(all[0].from, 0.0) && all[0].speed == 0.5);
    // Its volume changes later too, at the same place in the sound.
    assert!((all[0].gain_at(s(4.0)) - gain(-10.0)).abs() < 1e-3);
    // Cut from the front, it starts partway in.
    t.run(Command::ResizeItem { item: i, edge: Edge::Start, by: s(2.0) });
    let all = heard_in(&t, 0.0, 20.0);
    assert!(near(all[0].start, 3.0) && near(all[0].from, 1.0), "{all:?}");
    // Around again, in a scene in a scene.
    t.run(Command::ResizeItem { item: i, edge: Edge::End, by: s(8.0) });
    let outer = t.run(Command::MakeScene(vec![i]))[0];
    t.run(Command::SetSpeed { items: vec![outer], speed: 2.0 });
    let all = heard_in(&t, 0.0, 20.0);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all.iter().all(|h| h.speed == 1.0));
    assert!(near(all[0].start, 3.0) && near(all[0].from, 1.0) && near(all[0].end, 6.0));
    assert!(near(all[1].start, 6.0) && near(all[1].from, 0.0) && near(all[1].end, 10.0), "{all:?}");
}

#[test]
fn keeping_the_frames_leaves_clips_alone_unless_asked() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 2.0, 24, 1);
    let made = t.place(&v, 0, 1.0, Onto::Overwrite);
    t.run(Command::SetLevels { item: made[1], levels: vec![Level { at: s(0.0), db: 0.0 }, Level { at: s(2.0), db: -12.0 }] });
    let before = t.spans();
    let rate = Rate::whole(48).unwrap();
    t.run(Command::SetRateKeepingFrames { rate, clips: false });
    assert_eq!((t.spans(), t.item(made[0]).clip().unwrap().speed), (before, 1.0));
    t.0.undo();
    t.run(Command::SetRateKeepingFrames { rate, clips: true });
    assert_eq!(t.spans(), [[(0.5, 1.5)], [(0.5, 1.5)]]);
    let sound = t.item(made[1]);
    assert_eq!((sound.clip().unwrap().speed, sound.sound().unwrap().levels[1].at), (2.0, s(1.0)));
    // The same frame still shows the same picture.
    assert!((t.shown(30).unwrap() - 0.25).abs() < 0.01);
    // Too fast for a clip is refused, not done halfway.
    let slow = Rate::whole(1).unwrap();
    t.run(Command::SetRateKeepingFrames { rate: slow, clips: false });
    assert!(t.0.run(&Command::SetRateKeepingFrames { rate: Rate::whole(240).unwrap(), clips: true }).is_err());
}

#[test]
fn drawings_that_move_onto_a_clip_never_cut_it() {
    let mut t = T::new();
    let v = media(MediaKind::Video, 4.0, 24, 0);
    let clip = t.place(&v, 0, 0.0, Onto::Overwrite)[0];
    let layer = t.layer(0);
    t.run(Command::NewCel { layer, frame: 96, hold: 24, copy: false });
    // At twice the speed the drawing is due in the middle of the video.
    t.run(Command::SetRateKeepingFrames { rate: Rate::whole(48).unwrap(), clips: false });
    assert_eq!(t.spans(), [[(2.0, 2.5)], [(0.0, 4.0)]]);
    assert_eq!(t.item(clip).len, s(4.0));
    let names: Vec<_> = t.0.project().main.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Layer 1", "Layer 1 clips"]);
}

#[test]
fn a_scene_of_clips_keeps_its_length_with_them() {
    let mut t = T::new();
    let id = t.place(&media(MediaKind::Audio, 3.0, 0, 1), 0, 1.0, Onto::Overwrite)[0];
    t.run(Command::MakeScene(vec![id]));
    t.run(Command::SetRateKeepingFrames { rate: Rate::whole(12).unwrap(), clips: false });
    assert_eq!(t.spans(), [[(1.0, 4.0)]]);
    assert_eq!(t.0.project().scene_len(t.0.project().scenes[0].id), s(3.0));
}

#[test]
fn guide_sounds_are_only_heard_on_their_own_timeline() {
    let mut t = T::new();
    let id = t.place(&media(MediaKind::Audio, 3.0, 0, 1), 0, 0.0, Onto::Overwrite)[0];
    t.run(Command::SetGuide { layer: t.layer(0), guide: true });
    assert_eq!(heard(t.0.project(), None, Tick::ZERO, s(1.0)).sounds.len(), 1);
    let layer = t.layer(0);
    t.run(Command::AddLayer { beside: Some(layer), below: false, guide: false });
    let layer = t.layer(0);
    let cel = t.run(Command::NewCel { layer, frame: 0, hold: 72, copy: false })[0];
    t.run(Command::MakeScene(vec![cel, id]));
    assert_eq!(heard(t.0.project(), None, Tick::ZERO, s(1.0)).sounds.len(), 0);
}

#[test]
fn images_keep_their_frames_like_drawings_do() {
    let mut t = T::new();
    let image = t.place(&media(MediaKind::Image, 1.0, 0, 0), 0, 1.0, Onto::Overwrite)[0];
    t.run(Command::AddKey { item: image, frame: 48 });
    t.run(Command::SetRateKeepingFrames { rate: Rate::whole(48).unwrap(), clips: false });
    // It was 5 seconds long, with its second keyframe a second in.
    assert_eq!(t.spans(), [[(0.5, 3.0)]]);
    let i = t.item(image);
    assert_eq!((i.motion().unwrap().keys[1].at, i.clip().unwrap().speed), (s(0.5), 1.0));
    // A scene of nothing but images goes along too.
    t.run(Command::MakeScene(vec![image]));
    t.run(Command::SetRateKeepingFrames { rate: Rate::whole(24).unwrap(), clips: false });
    assert_eq!(t.spans(), [[(1.0, 6.0)]]);
}

#[test]
fn effects_on_a_timeline_stay_with_its_clips() {
    let fades = |drawing: bool| {
        let mut t = T::new();
        t.place(&media(MediaKind::Video, 4.0, 24, 0), 0, 0.0, Onto::Overwrite);
        if drawing {
            t.run(Command::AddLayer { beside: None, below: false, guide: false });
            t.run(Command::NewCel { layer: t.layer(0), frame: 0, hold: 24, copy: false });
        }
        let on = Target::Timeline(None);
        t.run(Command::AddEffect { on: vec![on], what: What::Fade });
        t.run(Command::AddEffect { on: vec![on], what: What::Opacity });
        let effect = t.0.project().main.effects[1].id;
        t.run(Command::KeyKnob { on, effect, keys: vec!["amount".into()], frame: 48, set: true });
        let now = |t: &T| {
            let all = &t.0.project().main.effects;
            (all[0].get("end", Tick::ZERO), all[1].marks("amount")[0].at.seconds())
        };
        let before = now(&t);
        t.run(Command::SetRateKeepingFrames { rate: Rate::whole(48).unwrap(), clips: false });
        (before, now(&t))
    };
    let (before, after) = fades(false);
    assert_eq!(before, after);
    // With a drawing there too, they go with the drawing.
    let (before, after) = fades(true);
    assert_eq!((before.0 / 2.0, before.1 / 2.0), after);
}

#[test]
fn the_project_knows_when_clips_are_tied_to_drawings() {
    let mut t = T::new();
    let sound = t.place(&media(MediaKind::Audio, 1.0, 0, 1), 0, 0.0, Onto::Overwrite)[0];
    t.run(Command::AddLayer { beside: None, below: false, guide: false });
    let cel = t.run(Command::NewCel { layer: t.layer(0), frame: 0, hold: 24, copy: false })[0];
    assert!(!t.0.project().has_tied_footage());
    t.run(Command::Link(vec![sound, cel]));
    assert!(t.0.project().has_tied_footage());
    t.0.undo();
    t.run(Command::MakeScene(vec![sound, cel]));
    assert!(t.0.project().has_tied_footage());
    t.0.undo();
    // Alone in a scene, it stays as it is, and so does the scene.
    t.run(Command::MakeScene(vec![sound]));
    assert!(!t.0.project().has_tied_footage());
}

#[test]
fn stretching_keeps_the_volume_curve_and_keyframes_in_step() {
    let mut t = T::new();
    let made = t.place(&media(MediaKind::Video, 2.0, 24, 1), 0, 0.0, Onto::Overwrite);
    t.run(Command::AddKey { item: made[0], frame: 24 });
    t.run(Command::SetLevels { item: made[1], levels: vec![Level { at: s(1.0), db: -6.0 }] });
    t.run(Command::Stretch { items: vec![], item: made[0], edge: Edge::End, by: s(2.0) });
    assert_eq!(t.spans(), [[(0.0, 4.0)], [(0.0, 4.0)]]);
    assert_eq!(t.item(made[0]).motion().unwrap().keys.last().unwrap().at, s(2.0));
    let sound = t.item(made[1]);
    assert_eq!((sound.sound().unwrap().levels[0].at, sound.clip().unwrap().speed), (s(2.0), 0.5));
}
