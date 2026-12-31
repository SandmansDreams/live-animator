//! Keeping brushes, and reading them from other files.

use brushes::*;
use craft_psd::abr::{AbrSample, LegacyBrush, LegacyTip, write_v6_folders, write_v12};
use craft_psd::descriptor::{Descriptor, UnicodeString, Value as Part};
use craft_psd::patterns::PsdPattern;
use engine::Grain;
use engine::settings::*;
use std::path::Path;
use std::sync::Arc;

fn library(folder: &Path) -> Library {
    let (library, problem) = Library::open(folder);
    assert_eq!(problem, None);
    library
}
fn pictures(folder: &Path) -> usize {
    std::fs::read_dir(folder).unwrap().filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|e| e == "png")).count()
}
fn grain(side: usize) -> Arc<Grain> {
    Arc::new(Grain::new((side, side), (0..side * side).map(|n| (n % 3) as f32 / 2.0).collect()).unwrap())
}
fn new(name: &str, tip: Option<Arc<Grain>>) -> New {
    New { name: name.into(), set: "Pack".into(), how: Values::new(), tip, paper: None }
}
fn number(b: &New, key: &str) -> i64 {
    engine::settings::number(key, &Values::new(), &b.how)
}

#[test]
fn starter_brushes_all_paint_something_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let mut l = library(dir.path());
    let all: Vec<Brush> = l.all().cloned().collect();
    let (w, h) = (300u32, 70u32);
    let mut sheet = Vec::new();
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for b in &all {
        assert!(b.is_starter() && b.how.keys().all(|k| OF_A_BRUSH.contains(&k.as_str())), "{}", b.name);
        for (key, v) in &b.how {
            assert!(find(key).unwrap().accepts(v), "{}: {key}", b.name);
        }
        let tip = l.tip(&b.id, &b.how);
        assert_eq!(tip.picture.is_some(), b.tip.is_some(), "{}", b.name);
        let paint = sample_stroke(tip, (w, h));
        let ink: u64 = paint.iter().map(|v| u64::from(*v)).sum();
        assert!(ink > 20_000 && ink < 255 * u64::from(w * h) / 2, "{}: {ink}", b.name);
        assert!(!seen.contains(&paint), "{}", b.name);
        sheet.extend(paint.iter().map(|v| 255 - v));
        seen.push(paint);
    }
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pictures/brushes.png");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    image::save_buffer(file, &sheet, w, h * all.len() as u32, image::ExtendedColorType::L8).unwrap();
    assert_eq!(l.chosen().id, FIRST);
}

#[test]
fn saved_brushes_are_there_next_time() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Brushes");
    let mut l = library(&folder);
    let shared = grain(9);
    let stored = store(&folder, vec![new("One", Some(shared.clone())), new("Two", Some(shared)), new("Three", None)]).unwrap();
    let first = stored[0].id.clone();
    l.add(stored).unwrap();
    assert_eq!(l.chosen().id, first);
    assert_eq!(pictures(&folder), 1, "two brushes with the same tip share its picture");
    let how: Values = [(PIXEL_SIZE.to_owned(), Value::Number(33))].into();
    let mine = l.save_as("My chalk", "starter:Chalk", how.clone()).unwrap();

    let mut l = library(&folder);
    let saved: Vec<(String, String)> = l.all().filter(|b| !b.is_starter()).map(|b| (b.set.clone(), b.name.clone())).collect();
    let expected = [("Pack", "One"), ("Pack", "Two"), ("Pack", "Three"), (MINE, "My chalk")];
    assert_eq!(saved, expected.map(|(a, b)| (a.to_owned(), b.to_owned())));
    assert_eq!(l.chosen().id, mine);
    let tip = l.tip(&mine, &how);
    assert!(tip.size == 33.0 && tip.picture.is_some());
    assert_eq!(l.tip(&first, &Values::new()).picture.unwrap().size(), (9, 9));

    // A picture goes when the last brush with it does. Starters can't be changed or deleted.
    let two = l.all().find(|b| b.name == "Two").unwrap().id.clone();
    l.delete(&[first]).unwrap();
    assert_eq!(pictures(&folder), 1);
    l.change(&two, |b| b.name = "Zwei".into()).unwrap();
    l.delete(&[two, mine, "starter:Chalk".into()]).unwrap();
    assert_eq!(pictures(&folder), 0);
    let l = library(&folder);
    assert!(l.find("starter:Chalk").is_some());
    assert_eq!(l.all().filter(|b| !b.is_starter()).map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Three"]);
    assert_eq!(l.chosen().id, FIRST, "the chosen one was deleted");
}

