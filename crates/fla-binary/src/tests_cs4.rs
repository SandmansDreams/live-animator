//! What CS4 writes differently from Flash 8. Each test writes the same thing both ways, and checks
//! that it opens the same. The bytes are all made here.

use crate::library::{self, MediaKind};
use crate::shape::{self, Layout};
use crate::tests::{Ar, FrameSpec, InstSpec, Pt, Styles, common_settings, cstr, edge, identity, properties, scene, shape_head, write};
use crate::text_tests::{Head, Style, record_in, units};
use anicraft_doc::{Document, Element, ElementKind, Filter};

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Two scenes and a symbol.
fn contents(cs4: bool) -> Vec<u8> {
    let entry = if cs4 { 0x19 } else { 0x17 };
    let mut c = vec![0u8; 32];
    c[0] = if cs4 { 0x47 } else { 0x3F };
    c.extend(properties([0, 11_000, 0, 8_000], 24 << 16));
    c.extend([0xFF, 0xFF, 0x01, 0x00, 13, 0]);
    c.extend(b"CDocumentPage");
    c.extend([entry, 5]);
    c.extend(utf16("P 1 1"));
    c.extend(cstr("One"));
    for (stream, label) in [("P 2 1", "Two"), ("Symbol 9", "Box")] {
        c.extend([0x01, 0x80, entry, stream.len() as u8]);
        c.extend(utf16(stream));
        c.extend(cstr(label));
        c.extend(9u32.to_le_bytes());
        c.extend([0; 9]);
    }
    c
}

/// A half circle, more or less: three lines and a curve.
fn drawing(cs4: bool) -> Vec<u8> {
    let mut d = shape_head([0x10000, 0, 0, 0x10000, 0, 0], 4);
    d.extend([1, 0, 0xFF, 0, 0, 0xFF, 0, 0, 0, 0]);
    let mut line = |first: bool, ctrl: Option<Pt>, to: Pt| {
        let straight = ctrl.is_none();
        edge(&mut d, first.then_some(Styles::Narrow(0, 0, 1)), first.then_some(Pt::Half(0, 0)), ctrl, Some(to));
        if cs4 && straight {
            d.push(0);
        }
    };
    line(true, None, Pt::Half(400, 0));
    line(false, None, Pt::Half(0, 400));
    line(false, Some(Pt::Half(-200, 200)), Pt::Half(-200, -200));
    line(false, None, Pt::Half(0, -400));
    d.push(0);
    let start = shape_head([0; 6], 0).len() - 29; // the matrix, a byte and the count
    d.split_off(start)
}

/// The settings behind a filter's kind.
fn filter(kind: u8, color: [u8; 4], blur: f32) -> Vec<u8> {
    let mut f = vec![kind, 3, 4, 1, 1, 0, 0, 0];
    f.extend(color);
    for v in [5.0, blur, blur, std::f32::consts::FRAC_PI_4] {
        f.extend(f32::to_le_bytes(v));
    }
    for v in [0u32, 0, 3, 150, 0] {
        f.extend(v.to_le_bytes());
    }
    f
}

/// A page with one of everything: a drawing, a drawing object, a text, a symbol, a movie clip and a
/// button, and a second keyframe, which only reads right if everything before it did.
fn page(cs4: bool) -> Vec<u8> {
    let mut w = Ar::new();
    w.cs4 = cs4;
    let body = drawing(cs4);
    w.page(|w| {
        w.layer("art", 0, None, |w| {
            w.frame(&body, &FrameSpec { duration: 4, ..FrameSpec::default() }, |w| {
                w.object("CPicShape", 0, None, 1, 0x03, |_| {});
                w.out.extend(&body);
                w.i32(0);
                w.tag("CPicText");
                w.out.extend(record_in(&Head { field: 3, ..Head::default() }, &[(units("Score"), Style::default())], cs4));
                w.instance(&InstSpec { filters: vec![filter(1, [255; 4], 12.0), filter(2, [255, 153, 0, 255], 27.0)], blend: 3, ..InstSpec::default() });
                w.instance(&InstSpec { class: "CPicSprite", first_frame: 2, ..InstSpec::default() });
                w.out.push(0x08);
                w.actions("");
                w.string("clip");
                w.i32(2);
                w.out.extend([0; 18]);
                w.string("<component metaDataFetched='true'>\n</component>");
                w.instance(&InstSpec { class: "CPicButton", ..InstSpec::default() });
                w.out.push(0x0B);
                w.actions("on (release) { nextFrame(); }");
                w.out.push(0);
                w.string("");
                w.i32(0);
            });
            w.frame(&body, &FrameSpec { duration: 6, script: "stop();", ..FrameSpec::default() }, |_| {});
        });
        w.layer("above", 0, None, |w| w.frame(&[], &FrameSpec { duration: 10, ..FrameSpec::default() }, |_| {}));
    });
    w.out
}

fn open(cs4: bool) -> (Document, crate::Report) {
    let pages = [("Contents", contents(cs4)), ("P 1 1", page(cs4)), ("P 2 1", page(cs4)), ("Symbol 9", page(cs4))];
    crate::doc::import(&write(&pages)).expect("opens")
}

