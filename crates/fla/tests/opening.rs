//! Opens files made to use everything the format has, and checks each frame against where AniCraft
//! puts things. The files are AniCraft's own; see THIRD_PARTY.md.

use anicraft_doc as ani;
use engine::{Kind, Project, evaluate, file};
use geom::Rect;
use std::path::PathBuf;

fn sample(name: &str) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files")).join(name)
}
fn open(name: &str) -> (Project, Vec<String>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let o = fla::open(&sample(name), &dir.path().join("media")).unwrap_or_else(|why| panic!("{name}: {why}"));
    (o.project, o.notes, dir)
}
fn original(name: &str) -> ani::Document {
    let path = sample(name);
    if path.is_dir() { anicraft_xfl::import_path(&path).unwrap().0 } else { fla_binary::import(&std::fs::read(path).unwrap()).unwrap().0 }
}

/// The area of each thing on a frame, bottom first, as AniCraft has it.
fn theirs(doc: &ani::Document, frame: u32) -> Vec<Rect> {
    let shown = ani::evaluate(doc, frame);
    let seen = shown.items.iter().filter(|i| i.masks.is_none() && !i.guide && !i.path.cmds.is_empty());
    seen.map(|i| {
        let b = i.path.transformed(&i.transform).bounds();
        Rect::new(b.min.x, b.min.y, b.max.x, b.max.y)
    })
    .collect()
}

/// The same, as we have it. A shape's line and fill count as one thing.
fn ours(p: &Project, frame: i64) -> Vec<Rect> {
    let mut all = Vec::new();
    let picture = evaluate(p, p.rate.frames(frame));
    let is_mask = |n: usize| picture.groups.iter().any(|g| g.mask().contains(&n));
    for (_, d) in picture.drawings.iter().enumerate().filter(|(n, _)| !is_mask(*n)) {
        all.extend(d.drawing.still().map(|s| s.bounds().transformed(&d.at)));
        let shapes = d.drawing.shapes();
        for (n, s) in shapes.iter().enumerate() {
            if n == 0 || shapes[n - 1].path != s.path {
                all.push(s.path.transformed(&d.at).bounds());
            }
        }
    }
    all
}
fn near(a: &Rect, b: &Rect) -> bool {
    a.min.distance(b.min) < 0.6 && a.max.distance(b.max) < 0.6
}

#[test]
fn everything_is_where_it_was_on_every_frame() {
    for name in ["bitmaps", "colour", "filters", "gradients", "guides", "masks", "primitives", "scenes", "shapes", "sounds", "symbols", "tweens", "unknowns", "video"] {
        let (p, _, _dir) = open(name);
        // AniCraft's list leaves out the guide layers as well.
        let p = p.finished(false);
        let doc = original(name);
        let frames = doc.frame_count();
        assert_eq!(p.rate.count(p.main.end()), i64::from(frames), "{name} has another length");
        for frame in 0..frames {
            let (a, b) = (theirs(&doc, frame), ours(&p, i64::from(frame)));
            assert_eq!(a.len(), b.len(), "{name}, frame {frame}\n{a:?}\n{b:?}");
            for (a, b) in a.iter().zip(&b) {
                assert!(near(a, b), "{name}, frame {frame}: {a:?} came out at {b:?}");
            }
        }
    }
}

#[test]
fn guide_layers_stay_guides() {
    let (p, _, _dir) = open("guides");
    let guides = p.main.layers.iter().filter(|l| l.guide).count();
    assert!(guides > 0 && p.main.layers.iter().all(|l| !l.guide || !l.hidden));
    assert!(evaluate(&p, engine::Tick::ZERO).drawings.len() > evaluate(&p.finished(false), engine::Tick::ZERO).drawings.len());
}

#[test]
fn a_file_from_flash_8_opens() {
    let (p, notes, _dir) = open("flash8-tester.fla");
    // AniCraft's list leaves out the guide layers as well.
    let p = p.finished(false);
    let doc = original("flash8-tester.fla");
    assert_eq!((p.stage, p.rate.fps(), p.main.layers.len()), ((550, 400), 12.0, 7));
    let whole = |all: Vec<Rect>| all.iter().fold(Rect::EMPTY, |a, b| a.union(b));
    for frame in 0..24 {
        let (a, b) = (whole(theirs(&doc, frame)), whole(ours(&p, i64::from(frame))));
        // Its fonts can be different ones on this computer, but they take up about the same room.
        assert!(a.min.distance(b.min) < 12.0 && a.max.distance(b.max) < 12.0, "frame {frame}: {a:?} came out at {b:?}");
    }
    assert!(notes.iter().any(|n| n.contains("shape tween")), "{notes:?}");
}

