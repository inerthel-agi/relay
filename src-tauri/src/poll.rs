//! One in-memory live poll. Only counts and filtered text are public.
use crate::{config::AppConfig, moderation::MessageVerdict, state::AppCore};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::{oneshot, watch};

pub(crate) use crate::bot::locales::label;
pub(crate) const MAX_SECONDS: u32 = 86_400;
pub(crate) const WINNER_MS: u64 = 10_000;

#[derive(Clone, Debug)]
pub(crate) struct Draft {
    pub question: String,
    pub answers: Vec<String>,
    pub duration_seconds: u32,
}

impl Draft {
    pub fn new(
        question: String,
        answers: Vec<String>,
        duration_seconds: u32,
    ) -> Result<Self, &'static str> {
        fn clean(value: String, max: usize) -> Option<String> {
            let value = value.trim();
            (!value.is_empty()
                && value.encode_utf16().count() <= max
                && !value.chars().any(char::is_control))
            .then(|| value.to_owned())
        }
        let question = clean(question, 256).ok_or("pollInvalid")?;
        if !(2..=4).contains(&answers.len()) || !(1..=MAX_SECONDS).contains(&duration_seconds) {
            return Err("pollInvalid");
        }
        let answers = answers
            .into_iter()
            .map(|value| clean(value, 80))
            .collect::<Option<Vec<_>>>()
            .ok_or("pollInvalid")?;
        for (i, answer) in answers.iter().enumerate() {
            if answers[..i]
                .iter()
                .any(|other| other.to_lowercase() == answer.to_lowercase())
            {
                return Err("pollInvalid");
            }
        }
        Ok(Self {
            question,
            answers,
            duration_seconds,
        })
    }

    pub async fn allowed(
        &self,
        core: &AppCore,
        cfg: &AppConfig,
        author: Option<&MessageVerdict>,
    ) -> bool {
        let Some(combined) =
            checked_text(cfg, &self.question, self.answers.iter().map(String::as_str))
        else {
            return false;
        };
        core.notification_watch(cfg, &combined, author)
            .await
            .is_none()
    }
}

