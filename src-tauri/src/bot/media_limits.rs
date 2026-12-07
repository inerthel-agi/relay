use super::*;
use std::collections::{HashMap, HashSet};
use std::sync::Weak;

#[derive(Default)]
pub(crate) struct MemberMediaLimits {
    posts: HashMap<u64, Post>,
    last: HashMap<u64, Instant>,
}

struct Post {
    member: u64,
    units: usize,
    refused: bool,
    at: Instant,
    processing: Weak<()>,
}

impl MemberMediaLimits {
    // The guard covers the gap between admission, moderation and stage insertion.
    #[allow(clippy::too_many_arguments)]
    fn admit(
        &mut self,
        member: u64,
        message: u64,
        units: usize,
        cooldown: u32,
        limit: u16,
        waiting: &HashMap<u64, usize>,
        settled: &HashSet<u64>,
        untracked: usize,
        now: Instant,
    ) -> Result<Arc<()>, bool> {
        self.posts.retain(|id, post| {
            post.processing.strong_count() > 0
                || waiting.contains_key(id)
                || now.duration_since(post.at) <= Duration::from_secs(125)
        });
        self.last
            .retain(|_, at| now.duration_since(*at) < Duration::from_secs(u64::from(cooldown)));
        let old = self.posts.get(&message);
        if old.is_some_and(|post| post.refused) {
            return Err(false);
        }
        let previous = old.map_or(0, |post| post.units);
        let work = old
            .and_then(|post| post.processing.upgrade())
            .unwrap_or_default();
        let used = self
            .posts
            .iter()
            .filter(|(_, post)| post.member == member)
            .map(|(id, post)| {
                // A post whose processing ended after the queue reads may have
                // reached a queue they did not see: it counts in full.
                if post.processing.strong_count() > 0 || !settled.contains(id) {
                    post.units
                } else {
                    waiting.get(id).copied().unwrap_or(0).min(post.units)
                }
            })
            .sum::<usize>()
            + untracked;
        let extra = units.saturating_sub(previous);
        let refused = (old.is_none() && self.last.contains_key(&member))
            || (extra != 0 && limit != 0 && used + extra > usize::from(limit));
        self.posts.insert(
            message,
            Post {
                member,
                units: if refused {
                    previous
                } else {
                    previous.max(units)
                },
                refused,
                at: now,
                processing: Arc::downgrade(&work),
            },
        );
        if refused {
            return Err(true);
        }
        if previous == 0 && cooldown != 0 {
            self.last.insert(member, now);
        }
        Ok(work)
    }

    /// The member's posts already out of processing. A post reaches its queue
    /// before its processing ends, so the queue reads that follow see each of them.
    fn settled(&self, member: u64) -> HashSet<u64> {
        self.posts
            .iter()
            .filter(|(_, post)| post.member == member && post.processing.strong_count() == 0)
            .map(|(id, _)| *id)
            .collect()
    }

    /// A post the moderation gate refused is never shown: it gives back its
    /// place and the member's delay it started.
    pub(super) fn release(&mut self, message: u64) {
        if let Some(post) = self.posts.remove(&message)
            && self.last.get(&post.member) == Some(&post.at)
        {
            self.last.remove(&post.member);
        }
    }
}

fn applies(config: &AppConfig, member: u64, roles: &[String], staff: bool) -> bool {
    let settings = &config.live_comfort;
    (settings.media_member_cooldown_seconds != 0 || settings.media_member_max_pending != 0)
        && !staff
        && !config
            .moderation
            .trusted_user_ids
            .contains(&member.to_string())
        && !roles
            .iter()
            .any(|id| config.moderation.trusted_role_ids.contains(id))
}

