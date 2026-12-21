use crate::clock::now_ms;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::FutureExt;
use serde::Serialize;
use tokio::sync::{Mutex, broadcast, watch};

use crate::model::{NotificationEvent, RelayEvent};

const READY_TIMEOUT: Duration = Duration::from_secs(20);
const CLAIM_TIMEOUT: Duration = Duration::from_secs(3);
// An absent output never acknowledges a display. Retain recent samples for slow pages.
const UNREPORTED_DISPLAY_LIMIT: usize = 256;
/// A reserved item still not ready after this many ready timeouts (5 min)
/// was lost by its caller. Longer than any check, download or HEVC transcode.
const ABANDON_AFTER_READY_TIMEOUTS: u32 = 15;

pub const SOFT_QUEUE_LIMIT: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SoftPauseState {
    pub paused: bool,
    pub waiting: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeferredKind {
    Reaction,
    Featured,
}

type DeferredStart = (DeferredKind, futures_util::future::BoxFuture<'static, ()>);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StageLane {
    Media,
    Notification,
    Music,
    /// Stickers and small images: they show at once, beside media and music.
    Sticker,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct StageOrderKey {
    pub timestamp_ms: u64,
    pub message_id: u64,
    pub part: u16,
    pub insertion: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct StageTicket(pub(crate) u64);

pub(crate) struct WaitingTicket {
    pub ticket: StageTicket,
    scheduler: StageScheduler,
    started: bool,
}

impl WaitingTicket {
    pub fn begin(mut self) -> StageTicket {
        self.started = true;
        if self.ticket.0 != 0 {
            self.scheduler.spawn_ready_timeout(self.ticket, now_ms());
        }
        self.ticket
    }
}

impl Drop for WaitingTicket {
    fn drop(&mut self) {
        if self.started || self.ticket.0 == 0 {
            return;
        }
        let scheduler = self.scheduler.clone();
        let ticket = self.ticket;
        tokio::spawn(async move {
            scheduler.cancel(ticket).await;
        });
    }
}

/// What became of an item handed to the stage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Readiness {
    /// Waits for its turn on screen.
    Queued,
    /// Discarded, with the reason for the decision log: outputs paused, or
    /// pinned messages whose text queue is full.
    Dropped(&'static str),
    /// Its ticket was already cancelled.
    Cancelled,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub author: String,
    pub ready: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct UpNext {
    pub count: usize,
    pub avatars: Vec<String>,
}

impl UpNext {
    pub(crate) fn for_output(&self, show_author: bool) -> Self {
        Self {
            count: self.count,
            avatars: if show_author {
                self.avatars.clone()
            } else {
                Vec::new()
            },
        }
    }
}

#[derive(Clone)]
pub struct StageScheduler {
    inner: Arc<Inner>,
}

struct Inner {
    up_next: watch::Sender<UpNext>,
    relay_tx: broadcast::Sender<RelayEvent>,
    next_id: AtomicU64,
    next_insertion: AtomicU64,
    ready_timeout: Duration,
    claim_timeout: Duration,
    /// Set by the panic button: new content is dropped until resumed.
    paused: AtomicBool,
    /// When the current pause began (0: not paused), and the paused time of
    /// earlier pauses: a track must not be ended for time spent paused.
    paused_since_ms: AtomicU64,
    paused_total_ms: AtomicU64,
    state: Mutex<SchedulerState>,
}

#[derive(Default)]
struct SchedulerState {
    soft_paused: bool,
    starting_deferred: Option<(DeferredKind, u64)>,
    deferred: BTreeMap<u64, DeferredStart>,
    messages_pinned: bool,
    message_queue_limit: usize,
    ordered: BTreeMap<StageOrderKey, StageTicket>,
    entries: HashMap<StageTicket, TicketEntry>,
    pending_displays: BTreeMap<u64, PendingDisplay>,
    /// Text cards, stickers, and media with music each have their own place
    /// on screen. At most one item per place.
    active: Vec<ActiveTicket>,
    media_busy: bool,
    music_busy: bool,
    notification_busy: bool,
    sticker_busy: bool,
}

impl SchedulerState {
    fn pin_messages(&mut self, pinned: bool, queue_limit: usize) {
        self.messages_pinned = pinned;
        self.message_queue_limit = queue_limit.max(1);
        if pinned
            && let Some(active) = self
                .active
                .iter()
                .find(|active| is_text(active.lane))
                .copied()
        {
            self.finish(active.ticket);
        }
    }

    fn up_next(&self) -> UpNext {
        let mut unchecked = HashMap::new();
        for (ticket, entry) in &self.entries {
            if entry.event.is_none() && !self.is_active(*ticket) {
                let part = unchecked
                    .entry(message_group(entry.original_key))
                    .or_insert(entry.original_key.part);
                *part = (*part).min(entry.original_key.part);
            }
        }
        let mut waiting: Vec<_> = self
            .ordered
            .iter()
            .filter_map(|(key, ticket)| {
                let entry = self.entries.get(ticket)?;
                if unchecked
                    .get(&message_group(entry.original_key))
                    .is_some_and(|part| *part < entry.original_key.part)
                {
                    return None;
                }
                let author = match entry.event.as_ref()? {
                    RelayEvent::Media(media) => &media.author,
                    RelayEvent::Sticker(sticker) => &sticker.author,
                    _ => return None,
                };
                Some((
                    entry.soft_order.is_none(),
                    entry.soft_order,
                    key,
                    &author.display_avatar_url,
                ))
            })
            .collect();
        // Held arrivals have priority over newer requests when a soft pause resumes.
        waiting.sort_unstable_by_key(|(normal, held, key, _)| (*normal, *held, *key));
        let mut avatars: Vec<String> = Vec::new();
        for (_, _, _, url) in &waiting {
            if !avatars.contains(*url)
                && reqwest::Url::parse(url).is_ok_and(|url| {
                    url.scheme() == "https"
                        && url.username().is_empty()
                        && url.password().is_none()
                        && matches!(
                            url.host_str(),
                            Some("cdn.discordapp.com" | "media.discordapp.net")
                        )
                })
            {
                avatars.push((*url).clone());
                if avatars.len() == 3 {
                    break;
                }
            }
        }
        UpNext {
            count: waiting.len(),
            avatars,
        }
    }

    fn waiting_count(&self) -> usize {
        self.entries.len().saturating_sub(self.active.len())
            + self.deferred.len()
            + usize::from(self.starting_deferred.is_some())
    }

    /// A demoted entry has no key until its check ends: it no longer keeps
    /// the items held after it waiting.
    fn first_held(&self) -> Option<(&StageTicket, &TicketEntry)> {
        self.entries
            .iter()
            .filter(|(_, entry)| {
                entry.soft_order.is_some()
                    && entry.key.is_some()
                    && !(self.messages_pinned && is_text(entry.lane))
            })
            .min_by_key(|(_, entry)| entry.soft_order)
    }

    fn is_active(&self, ticket: StageTicket) -> bool {
        self.active.iter().any(|active| active.ticket == ticket)
    }

    /// The item left the screen: it leaves the scheduler.
    fn finish(&mut self, ticket: StageTicket) {
        self.active.retain(|active| active.ticket != ticket);
        self.entries.remove(&ticket);
    }

    /// What holds a place on screen, for the delay log.
    fn place_holder(&self, place: usize) -> Option<&'static str> {
        if let Some(active) = self.active.iter().find(|a| place_of(a.lane) == place) {
            return Some(lane_name(active.lane));
        }
        match place {
            MEDIA_PLACE if self.music_busy => Some("music"),
            MEDIA_PLACE if self.media_busy => Some("media"),
            TEXT_PLACE if self.notification_busy => Some("notification"),
            STICKER_PLACE if self.sticker_busy => Some("sticker"),
            _ => None,
        }
    }

    fn place_free(&self, place: usize) -> bool {
        let busy = match place {
            MEDIA_PLACE => self.media_busy || self.music_busy,
            TEXT_PLACE => self.notification_busy,
            _ => self.sticker_busy,
        };
        !busy
            && !self
                .active
                .iter()
                .any(|active| place_of(active.lane) == place)
    }

    /// The oldest ready item of each place, in Discord order. A part never
    /// passes an older part of its own message that is still being checked:
    /// a message shows only once every part passed.
    fn next_ready(&self) -> Option<(StageOrderKey, StageTicket)> {
        if let Some((ticket, entry)) = self.first_held() {
            let group = message_group(entry.original_key);
            let unchecked = self.entries.iter().any(|(id, other)| {
                !self.is_active(*id)
                    && other.event.is_none()
                    && other.original_key.part < entry.original_key.part
                    && message_group(other.original_key) == group
            });
            return entry
                .event
                .as_ref()
                .and(entry.key)
                .filter(|_| !unchecked && self.place_free(place_of(entry.lane)))
                .map(|key| (key, *ticket));
        }
        let mut seen_places = [false; 3];
        let mut unchecked_messages = HashSet::new();
        for (key, ticket) in &self.ordered {
            let Some(entry) = self.entries.get(ticket) else {
                continue;
            };
            let group = message_group(entry.original_key);
            if entry.event.is_none() {
                unchecked_messages.insert(group);
            }
            let place = place_of(entry.lane);
            // Pinned messages wait in their own bounded lane.
            if place == TEXT_PLACE && self.messages_pinned {
                continue;
            }
            if std::mem::replace(&mut seen_places[place], true) {
                continue;
            }
            if entry.event.is_some()
                && self.place_free(place)
                && !unchecked_messages.contains(&group)
            {
                return Some((*key, *ticket));
            }
        }
        None
    }
}

struct TicketEntry {
    soft_order: Option<u64>,
    duration_ms: Option<u64>,
    original_key: StageOrderKey,
    key: Option<StageOrderKey>,
    lane: StageLane,
    event: Option<RelayEvent>,
    /// Wall-clock times of the steps before display, for the delay log.
    reserved_at_ms: u64,
    begun_at_ms: Option<u64>,
    ready_at_ms: Option<u64>,
    /// What held its place on screen when it became ready.
    ready_behind: Option<&'static str>,
}

/// A media sent to the outputs whose first display is not reported yet.
#[derive(Clone, Copy)]
struct PendingDisplay {
    posted_at_ms: u64,
    reserved_at_ms: u64,
    begun_at_ms: u64,
    ready_at_ms: u64,
    dispatched_at_ms: u64,
    what: &'static str,
    lane: StageLane,
    after_soft_pause: bool,
    ready_behind: Option<&'static str>,
}

/// Where the time went between a Discord post and its first display. A
/// step that did not happen counts as 0 ms. Never carries any content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayDelay {
    pub total_ms: u64,
    /// Discord to Relay: gateway delivery and the message checks.
    pub to_relay_ms: u64,
    /// Waiting for one of the shared media download slots.
    pub slot_ms: u64,
    /// Download and media checks.
    pub checks_ms: u64,
    /// Ready, waiting for its place on screen.
    pub queue_ms: u64,
    /// Sent to the pages, until one showed it.
    pub page_ms: u64,
    pub what: &'static str,
    pub lane: StageLane,
    pub after_soft_pause: bool,
    /// What held its place on screen when it became ready. None with a wait:
    /// it waited for an earlier message.
    pub ready_behind: Option<&'static str>,
}

impl PendingDisplay {
    fn delay(self, displayed_at_ms: u64) -> Option<DisplayDelay> {
        // Each step starts where the previous one ended, even if a clock read came late.
        let begun = self.begun_at_ms.max(self.reserved_at_ms);
        let ready = self.ready_at_ms.max(begun);
        let dispatched = self.dispatched_at_ms.max(ready);
        Some(DisplayDelay {
            // Discord's clock may run ahead of this PC's: the total then starts on arrival.
            total_ms: displayed_at_ms.checked_sub(self.posted_at_ms.min(self.reserved_at_ms))?,
            to_relay_ms: self.reserved_at_ms.saturating_sub(self.posted_at_ms),
            slot_ms: begun - self.reserved_at_ms,
            checks_ms: ready - begun,
            queue_ms: dispatched - ready,
            page_ms: displayed_at_ms.saturating_sub(dispatched),
            what: self.what,
            lane: self.lane,
            after_soft_pause: self.after_soft_pause,
            ready_behind: self.ready_behind,
        })
    }
}

impl std::fmt::Display for DisplayDelay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let lane = match self.lane {
            StageLane::Sticker => "sticker",
            StageLane::Media | StageLane::Music | StageLane::Notification => "media",
        };
        write!(
            f,
            "{} ms ({}, {lane} place; to Relay {} ms, download slot {} ms, download and checks {} ms, waiting for screen {} ms{}, page {} ms{})",
            self.total_ms,
            self.what,
            self.to_relay_ms,
            self.slot_ms,
            self.checks_ms,
            self.queue_ms,
            match (self.queue_ms, self.ready_behind) {
                (0, _) => String::new(),
                (_, Some(holder)) => format!(" behind {holder}"),
                (_, None) => " behind an earlier message".into(),
            },
            self.page_ms,
            if self.after_soft_pause {
                ", held by soft pause"
            } else {
                ""
            },
        )
    }
}

