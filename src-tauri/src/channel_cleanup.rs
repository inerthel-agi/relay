use std::{sync::Arc, time::Duration};

use serde::Serialize;
use serenity::{
    all::{ChannelId, GetMessages, MessageId},
    async_trait,
    http::Http,
};
use tokio::{
    sync::{mpsc, watch},
    time::Instant,
};

use crate::{
    bot::{deletion_groups, is_unknown_message},
    config::AppConfig,
    state::AppCore,
};

const RETENTION_SECONDS: u64 = 24 * 60 * 60;
const FIRST_DELAY: Duration = Duration::from_secs(30);
const SWEEP_INTERVAL: Duration = Duration::from_secs(5 * 60);
const MAX_PAGES: usize = 10;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupStatus {
    pub channel_id: Option<String>,
    pub last_at_ms: Option<u64>,
    pub deleted: usize,
    pub already_gone: usize,
    pub refused: usize,
    pub next_at_ms: Option<u64>,
    pub running: bool,
    pub queued: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum ChannelKind {
    Media,
    FormerMessages,
}

impl ChannelKind {
    fn source(self) -> &'static str {
        match self {
            Self::Media => "cleanup",
            Self::FormerMessages => "formerCleanup",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CleanupRule {
    channel: u64,
    legacy_welcome: Option<u64>,
    reaction_protected: Option<u64>,
}

#[derive(Default)]
struct Scan {
    rule: Option<CleanupRule>,
    before: Option<MessageId>,
}

fn rule(config: &AppConfig, kind: ChannelKind) -> Option<CleanupRule> {
    let (enabled, channel, welcome) = match kind {
        ChannelKind::Media => (
            config.media_cleanup_enabled,
            &config.watched_channel_id,
            config.media_welcome_message_id.as_str(),
        ),
        ChannelKind::FormerMessages => (
            config.former_message_cleanup_enabled,
            &config.former_message_channel_id,
            config.former_message_welcome_message_id.as_str(),
        ),
    };
    if !enabled {
        return None;
    }
    let channel = channel.parse::<u64>().ok().filter(|id| *id > 0)?;
    let legacy_welcome = welcome.parse::<u64>().ok().filter(|id| *id > 0);
    Some(CleanupRule {
        channel,
        legacy_welcome,
        reaction_protected: crate::reaction_protection::protected_message_for_channel(
            &config.reactions.protected_channel_id,
            &config.reactions.protected_message_id,
            channel,
        ),
    })
}

pub async fn settings_changed(core: &AppCore, previous: &AppConfig, next: &AppConfig) {
    for kind in [ChannelKind::Media, ChannelKind::FormerMessages] {
        if rule(previous, kind) != rule(next, kind) {
            core.set_alert(kind.source(), None).await;
        }
    }
}

#[derive(Clone, Copy)]
struct Candidate {
    id: MessageId,
    pinned: bool,
}

impl CleanupRule {
    fn eligible(&self, candidate: &Candidate, now: u64) -> bool {
        let id = candidate.id.get();
        let created_ms = crate::clock::discord_timestamp_ms(id);
        !candidate.pinned
            && self.legacy_welcome != Some(id)
            && self.reaction_protected != Some(id)
            && now.saturating_sub(created_ms) >= RETENTION_SECONDS * 1000
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeleteResult {
    Deleted,
    Gone,
    Refused,
}

#[async_trait]
trait CleanupDiscord: Sync {
    async fn page(
        &self,
        channel: ChannelId,
        before: Option<MessageId>,
    ) -> Result<Vec<Candidate>, ()>;
    async fn is_pinned(&self, channel: ChannelId, id: MessageId) -> Result<bool, DeleteResult>;
    async fn delete(&self, channel: ChannelId, ids: &[MessageId]) -> DeleteResult;
}

#[async_trait]
impl CleanupDiscord for Http {
    async fn page(
        &self,
        channel: ChannelId,
        before: Option<MessageId>,
    ) -> Result<Vec<Candidate>, ()> {
        let mut request = GetMessages::new().limit(100);
        if let Some(before) = before {
            request = request.before(before);
        }
        channel
            .messages(self, request)
            .await
            .map(|messages| {
                messages
                    .into_iter()
                    .map(|m| Candidate {
                        id: m.id,
                        pinned: m.pinned,
                    })
                    .collect()
            })
            .map_err(|_| ())
    }

    async fn is_pinned(&self, channel: ChannelId, id: MessageId) -> Result<bool, DeleteResult> {
        channel
            .message(self, id)
            .await
            .map(|message| message.pinned)
            .map_err(delete_failure)
    }

    async fn delete(&self, channel: ChannelId, ids: &[MessageId]) -> DeleteResult {
        // Serenity uses the single-message endpoint for a slice of length one.
        match channel.delete_messages(self, ids).await {
            Ok(()) => DeleteResult::Deleted,
            Err(error) => delete_failure(error),
        }
    }
}

fn delete_failure(error: serenity::Error) -> DeleteResult {
    if is_unknown_message(&error) {
        DeleteResult::Gone
    } else {
        DeleteResult::Refused
    }
}

#[derive(Default, Debug)]
struct Sweep {
    deleted: usize,
    gone: usize,
    refused: usize,
    read_failed: bool,
    interrupted: bool,
}

async fn still_enabled(
    core: &AppCore,
    kind: ChannelKind,
    expected: &CleanupRule,
    generation: u64,
) -> bool {
    {
        let status = core.bot_status.read().await;
        if !status.connected || status.connection_generation != generation {
            return false;
        }
    }
    rule(&*core.config.read().await, kind).as_ref() == Some(expected)
}

async fn sweep(
    core: &AppCore,
    discord: &impl CleanupDiscord,
    kind: ChannelKind,
    current: &CleanupRule,
    scan: &mut Scan,
) -> Sweep {
    if scan.rule.as_ref() != Some(current) {
        scan.before = None;
        scan.rule = Some(current.clone());
    }
    let generation = core.bot_status.read().await.connection_generation;
    let mut result = Sweep::default();
    let channel = ChannelId::new(current.channel);
    for _ in 0..MAX_PAGES {
        if !still_enabled(core, kind, current, generation).await {
            result.interrupted = true;
            return result;
        }
        let Ok(page) = discord.page(channel, scan.before).await else {
            result.read_failed = true;
            break;
        };
        let now = crate::clock::now_ms();
        let candidates = page
            .iter()
            // A poll can last as long as the retention: its message stays until it ends.
            .filter(|m| {
                current.eligible(m, now)
                    && core.poll.active_message(current.channel) != Some(m.id.get())
            })
            .map(|m| m.id);
        let (mut recent, old) = deletion_groups(candidates, now / 1000);
        if recent.len() >= 2 {
            if !still_enabled(core, kind, current, generation).await {
                result.interrupted = true;
                return result;
            }
            if discord.delete(channel, &recent).await == DeleteResult::Deleted {
                result.deleted += recent.len();
                recent.clear();
            }
        }
        // A rejected batch can contain a single bad ID. Retry individually and keep moving.
        for id in recent.into_iter().chain(old) {
            if !still_enabled(core, kind, current, generation).await {
                result.interrupted = true;
                return result;
            }
            // Recheck the pin and the saved rule immediately before each slow single deletion.
            let outcome = match discord.is_pinned(channel, id).await {
                Ok(true) => continue,
                Ok(false) => {
                    if !still_enabled(core, kind, current, generation).await {
                        result.interrupted = true;
                        return result;
                    }
                    discord.delete(channel, &[id]).await
                }
                Err(failure) => failure,
            };
            match outcome {
                DeleteResult::Deleted => result.deleted += 1,
                DeleteResult::Gone => result.gone += 1,
                DeleteResult::Refused => result.refused += 1,
            }
        }
        scan.before = if page.len() == 100 {
            page.iter().map(|m| m.id).min()
        } else {
            None
        };
        if scan.before.is_none() {
            break;
        }
    }
    result
}

async fn run_sweep(
    core: &AppCore,
    discord: &impl CleanupDiscord,
    kind: ChannelKind,
    scan: &mut Scan,
    requested_channel: Option<u64>,
) {
    if !core.bot_status.read().await.connected {
        return;
    }
    let current = rule(&*core.config.read().await, kind);
    let Some(current) = current else {
        *scan = Scan::default();
        core.set_alert(kind.source(), None).await;
        return;
    };
    if requested_channel.is_some_and(|id| id != current.channel) {
        return;
    }
    if kind == ChannelKind::Media {
        core.bot_status.write().await.cleanup.running = true;
    }
    let started = Instant::now();
    let outcome = sweep(core, discord, kind, &current, scan).await;
    crate::app_log::info(format_args!(
        "24-hour {} sweep: {} ms, {} deleted, {} already gone, {} refused, read failed: {}, interrupted: {}",
        kind.source(),
        started.elapsed().as_millis(),
        outcome.deleted,
        outcome.gone,
        outcome.refused,
        outcome.read_failed,
        outcome.interrupted
    ));
    let config = core.config.read().await;
    let same_rule = rule(&config, kind).as_ref() == Some(&current);
    let mut status = core.bot_status.write().await;
    if kind == ChannelKind::Media {
        status.cleanup.running = false;
    }
    if !same_rule {
        return;
    }
    let error = if outcome.read_failed {
        Some("cleanupReadFailed")
    } else if outcome.refused > 0 {
        Some("cleanupDeleteFailed")
    } else {
        None
    };
    if error.is_some() || !outcome.interrupted {
        status.set_alert(kind.source(), error.map(String::from));
    }
    if kind == ChannelKind::Media {
        status.cleanup.channel_id = Some(current.channel.to_string());
        status.cleanup.last_at_ms = Some(crate::clock::now_ms());
        status.cleanup.deleted = outcome.deleted;
        status.cleanup.already_gone = outcome.gone;
        status.cleanup.refused = outcome.refused;
    }
}

#[tauri::command]
pub async fn clean_channel_now(
    core: tauri::State<'_, Arc<AppCore>>,
    channel_id: String,
) -> Result<(), &'static str> {
    let runtime = core.bot_runtime.lock().await;
    let runtime = runtime.as_ref().ok_or("botOffline")?;
    let saved = rule(&*core.config.read().await, ChannelKind::Media).ok_or("cleanupSaveFirst")?;
    if saved.channel.to_string() != channel_id {
        return Err("cleanupSaveFirst");
    }
    let mut status = core.bot_status.write().await;
    if !status.connected {
        return Err("botOffline");
    }
    if status.cleanup.running || status.cleanup.queued {
        return Err("cleanupRunning");
    }
    match runtime
        .cleanup_now
        .try_send((status.connection_generation, saved.channel))
    {
        Ok(()) => status.cleanup.queued = true,
        Err(mpsc::error::TrySendError::Full(_)) => return Err("cleanupRunning"),
        Err(mpsc::error::TrySendError::Closed(_)) => return Err("botOffline"),
    }
    Ok(())
}

pub async fn run(
    core: Arc<AppCore>,
    http: Arc<Http>,
    connection: watch::Receiver<Option<Instant>>,
    requests: mpsc::Receiver<(u64, u64)>,
) {
    schedule(&core, http.as_ref(), connection, requests).await;
}

async fn schedule(
    core: &AppCore,
    discord: &impl CleanupDiscord,
    mut connection: watch::Receiver<Option<Instant>>,
    mut requests: mpsc::Receiver<(u64, u64)>,
) {
    let mut scans = [Scan::default(), Scan::default()];
    loop {
        let start = match connection.wait_for(Option::is_some).await {
            Ok(value) => *value,
            Err(_) => return,
        };
        let Some(start) = start else { continue };
        let mut next = start + FIRST_DELAY;
        loop {
            let delay = next.saturating_duration_since(Instant::now());
            {
                let mut status = core.bot_status.write().await;
                status.cleanup.next_at_ms = status
                    .connected
                    .then(|| crate::clock::now_ms().saturating_add(delay.as_millis() as u64));
            }
            tokio::select! {
                biased;
                result = connection.changed() => {
                    if result.is_err() { return; }
                    core.bot_status.write().await.cleanup.next_at_ms = None;
                    break;
                }
                _ = tokio::time::sleep_until(next) => {
                    // A due automatic pass already covers a request queued for this channel.
                    if requests.try_recv().is_ok() { core.bot_status.write().await.cleanup.queued = false; }
                    for (kind, scan) in [ChannelKind::Media, ChannelKind::FormerMessages].into_iter().zip(&mut scans) {
                        run_sweep(core, discord, kind, scan, None).await;
                    }
                    next += SWEEP_INTERVAL;
                    if next <= Instant::now() { next = Instant::now() + SWEEP_INTERVAL; }
                }
                request = requests.recv() => {
                    let Some((generation, channel)) = request else { return; };
                    {
                        let mut status = core.bot_status.write().await;
                        status.cleanup.queued = false;
                        if status.connection_generation != generation { continue; }
                    }
                    run_sweep(core, discord, ChannelKind::Media, &mut scans[0], Some(channel)).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
