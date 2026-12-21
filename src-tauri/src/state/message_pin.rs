use std::collections::{HashMap, VecDeque};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::model::{MessagePinEvent, NotificationEvent};

use super::AppCore;

const AUTHORITATIVE_TTS_LIMIT: usize = 128;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePinStatus {
    pub current: Option<NotificationEvent>,
    pub pinned: bool,
}

#[derive(Default)]
pub(crate) struct MessagePinRuntime {
    visible: HashMap<u64, VisibleNotification>,
    authoritative: VecDeque<NotificationEvent>,
    next_client_id: u64,
    next_sequence: u64,
    pinned: Option<NotificationEvent>,
    featured_until_ms: Option<u64>,
    feature_generation: u64,
}

struct VisibleNotification {
    event: NotificationEvent,
    sequence: u64,
}

impl MessagePinRuntime {
    pub(super) fn remember_authoritative(&mut self, event: NotificationEvent) {
        if event.id.is_empty() {
            return;
        }
        self.authoritative.retain(|known| known.id != event.id);
        self.authoritative.push_back(event);
        while self.authoritative.len() > AUTHORITATIVE_TTS_LIMIT {
            self.authoritative.pop_front();
        }
    }

    fn authoritative_event(&self, id: &str) -> Option<NotificationEvent> {
        self.authoritative
            .iter()
            .rev()
            .find(|event| event.id == id)
            .cloned()
            .or_else(|| self.pinned.as_ref().filter(|event| event.id == id).cloned())
    }

    fn current(&self) -> Option<NotificationEvent> {
        self.visible
            .values()
            .max_by_key(|notification| notification.sequence)
            .map(|notification| notification.event.clone())
    }

    fn status(&self) -> MessagePinStatus {
        MessagePinStatus {
            current: self.current(),
            pinned: self.pinned.is_some(),
        }
    }

    fn pin_event(&self) -> MessagePinEvent {
        MessagePinEvent {
            featured_until_ms: self.featured_until_ms,
            pinned: self.pinned.is_some(),
            message: self.pinned.clone(),
        }
    }
}

impl AppCore {
    /// Register one notification output connection for visibility tracking.
    pub async fn register_notification_output(&self) -> u64 {
        let mut state = self.message_pin.lock().await;
        state.next_client_id = state.next_client_id.wrapping_add(1).max(1);
        state.next_client_id
    }

    /// Record the message currently displayed by one notification output.
    pub async fn report_notification_output(&self, client_id: u64, event: NotificationEvent) {
        let mut state = self.message_pin.lock().await;
        let Some(event) = state.authoritative_event(&event.id) else {
            return;
        };
        state.next_sequence = state.next_sequence.wrapping_add(1).max(1);
        let sequence = state.next_sequence;
        state
            .visible
            .insert(client_id, VisibleNotification { event, sequence });
    }

    pub(crate) async fn remember_authoritative_notification(&self, event: &NotificationEvent) {
        self.message_pin
            .lock()
            .await
            .remember_authoritative(event.clone());
    }

    pub(crate) async fn recent_notification(&self, id: &str) -> Option<NotificationEvent> {
        self.message_pin.lock().await.authoritative_event(id)
    }

    /// Remove one output's visibility report. An optional ID prevents a stale
    /// end event from clearing a newer notification from the same connection.
    pub async fn clear_notification_output(&self, client_id: u64, message_id: Option<&str>) {
        let mut state = self.message_pin.lock().await;
        let should_clear = state
            .visible
            .get(&client_id)
            .is_some_and(|notification| message_id.is_none_or(|id| notification.event.id == id));
        if should_clear {
            state.visible.remove(&client_id);
        }
    }

    pub async fn message_status(&self) -> MessagePinStatus {
        self.message_pin.lock().await.status()
    }

    pub async fn message_pin_event(&self) -> MessagePinEvent {
        self.message_pin.lock().await.pin_event()
    }

    /// Pin the currently visible message, optionally checking an expected ID.
    /// The event is copied from an authenticated output report, so callers
    /// cannot inject an arbitrary Discord message into the output.
    pub async fn pin_current_message(
        &self,
        expected_id: Option<String>,
    ) -> Result<MessagePinStatus> {
        let mut state = self.message_pin.lock().await;
        let current = state
            .current()
            .context("No notification is currently visible.")?;
        if expected_id.as_deref().is_some_and(|id| id != current.id) {
            bail!("The selected notification is no longer visible.");
        }
        if state.featured_until_ms.is_some()
            || state.pinned.as_ref().is_none_or(|old| old.id != current.id)
        {
            state.pinned = Some(current);
            state.featured_until_ms = None;
            let limit = usize::from(self.config.read().await.notification_queue_limit);
            self.stage_scheduler.pin_without_dispatch(true, limit).await;
            let _ = self
                .relay_tx
                .send(crate::model::RelayEvent::MessagePin(state.pin_event()));
        }
        Ok(state.status())
    }