fn display_label(event: &RelayEvent) -> &'static str {
    match event {
        RelayEvent::Media(media) => match media.kind {
            crate::model::MediaKind::Image => "image",
            crate::model::MediaKind::Gif => "gif",
            crate::model::MediaKind::Video => "video",
            crate::model::MediaKind::Audio => "audio",
        },
        RelayEvent::Sticker(sticker) if sticker.format == "image" => "small image",
        RelayEvent::Sticker(_) => "sticker",
        _ => "other",
    }
}

#[derive(Clone, Copy)]
struct ActiveTicket {
    ticket: StageTicket,
    lane: StageLane,
    saw_busy: bool,
}

fn stamp_deadline(
    event: &mut RelayEvent,
    ticket: StageTicket,
    duration_ms: Option<u64>,
) -> Option<tokio::time::Instant> {
    let ms = duration_ms?;
    let (id, ends_at) = match event {
        RelayEvent::Media(media) => (&mut media.display_ticket, &mut media.ends_at),
        RelayEvent::Sticker(sticker) => (&mut sticker.display_ticket, &mut sticker.ends_at),
        RelayEvent::TestOutput(sample) => {
            if let Some(media) = sample.media.as_mut() {
                (&mut media.display_ticket, &mut media.ends_at)
            } else {
                let sticker = sample.sticker.as_mut()?;
                (&mut sticker.display_ticket, &mut sticker.ends_at)
            }
        }
        _ => return None,
    };
    *id = Some(ticket.0);
    *ends_at = Some(now_ms().saturating_add(ms));
    Some(tokio::time::Instant::now() + Duration::from_millis(ms))
}