#[test]
fn a_cs4_file_opens_the_same_as_a_flash_8_one() {
    let ((new, report), (old, _)) = (open(true), open(false));
    assert_eq!(new.scenes.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
    let layers = &scene(&new).layers;
    assert_eq!(layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["above", "art"]);
    assert_eq!(layers[1].keyframes.iter().map(|k| (k.start, k.duration, k.elements.len())).collect::<Vec<_>>(), [(0, 4, 6), (4, 6, 1)]);
    assert_eq!(new.scenes, old.scenes);
    assert_eq!(new.library, old.library);
    assert_eq!((new.stage.width, new.stage.height), (550, 400));
    // Only what has no place in a document.
    assert_eq!(report.skipped.keys().map(String::as_str).collect::<Vec<_>>(), ["scripts on instances (left out; frame scripts are kept)"]);
}

#[test]
fn filters_come_with_their_settings_and_the_blend_mode_after_them() {
    for cs4 in [false, true] {
        let (doc, _) = open(cs4);
        let symbol = |e: &&std::sync::Arc<Element>| matches!(&e.kind, ElementKind::Symbol { filters, .. } if !filters.is_empty());
        let e = scene(&doc).layers[1].keyframes[0].elements.iter().find(symbol).expect("the one with filters");
        let ElementKind::Symbol { filters, blend, .. } = &e.kind else { unreachable!() };
        assert_eq!(*blend, anicraft_doc::BlendMode::Multiply);
        assert!(matches!(filters[0].filter, Filter::Blur { blur_x: 12.0, blur_y: 12.0, quality: 3 }), "{filters:?}");
        assert!(matches!(filters[1].filter, Filter::Glow { blur_x: 27.0, strength: 1.5, color, .. } if color.r == 1.0 && color.b == 0.0), "{filters:?}");
    }
}

#[test]
fn a_filter_of_an_unknown_kind_costs_only_itself() {
    let mut w = Ar::new();
    w.cs4 = true;
    w.page(|w| {
        w.layer("art", 0, None, |w| {
            w.frame(&[], &FrameSpec { duration: 4, ..FrameSpec::default() }, |w| {
                w.instance(&InstSpec { filters: vec![filter(9, [0; 4], 1.0)], ..InstSpec::default() });
                w.instance(&InstSpec { first_frame: 3, ..InstSpec::default() });
            });
        });
    });
    let (doc, report) = crate::doc::import(&write(&[("Contents", contents(true)), ("P 1 1", w.out), ("P 2 1", page(true)), ("Symbol 9", page(true))])).expect("opens");
    assert_eq!(scene(&doc).layers[0].keyframes[0].elements.len(), 2);
    assert_eq!(report.skipped.get("filters and blend modes on filtered instances (left out)"), Some(&1), "{:?}", report.skipped);
}

#[test]
fn the_cubic_curves_behind_a_shape_are_skipped_whole() {
    // One with two cuts and both ends, one with neither (its other bits mean nothing here).
    let mut d = 2u32.to_le_bytes().to_vec();
    d.extend([7; 32]);
    d.push(2);
    d.extend([1; 20]);
    d.push(0b0101_0011);
    d.extend([9; 16]);
    d.extend([7; 32]);
    d.extend([0, 0b0100]);
    let end = d.len();
    d.extend([0xAA; 40]);
    assert_eq!(shape::skip_cubics(&d, 0, Layout::New), Ok(end));
    assert_eq!(shape::skip_cubics(&d, 0, Layout::Old), Ok(4 + 64));
    for cut in 0..end {
        assert!(shape::skip_cubics(&d[..cut], 0, Layout::New).is_err());
    }
}

#[test]
fn sounds_are_found_in_a_cs4_list() {
    for cs4 in [false, true] {
        let mut c = vec![0xFF, 0xFF, 0x01, 0x00, 0x0B, 0x00];
        c.extend(b"CMediaSound");
        c.extend([if cs4 { 7 } else { 6 }, 5]);
        c.extend(utf16("M 2 1"));
        c.extend(cstr("beep"));
        c.extend(8u16.to_le_bytes());
        c.extend(cstr("/beep.wav"));
        c.extend(1u32.to_le_bytes());
        c.extend(identity((0, 0), (5, 6)));
        c.extend(common_settings());
        if cs4 {
            let end = c.len();
            c[end - 4] = 0;
        }
        c.extend([0x0A, 0x0F, 0x00, 4, 0, 0, 0]);
        let (items, missing) = library::media_items(&c, |s| s == "M 2 1");
        assert!(missing.is_empty());
        assert_eq!(items.iter().map(|i| (i.kind, i.id, i.sound)).collect::<Vec<_>>(), [(Some(MediaKind::Sound), 8, Some((0x0F, 4)))]);
    }
}

#[test]
fn a_damaged_cs4_file_never_panics() {
    let whole = page(true);
    for at in (0..whole.len()).step_by(3) {
        let mut bad = whole.clone();
        bad[at] ^= 0x55;
        for page in [bad, whole[..at].to_vec()] {
            let _ = crate::doc::import(&write(&[("Contents", contents(true)), ("P 1 1", page), ("Symbol 9", Vec::new())]));
        }
    }
}

#[test]
fn files_older_than_flash_8_say_so() {
    let mut c = contents(false);
    c[0] = 0x38;
    assert!(matches!(crate::doc::import(&write(&[("Contents", c)])), Err(crate::ImportError::UnsupportedVersion)));
}
