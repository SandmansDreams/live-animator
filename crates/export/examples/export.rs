//! Exports a project from the command line: `export project.live out.mp4 [part of full size]`.
//! For SWF, `novideo` leaves videos out. For PNG and JPG, a number picks the frame.

use engine::Tick;
use export::{Job, Progress, Quality, What};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to, more @ ..] = args.as_slice() else { return Err("Give a project and a file to make.".into()) };
    let project = Arc::new(engine::file::open(Path::new(from)).map_err(|e| e.to_string())?);
    let (rate, stage) = (project.rate, project.stage);
    let extra = more.first().map(String::as_str);
    let what = match Path::new(to).extension().and_then(|e| e.to_str()) {
        Some("mp4") => {
            let scale: f32 = extra.and_then(|s| s.parse().ok()).unwrap_or(1.0);
            What::Mp4 { size: ((stage.0 as f32 * scale) as u32, (stage.1 as f32 * scale) as u32), quality: Quality::Best }
        }
        Some("swf") => {
            println!("{:?}", export::limits(&project, false));
            What::Swf { video: extra != Some("novideo") }
        }
        _ => What::Picture { at: extra.and_then(|s| s.parse().ok()).map_or(Tick::ZERO, |n| rate.frames(n)), size: stage },
    };
    let frames = rate.count(project.main.end());
    let job = Job { project, saved: Some(from.into()), which: None, area: None, hidden: false, what, to: to.into() };
    let began = Instant::now();
    export::run(&job, &Progress::default()).map_err(|why| format!("{why:?}"))?;
    let (took, size) = (began.elapsed().as_secs_f64(), std::fs::metadata(to).map_or(0, |m| m.len()));
    println!("{to}: {frames} frames in {took:.1} s, {:.1} a second, {:.2} MB", frames as f64 / took, size as f64 / 1e6);
    Ok(())
}