impl StageScheduler {
    pub(crate) async fn pin_without_dispatch(&self, pinned: bool, queue_limit: usize) {
        self.inner
            .state
            .lock()
            .await
            .pin_messages(pinned, queue_limit);
    }
    pub(crate) async fn watch_up_next(&self) -> watch::Receiver<UpNext> {
        let state = self.inner.state.lock().await;
        let mut rx = self.inner.up_next.subscribe();
        self.update_up_next(&state);
        rx.mark_changed();
        rx
    }

    fn update_up_next(&self, state: &SchedulerState) {
        if self.inner.up_next.receiver_count() == 0 {
            return;
        }
        let next = if self.is_paused() {
            UpNext::default()
        } else {
            state.up_next()
        };
        self.inner.up_next.send_if_modified(|old| {
            if *old == next {
                false
            } else {
                *old = next;
                true
            }
        });
    }

    pub(crate) async fn pump(&self) {
        self.try_dispatch().await;
    }

    #[cfg(test)]
    pub async fn set_messages_pinned(&self, pinned: bool, queue_limit: usize) {
        self.pin_without_dispatch(pinned, queue_limit).await;
        self.try_dispatch().await;
    }
    pub fn new(relay_tx: broadcast::Sender<RelayEvent>) -> Self {
        Self::with_timeouts(relay_tx, READY_TIMEOUT, CLAIM_TIMEOUT)
    }