#[test]
fn tweens_stay_tweens() {
    let (p, notes, _dir) = open("tweens");
    let tweened = p.items().filter(|i| i.motion().is_some_and(|m| m.keys.len() > 1)).collect::<Vec<_>>();
    assert!(tweened.len() >= 4, "only {} are tweened", tweened.len());
    let most = tweened.iter().map(|i| i.motion().unwrap().keys.len()).max().unwrap();
    assert!(most <= 13, "one has {most} keyframes in 13 frames");
    // A shape tween has a drawing for each frame.
    assert!(p.items().any(|i| matches!(&i.kind, Kind::Group(c) if c.len() == 12)), "{notes:?}");
}

#[test]
fn it_can_be_saved_and_opened_again() {
    for name in ["symbols", "bitmaps", "sounds", "tweens", "text", "flash8-tester.fla"] {
        let (p, _, dir) = open(name);
        let path = dir.path().join("Saved.live");
        file::save(&p, &path).unwrap();
        let back = file::open(&path).unwrap();
        assert!(back == p, "{name} came back different");
        assert!(p.media.iter().all(|m| m.path.is_file()));
    }
}

#[test]
fn sounds_start_where_they_did() {
    let (p, notes, _dir) = open("sounds");
    let doc = original("sounds");
    // Working out where each one plays is AniCraft's job there, so this asks for the same thing.
    let rate = 44_100;
    let mut theirs: Vec<i64> = anicraft_doc::sound::voices(&doc, rate).iter().map(|v| (v.at as f64 / f64::from(rate) * p.rate.fps()).round() as i64).collect();
    let mut ours: Vec<i64> = p.items().filter(|i| i.sound().is_some()).map(|i| p.rate.nearest(i.start)).collect();
    theirs.sort_unstable();
    ours.sort_unstable();
    assert!(!theirs.is_empty() && theirs.iter().all(|t| ours.contains(t)), "{theirs:?} came out at {ours:?}\n{notes:?}");
    assert!(p.items().filter(|i| i.sound().is_some()).all(|i| i.end() <= p.main.end()));
}

#[test]
fn text_stays_text_unless_titles_cannot_do_it() {
    let (p, _, _dir) = open("text");
    let titles: Vec<&str> = p.items().filter_map(|i| i.title()).map(|t| t.words.text.as_str()).collect();
    assert!(titles.contains(&"type here"), "{titles:?}");
    // One of these wraps, and the other has two sizes and colors.
    assert!(!titles.iter().any(|t| t.contains("wraps") || t.contains("Corpus")), "{titles:?}");
}

