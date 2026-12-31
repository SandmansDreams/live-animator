//! Procreate's brushes. The files are zips: each brush has a folder with its settings, a picture of
//! its shape and one of its grain, where light parts paint. Nobody has published what the settings
//! mean, so this goes by their names, by what they do in the app, and by comparing real brushes with
//! the previews that are saved with them.

use crate::reading::{How, LeftOut, light_paints};
use crate::zip::Zip;
use crate::{Found, New};
use craft_plist::{Value as Part, parse_binary, parse_xml};
use engine::Grain;
use engine::settings::*;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

const SETTINGS: &str = "Brush.archive";
/// Sizes are a share of the biggest a brush gets. This is about how many pixels that is.
const BIGGEST: f64 = 200.0;
/// Its grain is this much finer than its picture.
const FINER: f64 = 0.3;
/// The grain is in every stamp there, so where they overlap it fills in. Here it's in the whole stroke
/// at once, so the picture is filled in instead, by about as much as this many stamps would.
const BUILDS_UP: i32 = 3;
/// With less than this, pressing harder barely changes anything.
const NOTICEABLE: f64 = 0.25;

pub fn read(bytes: &[u8], name: &str) -> Result<Found, String> {
    let zip = Zip::open(bytes).ok_or("It isn't a Procreate brush file, or it's damaged.")?;
    let list = zip.read("brushset.plist").and_then(|b| parse_binary(&b).or_else(|_| parse_xml(&b)).ok());
    let set = list.as_ref().and_then(|l| l.get("name")?.as_str()).filter(|n| !n.trim().is_empty()).unwrap_or(name).to_owned();

    // The file of a single brush has no folder. In a set, "Reset" is a brush as it was at first, and
    // "Sub01" the second half of one that's made of two.
    let mut folders: Vec<&str> = zip.names().filter_map(|n| n.strip_suffix(SETTINGS)).filter(|f| f.is_empty() || f.matches('/').count() == 1).collect();
    folders.retain(|f| !matches!(*f, "Reset/" | "Sub01/"));
    let order = list.as_ref().and_then(|l| l.get("brushes")?.as_array()).unwrap_or_default();
    folders.sort_by_key(|f| order.iter().position(|o| o.as_str() == Some(f.trim_end_matches('/'))).unwrap_or(usize::MAX));

    let mut found = Found::default();
    let mut pictures = Pictures::default();
    let mut left_out = LeftOut::new(["a second tip", "colors that change", "wet paint or mixing", "a picture that only comes with Procreate"]);
    let mut lost = 0;
    for (n, folder) in folders.iter().enumerate() {
        let Some(b) = zip.read(&format!("{folder}{SETTINGS}")).and_then(|b| Archive::open(&b)) else {
            lost += 1;
            continue;
        };
        let flipped = b.on("shapeInverted");
        let shape = zip.read(&format!("{folder}Shape.png"));
        let tip = shape.as_ref().and_then(|p| pictures.get(p, [f64::from(u8::from(flipped)), 0.0, 0.0], true));
        if shape.is_some() && tip.is_none() {
            lost += 1;
            continue;
        }
        let grain = zip.read(&format!("{folder}Grain.png"));
        let look = [f64::from(u8::from(b.on("textureInverted"))), b.number("textureBrightness"), b.number("textureContrast")];
        let paper = grain.as_ref().and_then(|p| pictures.get(p, look, false));

        let mut how = settings_of(&b);
        if paper.is_some() {
            how.number(PIXEL_PAPER, b.number("grainDepth") * 100.0);
            how.number(PIXEL_PAPER_SIZE, b.number("textureScale") * FINER * 100.0);
        }
        let any = |keys: &[&str]| keys.iter().any(|k| b.number(k).abs() > 0.001);
        left_out.count([
            zip.names().any(|n| n.strip_prefix(folder) == Some("Sub01/Brush.archive")),
            any(&["dynamicsJitterHue", "dynamicsJitterSaturation", "dynamicsJitterLightness", "dynamicsJitterDarkness", "jitterSecondary"])
                || any(&["dynamicsJitterStrokeHue", "dynamicsJitterStrokeSaturation", "dynamicsJitterStrokeLightness", "dynamicsJitterStrokeDarkness", "jitterStrokeSecondary"])
                || any(&["dynamicsPressureHue", "dynamicsPressureSaturation", "dynamicsPressureBrightness", "dynamicsPressureSecondaryColor"]),
            any(&["dynamicsMix", "wetEdgesAmount", "burntEdgesAmount"]),
            (shape.is_none() && b.text("bundledShapePath").is_some()) || (grain.is_none() && b.text("bundledGrainPath").is_some()),
        ]);
        let title = b.text("name").filter(|n| !n.trim().is_empty()).map_or_else(|| format!("{name} {}", n + 1), str::to_owned);
        found.brushes.push(New { name: title, set: set.clone(), how: how.0, tip, paper });
    }
    if found.brushes.is_empty() {
        return Err("None of the brushes in it could be read.".into());
    }
    found.notes = left_out.notes(lost);
    Ok(found)
}