    fn with_timeouts(
        relay_tx: broadcast::Sender<RelayEvent>,
        ready_timeout: Duration,
        claim_timeout: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                up_next: watch::Sender::new(UpNext::default()),
                relay_tx,
                next_id: AtomicU64::new(1),
                next_insertion: AtomicU64::new(1),
                ready_timeout,
                claim_timeout,
                paused: AtomicBool::new(false),
                paused_since_ms: AtomicU64::new(0),
                paused_total_ms: AtomicU64::new(0),
                state: Mutex::new(SchedulerState::default()),
            }),
        }
    }

    pub async fn reserve(
        &self,
        timestamp_ms: u64,
        message_id: &str,
        part: u16,
        lane: StageLane,
    ) -> StageTicket {
        self.reserve_waiting(timestamp_ms, message_id, part, lane)
            .await
            .begin()
    }

    /// Keep Discord order while waiting for an ingest slot, without timing out work that has not started.
    pub(crate) async fn reserve_waiting(
        &self,
        timestamp_ms: u64,
        message_id: &str,
        part: u16,
        lane: StageLane,
    ) -> WaitingTicket {
        let ticket = StageTicket(self.inner.next_id.fetch_add(1, Ordering::Relaxed));
        let key = StageOrderKey {
            timestamp_ms,
            message_id: message_id.parse().unwrap_or(u64::MAX),
            part,
            insertion: self.inner.next_insertion.fetch_add(1, Ordering::Relaxed),
        };
        {
            let mut state = self.inner.state.lock().await;
            if self.is_paused() {
                return WaitingTicket {
                    ticket: StageTicket(0),
                    scheduler: self.clone(),
                    started: false,
                };
            }
            let soft_buffered = state.soft_paused;
            if soft_buffered && state.waiting_count() >= SOFT_QUEUE_LIMIT {
                crate::app_log::warn(format_args!(
                    "Stage: soft-pause buffer full ({SOFT_QUEUE_LIMIT}), a {lane:?} output was dropped."
                ));
                return WaitingTicket {
                    ticket: StageTicket(0),
                    scheduler: self.clone(),
                    started: false,
                };
            }
            state.ordered.insert(key, ticket);
            state.entries.insert(
                ticket,
                TicketEntry {
                    soft_order: soft_buffered.then_some(key.insertion),
                    duration_ms: None,
                    original_key: key,
                    key: Some(key),
                    lane,
                    event: None,
                    reserved_at_ms: now_ms(),
                    begun_at_ms: None,
                    ready_at_ms: None,
                    ready_behind: None,
                },
            );
        }
        let reservation = WaitingTicket {
            ticket,
            scheduler: self.clone(),
            started: false,
        };
        self.try_dispatch().await;
        reservation
    }

    pub async fn enqueue(&self, event: RelayEvent, lane: StageLane) -> StageTicket {
        let (timestamp, message_id, part) = event_order(&event);
        let numeric_message_id = message_id.parse().unwrap_or(u64::MAX);
        let reserved = {
            let state = self.inner.state.lock().await;
            state.ordered.iter().find_map(|(key, ticket)| {
                let entry = state.entries.get(ticket)?;
                (key.timestamp_ms == timestamp
                    && key.message_id == numeric_message_id
                    && entry.original_key.part == part
                    && entry.lane == lane
                    && entry.event.is_none())
                .then_some(*ticket)
            })
        };
        if let Some(ticket) = reserved {
            self.ready(ticket, event).await;
            return ticket;
        }
        let ticket = self.reserve(timestamp, &message_id, part, lane).await;
        self.ready(ticket, event).await;
        ticket
    }

    /// The lane a ticket waits on, until it leaves the stage.
    pub(crate) async fn lane_of(&self, ticket: StageTicket) -> Option<StageLane> {
        let state = self.inner.state.lock().await;
        state.entries.get(&ticket).map(|entry| entry.lane)
    }

    /// True while media, a sticker or music is on screen.
    pub async fn media_on_screen(&self) -> bool {
        let state = self.inner.state.lock().await;
        !state.place_free(MEDIA_PLACE) || !state.place_free(STICKER_PLACE)
    }

    pub async fn drop_soft_for_panic(&self) {
        let mut state = self.inner.state.lock().await;
        state.soft_paused = false;
        state.deferred.clear();
        state.starting_deferred = None;
        self.update_up_next(&state);
    }

    pub(crate) async fn send_test(
        &self,
        event: crate::model::OutputTestEvent,
        duration: Option<u64>,
    ) -> Result<(), &'static str> {
        let state = self.inner.state.lock().await;
        if self.is_paused() {
            return Err("livePanicActive");
        }
        if state.soft_paused {
            return Err("livePaused");
        }
        let ticket = StageTicket(self.inner.next_id.fetch_add(1, Ordering::Relaxed));
        let mut event = RelayEvent::TestOutput(Box::new(event));
        let deadline = stamp_deadline(&mut event, ticket, duration);
        let _ = self.inner.relay_tx.send(event);
        if let Some(at) = deadline {
            self.expire_at(ticket, at);
        }
        Ok(())
    }

    pub async fn soft_state(&self) -> SoftPauseState {
        let state = self.inner.state.lock().await;
        SoftPauseState {
            paused: state.soft_paused,
            waiting: state.waiting_count(),
        }
    }

    #[cfg(test)]
    pub async fn set_soft_paused(&self, paused: bool) -> Result<(), &'static str> {
        self.change_soft_pause(Some(paused)).await
    }

    pub(crate) async fn change_soft_pause(
        &self,
        requested: Option<bool>,
    ) -> Result<(), &'static str> {
        let paused = {
            let mut state = self.inner.state.lock().await;
            if self.is_paused() {
                return Err("livePanicActive");
            }
            let paused = requested.unwrap_or(!state.soft_paused);
            if state.soft_paused == paused {
                return Ok(());
            }
            state.soft_paused = paused;
            if paused {
                let active: HashSet<_> = state.active.iter().map(|item| item.ticket).collect();
                for (id, entry) in &mut state.entries {
                    if !active.contains(id) {
                        entry
                            .soft_order
                            .get_or_insert(entry.key.unwrap_or(entry.original_key).insertion);
                    }
                }
            }
            self.update_up_next(&state);
            paused
        };
        if !paused {
            self.try_dispatch().await;
        }
        Ok(())
    }

    pub(crate) async fn start_or_defer(
        &self,
        kind: DeferredKind,
        limit: usize,
        resume_order: Option<u64>,
        already_waiting: bool,
        deferred: impl FnOnce(u64) -> futures_util::future::BoxFuture<'static, ()>,
        start: impl FnOnce(),
    ) -> Result<Option<usize>, &'static str> {
        let mut state = self.inner.state.lock().await;
        if self.is_paused() {
            return Err("livePanicActive");
        }
        if let Some(order) = resume_order
            && state.starting_deferred != Some((kind, order))
        {
            return Err("liveQueueCancelled");
        }
        if kind == DeferredKind::Featured && resume_order.is_none() {
            state.deferred.retain(|_, (old, _)| *old != kind);
            if state
                .starting_deferred
                .is_some_and(|(active, _)| active == kind)
            {
                state.starting_deferred = None;
            }
        }
        let behind_buffer = resume_order.is_none()
            && kind == DeferredKind::Reaction
            && (state.starting_deferred.is_some()
                || !state.deferred.is_empty()
                || state.first_held().is_some());
        if !state.soft_paused && !behind_buffer {
            if kind == DeferredKind::Featured {
                state.pin_messages(true, limit);
            }
            start();
            return Ok(None);
        }
        if !already_waiting
            && kind == DeferredKind::Reaction
            && state.deferred.values().filter(|(k, _)| *k == kind).count() >= limit
        {
            return Err("liveQueueFull");
        }
        let count = state.waiting_count();
        if !already_waiting && count >= SOFT_QUEUE_LIMIT {
            return Err("liveQueueFull");
        }
        let order = resume_order
            .unwrap_or_else(|| self.inner.next_insertion.fetch_add(1, Ordering::Relaxed));
        state.deferred.insert(order, (kind, deferred(order)));
        if resume_order.is_some() {
            state.starting_deferred = None;
        }
        Ok(Some(count + 1))
    }

    pub(crate) async fn cancel_deferred(&self, kind: DeferredKind) {
        let mut state = self.inner.state.lock().await;
        state.deferred.retain(|_, (old, _)| *old != kind);
        if state
            .starting_deferred
            .is_some_and(|(active, _)| active == kind)
        {
            state.starting_deferred = None;
        }
    }

    pub(crate) async fn is_soft_ticket(&self, ticket: StageTicket) -> bool {
        self.inner
            .state
            .lock()
            .await
            .entries
            .get(&ticket)
            .is_some_and(|entry| entry.soft_order.is_some())
    }

    pub(crate) async fn waiting_media(&self) -> HashMap<u64, usize> {
        let state = self.inner.state.lock().await;
        let mut result = HashMap::new();
        for (ticket, entry) in &state.entries {
            // In-flight checks are counted by the member's admission guard.
            if !state.is_active(*ticket)
                && matches!(&entry.event, Some(RelayEvent::Media(media)) if !matches!(media.kind, crate::model::MediaKind::Audio))
            {
                *result.entry(entry.original_key.message_id).or_default() += 1;
            }
        }
        result
    }

    pub fn set_paused(&self, paused: bool) {
        let was_paused = self.inner.paused.swap(paused, Ordering::SeqCst);
        let now = now_ms().max(1);
        if paused && !was_paused {
            self.inner.paused_since_ms.store(now, Ordering::SeqCst);
        } else if !paused && was_paused {
            let since = self.inner.paused_since_ms.swap(0, Ordering::SeqCst);
            if since > 0 {
                self.inner
                    .paused_total_ms
                    .fetch_add(now.saturating_sub(since), Ordering::SeqCst);
            }
        }
    }

    /// Time spent paused since Relay started, the current pause included.
    pub fn paused_ms_total(&self) -> u64 {
        let since = self.inner.paused_since_ms.load(Ordering::SeqCst);
        let current = if since > 0 {
            now_ms().saturating_sub(since)
        } else {
            0
        };
        self.inner.paused_total_ms.load(Ordering::SeqCst) + current
    }

    pub fn is_paused(&self) -> bool {
        self.inner.paused.load(Ordering::SeqCst)
    }

    pub async fn ready(&self, ticket: StageTicket, event: RelayEvent) -> Readiness {
        self.ready_timed(ticket, event, None).await
    }

    #[expect(
        clippy::expect_used,
        reason = "the ticket was checked just before, under the same lock"
    )]
    pub(crate) async fn ready_timed(
        &self,
        ticket: StageTicket,
        event: RelayEvent,
        duration_ms: Option<u64>,
    ) -> Readiness {
        if ticket.0 == 0 {
            return Readiness::Dropped(if self.is_paused() {
                "outputs_paused"
            } else {
                "queue_full"
            });
        }
        let readiness = {
            let mut state = self.inner.state.lock().await;
            if !state.entries.contains_key(&ticket) {
                return Readiness::Cancelled;
            }
            // While paused, content that becomes ready is discarded rather than queued,
            // so resuming does not flood the stream with everything sent meanwhile.
            let dropped = if self.is_paused() {
                Some("outputs_paused")
            } else if state.messages_pinned
                && !state.soft_paused
                && matches!(&event, RelayEvent::Notification(_))
                && state
                    .entries
                    .values()
                    .filter(|entry| is_text(entry.lane) && entry.event.is_some())
                    .count()
                    >= state.message_queue_limit
            {
                Some("queue_full")
            } else {
                None
            };
            if let Some(reason) = dropped {
                if let Some(entry) = state.entries.remove(&ticket) {
                    if let Some(key) = entry.key {
                        state.ordered.remove(&key);
                    }
                    // The other parts of the message no longer wait for it.
                    self.reinsert_ready_group_for_key(&mut state, entry.original_key);
                }
                Readiness::Dropped(reason)
            } else {
                let entry = state
                    .entries
                    .get_mut(&ticket)
                    .expect("checked stage ticket");
                entry.duration_ms = duration_ms;
                // A small image becomes a sticker when it is ready, and a
                // sticker sent back to review may come back as media.
                match &event {
                    RelayEvent::Sticker(_) => entry.lane = StageLane::Sticker,
                    RelayEvent::Media(_) if entry.lane == StageLane::Sticker => {
                        entry.lane = StageLane::Media;
                    }
                    _ => {}
                }
                entry.event = Some(event);
                entry.ready_at_ms = Some(now_ms());
                let place = place_of(entry.lane);
                let demoted = entry.key.is_none();
                let behind = state.place_holder(place);
                state
                    .entries
                    .get_mut(&ticket)
                    .expect("checked stage ticket")
                    .ready_behind = behind;
                if demoted {
                    self.reinsert_ready_group(&mut state, ticket);
                }
                Readiness::Queued
            }
        };
        self.try_dispatch().await;
        readiness
    }

    pub async fn cancel(&self, ticket: StageTicket) {
        self.cancel_many(&[ticket]).await;
    }

    /// Withdraws every part of the ticket's message that is not on screen yet.
    /// A held or dropped text must not leave its message's ready media to show
    /// on their own once the text no longer gates them.
    pub async fn cancel_message(&self, ticket: StageTicket) {
        let tickets = {
            let state = self.inner.state.lock().await;
            let Some(group) = state
                .entries
                .get(&ticket)
                .map(|entry| message_group(entry.original_key))
            else {
                return;
            };
            state
                .entries
                .iter()
                .filter(|(other, entry)| {
                    message_group(entry.original_key) == group && !state.is_active(**other)
                })
                .map(|(other, _)| *other)
                .collect::<Vec<_>>()
        };
        self.cancel_many(&tickets).await;
    }

    /// Cancels several tickets in one step, so a part that is already ready
    /// never reaches the stage while its siblings are still being removed.
    pub async fn cancel_many(&self, tickets: &[StageTicket]) {
        {
            let mut state = self.inner.state.lock().await;
            let mut original_keys = Vec::with_capacity(tickets.len());
            for ticket in tickets {
                if state.is_active(*ticket) {
                    continue;
                }
                if let Some(entry) = state.entries.remove(ticket) {
                    if let Some(key) = entry.key {
                        state.ordered.remove(&key);
                    }
                    original_keys.push(entry.original_key);
                }
            }
            for key in original_keys {
                self.reinsert_ready_group_for_key(&mut state, key);
            }
        }
        self.try_dispatch().await;
    }

    /// Consume the first acknowledgement, even if a slow output missed the stage claim timeout.
    pub async fn media_display_delay(
        &self,
        ticket: u64,
        displayed_at_ms: u64,
    ) -> Option<DisplayDelay> {
        let mut state = self.inner.state.lock().await;
        state
            .pending_displays
            .remove(&ticket)?
            .delay(displayed_at_ms)
    }

    #[cfg(test)]
    pub async fn stage_state(&self, media_busy: bool, music_busy: bool, notification_busy: bool) {
        self.lanes_state(media_busy, music_busy, notification_busy, false)
            .await;
    }

    pub async fn lanes_state(
        &self,
        media_busy: bool,
        music_busy: bool,
        notification_busy: bool,
        sticker_busy: bool,
    ) {
        {
            let mut state = self.inner.state.lock().await;
            state.media_busy = media_busy;
            state.music_busy = music_busy;
            state.notification_busy = notification_busy;
            state.sticker_busy = sticker_busy;
            let mut completed = Vec::new();
            for active in state.active.iter_mut() {
                let busy = match active.lane {
                    StageLane::Media => media_busy,
                    StageLane::Notification => notification_busy,
                    StageLane::Music => music_busy,
                    StageLane::Sticker => sticker_busy,
                };
                if busy {
                    active.saw_busy = true;
                } else if active.saw_busy {
                    completed.push(active.ticket);
                }
            }
            for ticket in completed {
                state.finish(ticket);
            }
        }
        self.try_dispatch().await;
    }

    pub async fn queue_snapshot(&self) -> Vec<QueueItem> {
        let state = self.inner.state.lock().await;
        state
            .ordered
            .values()
            .filter_map(|ticket| {
                let entry = state.entries.get(ticket)?;
                let (kind, title, author) = match &entry.event {
                    Some(RelayEvent::Media(media)) => (
                        format!("{:?}", media.kind).to_lowercase(),
                        media
                            .title
                            .clone()
                            .unwrap_or_else(|| media.filename.clone()),
                        media.author.username.clone(),
                    ),
                    Some(RelayEvent::Notification(notification)) => (
                        "notification".into(),
                        "Message".into(),
                        notification.author.username.clone(),
                    ),
                    Some(RelayEvent::Sticker(sticker)) => (
                        "sticker".into(),
                        sticker.name.clone(),
                        sticker.author.username.clone(),
                    ),
                    Some(RelayEvent::MusicPlay(music)) => (
                        "music".into(),
                        music.title.clone(),
                        music.requested_by.clone(),
                    ),
                    None if entry.lane == StageLane::Music => {
                        return None;
                    }
                    _ => ("preparing".into(), String::new(), String::new()),
                };
                Some(QueueItem {
                    id: format!("stage:{}", ticket.0),
                    kind,
                    title,
                    author,
                    ready: entry.event.is_some(),
                })
            })
            .collect()
    }

    pub async fn remove_queued_music(&self, id: u64) -> Option<String> {
        let ticket = StageTicket(id);
        let playback_id = {
            let mut state = self.inner.state.lock().await;
            if state.is_active(ticket) {
                return None;
            }
            let entry = state.entries.get(&ticket)?;
            let Some(RelayEvent::MusicPlay(music)) = &entry.event else {
                return None;
            };
            let playback_id = music.playback_id.clone();
            let entry = state.entries.remove(&ticket)?;
            if let Some(key) = entry.key {
                state.ordered.remove(&key);
            }
            self.reinsert_ready_group_for_key(&mut state, entry.original_key);
            playback_id
        };
        self.try_dispatch().await;
        Some(playback_id)
    }

    /// Reorder the requested non-active Music tickets while keeping every
    /// non-Music ticket in its existing scheduler slot. A current Music ticket
    /// can already be ready but waiting behind a busy lane, so it remains in
    /// place when it is not included in `ticket_order`. A queued track whose
    /// reservation was demoted after the ready delay has no slot to swap: its
    /// reservation is replaced at promotion, so it is accepted as it is.
    #[expect(
        clippy::expect_used,
        reason = "the tickets were checked just before, under the same lock"
    )]
    pub async fn reorder_music(&self, ticket_order: &[StageTicket]) -> bool {
        let accepted = {
            let mut state = self.inner.state.lock().await;
            let mut seen = HashSet::with_capacity(ticket_order.len());
            if ticket_order.is_empty() || ticket_order.iter().any(|ticket| !seen.insert(*ticket)) {
                false
            } else {
                let valid_tickets = ticket_order.iter().all(|ticket| {
                    state.entries.get(ticket).is_some_and(|entry| {
                        entry.lane == StageLane::Music
                            && !state.is_active(*ticket)
                            && entry
                                .key
                                .is_none_or(|key| state.ordered.get(&key) == Some(ticket))
                    })
                });
                if !valid_tickets {
                    false
                } else {
                    let slotted = ticket_order
                        .iter()
                        .copied()
                        .filter(|ticket| state.entries.get(ticket).is_some_and(|e| e.key.is_some()))
                        .collect::<Vec<_>>();
                    let mut slot_keys = slotted
                        .iter()
                        .map(|ticket| {
                            state
                                .entries
                                .get(ticket)
                                .and_then(|entry| entry.key)
                                .expect("validated Music ticket key")
                        })
                        .collect::<Vec<_>>();
                    slot_keys.sort_unstable();
                    for key in &slot_keys {
                        state.ordered.remove(key);
                    }
                    for (key, ticket) in slot_keys.into_iter().zip(slotted) {
                        state.ordered.insert(key, ticket);
                        if let Some(entry) = state.entries.get_mut(&ticket) {
                            entry.key = Some(key);
                            if entry.soft_order.is_some() {
                                entry.soft_order = Some(key.insertion);
                            }
                        }
                    }
                    true
                }
            }
        };
        if accepted {
            self.try_dispatch().await;
        }
        accepted
    }

    #[expect(
        clippy::expect_used,
        reason = "the ticket was checked just before, under the same lock"
    )]
    pub async fn remove_queued(&self, id: u64) -> bool {
        let ticket = StageTicket(id);
        {
            let mut state = self.inner.state.lock().await;
            if state.is_active(ticket) {
                return false;
            }
            let Some(entry) = state.entries.get(&ticket) else {
                return false;
            };
            if entry.lane == StageLane::Music || entry.event.is_none() {
                return false;
            }
            let entry = state.entries.remove(&ticket).expect("checked ticket");
            if let Some(key) = entry.key {
                state.ordered.remove(&key);
            }
            self.reinsert_ready_group_for_key(&mut state, entry.original_key);
        }
        self.try_dispatch().await;
        true
    }

    pub async fn clear(&self) {
        let mut state = self.inner.state.lock().await;
        state.ordered.clear();
        state.entries.clear();
        state.active.clear();
        state.pending_displays.clear();
        state.deferred.clear();
        self.update_up_next(&state);
        state.starting_deferred = None;
        if self.is_paused() {
            state.soft_paused = false;
        }
    }

    /// Skip ends everything on screen: the pages hide the text card too.
    pub async fn skip_active(&self) {
        {
            let mut state = self.inner.state.lock().await;
            if state.active.is_empty() {
                return;
            }
            for active in std::mem::take(&mut state.active) {
                state.entries.remove(&active.ticket);
                state.pending_displays.remove(&active.ticket.0);
            }
        }
        self.try_dispatch().await;
    }

    #[expect(
        clippy::expect_used,
        reason = "next_ready only returns a registered, ready ticket, under the same lock"
    )]
    fn try_dispatch(&self) -> futures_util::future::BoxFuture<'_, ()> {
        Box::pin(async move {
            loop {
                let mut state = self.inner.state.lock().await;
                if self.is_paused() || state.soft_paused || state.starting_deferred.is_some() {
                    self.update_up_next(&state);
                    return;
                }
                if let Some((&order, _)) = state.deferred.first_key_value()
                    && state
                        .first_held()
                        .is_none_or(|(_, entry)| Some(order) < entry.soft_order)
                {
                    let (_, (kind, start)) =
                        state.deferred.pop_first().expect("checked deferred start");
                    state.starting_deferred = Some((kind, order));
                    self.update_up_next(&state);
                    let scheduler = self.clone();
                    let limit = self.inner.ready_timeout;
                    // A stage caller may already hold the reaction or pin lock needed by this start.
                    tokio::spawn(async move {
                        // A start that panics or never ends would stop the stage for ever.
                        let start = std::panic::AssertUnwindSafe(start).catch_unwind();
                        if !matches!(tokio::time::timeout(limit, start).await, Ok(Ok(()))) {
                            crate::app_log::warn(format_args!(
                                "Stage: a waiting {kind:?} start failed or took over {} s, dropped.",
                                limit.as_secs()
                            ));
                        }
                        let mut state = scheduler.inner.state.lock().await;
                        if state.starting_deferred == Some((kind, order)) {
                            state.starting_deferred = None;
                        }
                        drop(state);
                        scheduler.try_dispatch().await;
                    });
                    return;
                }

                let Some((key, ticket)) = state.next_ready() else {
                    self.update_up_next(&state);
                    return;
                };
                let entry = state.entries.get_mut(&ticket).expect("ready stage ticket");
                let after_soft_pause = entry.soft_order.is_some();
                entry.soft_order = None;
                let mut event = entry.event.take().expect("ready stage event");
                let duration = entry.duration_ms;
                let discord_posted_at_ms = match &event {
                    RelayEvent::Media(media) if media.display_ticket == Some(ticket.0) => {
                        media.message_id.parse().ok()
                    }
                    RelayEvent::Sticker(sticker) if sticker.display_ticket == Some(ticket.0) => {
                        sticker.message_id.parse().ok()
                    }
                    _ => None,
                }
                .map(crate::clock::discord_timestamp_ms);
                let deadline = stamp_deadline(&mut event, ticket, duration);
                let revocable = matches!(&event, RelayEvent::Media(media)
                    if media.display_ticket == Some(ticket.0)
                    && matches!(media.kind, crate::model::MediaKind::Video | crate::model::MediaKind::Audio));
                let lane = entry.lane;
                let pending = discord_posted_at_ms.map(|posted_at_ms| {
                    let dispatched_at_ms = now_ms();
                    PendingDisplay {
                        posted_at_ms,
                        reserved_at_ms: entry.reserved_at_ms,
                        begun_at_ms: entry.begun_at_ms.unwrap_or(entry.reserved_at_ms),
                        ready_at_ms: entry.ready_at_ms.unwrap_or(dispatched_at_ms),
                        dispatched_at_ms,
                        what: display_label(&event),
                        lane,
                        after_soft_pause,
                        ready_behind: entry.ready_behind,
                    }
                });
                state.ordered.remove(&key);
                if let Some(pending) = pending {
                    state.pending_displays.insert(ticket.0, pending);
                    if state.pending_displays.len() > UNREPORTED_DISPLAY_LIMIT {
                        state.pending_displays.pop_first();
                    }
                }
                state.active.push(ActiveTicket {
                    ticket,
                    lane,
                    saw_busy: false,
                });
                let _ = self.inner.relay_tx.send(event);
                drop(state);
                if let Some(at) = deadline {
                    self.expire_at(ticket, at);
                }
                self.spawn_claim_timeout(ticket, revocable);
            }
        })
    }

    fn expire_at(&self, ticket: StageTicket, at: tokio::time::Instant) {
        let scheduler = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep_until(at).await;
            let mut state = scheduler.inner.state.lock().await;
            if state.is_active(ticket) {
                state.finish(ticket);
            }
            let _ = scheduler
                .inner
                .relay_tx
                .send(RelayEvent::MediaExpired(ticket.0));
            drop(state);
            scheduler.try_dispatch().await;
        });
    }

    fn spawn_ready_timeout(&self, ticket: StageTicket, begun_at_ms: u64) {
        let scheduler = self.clone();
        let ready_timeout = self.inner.ready_timeout;
        tokio::spawn(async move {
            if let Some(entry) = scheduler.inner.state.lock().await.entries.get_mut(&ticket) {
                entry.begun_at_ms.get_or_insert(begun_at_ms);
            }
            tokio::time::sleep(ready_timeout).await;
            let demoted = {
                let mut state = scheduler.inner.state.lock().await;
                let active_ticket = state.is_active(ticket);
                let original_key = match state.entries.get(&ticket) {
                    Some(entry) if entry.soft_order.is_some() && entry.lane == StageLane::Music => {
                        return;
                    }
                    Some(entry) if entry.event.is_none() && !active_ticket => entry.original_key,
                    Some(_) => return,
                    None => return,
                };
                scheduler.demote_group(&mut state, original_key)
            };
            if demoted {
                scheduler.try_dispatch().await;
            }
            // Still not ready long after: whoever reserved it returned without
            // completing or cancelling it. Drop it, so the other parts of its
            // message can show and its entry does not stay forever.
            tokio::time::sleep(ready_timeout * (ABANDON_AFTER_READY_TIMEOUTS - 1)).await;
            let abandoned = {
                let mut state = scheduler.inner.state.lock().await;
                let unready = state.entries.get(&ticket).is_some_and(|entry| {
                    entry.event.is_none()
                        && !(entry.soft_order.is_some() && entry.lane == StageLane::Music)
                });
                if !unready || state.is_active(ticket) {
                    return;
                }
                let Some(entry) = state.entries.remove(&ticket) else {
                    return;
                };
                if let Some(key) = entry.key {
                    state.ordered.remove(&key);
                }
                scheduler.reinsert_ready_group_for_key(&mut state, entry.original_key);
                entry.lane
            };
            crate::app_log::warn(format_args!(
                "Stage: a {abandoned:?} item was never completed, dropped after {} s.",
                (ready_timeout * ABANDON_AFTER_READY_TIMEOUTS).as_secs()
            ));
            scheduler.try_dispatch().await;
        });
    }

    fn spawn_claim_timeout(&self, ticket: StageTicket, revocable: bool) {
        let scheduler = self.clone();
        let claim_timeout = self.inner.claim_timeout;
        tokio::spawn(async move {
            tokio::time::sleep(claim_timeout).await;
            {
                let mut state = scheduler.inner.state.lock().await;
                if !state
                    .active
                    .iter()
                    .any(|active| active.ticket == ticket && !active.saw_busy)
                {
                    return;
                }
                state.finish(ticket);
                // Withdraw the stale item before another page receives the next one.
                if revocable {
                    let _ = scheduler
                        .inner
                        .relay_tx
                        .send(RelayEvent::MediaExpired(ticket.0));
                }
            }
            scheduler.try_dispatch().await;
        });
    }

    fn demote_group(&self, state: &mut SchedulerState, original_key: StageOrderKey) -> bool {
        let group = message_group(original_key);
        // The active part is already on stage: demoting it would leave a
        // key-less entry that no later reinsertion can ever release.
        let tickets = state
            .entries
            .iter()
            .filter_map(|(ticket, entry)| {
                (message_group(entry.original_key) == group && !state.is_active(*ticket))
                    .then_some(*ticket)
            })
            .collect::<Vec<_>>();
        let mut demoted = false;
        for ticket in tickets {
            let Some(entry) = state.entries.get_mut(&ticket) else {
                continue;
            };
            if let Some(key) = entry.key.take() {
                state.ordered.remove(&key);
                demoted = true;
            }
        }
        demoted
    }

    fn reinsert_ready_group(&self, state: &mut SchedulerState, ticket: StageTicket) {
        let Some(entry) = state.entries.get(&ticket) else {
            return;
        };
        self.reinsert_ready_group_for_key(state, entry.original_key);
    }

    #[expect(
        clippy::expect_used,
        reason = "the tickets come from the entries map, under the same lock"
    )]
    fn reinsert_ready_group_for_key(
        &self,
        state: &mut SchedulerState,
        original_key: StageOrderKey,
    ) {
        let group = message_group(original_key);
        // Only demoted tickets wait for each other. A part reserved after the
        // demotion (a late GIF embed) keeps its slot and may already be active.
        let mut tickets = state
            .entries
            .iter()
            .filter_map(|(ticket, entry)| {
                (message_group(entry.original_key) == group && entry.key.is_none())
                    .then_some(*ticket)
            })
            .collect::<Vec<_>>();
        if tickets.is_empty()
            || !tickets.iter().all(|ticket| {
                state
                    .entries
                    .get(ticket)
                    .is_some_and(|entry| entry.event.is_some())
            })
        {
            return;
        }
        tickets.sort_by_key(|ticket| {
            state
                .entries
                .get(ticket)
                .expect("registered stage ticket")
                .original_key
        });
        let readiness_timestamp = now_ms();
        for ticket in tickets {
            let original_key = state
                .entries
                .get(&ticket)
                .expect("registered stage ticket")
                .original_key;
            let key = StageOrderKey {
                timestamp_ms: readiness_timestamp,
                message_id: original_key.message_id,
                part: original_key.part,
                insertion: self.inner.next_insertion.fetch_add(1, Ordering::Relaxed),
            };
            let entry = state
                .entries
                .get_mut(&ticket)
                .expect("registered stage ticket");
            if entry.key.is_none() {
                entry.key = Some(key);
                state.ordered.insert(key, ticket);
            }
        }
    }
}