/// A copy of a sample with some of its text changed.
fn changed(name: &str, file: &str, from: &str, to: &str) -> (Project, Vec<String>, tempfile::TempDir) {
    fn copy(from: &std::path::Path, to: &std::path::Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
            if e.path().is_dir() { copy(&e.path(), &to.join(e.file_name())) } else { std::fs::copy(e.path(), to.join(e.file_name())).unwrap(); }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let there = dir.path().join(name);
    copy(&sample(name), &there);
    let was = std::fs::read_to_string(there.join(file)).unwrap();
    assert!(was.contains(from), "{file} doesn't have {from}");
    std::fs::write(there.join(file), was.replace(from, to)).unwrap();
    let o = fla::open(&there, &dir.path().join("media")).unwrap();
    (o.project, o.notes, dir)
}

/// Flash has no margin around text that only shows, so its letters begin right where its box does.
#[test]
fn text_is_exactly_where_flash_puts_it() {
    let (p, notes, _dir) = changed("text", "DOMDocument.xml", "Corpus&#xD;", "HHH&#xD;");
    if notes.iter().any(|n| n.contains("no fonts")) {
        return;
    }
    let letters = evaluate(&p, engine::Tick::ZERO).drawings.iter().flat_map(|d| d.drawing.shapes().iter().map(|s| s.path.bounds().transformed(&d.at)).collect::<Vec<_>>()).filter(|b| b.min.y < 60.0 && b.min.x > 10.0 && b.max.x < 200.0).fold(Rect::EMPTY, |a, b| a.union(&b));
    // The box is at 20, 16, and an H at this size starts about 2 pixels into its own space.
    assert!((20.0..23.0).contains(&letters.min.x), "{letters:?}");
}

/// In Flash that's only for whoever is working on the symbol.
#[test]
fn a_layer_hidden_inside_a_symbol_still_shows() {
    let shown = |p: &Project| evaluate(p, engine::Tick::ZERO).drawings.len();
    let (whole, _, _dir) = open("symbols");
    let (p, notes, _dir) = changed("symbols", "LIBRARY/Parts/Badge.xml", "<DOMLayer ", "<DOMLayer visible=\"false\" ");
    assert_eq!(shown(&p), shown(&whole));
    assert!(!notes.iter().any(|n| n.contains("hidden")), "{notes:?}");
    // On the main timeline, it's hidden on the stage in Flash too.
    let (p, notes, _dir) = changed("symbols", "DOMDocument.xml", "<DOMLayer ", "<DOMLayer visible=\"false\" ");
    assert_eq!(shown(&p), 0);
    assert!(notes.iter().any(|n| n.contains("hidden layers")), "{notes:?}");
}

#[test]
fn a_locked_layer_stays_locked() {
    let (p, _, _dir) = changed("symbols", "DOMDocument.xml", "<DOMLayer ", "<DOMLayer locked=\"true\" ");
    assert!(p.main.layers.iter().all(|l| l.locked));
    let (p, _, _dir) = open("symbols");
    assert!(p.main.layers.iter().all(|l| !l.locked));
}

/// AniCraft's own preview plays on past scripts, so there's nothing there to compare with.
#[test]
fn a_symbol_that_a_script_stops_stays_stopped() {
    let (p, _, _dir) = open("interactive");
    let door = p.scenes.iter().find(|s| s.name == "Door").unwrap();
    assert!(p.rate.count(door.timeline.end()) > 1);
    let still = p.scenes.iter().find(|s| s.name == "Door, frame 1").unwrap();
    let placed: Vec<engine::Id> = p.items().filter_map(|i| i.instance()).map(|i| i.scene).collect();
    assert!(placed.contains(&still.id) && !placed.contains(&door.id));
}

#[test]
fn files_already_beside_it_are_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let media = dir.path().join("media");
    let first = fla::open(&sample("bitmaps"), &media).unwrap().project;
    let again = fla::open(&sample("bitmaps"), &media).unwrap().project;
    let paths = |p: &Project| p.media.iter().map(|m| m.path.clone()).collect::<Vec<_>>();
    assert_eq!(paths(&first), paths(&again), "the same files should be used again");
    let changed = &first.media[0].path;
    std::fs::write(changed, b"someone's own work").unwrap();
    let third = fla::open(&sample("bitmaps"), &media).unwrap().project;
    assert_ne!(third.media[0].path, *changed);
    assert_eq!(std::fs::read(changed).unwrap(), b"someone's own work");
}

#[test]
fn damaged_files_are_refused_and_never_crash() {
    let dir = tempfile::tempdir().unwrap();
    let whole = std::fs::read(sample("flash8-tester.fla")).unwrap();
    let path = dir.path().join("damaged.fla");
    let mut refused = 0;
    for n in 0..60 {
        let mut bytes = whole.clone();
        if n % 2 == 0 {
            bytes.truncate(whole.len() * n / 60);
        } else {
            for k in 0..40 {
                let at = (n * 7919 + k * 104_729) % bytes.len();
                bytes[at] ^= (n * 31 + k) as u8;
            }
        }
        std::fs::write(&path, bytes).unwrap();
        if let Err(why) = fla::open(&path, &dir.path().join("media")) {
            assert!(!why.is_empty() && !why.contains("AniCraft"), "{why}");
            refused += 1;
        }
    }
    assert!(refused > 10);
    assert!(fla::open(&dir.path().join("missing.fla"), dir.path()).is_err());
    std::fs::write(&path, "not one at all").unwrap();
    assert!(fla::open(&path, dir.path()).is_err());
}