fn checked_text<'a>(
    cfg: &AppConfig,
    question: &'a str,
    answers: impl Iterator<Item = &'a str> + Clone,
) -> Option<String> {
    let scoped =
        crate::moderation::scope_config(cfg.clone(), crate::moderation::Lane::Notifications);
    let mut fields = std::iter::once(question).chain(answers);
    let combined = fields.clone().collect::<Vec<_>>().join("\n");
    let allowed = |text: &str| {
        let report = crate::state::classify_notification_privacy(text, &[], &scoped);
        matches!(
            crate::privacy::action_for(&report, &scoped),
            crate::privacy::PrivacyAction::Allow
        )
    };
    (fields.all(allowed) && allowed(&combined)).then_some(combined)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Answer {
    pub text: String,
    pub votes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    pub question: String,
    pub answers: Vec<Answer>,
    pub total_votes: usize,
    pub ends_at: u64,
    pub finished: bool,
}

impl Snapshot {
    pub(crate) fn new(id: String, draft: &Draft, now: u64) -> Self {
        Self {
            id,
            question: draft.question.clone(),
            answers: draft
                .answers
                .iter()
                .map(|text| Answer {
                    text: text.clone(),
                    votes: 0,
                })
                .collect(),
            total_votes: 0,
            ends_at: now.saturating_add(u64::from(draft.duration_seconds) * 1000),
            finished: false,
        }
    }
    pub(crate) fn winners(&self) -> Vec<&str> {
        let high = self
            .answers
            .iter()
            .map(|answer| answer.votes)
            .max()
            .unwrap_or(0);
        self.answers
            .iter()
            .filter(|a| high > 0 && a.votes == high)
            .map(|a| a.text.as_str())
            .collect()
    }
}

struct Active {
    snapshot: Snapshot,
    channel: u64,
    message: u64,
    voters: HashMap<u64, usize>,
    stop: oneshot::Sender<Option<Snapshot>>,
}
#[derive(Default)]
struct State {
    generation: u64,
    shutting_down: bool,
    active: Option<Active>,
}

pub(crate) struct Runtime {
    pub starting: tokio::sync::Mutex<()>,
    state: Mutex<State>,
    discord_work: Arc<tokio::sync::RwLock<()>>,
    latest: watch::Sender<Option<Snapshot>>,
    native_name: AtomicBool,
}

fn owns_name(cfg: &AppConfig) -> bool {
    cfg.screen.poll_enabled
        || !cfg
            .custom_commands
            .iter()
            .any(|c| c.enabled && c.name == "poll")
}

impl Runtime {
    pub fn new(cfg: &AppConfig) -> Self {
        Self {
            starting: Default::default(),
            state: Default::default(),
            discord_work: Default::default(),
            latest: watch::Sender::new(None),
            native_name: AtomicBool::new(owns_name(cfg)),
        }
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn handles_name(&self) -> bool {
        self.native_name.load(Ordering::Acquire)
    }
    /// The message of the poll running in this channel: a cleanup must leave it.
    pub fn active_message(&self, channel: u64) -> Option<u64> {
        self.lock()
            .active
            .as_ref()
            .filter(|poll| poll.channel == channel)
            .map(|poll| poll.message)
    }
    pub fn subscribe(&self) -> watch::Receiver<Option<Snapshot>> {
        self.latest.subscribe()
    }
    pub fn generation_if_free(&self) -> Result<u64, &'static str> {
        let state = self.lock();
        if state.shutting_down {
            Err("pollUnavailable")
        } else if state.active.is_some() {
            Err("pollBusy")
        } else {
            Ok(state.generation)
        }
    }
    /// Acquired before checking the generation for POST; released after the last PATCH.
    pub fn track_discord(&self) -> Result<tokio::sync::OwnedRwLockReadGuard<()>, &'static str> {
        self.discord_work
            .clone()
            .try_read_owned()
            .map_err(|_| "pollUnavailable")
    }
    pub fn activate(
        &self,
        generation: u64,
        snapshot: Snapshot,
        channel: u64,
        message: u64,
    ) -> Option<oneshot::Receiver<Option<Snapshot>>> {
        let mut state = self.lock();
        if state.shutting_down || state.generation != generation || state.active.is_some() {
            return None;
        }
        let (stop, rx) = oneshot::channel();
        state.active = Some(Active {
            snapshot: snapshot.clone(),
            channel,
            message,
            voters: HashMap::new(),
            stop,
        });
        self.latest.send_replace(Some(snapshot));
        Some(rx)
    }
    pub fn vote(
        &self,
        id: &str,
        index: usize,
        user: u64,
        channel: u64,
        message: u64,
        now: u64,
    ) -> bool {
        let mut state = self.lock();
        let Some(poll) = state.active.as_mut() else {
            return false;
        };
        if poll.channel != channel
            || poll.message != message
            || poll.snapshot.id != id
            || poll.snapshot.finished
            || now >= poll.snapshot.ends_at
            || index >= poll.snapshot.answers.len()
        {
            return false;
        }
        match poll.voters.insert(user, index) {
            Some(old) if old == index => return true,
            Some(old) => poll.snapshot.answers[old].votes -= 1,
            None => poll.snapshot.total_votes += 1,
        }
        poll.snapshot.answers[index].votes += 1;
        self.latest.send_replace(Some(poll.snapshot.clone()));
        true
    }
    pub fn finish(&self, id: &str) -> Option<Snapshot> {
        let mut state = self.lock();
        let poll = state
            .active
            .as_mut()
            .filter(|p| p.snapshot.id == id && !p.snapshot.finished)?;
        poll.voters = HashMap::new();
        poll.snapshot.finished = true;
        self.latest.send_replace(Some(poll.snapshot.clone()));
        Some(poll.snapshot.clone())
    }
    pub fn hide_finished(&self, id: &str) {
        let mut state = self.lock();
        if state
            .active
            .as_ref()
            .is_some_and(|p| p.snapshot.id == id && p.snapshot.finished)
        {
            state.active = None;
            self.latest.send_replace(None);
        }
    }
    pub fn invalidate_pending(&self) {
        let mut state = self.lock();
        state.generation = state.generation.wrapping_add(1);
    }
    pub fn invalidate(&self) {
        let mut state = self.lock();
        state.generation = state.generation.wrapping_add(1);
        if let Some(poll) = state.active.take() {
            let _ = poll.stop.send(None);
            self.latest.send_replace(None);
        }
    }
    pub fn shutdown(&self) -> Option<impl Future<Output = ()> + '_> {
        let mut state = self.lock();
        state.shutting_down = true;
        state.generation = state.generation.wrapping_add(1);
        if let Some(mut poll) = state.active.take() {
            poll.snapshot.finished = true;
            let _ = poll.stop.send(Some(poll.snapshot));
            self.latest.send_replace(None);
        }
        // Every POST that could already reach Discord owns a read guard, even
        // before activation and after Panic. The exit hook bounds this wait.
        self.discord_work.try_write().is_err().then_some(async {
            drop(self.discord_work.write().await);
        })
    }
    pub fn settings_changed(&self, old: &AppConfig, new: &AppConfig) {
        self.native_name.store(owns_name(new), Ordering::Release);
        if !old.screen.poll_enabled && !new.screen.poll_enabled {
            return;
        }
        if (old.screen.poll_enabled && !new.screen.poll_enabled)
            || old.watched_channel_id != new.watched_channel_id
            || old.relay_channel_conflict() != new.relay_channel_conflict()
        {
            self.invalidate();
            return;
        }
        let text_policy = old.moderation.filter_scopes.notifications
            != new.moderation.filter_scopes.notifications
            || crate::privacy::config_signature(old) != crate::privacy::config_signature(new);
        if !text_policy
            && old.ai.watch_messages == new.ai.watch_messages
            && old.ai.provider == new.ai.provider
            && old.ai.model_tier == new.ai.model_tier
        {
            return;
        }
        let mut state = self.lock();
        state.generation = state.generation.wrapping_add(1);
        if text_policy
            && state.active.as_ref().is_some_and(|p| {
                checked_text(
                    new,
                    &p.snapshot.question,
                    p.snapshot.answers.iter().map(|a| a.text.as_str()),
                )
                .is_none()
            })
            && let Some(poll) = state.active.take()
        {
            let _ = poll.stop.send(None);
            self.latest.send_replace(None);
        }
    }
}

