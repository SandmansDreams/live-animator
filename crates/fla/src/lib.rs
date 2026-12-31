//! Opens `.fla` files. AniCraft's readers do the reading, for both kinds: the ones that Flash CS5
//! and later save, and the older ones from Flash 8 to CS4. This turns what they find into a project.
//!
//! What a project can't hold yet is brought over as the closest thing, and said so.

mod art;
mod convert;
mod files;
mod masks;
mod moves;

pub use files::folder_for;

use engine::Project;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

pub const EXTENSIONS: &[&str] = &["fla", "xfl"];
/// Bigger than this is a damaged file, or one that wouldn't fit in memory.
const LARGEST: u64 = 1024 * 1024 * 1024;

pub struct Opened {
    pub project: Project,
    /// What's different from the original, in words for the user.
    pub notes: Vec<String>,
}

pub fn is_fla(path: &Path) -> bool {
    path.extension().is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Reads a file, and writes the pictures and sounds inside it to `folder`.
pub fn open(path: &Path, folder: &Path) -> Result<Opened, String> {
    let read = || -> Result<Opened, String> {
        let (doc, mut said) = document(path)?;
        let (project, mut notes) = convert::project(&doc, &std::mem::take(&mut said.lines), folder)?;
        said.add_to(&mut notes);
        Ok(Opened { project, notes: notes.lines(folder) })
    };
    // These files come from anywhere, and a damaged one shouldn't end the program.
    std::panic::catch_unwind(read).unwrap_or_else(|_| Err("This file is damaged and can't be opened.".into()))
}

/// What the reader left out or changed.
#[derive(Default)]
struct Said {
    counts: BTreeMap<String, usize>,
    fonts: BTreeSet<String>,
    /// The gradients on lines, which a document has no room for.
    lines: Vec<(Arc<anicraft_geom::Path>, anicraft_doc::Paint)>,
}

fn document(path: &Path) -> Result<(anicraft_doc::Document, Said), String> {
    let gone = |e: std::io::Error| format!("It can't be read. ({e})");
    let size = std::fs::metadata(path).map_err(gone)?.len();
    if size > LARGEST {
        return Err("This file is too large to open.".into());
    }
    let said = |skipped: BTreeMap<String, usize>, kept: [BTreeMap<String, usize>; 2], fonts| {
        let mut counts = skipped;
        for (what, n) in kept.into_iter().flatten().filter(|(what, _)| what.contains("script")) {
            *counts.entry(what).or_default() += n;
        }
        Said { counts, fonts, lines: Vec::new() }
    };
    if path.is_file() {
        let mut start = [0; 8];
        let read = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut start)).map_err(gone)?;
        if fla_binary::is_legacy(&start[..read]) {
            let (doc, r) = fla_binary::import(&std::fs::read(path).map_err(gone)?).map_err(|e| match e {
                fla_binary::ImportError::UnsupportedVersion => "This file is from an older version of Flash than can be opened. Flash 8 and later work.".to_owned(),
                e => format!("This file is damaged and can't be opened. ({})", plain(&e.to_string())),
            })?;
            return Ok((doc, Said { lines: r.line_paints, ..said(r.skipped, [r.kept, r.runs], r.missing_fonts) }));
        }
    }
    let (doc, r) = anicraft_xfl::import_path(path).map_err(|e| match e {
        anicraft_xfl::XflError::Io(e) => gone(e),
        e => format!("This file can't be opened. ({})", plain(&e.to_string())),
    })?;
    Ok((doc, said(r.skipped, [r.kept, r.runs], r.missing_fonts)))
}

/// The readers' messages are written for AniCraft.
fn plain(message: &str) -> String {
    message.replace("AniCraft", "Live Animator")
}

/// What's different from the original.
#[derive(Default)]
pub(crate) struct Notes {
    counts: BTreeMap<String, usize>,
    fonts: BTreeSet<String>,
    /// Pictures and sounds that couldn't be written, and why.
    failed: Vec<String>,
    /// How many pictures and sounds were.
    written: usize,
    /// Going over something that has been counted already.
    quiet: bool,
}

impl Notes {
    pub(crate) fn count(&mut self, what: &str) {
        if !self.quiet {
            *self.counts.entry(what.to_owned()).or_default() += 1;
        }
    }

    fn lines(self, folder: &Path) -> Vec<String> {
        let mut lines = Vec::new();
        if self.written > 0 {
            lines.push(format!("Its pictures and sounds are now in the folder “{}”, next to it.", folder.file_name().unwrap_or_default().to_string_lossy()));
        }
        lines.extend(self.failed);
        lines.extend(self.counts.into_iter().map(|(what, n)| counted(n, &what)));
        if !self.fonts.is_empty() {
            let fonts: Vec<String> = self.fonts.into_iter().collect();
            lines.push(format!("Fonts that aren't on this computer: {}", fonts.join(", ")));
        }
        lines
    }
}

/// "3 missing library files", or "1 missing library file".
fn counted(n: usize, what: &str) -> String {
    if n != 1 {
        return format!("{n} {what}");
    }
    // The thing itself is whatever comes before the first of these.
    let end = [" (", " that ", " of ", " in ", " with ", " on ", " filled ", " mixed "].iter().filter_map(|w| what.find(w)).min().unwrap_or(what.len());
    let (thing, rest) = what.split_at(end);
    let one = |w: &str| match w {
        w if w.ends_with("ies") => format!("{}y", &w[..w.len() - 3]),
        w if w.ends_with('s') && !w.ends_with("ss") => w[..w.len() - 1].to_owned(),
        w => w.to_owned(),
    };
    let thing = match thing {
        "shadows, glows and bevels" => "shadow, glow or bevel".into(),
        t => t.rsplit_once(' ').map_or_else(|| one(t), |(first, last)| format!("{first} {}", one(last))),
    };
    format!("1 {thing}{}", rest.replacen(" that move ", " that moves ", 1))
}

#[test]
fn one_of_something_reads_right() {
    let says = [
        ("gradients mixed as light (now mixed as colors)", "1 gradient mixed as light (now mixed as colors)"),
        ("shapes filled with a picture (now one color)", "1 shape filled with a picture (now one color)"),
        ("missing library files", "1 missing library file"),
        ("sounds that move between left and right (now in the middle)", "1 sound that moves between left and right (now in the middle)"),
        ("instances of missing bitmaps", "1 instance of missing bitmaps"),
    ];
    for (many, single) in says {
        assert_eq!(counted(1, many), single);
        assert_eq!(counted(2, many), format!("2 {many}"));
    }
}

impl Said {
    fn add_to(self, notes: &mut Notes) {
        for (what, n) in self.counts {
            // All kinds of script come to the same thing here.
            let what = if what.contains("script") { "scripts (left out)".into() } else { plain(&what) };
            *notes.counts.entry(what).or_default() += n;
        }
        notes.fonts.extend(self.fonts);
    }
}