pub(super) async fn admit_visual_post(
    core: &AppCore,
    http: &Http,
    msg: &Message,
    config: &AppConfig,
    roles: &[String],
    staff: bool,
) -> Result<Option<Arc<()>>, ()> {
    let member = msg.author.id.get();
    // Panic drops what becomes ready: such a post must not start the member's delay.
    if core.outputs_paused()
        || !applies(config, member, roles, staff)
        || core
            .moderation_verdict(&msg.id.to_string())
            .is_some_and(|v| v.trusted)
    {
        return Ok(None);
    }
    let units = msg
        .attachments
        .iter()
        .filter_map(classify_attachment)
        .take(3)
        .filter(|kind| !matches!(kind, MediaKind::Audio))
        .count()
        + message_gifs(&msg.content, &msg.embeds)
            .len()
            .max(gif_links(&msg.content).count());
    if units == 0 {
        return Ok(None);
    }
    let limit = config.live_comfort.media_member_max_pending;
    let mut waiting = HashMap::new();
    let mut settled = HashSet::new();
    if limit != 0 {
        settled = core.member_media_limits.lock().await.settled(member);
        waiting = core.stage_scheduler.waiting_media().await;
        for pending in core
            .pending_media
            .read()
            .await
            .iter()
            .filter(|item| !matches!(item.media.kind, MediaKind::Audio))
        {
            if let Ok(id) = pending.media.message_id.parse::<u64>() {
                *waiting.entry(id).or_default() += 1;
            }
        }
    }
    // Taken after the queue reads, so a slow read never makes other posts wait.
    let mut limits = core.member_media_limits.lock().await;
    let untracked = waiting
        .iter()
        .filter(|(id, _)| {
            !limits.posts.contains_key(id)
                && core
                    .moderation_verdict(&id.to_string())
                    .is_some_and(|v| v.author_id == member.to_string())
        })
        .map(|(_, n)| *n)
        .sum();
    let result = limits.admit(
        member,
        msg.id.get(),
        units,
        config.live_comfort.media_member_cooldown_seconds,
        limit,
        &waiting,
        &settled,
        untracked,
        Instant::now(),
    );
    drop(limits);
    match result {
        Ok(work) => Ok(Some(work)),
        Err(notify) => {
            if notify {
                let failed = msg
                    .react(http, serenity::all::ReactionType::Unicode("⏳".into()))
                    .await
                    .is_err();
                report_action_result(core, failed, "mediaLimitReaction", "liveReactionFailed")
                    .await;
            }
            Err(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_parts_held_items_and_late_embeds_share_the_limit() {
        let now = Instant::now();
        let empty = HashMap::new();
        let none = HashSet::new();
        let mut limits = MemberMediaLimits::default();
        let work = limits.admit(1, 10, 2, 0, 2, &empty, &none, 0, now).unwrap();
        assert!(limits.admit(1, 10, 2, 0, 2, &empty, &none, 0, now).is_ok());
        assert_eq!(
            limits.admit(1, 11, 1, 0, 2, &empty, &none, 0, now),
            Err(true)
        );
        assert_eq!(
            limits.admit(1, 11, 1, 0, 2, &empty, &none, 0, now),
            Err(false)
        );
        assert!(limits.admit(2, 12, 1, 0, 2, &empty, &none, 0, now).is_ok());
        drop(work);
        // Ended before the queue reads: the reads say what still waits.
        let settled = HashSet::from([10]);
        let waiting = HashMap::from([(10, 1)]);
        assert!(
            limits
                .admit(1, 13, 1, 0, 2, &waiting, &settled, 0, now)
                .is_ok()
        );
        // Ended after them: it counts in full.
        assert_eq!(
            limits.admit(1, 14, 2, 0, 2, &empty, &settled, 0, now),
            Err(true)
        );
        let settled = HashSet::from([10, 13]);
        assert!(
            limits
                .admit(1, 15, 2, 0, 2, &empty, &settled, 0, now)
                .is_ok()
        );
    }
    #[test]
    fn cooldown_starts_only_after_admission_and_exempt_members_bypass_both_limits() {
        let now = Instant::now();
        let empty = HashMap::new();
        let none = HashSet::new();
        let mut limits = MemberMediaLimits::default();
        assert!(limits.admit(1, 1, 1, 5, 0, &empty, &none, 0, now).is_ok());
        assert!(
            limits
                .admit(
                    1,
                    2,
                    1,
                    5,
                    0,
                    &empty,
                    &none,
                    0,
                    now + Duration::from_secs(4)
                )
                .is_err()
        );
        assert!(
            limits
                .admit(
                    1,
                    3,
                    1,
                    5,
                    0,
                    &empty,
                    &none,
                    0,
                    now + Duration::from_secs(5)
                )
                .is_ok()
        );
        let mut cfg = AppConfig::default();
        assert!(!applies(&cfg, 1, &[], false));
        cfg.live_comfort.media_member_max_pending = 1;
        cfg.moderation.trusted_user_ids = vec!["7".into()];
        cfg.moderation.trusted_role_ids = vec!["8".into()];
        assert!(!applies(&cfg, 1, &[], true));
        assert!(!applies(&cfg, 7, &[], false));
        assert!(!applies(&cfg, 1, &["8".into()], false));
        assert!(applies(&cfg, 1, &[], false));
    }
}
