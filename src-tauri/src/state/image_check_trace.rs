//! Only the latest 100 decisions are kept in panel memory. Small JSON segments
//! retain every decision for 24 hours without rewriting a whole stream's history.
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, Notify};

use super::AppCore;
use crate::{ai::image_guard::ImageScores, clock::now_ms};

const RETENTION_MS: u64 = 24 * 60 * 60 * 1000;
const SEGMENT_ENTRIES: usize = 256;
const MAX_SEGMENT_BYTES: usize = 128 * 1024;
const PANEL_ENTRIES: usize = 100;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Decision {
    Clear,
    Release,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct TraceEntry {
    at_ms: u64,
    decision: Decision,
    scores: ImageScores,
}

fn validated(scores: ImageScores) -> ImageScores {
    let value = |s: Option<f64>| s.filter(|score| score.is_finite() && (0.0..=1.0).contains(score));
    ImageScores {
        sexual: value(scores.sexual),
        violence: value(scores.violence),
        self_harm: value(scores.self_harm),
    }
}

fn current(at_ms: u64, now: u64) -> bool {
    at_ms <= now && now - at_ms < RETENTION_MS
}

struct Segment {
    id: u64,
    first: u64,
    last: u64,
    count: usize,
}

impl Segment {
    fn from_rows(id: u64, rows: &[TraceEntry]) -> Option<Self> {
        Some(Self {
            id,
            first: rows.first()?.at_ms,
            last: rows.last()?.at_ms,
            count: rows.len(),
        })
    }
}

struct Store {
    directory: PathBuf,
    enabled: bool,
    ready: bool,
    segments: Vec<Segment>,
    recent: VecDeque<TraceEntry>,
}

fn redirected(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn local_directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !redirected(&meta) => Ok(true),
        Ok(_) => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

fn read_segment(path: &Path) -> io::Result<(Vec<TraceEntry>, bool)> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || redirected(&meta) {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut buffer = Vec::new();
    File::open(path)?
        .take(MAX_SEGMENT_BYTES as u64 + 1)
        .read_to_end(&mut buffer)?;
    if buffer.len() > MAX_SEGMENT_BYTES {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let values: Vec<serde_json::Value> =
        serde_json::from_slice(&buffer).map_err(|_| io::ErrorKind::InvalidData)?;
    let count = values.len();
    if count > SEGMENT_ENTRIES {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let rows: Vec<TraceEntry> = values
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect();
    let changed = rows.len() != count;
    Ok((rows, changed))
}

fn remove_file(path: &Path) -> io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && (!meta.is_file() || redirected(&meta))
    {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    match fs::remove_file(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

impl Store {
    fn path(&self, id: u64) -> PathBuf {
        self.directory.join(format!("{id:020}.json"))
    }

    fn replace(&self, id: u64, rows: &[TraceEntry]) -> io::Result<()> {
        let path = self.path(id);
        let exists = local_directory(&self.directory)?;
        if let Ok(meta) = fs::symlink_metadata(&path)
            && (!meta.is_file() || redirected(&meta))
        {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        if rows.is_empty() {
            return remove_file(&path);
        }
        let bytes = serde_json::to_vec(rows)?;
        if rows.len() > SEGMENT_ENTRIES || bytes.len() > MAX_SEGMENT_BYTES {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        if !exists {
            match fs::create_dir(&self.directory) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
            if !local_directory(&self.directory)? {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
        }
        let temp = path.with_extension("json.tmp");
        let result = (|| {
            remove_file(&temp)?;
            let mut file = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = remove_file(&temp);
        }
        result
    }

    fn remember(&mut self, entry: TraceEntry) {
        if self.recent.len() == PANEL_ENTRIES {
            self.recent.pop_front();
        }
        self.recent.push_back(entry);
    }

    fn reload(&mut self, now: u64) -> io::Result<()> {
        self.ready = false;
        self.segments.clear();
        self.recent.clear();
        if !local_directory(&self.directory)? {
            self.ready = true;
            return Ok(());
        }
        let paths = match fs::read_dir(&self.directory) {
            Ok(paths) => paths,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                self.ready = true;
                return Ok(());
            }
            Err(err) => return Err(err),
        };
        let mut ids = Vec::new();
        for entry in paths {
            let entry = entry?;
            let meta = fs::symlink_metadata(entry.path())?;
            if !meta.is_file() || redirected(&meta) {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let (name, temp) = name
                .strip_suffix(".tmp")
                .map_or((&*name, false), |name| (name, true));
            let Some(number) = name
                .strip_suffix(".json")
                .filter(|n| n.len() == 20 && n.bytes().all(|b| b.is_ascii_digit()))
            else {
                continue;
            };
            let Ok(id) = number.parse::<u64>() else {
                continue;
            };
            if temp {
                remove_file(&entry.path())?;
            } else {
                ids.push(id);
            }
        }
        ids.sort_unstable();
        for id in ids {
            let path = self.path(id);
            let (mut rows, invalid) = match read_segment(&path) {
                Ok(rows) => rows,
                Err(err) if err.kind() == io::ErrorKind::InvalidData => {
                    remove_file(&path)?;
                    continue;
                }
                Err(err) => return Err(err),
            };
            let size = rows.len();
            rows.retain(|row| current(row.at_ms, now));
            let mut rewrite = invalid
                || rows.len() != size
                || rows.is_empty()
                || !rows.is_sorted_by_key(|row| row.at_ms);
            rows.sort_by_key(|row| row.at_ms);
            for row in &mut rows {
                let scores = validated(row.scores.clone());
                rewrite |= scores != row.scores;
                row.scores = scores;
            }
            if rewrite {
                self.replace(id, &rows)?;
            }
            if let Some(segment) = Segment::from_rows(id, &rows) {
                self.segments.push(segment);
            }
            for row in rows {
                self.remember(row);
            }
        }
        self.ready = true;
        Ok(())
    }

    fn prune(&mut self, now: u64) -> io::Result<()> {
        if !local_directory(&self.directory)? {
            self.segments.clear();
            self.recent.clear();
            return Ok(());
        }
        self.recent.retain(|row| current(row.at_ms, now));
        if self
            .segments
            .iter()
            .any(|s| !current(s.first, now) || s.last > now)
        {
            // Only boundary segments need reading. Fully expired segments can be removed directly.
            let mut i = 0;
            while i < self.segments.len() {
                let segment = &self.segments[i];
                let id = segment.id;
                if current(segment.first, now) && segment.last <= now {
                    i += 1;
                    continue;
                }
                if segment.first > now || now.saturating_sub(segment.last) >= RETENTION_MS {
                    remove_file(&self.path(id))?;
                    self.segments.remove(i);
                    continue;
                }
                let (mut rows, _) = read_segment(&self.path(id))?;
                rows.retain(|row| current(row.at_ms, now));
                self.replace(id, &rows)?;
                if let Some(next) = Segment::from_rows(id, &rows) {
                    self.segments[i] = next;
                    i += 1;
                } else {
                    self.segments.remove(i);
                }
            }
        }
        Ok(())
    }

    fn record(&mut self, mut entry: TraceEntry) -> io::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if !self.ready {
            self.reload(entry.at_ms)?;
        }
        self.prune(entry.at_ms)?;
        entry.scores = validated(entry.scores);
        if let Some(tail) = self.segments.last().filter(|s| s.count < SEGMENT_ENTRIES) {
            let id = tail.id;
            let (mut rows, _) = read_segment(&self.path(id))?;
            rows.push(entry.clone());
            self.replace(id, &rows)?;
            if let Some(tail) = self.segments.last_mut() {
                tail.count = rows.len();
                tail.last = entry.at_ms;
            }
        } else {
            let id = self.segments.last().map_or(Ok(0), |s| {
                s.id.checked_add(1)
                    .ok_or_else(|| io::Error::other("image trace index overflow"))
            })?;
            self.replace(id, std::slice::from_ref(&entry))?;
            self.segments.push(Segment {
                id,
                first: entry.at_ms,
                last: entry.at_ms,
                count: 1,
            });
        }
        self.remember(entry);
        Ok(())
    }
}

pub(super) struct ImageCheckTrace {
    store: Arc<Mutex<Store>>,
    changed: Arc<Notify>,
}

impl ImageCheckTrace {
    pub(super) fn open(directory: PathBuf, enabled: bool, now: u64) -> Self {
        let mut store = Store {
            directory,
            enabled,
            ready: false,
            segments: Vec::new(),
            recent: VecDeque::new(),
        };
        if store.reload(now).is_err() {
            crate::app_log::warn("Accepted image decisions could not be loaded.");
        }
        Self {
            store: Arc::new(Mutex::new(store)),
            changed: Arc::new(Notify::new()),
        }
    }

    async fn update(
        &self,
        operation: impl FnOnce(&mut Store) -> io::Result<()> + Send + 'static,
    ) -> bool {
        let mut store = self.store.clone().lock_owned().await;
        let changed = self.changed.clone();
        let result = tokio::task::spawn_blocking(move || {
            let result = operation(&mut store);
            if result.is_err() {
                store.ready = false;
            }
            changed.notify_one();
            result
        })
        .await;
        let ok = matches!(result, Ok(Ok(())));
        if !ok {
            crate::app_log::warn("Accepted image decisions could not be saved or expired.");
        }
        ok
    }

    pub(super) async fn set_enabled(&self, enabled: bool) {
        self.update(move |store| {
            store.enabled = enabled;
            if store.ready {
                store.prune(now_ms())
            } else {
                store.reload(now_ms())
            }
        })
        .await;
    }

    async fn expire(&self) {
        loop {
            let (ready, next) = {
                let store = self.store.lock().await;
                (
                    store.ready,
                    store
                        .segments
                        .iter()
                        .map(|s| s.first.saturating_add(RETENTION_MS))
                        .min(),
                )
            };
            if !ready {
                tokio::time::sleep(Duration::from_secs(30)).await;
                self.update(|s| s.reload(now_ms())).await;
                continue;
            }
            if let Some(at) = next {
                tokio::select! {
                    _=self.changed.notified()=>continue,
                    _=tokio::time::sleep(Duration::from_millis(at.saturating_sub(now_ms())))=>{}
                }
                if !self.update(|s| s.prune(now_ms())).await {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            } else {
                self.changed.notified().await;
            }
        }
    }
}

impl AppCore {
    pub(crate) async fn record_accepted_image_check(
        &self,
        decision: &'static str,
        scores: ImageScores,
    ) {
        let decision = match decision {
            "clear" => Decision::Clear,
            "release" => Decision::Release,
            _ => return,
        };
        if !self.config.read().await.screen.trace_accepted_images {
            return;
        }
        self.image_check_trace
            .update(move |s| {
                s.record(TraceEntry {
                    at_ms: now_ms(),
                    decision,
                    scores,
                })
            })
            .await;
    }

    pub(crate) async fn recent_image_checks(&self) -> Vec<TraceEntry> {
        if !self.config.read().await.screen.trace_accepted_images {
            return Vec::new();
        }
        let store = self.image_check_trace.store.lock().await;
        if !store.ready || !store.enabled {
            return Vec::new();
        }
        let now = now_ms();
        store
            .recent
            .iter()
            .rev()
            .filter(|e| current(e.at_ms, now))
            .cloned()
            .collect()
    }

    pub(crate) async fn expire_image_check_trace(&self) {
        self.image_check_trace.expire().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store(dir: &Path, enabled: bool, now: u64) -> Store {
        let mut s = Store {
            directory: dir.join("image-check-trace"),
            enabled,
            ready: false,
            segments: vec![],
            recent: VecDeque::new(),
        };
        s.reload(now).unwrap();
        s
    }
    fn entry(at: u64) -> TraceEntry {
        TraceEntry {
            at_ms: at,
            decision: Decision::Clear,
            scores: ImageScores {
                sexual: Some(0.25),
                ..Default::default()
            },
        }
    }

    #[test]
    fn old_profiles_start_without_a_trace_file_and_disabled_history_keeps_its_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let mut off = store(dir.path(), false, 10);
        off.record(entry(10)).unwrap();
        assert!(!off.directory.exists());
        let mut on = store(dir.path(), true, 10);
        on.record(entry(10)).unwrap();
        let user_file = on.directory.join("notes.txt");
        fs::write(&user_file, b"fixture").unwrap();
        let path = on.path(0);
        let before = fs::read(&path).unwrap();
        let mut disabled = store(dir.path(), false, 11);
        disabled.record(entry(12)).unwrap();
        disabled.prune(10 + RETENTION_MS - 1).unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
        disabled.prune(10 + RETENTION_MS).unwrap();
        assert!(!path.exists());
        assert_eq!(fs::read(user_file).unwrap(), b"fixture");
    }

    #[test]
    fn redirected_trace_directory_is_never_read_or_modified() {
        let root = tempfile::tempdir().unwrap();
        let outside = root.path().join("elsewhere");
        fs::create_dir(&outside).unwrap();
        let file = outside.join("00000000000000000000.json");
        fs::write(&file, b"fixture must survive").unwrap();
        let link = root.path().join("image-check-trace");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        #[cfg(windows)]
        {
            // A directory junction exercises Windows reparse points without administrator rights.
            let mut cmd = std::process::Command::new("cmd.exe");
            crate::hidden_process::hide_window(&mut cmd);
            assert!(
                cmd.args(["/d", "/c", "mklink", "/j"])
                    .arg(&link)
                    .arg(&outside)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        }
        let mut state = Store {
            directory: link.clone(),
            enabled: false,
            ready: false,
            segments: vec![],
            recent: VecDeque::new(),
        };
        assert!(state.reload(10).is_err());
        assert!(state.replace(0, &[entry(10)]).is_err());
        assert_eq!(fs::read(file).unwrap(), b"fixture must survive");
        #[cfg(windows)]
        fs::remove_dir(link).unwrap();
        #[cfg(unix)]
        fs::remove_file(link).unwrap();
    }

    #[test]
    fn retention_is_exactly_24_hours_across_reopen_even_with_more_than_4096_events() {
        let dir = tempfile::tempdir().unwrap();
        let first = 2 * RETENTION_MS;
        let s = store(dir.path(), true, first);
        let mut count = 0;
        for seg in 0..17 {
            let group = (0..SEGMENT_ENTRIES)
                .map(|_| {
                    let row = entry(first + count);
                    count += 1;
                    row
                })
                .collect::<Vec<_>>();
            s.replace(seg, &group).unwrap();
        }
        let mut loaded = store(dir.path(), true, first + count);
        assert_eq!(
            loaded.segments.iter().map(|s| s.count).sum::<usize>(),
            17 * 256
        );
        assert_eq!(loaded.recent.len(), PANEL_ENTRIES);
        assert_eq!(loaded.recent.back().unwrap().at_ms, first + count - 1);
        loaded.record(entry(first + count)).unwrap();
        assert_eq!(loaded.segments.len(), 18);
        loaded.prune(first + RETENTION_MS).unwrap();
        let (remaining, invalid) = read_segment(&loaded.path(0)).unwrap();
        assert!(!invalid);
        assert_eq!(remaining.len(), 255);
        assert_eq!(remaining[0].at_ms, first + 1);
        let reopened = store(dir.path(), true, first + RETENTION_MS + count);
        assert!(reopened.segments.is_empty());
        assert_eq!(fs::read_dir(&reopened.directory).unwrap().count(), 0);
    }

    #[test]
    fn disk_and_panel_rows_only_contain_decision_time_and_real_finite_scores() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path(), true, 100);
        s.record(TraceEntry {
            at_ms: 100,
            decision: Decision::Release,
            scores: ImageScores {
                sexual: Some(f64::NAN),
                violence: Some(1.1),
                self_harm: Some(0.02),
            },
        })
        .unwrap();
        let path = s.path(0);
        let exact = json!({"atMs":100,"decision":"release","scores":{"selfHarm":0.02}});
        let bytes = fs::read(&path).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            json!([exact])
        );
        let foreign = json!([exact,{"atMs":100,"decision":"clear","scores":{},"author":"fictional viewer"},
           {"atMs":100,"decision":"clear","scores":{"token":"fictional"}},{"atMs":100,"decision":"blocked","scores":{}}]);
        fs::write(&path, serde_json::to_vec(&foreign).unwrap()).unwrap();
        let clean = store(dir.path(), true, 100);
        assert_eq!(clean.recent.len(), 1);
        assert_eq!(
            serde_json::to_value(clean.recent.back().unwrap()).unwrap(),
            exact
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap(),
            json!([exact])
        );
    }

    #[tokio::test]
    async fn recording_is_opt_in_and_an_unrelated_config_save_preserves_the_trace() {
        let dir = tempfile::tempdir().unwrap();
        let core = AppCore::load(dir.path().join("config.json")).unwrap();
        let trace = dir.path().join("image-check-trace");
        core.record_accepted_image_check("clear", ImageScores::default())
            .await;
        assert!(!trace.exists());
        core.update_config(|cfg| cfg.screen.trace_accepted_images = true)
            .await
            .unwrap();
        core.record_accepted_image_check("hold", ImageScores::default())
            .await;
        assert!(!trace.exists());
        core.record_accepted_image_check("release", ImageScores::default())
            .await;
        assert_eq!(core.recent_image_checks().await.len(), 1);
        let path = trace.join("00000000000000000000.json");
        let before = fs::read(&path).unwrap();
        core.update_config(|cfg| cfg.screen.obs_card_max_height = 120)
            .await
            .unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
        core.update_config(|cfg| cfg.screen.trace_accepted_images = false)
            .await
            .unwrap();
        core.record_accepted_image_check("clear", ImageScores::default())
            .await;
        assert!(core.recent_image_checks().await.is_empty());
        assert_eq!(fs::read(&path).unwrap(), before);
        core.update_config(|cfg| cfg.screen.trace_accepted_images = true)
            .await
            .unwrap();
        assert_eq!(core.recent_image_checks().await.len(), 1);
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[tokio::test]
    async fn disabled_trace_expires_on_disk_while_idle_without_a_panel_read() {
        let dir = tempfile::tempdir().unwrap();
        let now = now_ms();
        let mut durable = store(dir.path(), true, now);
        durable
            .record(entry(now.saturating_sub(RETENTION_MS) + 150))
            .unwrap();
        let path = durable.path(0);
        assert!(path.exists());
        let trace = ImageCheckTrace::open(durable.directory, false, now_ms());
        let worker = tokio::spawn(async move { trace.expire().await });
        tokio::time::timeout(Duration::from_secs(3), async {
            while path.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        worker.abort();
    }
}