#[test]
fn a_layer_showing_a_scene_goes_round_as_it_did() {
    // Every symbol is as long as it was, empty frames included.
    for name in ["symbols", "interactive", "scripts"] {
        let (p, _, _dir) = open(name);
        for s in &original(name).library {
            let ours = p.scenes.iter().find(|x| x.name == s.name).unwrap();
            assert_eq!(p.rate.count(ours.timeline.end()), i64::from(s.timeline.frame_count()), "{name}: {}", s.name);
        }
    }
}

#[test]
fn gradients_stay_gradients_and_where_they_were() {
    let (p, notes, _dir) = open("gradients");
    assert!(!notes.iter().any(|n| n.contains("one color")), "{notes:?}");
    let doc = original("gradients");
    let shown = ani::evaluate(&doc, 0);
    let theirs: Vec<(ani::Paint, geom::Affine)> = shown.items.iter().filter_map(|i| Some((i.fill.clone()?, geom::Affine { m: i.transform.m }))).filter(|f| f.0.is_gradient()).collect();
    let all = evaluate(&p, engine::Tick::ZERO).drawings;
    let ours: Vec<(engine::Gradient, geom::Affine)> = all.iter().flat_map(|d| d.drawing.shapes().iter().filter_map(|s| Some((s.paint.gradient()?.clone(), d.at)))).collect();
    assert!(!theirs.is_empty() && theirs.len() == ours.len(), "{} and {}", theirs.len(), ours.len());
    for ((a, at), (b, on)) in theirs.iter().zip(&ours) {
        let (a_place, b_place) = (at.mul(&geom::Affine { m: a.frame(None).unwrap().m }), on.mul(&b.place));
        for corner in [(-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)].map(|(x, y)| geom::Vec2::new(x, y)) {
            assert!(a_place.apply(corner).distance(b_place.apply(corner)) < 0.5, "{a:?} {b:?}");
        }
        assert_eq!((a.stops().unwrap().len(), matches!(a, ani::Paint::Radial { .. })), (b.stops.len(), b.round));
    }
}

#[test]
fn tints_and_other_color_changes_look_as_they_did() {
    let (p, notes, _dir) = open("colour");
    assert!(!notes.iter().any(|n| n.contains("color")), "{notes:?}");
    let doc = original("colour");
    for frame in 0..doc.frame_count() {
        let shown = ani::evaluate(&doc, frame);
        let theirs: Vec<[u8; 3]> = shown.items.iter().filter_map(|i| i.fill.as_ref().map(|f| i.color.apply(f.primary_color()))).map(|c| [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)).collect();
        let picture = evaluate(&p, p.rate.frames(i64::from(frame)));
        let mut ours: Vec<[u8; 3]> = Vec::new();
        for (n, d) in picture.drawings.iter().enumerate() {
            let tones = picture.groups.iter().rev().filter(|g| (g.from..g.to).contains(&n)).filter_map(|g| if let engine::Look::Tone(t) = g.look { Some(t) } else { None });
            let tone = tones.fold(engine::Tone::SAME, |all, t| all.then(&t));
            for s in d.drawing.shapes().iter().filter(|s| s.width.is_none()) {
                let c = tone.on(engine::palette::color_of(&p.palette, &s.paint));
                ours.push([c.0[0], c.0[1], c.0[2]]);
            }
        }
        assert_eq!(theirs.len(), ours.len(), "frame {frame}");
        for (a, b) in theirs.iter().zip(&ours) {
            assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 3), "frame {frame}: {a:?} came out as {b:?}");
        }
    }
    // A plain tint is still one.
    let tint = p.items().flat_map(|i| &i.effects).find(|e| e.what == engine::What::Tint && (e.get("amount", engine::Tick::ZERO) - 60.0).abs() < 0.1).expect("the 60 % tint");
    assert_eq!(["red", "green", "blue"].map(|k| tint.get(k, engine::Tick::ZERO).round()), [233.0, 196.0, 106.0]);
}

