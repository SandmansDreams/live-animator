//! Photoshop's brush files. The older ones only have tips, and the ones since Photoshop 7 have all of
//! a brush's settings too.

use crate::reading::{How, LeftOut};
use crate::{Found, New, light};
use craft_psd::abr::{AbrSample, LegacyTip, parse};
use craft_psd::descriptor::{Descriptor, Value as Part};
use craft_psd::patterns::PsdPattern;
use engine::Grain;
use engine::settings::*;
use std::collections::HashMap;
use std::sync::Arc;

/// What can change something along a stroke, by Photoshop's numbers.
const PRESSURE: i64 = 2;
const DIRECTION: i64 = 6;

pub fn read(bytes: &[u8], name: &str) -> Result<Found, String> {
    let file = parse(bytes).map_err(|why| why.to_string())?;
    let mut found = Found::default();
    let numbered = |given: &str, n: usize| if given.trim().is_empty() { format!("{name} {}", n + 1) } else { plain(given) };

    for (n, b) in file.legacy.iter().enumerate() {
        let mut how = How::default();
        how.number(PIXEL_SPACING, f64::from(b.spacing));
        let tip = match &b.tip {
            LegacyTip::Computed { diameter, hardness, angle, roundness } => {
                how.number(PIXEL_SIZE, f64::from(*diameter));
                how.number(PIXEL_SOFT, 100.0 - f64::from(*hardness));
                how.number(PIXEL_ANGLE, -f64::from(*angle));
                how.number(PIXEL_ROUND, f64::from(*roundness));
                None
            }
            LegacyTip::Sampled(s) => {
                how.number(PIXEL_SIZE, f64::from(s.width.max(s.height)));
                let Some(tip) = grain(s) else { continue };
                Some(tip)
            }
        };
        found.brushes.push(New { name: numbered(&b.name, n), set: name.into(), how: how.0, tip, paper: None });
    }

    let tips: HashMap<&str, Arc<Grain>> = file.samples.iter().filter_map(|s| Some((s.id.as_str(), grain(s)?))).collect();
    let mut papers: HashMap<(&str, bool), Option<Arc<Grain>>> = HashMap::new();
    let mut left_out = LeftOut::new(["a second tip", "colors that change", "wet edges or noise"]);
    let mut lost = 0;
    for (n, preset) in file.presets.iter().enumerate() {
        let Some(shape) = part(preset, "Brsh") else {
            lost += 1;
            continue;
        };
        let tip = match text(shape, "sampledData") {
            Some(id) => match tips.get(id.as_str()) {
                Some(tip) => Some(tip.clone()),
                None => {
                    lost += 1;
                    continue;
                }
            },
            None if shape.class_id.is("computedBrush") => None,
            None => {
                lost += 1;
                continue;
            }
        };
        let mut how = settings_of(preset, shape, tip.as_deref());
        let paper = part(preset, "Txtr").filter(|_| on(preset, "useTexture")).and_then(|t| {
            let (id, inverted) = (text(t, "Idnt")?, on(preset, "InvT"));
            let pattern = file.patterns.iter().find(|p| p.id == id)?;
            papers.entry((&pattern.id, inverted)).or_insert_with(|| pattern_grain(pattern, inverted)).clone()
        });
        if paper.is_some() {
            how.number(PIXEL_PAPER, number(preset, "textureDepth").unwrap_or(100.0));
            how.number(PIXEL_PAPER_SIZE, number(preset, "textureScale").unwrap_or(100.0));
        }
        let second = part(preset, "dualBrush").is_some_and(|d| on(d, "useDualBrush")) || on(preset, "useDualBrush");
        left_out.count([second, on(preset, "useColorDynamics"), on(preset, "Wtdg") || on(preset, "Nose")]);
        let folder = file.folders.get(n).filter(|f| !f.is_empty()).map(|f| f.join(" / "));
        found.brushes.push(New {
            name: numbered(&text(preset, "Nm  ").unwrap_or_default(), n),
            set: folder.unwrap_or_else(|| name.into()),
            how: how.0,
            tip,
            paper,
        });
    }
    // Only tips, with nothing that says how to use them.
    if file.presets.is_empty() {
        for (n, s) in file.samples.iter().enumerate() {
            let Some(tip) = tips.get(s.id.as_str()) else { continue };
            let mut how = How::default();
            how.number(PIXEL_SIZE, f64::from(s.width.max(s.height)));
            how.number(PIXEL_SPACING, 25.0);
            found.brushes.push(New { name: numbered("", n), set: name.into(), how: how.0, tip: Some(tip.clone()), paper: None });
        }
    }
    // Brushes of a set have to be next to each other.
    let sets: Vec<String> = found.brushes.iter().fold(Vec::new(), |mut all, b| {
        if !all.contains(&b.set) {
            all.push(b.set.clone());
        }
        all
    });
    found.brushes.sort_by_key(|b| sets.iter().position(|s| *s == b.set));

    found.notes = left_out.notes(lost);
    if found.brushes.is_empty() {
        return Err("None of the brushes in it could be read.".into());
    }
    Ok(found)
}

