//! File logging for diagnostics.
//!
//! Every line is appended to `<config_dir>/logs/thepit.log` with a UTC
//! timestamp and rotated to `thepit.log.1` once it grows past 5 MB. The
//! webview sends messages through the `log_frontend` command; the Settings
//! screen can open the logs folder or show/copy the log tail.
//!
//! Secrets never go into the log: API errors are sanitized upstream and
//! `redact` strips anything that looks like a Bearer token as a safety net.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
const LOG_FILE_NAME: &str = "thepit.log";

struct Logger {
    dir: PathBuf,
    path: PathBuf,
    file: Mutex<Option<File>>,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

/// Create the logs directory, rotate an oversized log, install the panic hook
/// and write the session header. Returns the log file path.
pub fn init(config_dir: &Path) -> PathBuf {
    let dir = config_dir.join("logs");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(LOG_FILE_NAME);
    rotate_if_needed(&path);
    let file = OpenOptions::new().create(true).append(true).open(&path).ok();
    let _ = LOGGER.set(Logger {
        dir: dir.clone(),
        path: path.clone(),
        file: Mutex::new(file),
    });
    install_panic_hook();
    info(
        "app",
        &format!(
            "--- The Pit {} session started ({}) ---",
            env!("CARGO_PKG_VERSION"),
            timestamp()
        ),
    );
    path
}

pub fn logs_dir() -> Option<PathBuf> {
    LOGGER.get().map(|logger| logger.dir.clone())
}

pub fn log_path() -> Option<PathBuf> {
    LOGGER.get().map(|logger| logger.path.clone())
}

pub fn info(target: &str, message: &str) {
    log("INFO", target, message);
}

pub fn warn(target: &str, message: &str) {
    log("WARN", target, message);
}

pub fn error(target: &str, message: &str) {
    log("ERROR", target, message);
}

pub fn log(level: &str, target: &str, message: &str) {
    let clean = redact(&message.replace(['\r', '\n'], " "));
    let line = format!("{} {:<5} {}: {}\n", timestamp(), level, target, clean);
    if let Some(logger) = LOGGER.get() {
        if let Ok(mut guard) = logger.file.lock() {
            if let Some(file) = guard.as_mut() {
                let _ = file.write_all(line.as_bytes());
                let _ = file.flush();
            }
        }
    }
    if cfg!(debug_assertions) {
        eprint!("{line}");
    }
}

/// Read at most `max_bytes` from the end of the current log file.
pub fn read_tail(max_bytes: usize) -> String {
    let Some(path) = log_path() else {
        return String::new();
    };
    let Ok(mut file) = File::open(&path) else {
        return String::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max_bytes as u64);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut buf = Vec::with_capacity((len - start) as usize);
    if file.take(max_bytes as u64).read_to_end(&mut buf).is_err() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    if start > 0 {
        // Dropped into the middle of a line — skip the partial first line.
        if let Some(pos) = text.find('\n') {
            return text[pos + 1..].to_string();
        }
    }
    text
}

/// Hide Bearer tokens (and `Authorization:` values) if a message ever
/// carries one by accident.
pub fn redact(text: &str) -> String {
    const NEEDLE: &str = "bearer ";
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(NEEDLE) {
        let start = pos + rel;
        out.push_str(&text[pos..start]);
        let value_start = start + NEEDLE.len();
        let value_end = text[value_start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';'))
            .map(|i| value_start + i)
            .unwrap_or(text.len());
        out.push_str(&text[start..value_start]);
        out.push_str("<redacted>");
        pos = value_end;
    }
    out.push_str(&text[pos..]);
    out
}

fn rotate_if_needed(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_LOG_BYTES {
            let backup = path.with_extension("log.1");
            let _ = fs::remove_file(&backup);
            let _ = fs::rename(path, &backup);
        }
    }
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".to_string());
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_default();
        error("panic", &format!("{message} ({location})"));
        default_hook(info);
    }));
}

fn timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let millis = now.subsec_millis();
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Convert days since the Unix epoch (1970-01-01) to a civil date.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates_match_known_epochs() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        // 2026-12-19 is 20_806 days after 1970-01-01
        assert_eq!(civil_from_days(20_806), (2026, 12, 19));
    }

    #[test]
    fn redact_hides_bearer_tokens() {
        assert_eq!(
            redact("http-header-fields=Authorization: Bearer secret-token-123,start=0"),
            "http-header-fields=Authorization: Bearer <redacted>,start=0"
        );
        assert_eq!(redact("no token here"), "no token here");
    }
}
