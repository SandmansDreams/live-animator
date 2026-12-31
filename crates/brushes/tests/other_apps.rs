//! Brushes from Procreate and Clip Studio Paint. The files are made here, in the shape that real ones have.

use brushes::*;
use engine::settings::*;
use std::io::Write;
use std::path::Path;

fn number(b: &New, key: &str) -> i64 {
    engine::settings::number(key, &Values::new(), &b.how)
}
fn on(b: &New, key: &str) -> bool {
    is_on(key, &Values::new(), &b.how)
}
/// A PNG in shades of gray.
fn png((w, h): (u32, u32), shade: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::GrayImage::from_fn(w, h, |x, y| image::Luma([shade(x, y)])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// Something in a binary property list.
enum Part {
    Text(&'static str),
    Real(f64),
    On(bool),
    Uid(u8),
    List(Vec<Part>),
    Dict(Vec<(&'static str, Part)>),
}
use Part::*;

/// Adds a part and everything in it, and says which one it is.
fn put(p: &Part, all: &mut Vec<Vec<u8>>) -> u16 {
    let long = |kind: u8, n: usize| if n < 15 { vec![kind | n as u8] } else { vec![kind | 15, 0x11, (n >> 8) as u8, n as u8] };
    let refs = |inside: Vec<u16>| inside.into_iter().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    let mut bytes = match p {
        Text(t) => long(0x50, t.len()),
        Real(_) => vec![0x23],
        On(on) => vec![8 + u8::from(*on)],
        Uid(n) => vec![0x80, *n],
        List(l) => long(0xa0, l.len()),
        Dict(d) => long(0xd0, d.len()),
    };
    bytes.extend(match p {
        Text(t) => t.as_bytes().to_vec(),
        Real(v) => v.to_be_bytes().to_vec(),
        On(_) | Uid(_) => Vec::new(),
        List(l) => refs(l.iter().map(|p| put(p, all)).collect()),
        Dict(d) => {
            let keys = d.iter().map(|(k, _)| put(&Text(k), all)).collect();
            let values = d.iter().map(|(_, v)| put(v, all)).collect();
            [refs(keys), refs(values)].concat()
        }
    });
    all.push(bytes);
    (all.len() - 1) as u16
}
fn plist(p: &Part) -> Vec<u8> {
    let mut all = Vec::new();
    let top = put(p, &mut all);
    let mut out = b"bplist00".to_vec();
    let mut places = Vec::new();
    for part in &all {
        places.extend((out.len() as u32).to_be_bytes());
        out.extend(part);
    }
    let table = out.len() as u64;
    out.extend(places);
    out.extend([0, 0, 0, 0, 0, 0, 4, 2]);
    for n in [all.len() as u64, u64::from(top), table] {
        out.extend(n.to_be_bytes());
    }
    out
}
/// The settings of a brush, the way Procreate keeps them.
fn archive(name: &'static str, settings: Vec<(&'static str, Part)>) -> Vec<u8> {
    let mut brush = vec![("name", Uid(2)), ("bundledShapePath", Uid(0)), ("bundledGrainPath", Uid(0))];
    brush.extend(settings);
    plist(&Dict(vec![("$top", Dict(vec![("root", Uid(1))])), ("$objects", List(vec![Text("$null"), Dict(brush), Text(name)]))]))
}

/// A zip. Every other file in it is packed, and the rest are kept as they are.
fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (n, (name, bytes)) in files.iter().enumerate() {
        let packed = n % 2 == 0;
        let held = if packed {
            let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            z.write_all(bytes).unwrap();
            z.finish().unwrap()
        } else {
            bytes.clone()
        };
        let at = out.len() as u32;
        let mut about = vec![20, 0, 0, 0, if packed { 8 } else { 0 }, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        about.extend((held.len() as u32).to_le_bytes());
        about.extend((bytes.len() as u32).to_le_bytes());
        about.extend((name.len() as u16).to_le_bytes());
        about.extend([0, 0]);
        out.extend(b"PK\x03\x04".iter().chain(&about).chain(name.as_bytes()).chain(&held));
        list.extend(b"PK\x01\x02\x14\x00".iter().chain(&about).chain(&[0; 10]));
        list.extend(at.to_le_bytes().iter().chain(name.as_bytes()));
    }
    let (at, count) = (out.len() as u32, (files.len() as u16).to_le_bytes());
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0".iter().chain(&count).chain(&count).chain(&(list.len() as u32).to_le_bytes()).chain(&at.to_le_bytes()));
    out.extend([0, 0]);
    out
}

/// Every way of cutting a file short, and many with something wrong in them. None may crash.
fn survives_damage(file: &Path, whole: &[u8]) {
    let step = (whole.len() / 300).max(1);
    for n in (0..whole.len()).step_by(step) {
        std::fs::write(file, &whole[..n]).unwrap();
        let _ = read(file);
        let mut wrong = whole.to_vec();
        wrong[n] ^= 0xff;
        std::fs::write(file, wrong).unwrap();
        let _ = read(file);
    }
}

#[test]
fn procreate_sets_come_over_with_their_settings() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Download (3).brushset");
    // The left half of the shape paints. The grain is dark at the top.
    let shape = png((40, 40), |x, _| if x < 20 { 255 } else { 0 });
    let grain = png((8, 8), |_, y| if y < 4 { 0 } else { 255 });
    let chalk = || {
        archive(
            "Chalky",
            vec![
                ("paintSize", Real(0.25)), ("maxSize", Real(2.0)), ("paintOpacity", Real(0.8)), ("maxOpacity", Real(0.5)), ("dynamicsGlazedFlow", Real(0.6)),
                ("plotSpacing", Real(0.12)), ("plotJitter", Real(0.3)), ("shapeScatter", Real(0.45)), ("shapeCount", Real(0.25)), ("shapeAngle", Real(std::f64::consts::FRAC_PI_2)),
                ("shapeRoundness", Real(0.5)), ("shapeRotation", Real(1.0)), ("dynamicsJitterSize", Real(0.2)), ("dynamicsJitterOpacity", Real(0.1)),
                ("dynamicsPressureSize", Real(0.0)), ("dynamicsPressureOpacity", Real(0.9)), ("grainDepth", Real(0.7)), ("textureScale", Real(2.0)),
                ("textureInverted", On(true)), ("textureBrightness", Real(0.0)), ("dynamicsJitterHue", Real(0.1)),
            ],
        )
    };
    let whole = zip(&[
        ("AA/Brush.archive", archive("Plain", vec![("paintSize", Real(0.1)), ("dynamicsPressureSize", Real(1.0)), ("dynamicsMix", Real(0.5))])),
        ("AA/Reset/Brush.archive", archive("Plain", Vec::new())),
        ("BB/Brush.archive", chalk()),
        ("BB/Shape.png", shape.clone()),
        ("BB/Grain.png", grain.clone()),
        ("BB/Sub01/Brush.archive", archive("Second", Vec::new())),
        ("BB/QuickLook/Thumbnail.png", shape.clone()),
        ("CC/Brush.archive", b"not settings".to_vec()),
        ("brushset.plist", plist(&Dict(vec![("name", Text("Sketching")), ("brushes", List(vec![Text("BB"), Text("AA"), Text("CC")]))]))),
    ]);
    std::fs::write(&file, &whole).unwrap();
    let found = read(&file).unwrap();
    let [chalky, plain] = found.brushes.as_slice() else { panic!("{found:?}") };
    assert_eq!([chalky, plain].map(|b| (b.name.as_str(), b.set.as_str())), [("Chalky", "Sketching"), ("Plain", "Sketching")]);
    let expected = [
        (PIXEL_SIZE, 100), (PIXEL_OPACITY, 40), (PIXEL_FLOW, 60), (PIXEL_SPACING, 12), (PIXEL_SCATTER, 30), (PIXEL_TURNS, 45), (PIXEL_COUNT, 4),
        (PIXEL_ANGLE, 90), (PIXEL_ROUND, 50), (PIXEL_SIZES, 20), (PIXEL_OPACITIES, 10), (PIXEL_PAPER, 70), (PIXEL_PAPER_SIZE, 60),
    ];
    for (key, v) in expected {
        assert_eq!(number(chalky, key), v, "{key}");
    }
    assert!(on(chalky, PIXEL_FOLLOW) && on(chalky, PIXEL_PRESS) && !on(chalky, PIXEL_PRESS_SIZE));
    assert!(on(plain, PIXEL_PRESS_SIZE) && !on(plain, PIXEL_PRESS) && plain.tip.is_none() && plain.paper.is_none());
    assert_eq!(chalky.tip.as_ref().unwrap().size(), (20, 40), "without its empty half");
    let paper = chalky.paper.as_ref().unwrap();
    assert_eq!((paper.paint()[0], paper.paint()[63]), (255, 0), "inverted");
    assert_eq!(
        found.notes,
        [
            "1 brush had a second tip, which it paints without here.",
            "1 brush had colors that change, which it paints without here.",
            "1 brush had wet paint or mixing, which it paints without here.",
            "1 brush couldn't be read.",
        ]
    );
    survives_damage(&file, &whole);

    // A brush on its own has no folder and no list.
    let one = dir.path().join("One.brush");
    std::fs::write(&one, zip(&[("Shape.png", shape), ("Brush.archive", chalk()), ("Grain.png", grain), ("Sub01/Brush.archive", chalk()), ("Reset/Brush.archive", chalk())])).unwrap();
    let alone = read(&one).unwrap().brushes;
    assert_eq!(alone.iter().map(|b| (b.name.as_str(), b.set.as_str(), b.tip.is_some())).collect::<Vec<_>>(), [("Chalky", "One", true)]);
    std::fs::write(&one, b"nothing").unwrap();
    assert!(read(&one).unwrap_err().contains("Procreate"));
}

/// A picture the way Clip Studio Paint keeps one: a small preview and the real one, inside something else.
fn material(side: u32) -> Vec<u8> {
    let dark_left = |side: u32| png((side, side), move |x, _| if x < side / 2 { 0 } else { 255 });
    [b"some header".to_vec(), dark_left(4), vec![7; 9], dark_left(side), vec![1, 2, 3]].concat()
}
fn wide(s: &str) -> Vec<u8> {
    [vec![0, 0, 0, 8], s.encode_utf16().flat_map(u16::to_le_bytes).collect(), vec![0; 4]].concat()
}

#[test]
fn clip_studio_brushes_come_over_with_what_can_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Dry Ink.sut");
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch(
        "pragma journal_mode = wal;
         create table Node(_PW_ID integer primary key, NodeName text, NodeVariantID integer);
         create table Variant(_PW_ID integer primary key, VariantID integer, BrushSize real, Opacity integer, BrushInterval real, BrushThickness integer,
             BrushHardness integer, BrushRotation real, BrushPatternImageArray blob, TextureImage blob);
         create table MaterialFile(_PW_ID integer primary key, CatalogPath text, FileData blob);
         insert into Node values(1, 'Folder', 0), (2, 'Dry Ink G', 5);",
    )
    .unwrap();
    db.execute("insert into Variant values(1, 5, 32.4, 90, 'odd', 60, 70, 350, ?1, ?2)", (wide("..:tip-material-one"), wide("..:paper-material"))).unwrap();
    let add = |id: i64, path: &str, data: Vec<u8>| db.execute("insert into MaterialFile values(?1, ?2, ?3)", (id, path, data)).unwrap();
    add(1, "a/b/paper-material", material(16));
    add(2, "a/b/tip-material-one", material(30));
    add(3, "a/b/never-used-anywhere", b"no picture".to_vec());
    db.close().unwrap();
    let whole = std::fs::read(&file).unwrap();
    let found = read(&file).unwrap();
    let [ink] = found.brushes.as_slice() else { panic!("{found:?}") };
    assert_eq!((ink.name.as_str(), ink.set.as_str()), ("Dry Ink G", "Dry Ink"));
    assert_eq!([PIXEL_SIZE, PIXEL_OPACITY, PIXEL_ROUND, PIXEL_SOFT, PIXEL_ANGLE, PIXEL_SPACING].map(|k| number(ink, k)), [32, 90, 60, 30, -10, 10]);
    assert_eq!((ink.tip.as_ref().unwrap().size(), ink.paper.as_ref().unwrap().size()), ((15, 30), (16, 16)));
    assert!(found.notes.iter().any(|n| n.contains("1 of the pictures")), "{:?}", found.notes);
    assert_eq!(std::fs::read(&file).unwrap(), whole, "the file isn't touched");
    survives_damage(&file, &whole);

    // One that nothing is known about still gives its pictures.
    let odd = dir.path().join("Odd.sut");
    let db = rusqlite::Connection::open(&odd).unwrap();
    db.execute_batch("create table MaterialFile(_PW_ID integer primary key, FileData blob);").unwrap();
    for side in [10, 20] {
        db.execute("insert into MaterialFile(FileData) values(?1)", [material(side)]).unwrap();
    }
    db.close().unwrap();
    let found = read(&odd).unwrap().brushes;
    assert_eq!(found.iter().map(|b| (b.name.as_str(), b.tip.as_ref().unwrap().size())).collect::<Vec<_>>(), [("Odd", (5, 10)), ("Odd 2", (10, 20))]);
    std::fs::write(&odd, b"nothing").unwrap();
    assert!(read(&odd).unwrap_err().contains("Clip Studio"));
}
