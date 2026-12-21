//! Review queue helpers shared by media, stickers and held text, plus the
//! decision log and the safety-delay/expiry tick.

use super::*;
use crate::clock::now_ms;
use crate::model::{AuthorIdentity, GuildTagIdentity, PendingText};
use crate::moderation::log::{LogAction, LogEntry, LogSummary};
use crate::moderation::{Lane, MessageVerdict};

pub(super) struct PendingEntry<'a> {
    pub media: MediaEvent,
    pub sticker: Option<StickerEvent>,
    pub sticker_bytes: Option<Arc<Vec<u8>>>,
    pub report: &'a PrivacyReport,
    pub hold_reason: Option<String>,
    pub release_at: Option<u64>,
    pub role_ids: &'a [String],
}

impl AppCore {
    /// Adds a line to the local decision log (never message content).
    pub fn record_moderation(
        &self,
        lane: Option<Lane>,
        action: LogAction,
        reason: &str,
        author_id: Option<String>,
    ) {
        if let Ok(mut log) = self.moderation_log.lock() {
            log.record(LogEntry {
                at: now_ms(),
                lane,
                action,
                reason: reason.to_owned(),
                author_id,
            });
        }
    }

    /// Manual review is on and the item's media type is not reviewed: dropped.
    pub(super) fn record_type_not_reviewed(&self, verdict: Option<MessageVerdict>) {
        self.record_moderation(
            Some(Lane::Media),
            LogAction::Ignored,
            "type_not_reviewed",
            verdict.map(|verdict| verdict.author_id),
        );
    }

    pub fn moderation_entries(&self) -> (Vec<LogEntry>, LogSummary) {
        self.moderation_log
            .lock()
            .map(|log| (log.entries(), log.summary(now_ms())))
            .unwrap_or_default()
    }

    pub fn clear_moderation_log(&self) {
        if let Ok(mut log) = self.moderation_log.lock() {
            log.clear();
        }
    }