fn settings_of(b: &Archive) -> How {
    let mut how = How::default();
    let percent = |key: &str| b.number(key) * 100.0;
    let up_to = |key: &str| b.maybe(key).filter(|v| *v > 0.0).unwrap_or(1.0);
    how.number(PIXEL_SIZE, b.maybe("paintSize").unwrap_or(0.1) * up_to("maxSize") * BIGGEST);
    how.number(PIXEL_SOFT, 0.0);
    how.number(PIXEL_OPACITY, b.maybe("paintOpacity").unwrap_or(1.0) * up_to("maxOpacity") * 100.0);
    how.number(PIXEL_FLOW, up_to("dynamicsGlazedFlow") * 100.0);
    how.number(PIXEL_SPACING, percent("plotSpacing"));
    // What Procreate calls scatter turns each stamp. Moving them off the line is its jitter.
    how.number(PIXEL_SCATTER, percent("plotJitter"));
    how.number(PIXEL_TURNS, percent("shapeScatter"));
    how.number(PIXEL_COUNT, b.number("shapeCount") * 16.0);
    how.number(PIXEL_ANGLE, b.number("shapeAngle").to_degrees());
    how.number(PIXEL_ROUND, up_to("shapeRoundness") * 100.0);
    how.toggle(PIXEL_FOLLOW, b.number("shapeRotation") > 0.5);
    how.number(PIXEL_SIZES, percent("dynamicsJitterSize"));
    how.number(PIXEL_OPACITIES, percent("dynamicsJitterOpacity"));
    how.toggle(PIXEL_PRESS_SIZE, b.number("dynamicsPressureSize") >= NOTICEABLE);
    how.toggle(PIXEL_PRESS, b.number("dynamicsPressureOpacity") >= NOTICEABLE);
    how
}

/// The pictures read so far, so ones that brushes share are only kept once.
#[derive(Default)]
struct Pictures(HashMap<u64, Option<Arc<Grain>>>);

impl Pictures {
    /// `look` is whether it's inverted, and how much lighter and stronger it is.
    fn get(&mut self, bytes: &[u8], look: [f64; 3], tip: bool) -> Option<Arc<Grain>> {
        let mut same = DefaultHasher::new();
        (bytes, look.map(f64::to_bits), tip).hash(&mut same);
        let [inverted, lighter, stronger] = look.map(|v| v as f32);
        let read = || {
            let grain = light_paints(bytes, |v| {
                let v = ((v + lighter - 0.5) * (1.0 + stronger).max(0.0) + 0.5).clamp(0.0, 1.0);
                let v = if inverted > 0.0 { 1.0 - v } else { v };
                if tip { v } else { 1.0 - (1.0 - v).powi(BUILDS_UP) }
            })?;
            Some(Arc::new(if tip { grain.trimmed()? } else { grain }))
        };
        self.0.entry(same.finish()).or_insert_with(read).clone()
    }
}

/// The settings of one brush. They're stored as a list of parts that point to each other.
struct Archive {
    parts: Part,
    root: usize,
}

impl Archive {
    fn open(bytes: &[u8]) -> Option<Archive> {
        let parts = parse_binary(bytes).ok()?;
        let root = parts.get("$top")?.get("root")?.as_uid()? as usize;
        let brush = Archive { parts, root };
        brush.find("name").or_else(|| brush.find("paintSize"))?;
        Some(brush)
    }
    fn part(&self, n: usize) -> Option<&Part> {
        self.parts.get("$objects")?.as_array()?.get(n)
    }
    fn find(&self, key: &str) -> Option<&Part> {
        match self.part(self.root)?.get(key)? {
            Part::Uid(n) => self.part(*n as usize),
            v => Some(v),
        }
    }
    fn maybe(&self, key: &str) -> Option<f64> {
        match self.find(key)? {
            Part::Real(v) => Some(*v).filter(|v| v.is_finite()),
            Part::Integer(v) => Some(*v as f64),
            Part::Bool(on) => Some(f64::from(u8::from(*on))),
            _ => None,
        }
    }
    fn number(&self, key: &str) -> f64 {
        self.maybe(key).unwrap_or(0.0)
    }
    fn on(&self, key: &str) -> bool {
        self.number(key) != 0.0
    }
    fn text(&self, key: &str) -> Option<&str> {
        self.find(key)?.as_str().filter(|t| *t != "$null")
    }
}
