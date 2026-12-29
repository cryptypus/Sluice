//! A small log file with a size limit. Holds no addresses.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_FILE: u64 = 1024 * 1024;
const KEEP_LINES: usize = 500;

struct Log {
    path: PathBuf,
    file: Option<File>,
    recent: VecDeque<String>,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

pub fn open(folder: &Path) {
    let path = folder.join("service.log");
    let file = OpenOptions::new().create(true).append(true).open(&path).ok();
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(Log { path, file, recent: VecDeque::new() });
}

pub fn write(line: impl AsRef<str>) {
    let mut guard = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(log) = guard.as_mut() else { return };
    let line = format!("{} {}", timestamp(), line.as_ref().replace(['\r', '\n'], " "));
    if log.recent.len() == KEEP_LINES {
        log.recent.pop_front();
    }
    log.recent.push_back(line.clone());
    if let Some(file) = &mut log.file {
        let _ = writeln!(file, "{line}");
        if file.metadata().is_ok_and(|m| m.len() > MAX_FILE) {
            // One old file is kept, so the log never takes more than 2 MB.
            log.file = None;
            let _ = std::fs::rename(&log.path, log.path.with_extension("old.log"));
            log.file = OpenOptions::new().create(true).append(true).open(&log.path).ok();
        }
    }
}

/// The last lines since the service started.
pub fn tail(lines: usize) -> Vec<String> {
    let guard = LOG.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().map_or(vec![], |l| l.recent.iter().skip(l.recent.len().saturating_sub(lines)).cloned().collect())
}

/// UTC, such as 2026-01-31 08:15:00Z.
fn timestamp() -> String {
    let s = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, time) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    // Civil date from days, after Howard Hinnant.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {:02}:{:02}:{:02}Z", time / 3600, time / 60 % 60, time % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_within_its_size_limit() {
        let dir = std::env::temp_dir().join(format!("sluice-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        open(&dir);
        for i in 0..3000 {
            write(format!("line {i} {}", "x".repeat(1000)));
        }
        write("two\nlines");
        let size: u64 = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().metadata().unwrap().len()).sum();
        assert!(size > MAX_FILE && size < 2 * MAX_FILE + 4096, "{size}");
        assert_eq!(tail(10_000).len(), KEEP_LINES);
        assert!(tail(1)[0].ends_with("two lines") && tail(1)[0].starts_with("20"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