fn settings_of(preset: &Descriptor, shape: &Descriptor, tip: Option<&Grain>) -> How {
    let mut how = How::default();
    let own = tip.map_or(20, |t| t.size().0.max(t.size().1)) as f64;
    how.number(PIXEL_SIZE, number(shape, "Dmtr").unwrap_or(own));
    how.number(PIXEL_SOFT, 100.0 - number(shape, "Hrdn").unwrap_or(100.0));
    // Photoshop turns the other way.
    how.number(PIXEL_ANGLE, -number(shape, "Angl").unwrap_or(0.0));
    how.number(PIXEL_ROUND, number(shape, "Rndn").unwrap_or(100.0));
    let spaced = !matches!(shape.get("Intr"), Some(Part::Boolean(false)));
    how.number(PIXEL_SPACING, if spaced { number(shape, "Spcn").unwrap_or(25.0) } else { 0.0 });

    let driven = |on: bool, key: &str, by: i64| on && part(preset, key).and_then(|d| number(d, "bVTy")) == Some(by as f64);
    let random = |on: bool, key: &str| part(preset, key).filter(|_| on).and_then(|d| number(d, "jitter")).unwrap_or(0.0);
    let shaped = on(preset, "useTipDynamics");
    how.toggle(PIXEL_PRESS_SIZE, driven(shaped, "szVr", PRESSURE));
    how.number(PIXEL_SIZES, random(shaped, "szVr"));
    how.toggle(PIXEL_FOLLOW, driven(shaped, "angleDynamics", DIRECTION));
    how.number(PIXEL_TURNS, random(shaped, "angleDynamics"));
    if on(preset, "useScatter") {
        how.number(PIXEL_SCATTER, random(true, "scatterDynamics"));
        how.number(PIXEL_COUNT, number(preset, "Cnt ").unwrap_or(1.0));
    }
    let painted = on(preset, "usePaintDynamics");
    how.toggle(PIXEL_PRESS, driven(painted, "opVr", PRESSURE) || driven(painted, "prVr", PRESSURE));
    how.number(PIXEL_OPACITIES, random(painted, "opVr").max(random(painted, "prVr")));
    if let Some(tool) = part(preset, "toolOptions") {
        how.number(PIXEL_OPACITY, number(tool, "Opct").unwrap_or(100.0));
        how.number(PIXEL_FLOW, number(tool, "flow").unwrap_or(100.0));
    }
    how
}

fn part<'a>(d: &'a Descriptor, key: &str) -> Option<&'a Descriptor> {
    match d.get(key)? {
        Part::Descriptor(d) | Part::GlobalObject(d) => Some(d),
        _ => None,
    }
}
fn number(d: &Descriptor, key: &str) -> Option<f64> {
    d.get(key)?.as_number()
}
fn on(d: &Descriptor, key: &str) -> bool {
    matches!(d.get(key), Some(Part::Boolean(true)))
}
fn text(d: &Descriptor, key: &str) -> Option<String> {
    match d.get(key)? {
        Part::Text(t) => Some(t.to_string_lossy().trim_end_matches('\0').to_owned()),
        _ => None,
    }
}

/// Built-in names look like `$$$/Presets/Brushes/Chalk=Chalk`.
fn plain(name: &str) -> String {
    let name = name.trim();
    name.strip_prefix("$$$/").and_then(|n| n.split_once('=')).map_or(name, |(_, n)| n).to_owned()
}

fn grain(s: &AbrSample) -> Option<Arc<Grain>> {
    Grain::new((s.width as usize, s.height as usize), s.to_unit()).map(Arc::new)
}

/// Light parts of a pattern let the paint through.
fn pattern_grain(p: &PsdPattern, inverted: bool) -> Option<Arc<Grain>> {
    let step = match p.depth {
        8 => 1,
        16 => 2,
        _ => return None,
    };
    let size = (p.width as usize, p.height as usize);
    // The first byte of each is enough.
    let at = |plane: &Vec<u8>, n: usize| plane.get(n * step).map_or(0.0, |v| f32::from(*v) / 255.0);
    let value = |n: usize| match (p.mode, p.channels.as_slice(), &p.palette) {
        (3, [r, g, b, ..], _) => light([at(r, n), at(g, n), at(b, n)]),
        (2, [index, ..], Some(colors)) => {
            let i = index.get(n).map_or(0, |i| usize::from(*i) * 3);
            colors.get(i..i + 3).map_or(0.0, |c| light([c[0], c[1], c[2]].map(|v| f32::from(v) / 255.0)))
        }
        (4, all @ [_, ..], _) => all.iter().map(|c| at(c, n)).sum::<f32>() / all.len() as f32,
        (_, [first, ..], _) => at(first, n),
        _ => 0.0,
    };
    let paint = (0..size.0 * size.1).map(|n| if inverted { 1.0 - value(n) } else { value(n) }).collect();
    Grain::new(size, paint).map(Arc::new)
}
