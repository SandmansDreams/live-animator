//! Opens `.fla` files and draws a few frames of each, to see how well they came over:
//!
//! `cargo run --release -p fla --example look -- <folder to write to> <file>…`
//!
//! Next to an XFL package with a `golden` folder of what its frames should look like, it draws those
//! frames, and puts the two side by side.

use engine::file;
use export::{Job, Progress, What};
use image::{Rgba, RgbaImage, imageops};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn main() {
    let mut paths = std::env::args_os().skip(1).map(PathBuf::from);
    let to = paths.next().expect("a folder to write to");
    std::fs::create_dir_all(&to).unwrap();
    for path in paths {
        let beside = if path.is_dir() { path.clone() } else { path.parent().unwrap_or(Path::new(".")).to_owned() };
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let began = std::time::Instant::now();
        let opened = match fla::open(&path, &to.join(format!("{name} media"))) {
            Ok(o) => o,
            Err(why) => {
                println!("{name}: {why}");
                continue;
            }
        };
        let p = Arc::new(opened.project);
        let frames = p.rate.count(p.main.end());
        println!("{name}: {frames} frames at {}, {} layers, {} scenes, {} files, opened in {:.2?}", p.rate, p.main.layers.len(), p.scenes.len(), p.media.len(), began.elapsed());
        opened.notes.iter().for_each(|n| println!("    {n}"));
        file::save(&p, &to.join(format!("{name}.live"))).unwrap();
        let mut golden: Vec<PathBuf> = std::fs::read_dir(beside.join("golden")).into_iter().flatten().map(|e| e.unwrap().path()).collect();
        golden.sort();
        let wanted: Vec<(i64, Option<PathBuf>)> = if golden.is_empty() {
            (0..6).map(|n| (n * frames / 6, None)).collect()
        } else {
            golden.into_iter().map(|g| (g.file_stem().unwrap().to_string_lossy().rsplit('-').next().unwrap().parse().unwrap(), Some(g))).collect()
        };
        for (n, golden) in wanted {
            let png = to.join(format!("{name} {n:03}.png"));
            let job = Job { project: p.clone(), saved: None, which: None, area: None, hidden: false, what: What::Picture { at: p.rate.frames(n), size: p.stage }, to: png.clone() };
            export::run(&job, &Progress::default()).unwrap();
            let Some(golden) = golden else { continue };
            let (ours, right) = (image::open(&png).unwrap().to_rgba8(), image::open(golden).unwrap().to_rgba8());
            let right = imageops::resize(&right, ours.width(), ours.height(), imageops::FilterType::Triangle);
            let off = ours.pixels().zip(right.pixels()).filter(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 40)).count();
            println!("    frame {n}: {:.2} % of it is different", off as f32 * 100.0 / (ours.width() * ours.height()) as f32);
            let mut both = RgbaImage::from_pixel(ours.width() * 2 + 10, ours.height(), Rgba([255, 0, 255, 255]));
            imageops::overlay(&mut both, &right, 0, 0);
            imageops::overlay(&mut both, &ours, i64::from(ours.width()) + 10, 0);
            both.save(&png).unwrap();
        }
    }
}