#[test]
fn a_damaged_list_is_kept_and_not_written_over() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("brushes.json"), "{ nonsense").unwrap();
    let (mut l, problem) = Library::open(dir.path());
    assert!(problem.is_some());
    l.choose("starter:Spray").unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("brushes that couldn't be read.json")).unwrap(), "{ nonsense");
    assert_eq!(library(dir.path()).chosen().name, "Spray");
}

#[test]
fn a_picture_becomes_a_tip() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Leaf.png");
    // A dark spot on white, off to the side.
    let mut picture = image::RgbaImage::from_pixel(40, 40, image::Rgba([255; 4]));
    (0..10).for_each(|n| picture.put_pixel(20 + n, 5, image::Rgba([0, 0, 0, 255])));
    picture.save(&file).unwrap();
    let found = read(&file).unwrap();
    let [leaf] = found.brushes.as_slice() else { panic!("{found:?}") };
    let tip = leaf.tip.as_ref().unwrap();
    assert_eq!((leaf.name.as_str(), leaf.set.as_str(), tip.size()), ("Leaf", MINE, (10, 1)));
    assert!(tip.paint().iter().all(|v| *v == 255));
    // With see-through parts, even white paints.
    let mut picture = image::RgbaImage::new(40, 40);
    (0..10).for_each(|n| picture.put_pixel(20, 5 + n, image::Rgba([255; 4])));
    picture.save(&file).unwrap();
    assert_eq!(read(&file).unwrap().brushes[0].tip.as_ref().unwrap().size(), (1, 10));
    // Nothing on it.
    image::RgbaImage::from_pixel(9, 9, image::Rgba([255; 4])).save(&file).unwrap();
    assert!(read(&file).unwrap_err().contains("empty"));
}

fn percent(v: f64) -> Part {
    Part::UnitFloat { unit: *b"#Prc", value: v }
}
fn words(s: &str) -> Part {
    Part::Text(UnicodeString::new_nul(s))
}
fn varies(by: i32, jitter: f64) -> Part {
    Part::Descriptor(Descriptor::new("brVr").with("bVTy", Part::Integer(by)).with("fStp", Part::Integer(25)).with("jitter", percent(jitter)).with("Mnm ", percent(0.0)))
}

