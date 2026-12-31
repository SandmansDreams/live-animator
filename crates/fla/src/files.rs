//! Pictures and sounds are kept inside a `.fla`, and a project only refers to its files, so they're
//! written to a folder beside it.

use engine::Media;
use std::path::{Path, PathBuf};

pub struct Files {
    folder: PathBuf,
    pub media: Vec<Media>,
}

impl Files {
    pub fn new(folder: PathBuf) -> Files {
        Files { folder, media: Vec::new() }
    }

    /// Makes sure there's somewhere to write to.
    pub fn ready(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.folder).map_err(|e| e.to_string())
    }

    /// Writes a file, or uses the one already there from last time.
    pub fn add(&mut self, name: &str, kind: &str, bytes: &[u8]) -> Result<Media, String> {
        let name = tidy(name);
        for n in 1.. {
            let path = self.folder.join(if n == 1 { format!("{name}.{kind}") } else { format!("{name} {n}.{kind}") });
            if self.media.iter().any(|m| m.path == path) {
                continue;
            }
            match std::fs::read(&path) {
                Ok(there) if there == bytes => {}
                // Someone else's, or changed since. It isn't ours to replace.
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::write(&path, bytes).map_err(|e| e.to_string())?,
                Err(e) => return Err(e.to_string()),
            }
            let media = match media::open(&path).and_then(|s| media::describe(&path, &s)) {
                Ok(m) => m,
                Err(why) => {
                    // It's no use to anyone.
                    let _ = std::fs::remove_file(&path);
                    return Err(why);
                }
            };
            self.media.push(media.clone());
            return Ok(media);
        }
        unreachable!("there's always another number")
    }
}

/// A sound as a WAV file, for the few kinds that can't be used as they are.
pub fn wav(rate: u32, channels: u16, samples: &[f32]) -> Vec<u8> {
    let len = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + len as usize);
    out.extend(b"RIFF");
    out.extend((36 + len).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(channels) * 2).to_le_bytes());
    out.extend((channels * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(len.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()));
    out
}

/// Where the files from inside `fla` go.
pub fn folder_for(fla: &Path) -> PathBuf {
    let name = fla.file_stem().unwrap_or_default().to_string_lossy();
    fla.with_file_name(format!("{name} media"))
}

/// A name from inside the file as one that every system allows. It can't lead anywhere else.
fn tidy(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    // What it was imported as, which it may not be any more.
    let stem = match last.rsplit_once('.') {
        Some((stem, kind)) if !stem.is_empty() && kind.len() <= 4 && kind.chars().all(|c| c.is_ascii_alphanumeric()) => stem,
        _ => last,
    };
    let clean: String = stem.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).take(80).collect();
    let clean = clean.trim().trim_end_matches('.').trim_start_matches('.').to_owned();
    // Windows keeps these for itself, whatever comes after a dot.
    let first = clean.split('.').next().unwrap_or_default().trim().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str())
        || (first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT")) && first.ends_with(|c: char| c.is_ascii_digit()));
    if clean.is_empty() || device { format!("Media {clean}").trim().to_owned() } else { clean }
}

#[cfg(test)]
mod tests {
    use super::tidy;

    #[test]
    fn names_from_a_file_stay_in_the_folder() {
        for (name, want) in [
            ("bg.png", "bg"),
            ("Props/Tree 2.jpg", "Tree 2"),
            ("..\\..\\evil.exe", "evil"),
            ("../..", "Media"),
            ("..", "Media"),
            ("", "Media"),
            ("con.wav", "Media con"),
            ("com1.a.wav", "Media com1.a"),
            ("a:b*c?", "a_b_c_"),
            ("Mr. Fox", "Mr. Fox"),
        ] {
            assert_eq!(tidy(name), want, "{name}");
        }
    }
}