fn event_order(event: &RelayEvent) -> (u64, String, u16) {
    match event {
        RelayEvent::Notification(NotificationEvent { timestamp, id, .. }) => {
            (*timestamp, id.clone(), 0)
        }
        RelayEvent::Sticker(event) => (event.timestamp, event.message_id.clone(), 100),
        RelayEvent::Media(event) => (event.timestamp, event.message_id.clone(), 200),
        RelayEvent::MusicPlay(event) => (now_ms(), event.playback_id.clone(), 300),
        _ => (now_ms(), String::new(), u16::MAX),
    }
}

fn message_group(key: StageOrderKey) -> (u64, u64) {
    (key.timestamp_ms, key.message_id)
}

fn lane_name(lane: StageLane) -> &'static str {
    match lane {
        StageLane::Media => "media",
        StageLane::Notification => "notification",
        StageLane::Music => "music",
        StageLane::Sticker => "sticker",
    }
}

fn is_text(lane: StageLane) -> bool {
    lane == StageLane::Notification
}

const MEDIA_PLACE: usize = 0;
const TEXT_PLACE: usize = 1;
const STICKER_PLACE: usize = 2;

/// Media and music share a place on screen; text cards and stickers each have their own.
fn place_of(lane: StageLane) -> usize {
    match lane {
        StageLane::Media | StageLane::Music => MEDIA_PLACE,
        StageLane::Notification => TEXT_PLACE,
        StageLane::Sticker => STICKER_PLACE,
    }
}

#[cfg(test)]
mod tests;
