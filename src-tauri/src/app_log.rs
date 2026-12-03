//! Relay's log file: `relay.log` in the app data folder, the previous one kept
//! as `relay.log.1`. Release builds have no console, so errors, panics and OBS
//! page errors are written here. Never log tokens, message text or user names:
//! ids and error kinds only.

use std::{
    fmt::Display,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, Once, OnceLock, PoisonError},
    time::Instant,
};

const FILE_NAME: &str = "relay.log";
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_LINE_CHARS: usize = 2_000;

struct Log {
    path: Option<PathBuf>,
    last_error: Option<String>,
}

static LOG: Mutex<Log> = Mutex::new(Log {
    path: None,
    last_error: None,
});

fn log() -> MutexGuard<'static, Log> {
    LOG.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes from now on into `directory`. Lines written before are kept only
/// in memory as the last error.
pub fn init(directory: &Path) {
    log().path = Some(directory.join(FILE_NAME));
}

const SESSION_MARKER: &str = "session.running";
static STARTED: OnceLock<Instant> = OnceLock::new();
static FIRST_WINDOW: Once = Once::new();
static FIRST_CONNECTION: Once = Once::new();

pub fn start_clock() {
    STARTED.get_or_init(Instant::now);
}

fn milestone(once: &Once, name: &str) {
    if let Some(started) = STARTED.get() {
        once.call_once(|| {
            info(format_args!(
                "Startup to {name}: {} ms",
                started.elapsed().as_millis()
            ))
        });
    }
}

pub fn window_shown() {
    milestone(&FIRST_WINDOW, "window shown");
}

pub fn bot_connected() {
    milestone(&FIRST_CONNECTION, "Discord connected");
}

/// Created only by the primary instance, after single-instance arbitration.
pub fn begin_session(directory: &Path) -> std::io::Result<bool> {
    fs::create_dir_all(directory)?;
    match fs::File::create_new(directory.join(SESSION_MARKER)) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(true),
        Err(error) => Err(error),
    }
}

pub fn end_session(directory: &Path) -> std::io::Result<()> {
    fs::remove_file(directory.join(SESSION_MARKER))
}

/// The folder holding the log files, once known.
pub fn directory() -> Option<PathBuf> {
    log().path.as_ref()?.parent().map(Path::to_path_buf)
}

/// The last line written as an error, shown in the panel.
pub fn last_error() -> Option<String> {
    log().last_error.clone()
}

pub fn info(message: impl Display) {
    write("INFO", &message.to_string(), true);
}

pub fn warn(message: impl Display) {
    write("WARN", &message.to_string(), true);
}

pub fn error(message: impl Display) {
    write("ERROR", &message.to_string(), true);
}

/// Logs every panic, of any thread or task, before the default handling.
/// A panic in a spawned task only ends that task: without this, the feature
/// it ran just stops with no trace.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|location| format!("{}:{}", location.file(), location.line()))
            .unwrap_or_else(|| "unknown location".into());
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("no message");
        let thread = std::thread::current();
        let line = format!(
            "panic in thread {} at {location}: {}",
            thread.name().unwrap_or("unnamed"),
            without_quoted_values(message)
        );
        // Never wait here: the panic may come from inside `write`.
        write("ERROR", &line, false);
        previous(info);
    }));
}

/// Panic messages quote the values involved (a string sliced at a bad index,
/// for instance), which may be message text: drop what is between backticks.
fn without_quoted_values(message: &str) -> String {
    let mut kept = String::with_capacity(message.len());
    for (index, part) in message.split('`').enumerate() {
        if index > 0 {
            kept.push('`');
        }
        kept.push_str(if index % 2 == 1 { "…" } else { part });
    }
    kept
}

fn write(level: &str, message: &str, wait: bool) {
    let line = format_line(crate::clock::now_ms(), level, message);
    let mut log = if wait {
        log()
    } else {
        match LOG.try_lock() {
            Ok(log) => log,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        }
    };
    if level == "ERROR" {
        log.last_error = Some(line.clone());
    }
    let Some(path) = log.path.clone() else {
        return;
    };
    // Logging never fails its caller: a full disk or a locked file loses the line.
    if fs::metadata(&path).is_ok_and(|metadata| metadata.len() >= MAX_BYTES) {
        let previous = path.with_extension("log.1");
        let _ = fs::remove_file(&previous);
        let _ = fs::rename(&path, &previous);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{line}");
    }
}

/// One line per entry: `2026-12-02T12:30:05.120Z ERROR message`.
fn format_line(now_ms: u64, level: &str, message: &str) -> String {
    let flat = message.replace(['\r', '\n'], " ");
    let message = match flat.char_indices().nth(MAX_LINE_CHARS) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    };
    format!("{} {level} {message}", utc_timestamp(now_ms))
}

fn utc_timestamp(now_ms: u64) -> String {
    let seconds = now_ms / 1_000;
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    let time = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        time / 3_600,
        time % 3_600 / 60,
        time % 60,
        now_ms % 1_000
    )
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian calendar
/// (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_session_without_a_clean_exit_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!begin_session(dir.path()).unwrap());
        assert!(begin_session(dir.path()).unwrap());
        end_session(dir.path()).unwrap();
        assert!(!begin_session(dir.path()).unwrap());
    }

    #[test]
    fn each_startup_milestone_is_recorded_once() {
        start_clock();
        let once = Once::new();
        milestone(&once, "test milestone");
        assert!(once.is_completed());
        once.call_once(|| panic!("duplicate timing"));
    }

    #[test]
    fn timestamps_are_utc_iso_8601() {
        assert_eq!(utc_timestamp(0), "1970-01-01T00:00:00.000Z");
        // 2026-12-02T12:30:05.120Z
        assert_eq!(utc_timestamp(1_796_214_605_120), "2026-12-02T12:30:05.120Z");
        // Leap day.
        assert_eq!(utc_timestamp(1_709_164_800_000), "2024-02-29T00:00:00.000Z");
    }

    #[test]
    fn lines_stay_on_one_line_and_bounded() {
        assert_eq!(
            format_line(0, "WARN", "first\r\nsecond"),
            "1970-01-01T00:00:00.000Z WARN first  second"
        );
        let long = format_line(0, "INFO", &"é".repeat(MAX_LINE_CHARS + 10));
        assert!(long.ends_with('…'));
        assert_eq!(long.chars().filter(|c| *c == 'é').count(), MAX_LINE_CHARS);
    }

    #[test]
    fn panic_messages_drop_quoted_values() {
        assert_eq!(
            without_quoted_values("byte index 5 is not a char boundary of `secret text`"),
            "byte index 5 is not a char boundary of `…`"
        );
        assert_eq!(without_quoted_values("no quotes"), "no quotes");
    }

    #[test]
    fn the_file_rotates_past_its_size_limit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(FILE_NAME);
        fs::write(&path, vec![b'x'; MAX_BYTES as usize]).unwrap();
        // The log is global: point it at the temporary file for this write only.
        let saved = log().path.replace(path.clone());
        error("after rotation");
        log().path = saved;
        assert_eq!(
            fs::metadata(path.with_extension("log.1")).unwrap().len(),
            MAX_BYTES
        );
        let current = fs::read_to_string(&path).unwrap();
        assert!(current.contains(" ERROR after rotation\n"), "{current}");
    }
}