#[test]
fn groups_stay_groups_and_loose_shapes_stay_loose() {
    let dir = tempfile::tempdir().unwrap();
    let square = |more: &str, x: i32| {
        format!(r##"<DOMShape {more}><fills><FillStyle index="1"><SolidColor color="#CC0000"/></FillStyle></fills><edges><Edge fillStyle1="1" edges="!{x} 0|{a} 0!{a} 0|{a} 1000!{a} 1000|{x} 1000!{x} 1000|{x} 0"/></edges></DOMShape>"##, a = x + 1000)
    };
    let elements = [
        square("", 0),
        format!("<DOMGroup><members>{}<DOMGroup><members>{}</members></DOMGroup></members></DOMGroup>", square("", 2000), square("", 4000)),
        square(r#"isDrawingObject="true""#, 6000),
    ];
    let xml = format!(r#"<DOMDocument xmlns="http://ns.adobe.com/xfl/2008/" width="400" height="100" frameRate="24" xflVersion="2.97"><timelines><DOMTimeline name="Scene 1"><layers><DOMLayer name="Art"><frames><DOMFrame index="0"><elements>{}</elements></DOMFrame></frames></DOMLayer></layers></DOMTimeline></timelines></DOMDocument>"#, elements.concat());
    std::fs::write(dir.path().join("DOMDocument.xml"), xml).unwrap();
    std::fs::write(dir.path().join("groups.xfl"), "PROXY-CS5").unwrap();
    let opened = fla::open(&dir.path().join("groups.xfl"), &dir.path().join("media")).unwrap();
    let drawing = opened.project.drawings().next().unwrap();
    let s = drawing.shapes();
    assert_eq!(s.iter().map(|s| s.groups.len()).collect::<Vec<_>>(), [0, 1, 2, 1], "{:?}", opened.notes);
    assert!(s[1].groups[0] == s[2].groups[0] && s[3].groups[0] != s[1].groups[0]);
}

#[test]
fn masks_mask_what_they_did_in_flash() {
    let (p, notes, _dir) = open("masks");
    assert!(!notes.iter().any(|n| n.contains("mask")), "{notes:?}");
    let t = &p.main;
    let of = |name: &str| t.layers.iter().position(|l| l.name == name).unwrap();
    let mask = |name: &str| t.mask_of(of(name)).map(|n| t.layers[n].name.as_str());
    assert_eq!(["Spot", "Stripes", "Window", "Sky", "Loose", "Ground"].map(mask), [None, Some("Spot"), None, Some("Window"), None, None]);
    let inside = p.scenes.iter().find(|s| s.name == "Peephole").unwrap();
    assert!(inside.timeline.layers.iter().any(|l| l.masking == engine::Masking::Mask));
    assert_eq!(evaluate(&p, engine::Tick::ZERO).groups.iter().filter(|g| !g.mask().is_empty()).count(), 4, "one is used twice");
}

/// A mask layer with a symbol in it that's also used by itself, and one that has two things in it.
#[test]
fn only_fills_count_in_a_mask_and_they_are_solid() {
    let dir = tempfile::tempdir().unwrap();
    let shape = r##"<DOMShape><fills><FillStyle index="1"><SolidColor color="#CC0000" alpha="0.4"/></FillStyle></fills><strokes><StrokeStyle index="1"><SolidStroke weight="4"><fill><SolidColor color="#000000"/></fill></SolidStroke></StrokeStyle></strokes><edges><Edge fillStyle1="1" strokeStyle="1" edges="!0 0|1000 0!1000 0|1000 1000!1000 1000|0 1000!0 1000|0 0"/></edges></DOMShape>"##;
    let symbol = |more: &str| format!(r#"<DOMSymbolInstance libraryItemName="Hole" symbolType="graphic" loop="loop"><matrix><Matrix {more}/></matrix></DOMSymbolInstance>"#);
    let layer = |name: &str, more: &str, elements: &str| format!(r#"<DOMLayer name="{name}" {more}><frames><DOMFrame index="0"><elements>{elements}</elements></DOMFrame></frames></DOMLayer>"#);
    let write = |alone: &str| {
        let layers = [
            layer("Hole", r#"layerType="mask""#, &format!("{shape}{}", symbol(r#"tx="100""#))),
            layer("Under", r#"parentLayerIndex="0""#, shape),
            layer("Alone", "", alone),
        ];
        let xml = format!(r#"<DOMDocument xmlns="http://ns.adobe.com/xfl/2008/" width="400" height="100" frameRate="24" xflVersion="2.97"><symbols><Include href="Hole.xml"/></symbols><timelines><DOMTimeline name="Scene 1"><layers>{}</layers></DOMTimeline></timelines></DOMDocument>"#, layers.concat());
        std::fs::write(dir.path().join("DOMDocument.xml"), xml).unwrap();
        std::fs::create_dir_all(dir.path().join("LIBRARY")).unwrap();
        let inside = format!(r#"<DOMSymbolItem xmlns="http://ns.adobe.com/xfl/2008/" name="Hole" symbolType="graphic"><timeline><DOMTimeline name="Hole"><layers>{}</layers></DOMTimeline></timeline></DOMSymbolItem>"#, layer("Layer 1", "", shape));
        std::fs::write(dir.path().join("LIBRARY/Hole.xml"), inside).unwrap();
        std::fs::write(dir.path().join("masks.xfl"), "PROXY-CS5").unwrap();
        fla::open(&dir.path().join("masks.xfl"), &dir.path().join("media")).unwrap().project
    };
    let check = |p: &Project| {
        assert_eq!(p.main.layers.iter().map(|l| l.masking).collect::<Vec<_>>(), [engine::Masking::Mask, engine::Masking::Masked, engine::Masking::None], "one mask layer, whatever is in it");
        let picture = evaluate(p, engine::Tick::ZERO);
        let mask = picture.groups.iter().find(|g| !g.mask().is_empty()).unwrap().mask();
        assert_eq!(mask.len(), 2);
        for (n, d) in picture.drawings.iter().enumerate() {
            let solid = d.drawing.shapes().iter().all(|s| s.width.is_none() && s.paint.is_solid(&p.palette));
            assert_eq!(solid, mask.contains(&n), "drawing {n}");
        }
    };
    // Used by itself as well, the symbol is kept the way it was.
    let p = write(&symbol(""));
    check(&p);
    assert!(p.scenes.iter().any(|s| s.name == "Hole") && p.scenes.iter().any(|s| s.name == "Hole (as a mask)"));
    // Otherwise only the solid one is left.
    let p = write(shape);
    check(&p);
    assert!(p.scenes.iter().all(|s| p.uses(s.id) == 1 && !s.name.contains("as a mask")), "{:?}", p.scenes.iter().map(|s| (&s.name, p.uses(s.id))).collect::<Vec<_>>());
}

#[test]
fn blend_modes_come_over_and_what_we_lack_is_said() {
    let (p, notes, _dir) = open("filters");
    let picture = evaluate(&p, engine::Tick::ZERO);
    let mut blends: Vec<&str> = picture.groups.iter().filter_map(|g| if let engine::Look::Blend(b) = g.look { Some(b.name()) } else { None }).collect();
    blends.sort_unstable();
    println!("{blends:?} {notes:?}");
    assert_eq!(blends, ["Add", "Difference", "Hard Light", "Multiply", "Overlay", "Screen"]);
    assert!(notes.iter().any(|n| n.contains("Subtract, Invert")));
}

#[test]
fn filters_come_over_as_effects() {
    use engine::What;
    let (p, notes, _dir) = open("filters");
    let effects: Vec<_> = p.items().flat_map(|i| &i.effects).collect();
    let count = |what| effects.iter().filter(|e| e.what == what).count();
    assert_eq!([What::Shadow, What::InnerShade, What::ColoredGlow, What::Bevel, What::Blur, What::Color].map(count), [4, 0, 2, 2, 1, 1]);
    let get = |what, n: usize, key: &str| effects.iter().filter(|e| e.what == what).nth(n).unwrap().get(key, engine::Tick::ZERO);
    let shadows: Vec<_> = (0..4).map(|n| (get(What::Shadow, n, "distance"), get(What::Shadow, n, "cut"), get(What::Shadow, n, "alone"))).collect();
    assert!(shadows.contains(&(6.0, 0.0, 0.0)) && shadows.contains(&(4.0, 1.0, 0.0)) && shadows.contains(&(5.0, 0.0, 1.0)), "{shadows:?}");
    // 8 across and 2 down.
    assert_eq!((get(What::Blur, 0, "wide"), get(What::Blur, 0, "tall")), (100.0, 25.0));
    assert!(notes.iter().any(|n| n == "2 glows and bevels with gradients (now with plain colors)"), "{notes:?}");
}