#[tauri::command]
pub async fn start_live_poll(
    core: tauri::State<'_, Arc<AppCore>>,
    question: String,
    answers: Vec<String>,
    duration_seconds: u32,
) -> Result<Snapshot, String> {
    let draft = Draft::new(question, answers, duration_seconds).map_err(str::to_owned)?;
    let http = core.discord_http().await.ok_or("pollUnavailable")?;
    if !core.bot_status.read().await.connected {
        return Err("pollUnavailable".into());
    }
    crate::bot::poll::start(core.inner().clone(), http, draft, None)
        .await
        .map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draft() -> Draft {
        Draft::new(
            "Choose".into(),
            vec!["A".into(), "B".into(), "C".into()],
            30,
        )
        .unwrap()
    }
    fn runtime() -> Runtime {
        Runtime::new(&AppConfig::default())
    }

    #[test]
    fn validates_button_limits_uniqueness_and_duration() {
        let args = |q: &str, a: &[&str], s| {
            Draft::new(q.into(), a.iter().map(|s| s.to_string()).collect(), s)
        };
        assert!(args(" ", &["A", "B"], 5).is_err());
        assert!(args("Q", &["A"], 5).is_err());
        assert!(args("Q", &["A", "B", "C", "D", "E"], 5).is_err());
        assert!(args("Q", &[" A", "a "], 5).is_err());
        assert!(args("Q", &["A", "B"], 0).is_err());
        assert!(args("Q", &["A", "B"], MAX_SECONDS + 1).is_err());
        assert!(args("Q", &["A", "B\nC"], 2).is_err());
        assert!(args(&"a".repeat(257), &["A", "B"], 2).is_err());
        assert!(args("Q", &[&"🎵".repeat(41), "B"], 2).is_err());
        assert!(args("Q", &[&"🎵".repeat(40), "B", "C", "D"], MAX_SECONDS).is_ok());
    }
    #[test]
    fn poll_votes_are_anonymous_replaceable_and_bound_to_the_message_and_deadline() {
        let runtime = runtime();
        let opened = Snapshot::new("id".into(), &draft(), 1000);
        let _stop = runtime.activate(0, opened.clone(), 7, 9).unwrap();
        assert_eq!(runtime.generation_if_free(), Err("pollBusy"));
        assert!(!runtime.vote("x", 0, 123, 7, 9, 1001));
        assert!(!runtime.vote("id", 0, 123, 8, 9, 1001));
        assert!(!runtime.vote("id", 0, 123, 7, 10, 1001));
        assert!(!runtime.vote("id", 8, 123, 7, 9, 1001));
        for (voter, index) in [(123, 0), (123, 0), (123, 1), (234, 0)] {
            assert!(runtime.vote("id", index, voter, 7, 9, 1002));
        }
        assert!(!runtime.vote("id", 2, 345, 7, 9, opened.ends_at));
        let done = runtime.finish("id").unwrap();
        assert_eq!(done.winners(), ["A", "B"]);
        assert_eq!(done.total_votes, 2);
        let public = serde_json::to_string(&done).unwrap();
        assert!(!public.contains("123"));
        assert!(!public.contains("234"));
        assert!(!public.contains("voter"));
        assert!(runtime.lock().active.as_ref().unwrap().voters.is_empty());
        runtime.hide_finished("other");
        assert!(runtime.generation_if_free().is_err());
        runtime.hide_finished("id");
        assert!(runtime.subscribe().borrow().is_none());
    }
    #[test]
    fn cancellation_and_stale_timers_cannot_resurrect_a_poll() {
        let runtime = runtime();
        let poll = Snapshot::new("one".into(), &draft(), 0);
        let epoch = runtime.generation_if_free().unwrap();
        runtime.invalidate();
        assert!(runtime.activate(epoch, poll.clone(), 1, 2).is_none());
        let epoch = runtime.generation_if_free().unwrap();
        let mut cancel = runtime.activate(epoch, poll, 1, 2).unwrap();
        runtime.invalidate();
        assert_eq!(cancel.try_recv(), Ok(None));
        let second = Snapshot::new("two".into(), &draft(), 40);
        let _second_listener = runtime
            .activate(runtime.generation_if_free().unwrap(), second, 1, 3)
            .unwrap();
        runtime.hide_finished("one");
        assert!(runtime.finish("one").is_none());
        let second = runtime.finish("two").unwrap();
        assert!(second.winners().is_empty());
    }
}