    /// The caller has already checked the original author's text, roles and moderation verdict.
    pub(crate) fn feature_approved(
        self: &std::sync::Arc<Self>,
        message: NotificationEvent,
    ) -> futures_util::future::BoxFuture<'_, Result<(), &'static str>> {
        self.start_feature(message, None)
    }

    fn start_feature(
        self: &std::sync::Arc<Self>,
        message: NotificationEvent,
        resume_order: Option<u64>,
    ) -> futures_util::future::BoxFuture<'_, Result<(), &'static str>> {
        Box::pin(async move {
            use crate::stage_scheduler::DeferredKind;
            let mut state = self.message_pin.lock().await;
            let config = self.config.read().await;
            if !config.live_comfort.featured_message_enabled {
                return Err("liveFeatureOff");
            }
            let duration = std::time::Duration::from_secs(u64::from(
                config.live_comfort.featured_duration_seconds,
            ));
            let queue_limit = usize::from(config.notification_queue_limit);
            drop(config);
            let weak = std::sync::Arc::downgrade(self);
            let later = message.clone();
            let deferred = move |order| -> futures_util::future::BoxFuture<'static, ()> {
                Box::pin(async move {
                    if let Some(core) = weak.upgrade() {
                        let _ = core.start_feature(later, Some(order)).await;
                    }
                })
            };
            let weak = std::sync::Arc::downgrade(self);
            self.stage_scheduler
                .start_or_defer(
                    DeferredKind::Featured,
                    queue_limit,
                    resume_order,
                    resume_order.is_some(),
                    deferred,
                    || {
                        state.feature_generation = state.feature_generation.wrapping_add(1);
                        let generation = state.feature_generation;
                        state.featured_until_ms = Some(
                            crate::clock::now_ms().saturating_add(duration.as_millis() as u64),
                        );
                        state.remember_authoritative(message.clone());
                        state.pinned = Some(message);
                        let _ = self
                            .relay_tx
                            .send(crate::model::RelayEvent::MessagePin(state.pin_event()));
                        tokio::spawn(async move {
                            tokio::time::sleep(duration).await;
                            if let Some(core) = weak.upgrade() {
                                core.remove_pin(Some(generation), true).await;
                            }
                        });
                    },
                )
                .await?;
            Ok(())
        })
    }

    pub(crate) async fn skip_featured(&self) -> bool {
        self.remove_pin(None, true).await
    }

    async fn remove_pin(&self, generation: Option<u64>, featured_only: bool) -> bool {
        let mut state = self.message_pin.lock().await;
        if state.pinned.is_none()
            || (featured_only && state.featured_until_ms.is_none())
            || generation.is_some_and(|id| id != state.feature_generation)
        {
            return false;
        }
        state.pinned = None;
        state.featured_until_ms = None;
        let _ = self
            .relay_tx
            .send(crate::model::RelayEvent::MessagePin(state.pin_event()));
        self.stage_scheduler.pin_without_dispatch(false, 50).await;
        drop(state);
        self.stage_scheduler.pump().await;
        true
    }

    pub async fn unpin_message(&self) -> MessagePinStatus {
        self.remove_pin(None, false).await;
        self.message_status().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AuthorIdentity, RelayEvent, VisualSegment};

    fn notification(id: &str) -> NotificationEvent {
        NotificationEvent {
            game_troll_receipt: false,
            reply: None,
            id: id.into(),
            text: format!("Message {id}"),
            author: AuthorIdentity {
                username: "tester".into(),
                display_avatar_url: String::new(),
            },
            guild_tag: None,
            timestamp: 1,
            segments: vec![VisualSegment {
                kind: "text".into(),
                value: format!("Message {id}"),
                url: None,
                animated: false,
            }],
        }
    }

    #[tokio::test]
    async fn featured_card_replaces_expires_and_skip_removes_only_the_current_feature() {
        let dir = tempfile::tempdir().unwrap();
        let core = AppCore::load(dir.path().join("config.json")).unwrap();
        core.config
            .write()
            .await
            .live_comfort
            .featured_message_enabled = true;
        core.config
            .write()
            .await
            .live_comfort
            .featured_duration_seconds = 1;
        core.feature_approved(notification("first")).await.unwrap();
        let first = core.message_pin.lock().await.feature_generation;
        core.feature_approved(notification("second")).await.unwrap();
        assert!(!core.remove_pin(Some(first), true).await);
        assert_eq!(core.message_pin_event().await.message.unwrap().id, "second");
        core.skip_playback().await;
        assert!(!core.message_pin_event().await.pinned);
        core.feature_approved(notification("timer")).await.unwrap();
        assert!(core.message_pin_event().await.featured_until_ms.is_some());
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while core.message_pin_event().await.pinned {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn soft_pause_keeps_only_the_latest_feature_and_starts_its_clock_on_resume() {
        let dir = tempfile::tempdir().unwrap();
        let core = AppCore::load(dir.path().join("config.json")).unwrap();
        core.config
            .write()
            .await
            .live_comfort
            .featured_message_enabled = true;
        core.stage_scheduler.set_soft_paused(true).await.unwrap();
        core.feature_approved(notification("first")).await.unwrap();
        core.feature_approved(notification("next")).await.unwrap();
        assert_eq!(core.stage_scheduler.soft_state().await.waiting, 1);
        assert!(!core.message_pin_event().await.pinned);
        let resume = crate::clock::now_ms();
        let mut events = core.relay_tx.subscribe();
        core.stage_scheduler.set_soft_paused(false).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        let shown = core.message_pin_event().await;
        assert_eq!(shown.message.unwrap().id, "next");
        assert!(shown.featured_until_ms.unwrap() >= resume + 20_000);
    }

    #[tokio::test]
    async fn pins_only_an_authenticated_visible_message_and_broadcasts_state() {
        let directory = tempfile::tempdir().unwrap();
        let core = AppCore::load(directory.path().join("config.json")).unwrap();
        let mut events = core.relay_tx.subscribe();
        let client = core.register_notification_output().await;
        core.remember_authoritative_notification(&notification("visible"))
            .await;
        core.report_notification_output(client, notification("visible"))
            .await;

        let status = core
            .pin_current_message(Some("visible".into()))
            .await
            .unwrap();
        assert_eq!(
            status.current.as_ref().map(|event| event.id.as_str()),
            Some("visible")
        );
        assert!(status.pinned);
        let RelayEvent::MessagePin(event) = events.recv().await.unwrap() else {
            panic!("expected message pin event");
        };
        assert!(event.pinned);
        assert_eq!(
            event.message.as_ref().map(|value| value.id.as_str()),
            Some("visible")
        );
    }

    #[tokio::test]
    async fn stale_or_missing_visibility_cannot_be_pinned() {
        let directory = tempfile::tempdir().unwrap();
        let core = AppCore::load(directory.path().join("config.json")).unwrap();
        assert!(core.pin_current_message(None).await.is_err());
        let client = core.register_notification_output().await;
        core.remember_authoritative_notification(&notification("visible"))
            .await;
        core.report_notification_output(client, notification("visible"))
            .await;
        assert!(
            core.pin_current_message(Some("other".into()))
                .await
                .is_err()
        );
        core.clear_notification_output(client, Some("visible"))
            .await;
        assert!(core.pin_current_message(None).await.is_err());
    }

    #[tokio::test]
    async fn unpin_is_ephemeral_and_does_not_restore_after_new_core_load() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        let core = AppCore::load(path.clone()).unwrap();
        let client = core.register_notification_output().await;
        core.remember_authoritative_notification(&notification("visible"))
            .await;
        core.report_notification_output(client, notification("visible"))
            .await;
        core.pin_current_message(None).await.unwrap();
        let status = core.unpin_message().await;
        assert!(!status.pinned);
        assert!(!AppCore::load(path).unwrap().message_status().await.pinned);
    }

    #[tokio::test]
    async fn output_reports_must_match_authoritative_message_content() {
        let directory = tempfile::tempdir().unwrap();
        let core = AppCore::load(directory.path().join("config.json")).unwrap();
        let client = core.register_notification_output().await;
        let trusted = notification("trusted");
        core.remember_authoritative_notification(&trusted).await;

        core.report_notification_output(client, notification("unknown"))
            .await;
        assert!(core.message_status().await.current.is_none());

        let mut tampered = trusted.clone();
        tampered.text = "injected text".into();
        tampered.author.username = "attacker".into();
        tampered.segments[0].value = "injected text".into();
        core.report_notification_output(client, tampered).await;
        let current = core
            .message_status()
            .await
            .current
            .expect("known notification should be visible");
        assert_eq!(current.id, trusted.id);
        assert_eq!(current.text, trusted.text);
        assert_eq!(current.author.username, trusted.author.username);
        assert_eq!(current.segments[0].value, trusted.segments[0].value);
    }

    #[tokio::test]
    async fn pinned_message_remains_authoritative_after_registry_eviction() {
        let directory = tempfile::tempdir().unwrap();
        let core = AppCore::load(directory.path().join("config.json")).unwrap();
        let client = core.register_notification_output().await;
        let trusted = notification("pinned");
        core.remember_authoritative_notification(&trusted).await;
        core.report_notification_output(client, trusted.clone())
            .await;
        core.pin_current_message(None).await.unwrap();

        for index in 0..AUTHORITATIVE_TTS_LIMIT {
            core.remember_authoritative_notification(&notification(&format!("other-{index}")))
                .await;
        }
        core.clear_notification_output(client, Some("pinned")).await;
        let mut tampered = trusted.clone();
        tampered.text = "injected after eviction".into();
        core.report_notification_output(client, tampered).await;
        let current = core
            .message_status()
            .await
            .current
            .expect("pinned fallback should resolve after eviction");
        assert_eq!(current.id, trusted.id);
        assert_eq!(current.text, trusted.text);
    }
}
