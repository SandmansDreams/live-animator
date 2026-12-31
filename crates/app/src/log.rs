//! A text file of what went wrong, so someone trying the app can send it back. It holds the app's
//! version, the computer's system and graphics card, and any errors. Nothing is sent anywhere.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static FILE: OnceLock<PathBuf> = OnceLock::new();
/// After this many bytes it starts over.
const LONGEST: u64 = 500_000;

/// Starts keeping a log, and adds every crash to it from here on.
pub fn start(file: &Path) {
    if FILE.set(file.to_owned()).is_err() {
        return;
    }
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    if std::fs::metadata(file).is_ok_and(|m| m.len() > LONGEST) {
        let _ = std::fs::remove_file(file);
    }
    add(&format!("----- Live Animator {} started on {} ({})", version(), std::env::consts::OS, std::env::consts::ARCH));
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        let thread = std::thread::current();
        add(&format!("Crash in {}: {why}\n{}", thread.name().unwrap_or("a thread"), std::backtrace::Backtrace::force_capture()));
        before(why);
    }));
}

/// Builds for other people also say which commit they came from.
pub fn version() -> String {
    option_env!("LIVE_ANIMATOR_BUILD").map_or_else(|| env!("CARGO_PKG_VERSION").into(), |b| format!("{} ({b})", env!("CARGO_PKG_VERSION")))
}

/// Adds a line. Does nothing before [`start`], as in tests.
pub fn add(text: &str) {
    let Some(file) = FILE.get() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{} {text}", now());
    }
}

/// The date and time in UTC.
fn now() -> String {
    let s = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (y, m, d) = date(s / 86_400);
    format!("{y}-{m:02}-{d:02} {:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
}

/// The year, month and day, that many days after 1 January 1970.
fn date(days: u64) -> (u64, u64, u64) {
    // Years are counted from March, so a leap day comes last.
    let z = days + 719_468;
    let (era, day) = (z / 146_097, z % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let left = day - (365 * year + year / 4 - year / 100);
    let m = (5 * left + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (year + era * 400 + u64::from(month <= 2), month, left - (153 * m + 2) / 5 + 1)
}

/// Opens the folder a file is in, with the file selected where the system can do that.
pub fn show(file: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = std::process::Command::new("open");
        c.arg("-R").arg(file);
        c
    };
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("explorer");
        // Explorer wants the quotes around the path only.
        c.raw_arg(format!("/select,\"{}\"", file.display()));
        c
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut command = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(file.parent().unwrap_or(file));
        c
    };
    command.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_are_right() {
        for (days, date) in [(0, (1970, 1, 1)), (59, (1970, 3, 1)), (11_016, (2000, 2, 29)), (20_817, (2026, 12, 30)), (20_818, (2026, 12, 31)), (20_819, (2027, 1, 1))] {
            assert_eq!(super::date(days), date);
        }
    }
}
