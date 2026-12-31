//! Compares SWF exports with the stage by playing them in Ruffle. Needs Ruffle's `exporter`
//! program in `RUFFLE`, and project files in `LIVE_ANIMATOR_PROJECTS`, separated by colons.

use engine::Tick;
use export::{Job, Progress, What};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn pixels(path: &Path) -> (u32, u32, Vec<u8>) {
    let i = image::open(path).unwrap().to_rgb8();
    (i.width(), i.height(), i.into_raw())
}

#[test]
#[ignore = "needs Ruffle"]
fn swf_matches_the_stage() {
    let ruffle = std::env::var("RUFFLE").unwrap();
    // How many frames to check in each, spread over the whole of it.
    let checks = 12;
    for file in std::env::var("LIVE_ANIMATOR_PROJECTS").unwrap().split(':').map(PathBuf::from) {
        let dir = tempfile::tempdir().unwrap();
        let project = Arc::new(engine::file::open(&file).unwrap());
        let make = |what, to: &Path| {
            let job = Job { project: project.clone(), saved: Some(file.clone()), which: None, area: None, hidden: false, what, to: to.to_owned() };
            export::run(&job, &Progress::default()).unwrap();
        };
        let movie = dir.path().join("movie.swf");
        make(What::Swf { video: true }, &movie);
        let count = project.rate.count(project.main.end());
        let mut worst = (0.0_f64, 0);
        let mut total = 0.0;
        for n in 0..checks {
            let frame = (count - 1) * n / (checks - 1);
            let (ours, theirs) = (dir.path().join("ours.png"), dir.path().join(format!("theirs {n}.png")));
            make(What::Picture { at: Tick(project.rate.frames(frame).0), size: project.stage }, &ours);
            let status = std::process::Command::new(&ruffle).arg(&movie).arg(&theirs).args(["-s", "--skipframes", &frame.to_string()]).output().unwrap();
            assert!(status.status.success(), "{status:?}");
            let (a, b) = (pixels(&ours), pixels(&theirs));
            assert_eq!((a.0, a.1), (b.0, b.1));
            let off = a.2.iter().zip(&b.2).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.2.len() as f64;
            // Pixels that are clearly a different color, in a thousand.
            let wrong = a.2.chunks(3).zip(b.2.chunks(3)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 64)).count() as f64 / (a.2.len() / 3) as f64 * 1000.0;
            total += off;
            if wrong > worst.0 {
                worst = (wrong, frame);
                if let Ok(keep) = std::env::var("KEEP") {
                    let name = file.file_stem().unwrap().to_string_lossy().into_owned();
                    std::fs::copy(&ours, format!("{keep}/{name} ours.png")).unwrap();
                    std::fs::copy(&theirs, format!("{keep}/{name} theirs.png")).unwrap();
                }
            }
        }
        println!("{}: off by {:.2} of 255 on average, and at worst {:.2} in 1000 pixels are clearly different (frame {})", file.display(), total / checks as f64, worst.0, worst.1);
        // A missing eye is less than 1.
        assert!(worst.0 < 0.5 && total / (checks as f64) < 2.0, "{} is different", file.display());
    }
}