#[test]
fn photoshop_brushes_come_over_with_their_settings() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Nature Pack.abr");
    let sample = AbrSample { id: "leaf-tip".into(), width: 30, height: 20, depth: 8, data: (0..600).map(|n| if n % 30 < 15 { 255 } else { 0 }).collect() };
    let pattern = PsdPattern { mode: 1, width: 4, height: 4, name: "Canvas".into(), id: "canvas".into(), palette: None, depth: 8, channels: vec![(0..16).map(|n| if n < 8 { 255 } else { 0 }).collect()], alpha: None };
    let leaf = Descriptor::new("brushPreset")
        .with("Nm  ", words("$$$/Presets/Brushes/Leaf=Leaf"))
        .with(
            "Brsh",
            Part::Descriptor(
                Descriptor::new("sampledBrush")
                    .with("Dmtr", Part::UnitFloat { unit: *b"#Pxl", value: 64.0 })
                    .with("Angl", Part::UnitFloat { unit: *b"#Ang", value: 30.0 })
                    .with("Rndn", percent(80.0))
                    .with("Spcn", percent(120.0))
                    .with("Intr", Part::Boolean(true))
                    .with("sampledData", words("leaf-tip")),
            ),
        )
        .with("useTipDynamics", Part::Boolean(true))
        .with("szVr", varies(2, 40.0))
        .with("angleDynamics", varies(6, 15.0))
        .with("useScatter", Part::Boolean(true))
        .with("scatterDynamics", varies(0, 250.0))
        .with("Cnt ", Part::Double(3.0))
        .with("useTexture", Part::Boolean(true))
        .with("Txtr", Part::Descriptor(Descriptor::new("Ptrn").with("Nm  ", words("Canvas")).with("Idnt", words("canvas"))))
        .with("textureDepth", percent(65.0))
        .with("textureScale", percent(200.0))
        .with("InvT", Part::Boolean(true))
        .with("usePaintDynamics", Part::Boolean(true))
        .with("opVr", varies(2, 0.0))
        .with("prVr", varies(0, 35.0))
        .with("useColorDynamics", Part::Boolean(true));
    let round = Descriptor::new("brushPreset").with("Nm  ", words("Plain")).with(
        "Brsh",
        Part::Descriptor(Descriptor::new("computedBrush").with("Dmtr", Part::UnitFloat { unit: *b"#Pxl", value: 5000.0 }).with("Hrdn", percent(25.0)).with("Spcn", percent(25.0))),
    );
    let missing = Descriptor::new("brushPreset").with("Nm  ", words("Lost")).with("Brsh", Part::Descriptor(Descriptor::new("sampledBrush").with("sampledData", words("gone"))));
    let folders = [vec!["Trees".to_owned()], vec![], vec![]];
    std::fs::write(&file, write_v6_folders(2, &[sample], &[pattern], &[leaf, round, missing], &folders, true).unwrap()).unwrap();

    let found = read(&file).unwrap();
    let [leaf, round] = found.brushes.as_slice() else { panic!("{found:?}") };
    assert_eq!((leaf.name.as_str(), leaf.set.as_str(), round.name.as_str(), round.set.as_str()), ("Leaf", "Trees", "Plain", "Nature Pack"));
    let expected = [
        (PIXEL_SIZE, 64), (PIXEL_ANGLE, -30), (PIXEL_ROUND, 80), (PIXEL_SPACING, 120), (PIXEL_SIZES, 40), (PIXEL_TURNS, 15), (PIXEL_SCATTER, 250),
        (PIXEL_COUNT, 3), (PIXEL_PAPER, 65), (PIXEL_PAPER_SIZE, 200), (PIXEL_OPACITIES, 35),
    ];
    for (key, v) in expected {
        assert_eq!(number(leaf, key), v, "{key}");
    }
    let on = |b: &New, key| is_on(key, &Values::new(), &b.how);
    assert!(on(leaf, PIXEL_PRESS_SIZE) && on(leaf, PIXEL_FOLLOW) && on(leaf, PIXEL_PRESS));
    assert!(!on(round, PIXEL_PRESS_SIZE) && !on(round, PIXEL_FOLLOW) && !on(round, PIXEL_PRESS));
    assert_eq!(leaf.tip.as_ref().unwrap().size(), (30, 20));
    // Inverted, so its light top half stops the paint.
    let paper = leaf.paper.as_ref().unwrap();
    assert_eq!((paper.paint()[0], paper.paint()[15]), (0, 255));
    // Bigger than it can be here, and softer than it's hard.
    assert_eq!((number(round, PIXEL_SIZE), number(round, PIXEL_SOFT), round.tip.is_none()), (1000, 75, true));
    assert_eq!(found.notes, ["1 brush had colors that change, which it paints without here.", "1 brush couldn't be read."]);

    // And from the library they paint.
    let mut l = library(&dir.path().join("Brushes"));
    let stored = store(l.folder(), found.brushes).unwrap();
    let id = stored[0].id.clone();
    l.add(stored).unwrap();
    // The same pack again is a set of its own.
    l.add(store(l.folder(), read(&file).unwrap().brushes).unwrap()).unwrap();
    let mut sets: Vec<&str> = l.all().filter(|b| !b.is_starter()).map(|b| b.set.as_str()).collect();
    sets.sort_unstable();
    assert_eq!(sets, ["Nature Pack", "Nature Pack 2", "Trees", "Trees 2"]);
    let how = l.find(&id).unwrap().how.clone();
    let tip = l.tip(&id, &how);
    assert!(tip.picture.is_some() && tip.paper.is_some());
    assert!(sample_stroke(tip, (200, 60)).iter().any(|v| *v > 100));
}

#[test]
fn old_photoshop_brushes_come_over_too() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Old.ABR");
    let brushes = [
        LegacyBrush { name: String::new(), spacing: 25, anti_alias: true, tip: LegacyTip::Computed { diameter: 19, hardness: 80, angle: -30, roundness: 50 } },
        LegacyBrush { name: "Star".into(), spacing: 40, anti_alias: true, tip: LegacyTip::Sampled(AbrSample { id: String::new(), width: 6, height: 9, depth: 8, data: vec![200; 54] }) },
    ];
    std::fs::write(&file, write_v12(2, &brushes, true).unwrap()).unwrap();
    let found = read(&file).unwrap().brushes;
    assert_eq!(found.iter().map(|b| (b.name.as_str(), number(b, PIXEL_SIZE), number(b, PIXEL_SPACING))).collect::<Vec<_>>(), [("Old 1", 19, 25), ("Star", 9, 40)]);
    assert_eq!((number(&found[0], PIXEL_SOFT), number(&found[0], PIXEL_ANGLE), number(&found[0], PIXEL_ROUND)), (20, 30, 50));
    // Anything else says why, and never crashes.
    let whole = std::fs::read(&file).unwrap();
    for cut in 0..whole.len() {
        std::fs::write(&file, &whole[..cut]).unwrap();
        let _ = read(&file);
    }
    std::fs::write(&file, b"not brushes").unwrap();
    assert!(read(&file).is_err());
}