    pub(crate) fn moderation_runtime(
        &self,
    ) -> std::sync::MutexGuard<'_, crate::moderation::ModerationRuntime> {
        self.moderation.lock().unwrap_or_else(|error| {
            crate::app_log::warn("Recovering the moderation runtime after a poisoned lock.");
            self.moderation.clear_poison();
            error.into_inner()
        })
    }

    pub fn moderation_verdict(&self, message_id: &str) -> Option<MessageVerdict> {
        self.moderation_runtime().verdict(message_id)
    }

    #[cfg(test)]
    pub fn remember_moderation_verdict(&self, message_id: &str, verdict: MessageVerdict) {
        self.moderation_runtime()
            .remember_verdict(message_id, verdict, now_ms());
    }

    /// Holds the parts of a message not yet submitted for review, with `reason`.
    pub fn hold_message_for_review(&self, message_id: &str, reason: &'static str) {
        let mut runtime = self.moderation_runtime();
        if let Some(mut verdict) = runtime.verdict(message_id) {
            verdict.hold = Some(reason);
            runtime.remember_verdict(message_id, verdict, now_ms());
        }
    }

    pub(crate) fn hold_trusted_image(
        &self,
        message: &serenity::all::Message,
        reason: &'static str,
    ) {
        let id = message.id.to_string();
        let mut runtime = self.moderation_runtime();
        let mut verdict = runtime.verdict(&id).unwrap_or_else(|| MessageVerdict {
            author_id: message.author.id.to_string(),
            channel_id: message.channel_id.to_string(),
            trusted: true,
            ..Default::default()
        });
        verdict.media_hold = Some(reason);
        runtime.remember_verdict(&id, verdict, now_ms());
    }

    pub(super) async fn enqueue_pending(&self, entry: PendingEntry<'_>) {
        let verdict = self.moderation_verdict(&entry.media.message_id);
        let author_id = verdict.as_ref().map(|verdict| verdict.author_id.clone());
        let channel_id = verdict.as_ref().map(|verdict| verdict.channel_id.clone());
        let mut pending = self.pending_media.write().await;
        // Evict the oldest unreviewed item instead of silently dropping new media.
        let evicted = if pending.len() >= MODERATION_QUEUE_LIMIT {
            pending.pop_front()
        } else {
            None
        };
        let pending_id = self.next_moderation_id.fetch_add(1, Ordering::Relaxed);
        let reason = entry
            .hold_reason
            .clone()
            .or_else(|| entry.report.primary_reason().map(str::to_owned))
            .unwrap_or_else(|| "manual_review".into());
        let delayed = entry.release_at.is_some();
        pending.push_back(PendingMedia {
            ai_advice: None,
            id: pending_id,
            media: entry.media,
            sticker: entry.sticker,
            sticker_bytes: entry.sticker_bytes,
            privacy_classification: (entry.report.classification
                != privacy::PrivacyClassification::Safe)
                .then_some(entry.report.classification),
            privacy_categories: entry.report.categories.clone(),
            privacy_reason: entry.report.primary_reason().map(str::to_owned),
            hold_reason: entry.hold_reason,
            release_at: entry.release_at,
            author_id: author_id.clone(),
            channel_id,
            queued_at: now_ms(),
        });
        drop(pending);
        self.review_changed.notify_one();
        if let Some(evicted) = evicted {
            self.pending_privacy_roles.write().await.remove(&evicted.id);
            self.record_moderation(
                Some(Lane::Media),
                LogAction::Evicted,
                "queue_full",
                evicted.author_id,
            );
        }
        if !entry.role_ids.is_empty() {
            self.pending_privacy_roles
                .write()
                .await
                .insert(pending_id, entry.role_ids.to_vec());
        }
        if !delayed {
            self.record_moderation(Some(Lane::Media), LogAction::Held, &reason, author_id);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn hold_text(
        &self,
        message_id: String,
        text: String,
        author: AuthorIdentity,
        guild_tag: Option<GuildTagIdentity>,
        timestamp: u64,
        segments: Vec<VisualSegment>,
        is_reply: bool,
        reason: &str,
        ai_advice: Option<crate::ai::advice::AiAdvice>,
    ) {
        let verdict = self.moderation_verdict(&message_id);
        let author_id = verdict.as_ref().map(|verdict| verdict.author_id.clone());
        let trusted = verdict.as_ref().is_some_and(|verdict| verdict.trusted);
        let mut pending = self.pending_texts.write().await;
        // Evict the oldest held text, like media, and say so in the log.
        let evicted = if pending.len() >= MODERATION_QUEUE_LIMIT {
            pending.pop_front()
        } else {
            None
        };
        pending.push_back(PendingText {
            is_reply,
            ai_advice,
            trusted,
            id: self.next_moderation_id.fetch_add(1, Ordering::Relaxed),
            message_id,
            text,
            author,
            guild_tag,
            segments,
            timestamp,
            reason: Some(reason.to_owned()),
            author_id: author_id.clone(),
            channel_id: verdict.map(|verdict| verdict.channel_id),
            queued_at: now_ms(),
        });
        drop(pending);
        if let Some(evicted) = evicted {
            self.record_moderation(
                Some(Lane::Notifications),
                LogAction::Evicted,
                "queue_full",
                evicted.author_id,
            );
        }
        self.record_moderation(
            Some(Lane::Notifications),
            LogAction::Held,
            reason,
            author_id,
        );
    }

    /// A waiting media and its sticker bytes, marked as pending AI advice.
    pub async fn media_for_advice(&self, id: u64) -> Option<(MediaEvent, Option<Arc<Vec<u8>>>)> {
        let mut pending = self.pending_media.write().await;
        let item = pending.iter_mut().find(|item| item.id == id)?;
        item.ai_advice = Some(crate::ai::advice::AiAdvice::Pending);
        Some((item.media.clone(), item.sticker_bytes.clone()))
    }

    /// Stores the advice on the media if it still waits; a decided item is left alone.
    pub async fn set_media_advice(&self, id: u64, advice: crate::ai::advice::AiAdvice) {
        if let Some(item) = self
            .pending_media
            .write()
            .await
            .iter_mut()
            .find(|item| item.id == id)
        {
            item.ai_advice = Some(advice);
        }
    }

    /// Held texts not yet sent to the AI, marked as pending. Trusted members are skipped.
    pub async fn take_texts_for_advice(&self) -> Vec<(u64, String)> {
        let mut pending = self.pending_texts.write().await;
        pending
            .iter_mut()
            .filter(|item| item.ai_advice.is_none() && !item.trusted)
            .map(|item| {
                item.ai_advice = Some(crate::ai::advice::AiAdvice::Pending);
                (item.id, item.text.clone())
            })
            .collect()
    }

    /// Stores the advice on the item if it is still waiting; a decided item is left alone.
    pub async fn set_text_advice(&self, id: u64, advice: crate::ai::advice::AiAdvice) {
        if let Some(item) = self
            .pending_texts
            .write()
            .await
            .iter_mut()
            .find(|item| item.id == id)
        {
            item.ai_advice = Some(advice);
        }
    }

    pub async fn approve_text(&self, id: u64) -> bool {
        let item = {
            let mut pending = self.pending_texts.write().await;
            let Some(index) = pending.iter().position(|item| item.id == id) else {
                return false;
            };
            pending.remove(index)
        };
        let Some(item) = item else {
            return false;
        };
        self.record_moderation(
            Some(Lane::Notifications),
            LogAction::Approved,
            item.reason.as_deref().unwrap_or("manual_review"),
            item.author_id.clone(),
        );
        let ticket = self
            .register_stage_output(item.timestamp, &item.message_id, 0, StageLane::Notification)
            .await;
        self.publish_notification_card_with_ticket(
            ticket,
            item.message_id,
            item.text,
            item.author,
            item.guild_tag,
            item.timestamp,
            item.segments,
            // A review can outlive the original message and its moderation verdict.
            item.is_reply.then(crate::model::NotificationReply::default),
        )
        .await;
        true
    }

    pub async fn reject_text(&self, id: u64) -> Option<PendingText> {
        let mut pending = self.pending_texts.write().await;
        let index = pending.iter().position(|item| item.id == id)?;
        let item = pending.remove(index)?;
        drop(pending);
        self.record_moderation(
            Some(Lane::Notifications),
            LogAction::Rejected,
            item.reason.as_deref().unwrap_or("manual_review"),
            item.author_id.clone(),
        );
        Some(item)
    }

    /// Author and Discord location of a pending item, for actions from the queue.
    pub async fn pending_origin(
        &self,
        id: u64,
    ) -> Option<(Option<String>, Option<String>, String)> {
        if let Some(item) = self
            .pending_media
            .read()
            .await
            .iter()
            .find(|item| item.id == id)
        {
            return Some((
                item.author_id.clone(),
                item.channel_id.clone(),
                item.media.message_id.clone(),
            ));
        }
        self.pending_texts
            .read()
            .await
            .iter()
            .find(|item| item.id == id)
            .map(|item| {
                (
                    item.author_id.clone(),
                    item.channel_id.clone(),
                    item.message_id.clone(),
                )
            })
    }

    /// Keep a message observed while slow moderation or a download crosses the edit deadline.
    pub(crate) async fn track_gif_preview(&self, id: serenity::all::MessageId) -> Arc<()> {
        self.gif_embed_waits
            .lock()
            .await
            .entry(id)
            .or_default()
            .processing
            .clone()
    }

    pub(crate) async fn observe_gif_embed(
        &self,
        id: serenity::all::MessageId,
        waiting: Option<serenity::all::UserId>,
    ) {
        if let Some(entry) = self.gif_embed_waits.lock().await.get_mut(&id) {
            if waiting.is_none() {
                entry.received = true;
            }
            entry.missing_author = waiting;
        }
    }

    pub(crate) async fn expire_gif_embeds(&self, now_seconds: u64) {
        self.gif_embed_waits.lock().await.retain(|id, entry| {
            if crate::bot::fresh_for_embeds(*id, now_seconds)
                || Arc::strong_count(&entry.processing) > 1
            {
                return true;
            }
            if !entry.received
                && let Some(author) = entry.missing_author
            {
                self.record_moderation(
                    Some(Lane::Media),
                    LogAction::Ignored,
                    "gif_embed_missing",
                    Some(author.to_string()),
                );
            }
            false
        });
    }

    /// Publishes safety-delayed media that nobody cancelled and expires old items.
    pub async fn moderation_tick(&self) {
        let now = now_ms();
        self.expire_gif_embeds(now / 1_000).await;
        let due = self
            .pending_media
            .read()
            .await
            .iter()
            .filter(|item| item.release_at.is_some_and(|at| at <= now))
            .map(|item| item.id)
            .collect::<Vec<_>>();
        for id in due {
            if self.approve_media_checked(id, false).await {
                self.record_moderation(
                    Some(Lane::Media),
                    LogAction::Released,
                    "safety_delay",
                    None,
                );
            }
        }
        let expiry_minutes = self.config.read().await.moderation.pending_expiry_minutes;
        if expiry_minutes == 0 {
            return;
        }
        let limit = u64::from(expiry_minutes) * 60_000;
        let expired_media = {
            let mut pending = self.pending_media.write().await;
            let (expired, kept): (VecDeque<_>, VecDeque<_>) = pending.drain(..).partition(|item| {
                item.release_at.is_none() && now.saturating_sub(item.queued_at) >= limit
            });
            *pending = kept;
            expired
        };
        for item in expired_media {
            self.pending_privacy_roles.write().await.remove(&item.id);
            self.record_moderation(
                Some(Lane::Media),
                LogAction::Expired,
                "expired",
                item.author_id,
            );
        }
        let expired_texts = {
            let mut pending = self.pending_texts.write().await;
            let (expired, kept): (VecDeque<_>, VecDeque<_>) = pending
                .drain(..)
                .partition(|item| now.saturating_sub(item.queued_at) >= limit);
            *pending = kept;
            expired
        };
        for item in expired_texts {
            self.record_moderation(
                Some(Lane::Notifications),
                LogAction::Expired,
                "expired",
                item.author_id,
            );
        }
    }
}
