use super::*;
use std::sync::Mutex;

fn at(ms: u64) -> MessageId {
    MessageId::new((ms - 1_420_070_400_000) << 22)
}

fn config() -> AppConfig {
    AppConfig {
        watched_channel_id: "2".into(),
        media_cleanup_enabled: true,
        ..Default::default()
    }
}

#[test]
fn retention_keeps_future_and_23h59_messages_and_expires_at_24h() {
    let now = crate::clock::now_ms();
    let rule = rule(&config(), ChannelKind::Media).unwrap();
    let eligible = |when| {
        rule.eligible(
            &Candidate {
                id: at(when),
                pinned: false,
            },
            now,
        )
    };
    assert!(!eligible(now + 1));
    assert!(!eligible(now - 86_340_000));
    assert!(!eligible(now - 86_400_000 + 1));
    assert!(eligible(now - 86_400_000));
    assert!(eligible(now - 30 * 86_400_000));
}

#[test]
fn channels_are_independent_and_disabled_by_default() {
    let mut cfg = AppConfig::default();
    assert!(rule(&cfg, ChannelKind::Media).is_none());
    assert!(rule(&cfg, ChannelKind::FormerMessages).is_none());
    cfg = config();
    assert_eq!(rule(&cfg, ChannelKind::Media).unwrap().channel, 2);
    assert!(rule(&cfg, ChannelKind::FormerMessages).is_none());
    cfg.former_message_channel_id = "3".into();
    cfg.former_message_cleanup_enabled = true;
    cfg.former_message_welcome_message_id = "7".into();
    assert_eq!(
        rule(&cfg, ChannelKind::FormerMessages)
            .unwrap()
            .legacy_welcome,
        Some(7)
    );
    cfg.former_message_welcome_message_id = "invalid".into();
    let former = rule(&cfg, ChannelKind::FormerMessages).unwrap();
    assert_eq!(former.channel, 3);
    assert_eq!(former.legacy_welcome, None);
}

#[test]
fn pins_reaction_protection_and_the_legacy_welcome_are_kept() {
    let now = crate::clock::now_ms();
    let id = at(now - 2 * 86_400_000);
    let mut cfg = config();
    let entry = Candidate { id, pinned: false };
    assert!(!rule(&cfg, ChannelKind::Media).unwrap().eligible(
        &Candidate {
            pinned: true,
            ..entry
        },
        now
    ));
    cfg.reactions.protected_channel_id = "2".into();
    cfg.reactions.protected_message_id = id.to_string();
    assert!(
        !rule(&cfg, ChannelKind::Media)
            .unwrap()
            .eligible(&entry, now)
    );
    cfg.former_message_channel_id = "3".into();
    cfg.former_message_cleanup_enabled = true;
    cfg.former_message_welcome_message_id = id.to_string();
    assert!(
        !rule(&cfg, ChannelKind::FormerMessages)
            .unwrap()
            .eligible(&entry, now)
    );
}

#[derive(Default)]
struct FakeDiscord {
    page: Vec<Candidate>,
    calls: Mutex<Vec<Vec<MessageId>>>,
    pin_lookups: Mutex<Vec<MessageId>>,
    refused: Option<MessageId>,
    gone: Option<MessageId>,
    pinned_since_page: Option<MessageId>,
    read_fails: bool,
}

#[async_trait]
impl CleanupDiscord for FakeDiscord {
    async fn page(&self, _: ChannelId, before: Option<MessageId>) -> Result<Vec<Candidate>, ()> {
        if self.read_fails {
            return Err(());
        }
        Ok(self
            .page
            .iter()
            .filter(|m| before.is_none_or(|id| m.id < id))
            .take(100)
            .copied()
            .collect())
    }

    async fn is_pinned(&self, _: ChannelId, id: MessageId) -> Result<bool, DeleteResult> {
        self.pin_lookups.lock().unwrap().push(id);
        if !self.page.iter().any(|message| message.id == id) {
            return Err(DeleteResult::Gone);
        }
        Ok(self.pinned_since_page == Some(id))
    }

    async fn delete(&self, _: ChannelId, ids: &[MessageId]) -> DeleteResult {
        self.calls.lock().unwrap().push(ids.to_vec());
        if self.refused.is_some_and(|id| ids.contains(&id)) {
            return DeleteResult::Refused;
        }
        if self.gone.is_some_and(|id| ids.contains(&id)) {
            return DeleteResult::Gone;
        }
        DeleteResult::Deleted
    }
}

#[tokio::test]
async fn upgraded_welcome_survives_saves_and_is_never_fetched_or_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let now = crate::clock::now_ms();
    let welcome = at(now - 3 * 86_400_000);
    let recent = [at(now - 2 * 86_400_000), at(now - 4 * 86_400_000)];
    let old = at(now - 16 * 86_400_000);
    let saved = serde_json::json!({
        "watchedChannelId": "2", "mediaCleanupEnabled": true, "mediaWelcomeMessageId": welcome.to_string(),
    });
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let core = AppCore::load(path.clone()).unwrap();
    core.update_config(|config| config.show_author = !config.show_author)
        .await
        .unwrap();
    drop(core);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["mediaWelcomeMessageId"], welcome.to_string());
    let core = AppCore::load(path).unwrap();
    core.bot_status.write().await.connected = true;

    for present in [true, false] {
        let mut page: Vec<_> = recent
            .iter()
            .chain([&old])
            .map(|&id| Candidate { id, pinned: false })
            .collect();
        if present {
            page.push(Candidate {
                id: welcome,
                pinned: false,
            });
        }
        let discord = FakeDiscord {
            page,
            ..Default::default()
        };
        run_sweep(
            &core,
            &discord,
            ChannelKind::Media,
            &mut Scan::default(),
            None,
        )
        .await;
        assert_eq!(*discord.calls.lock().unwrap(), [recent.to_vec(), vec![old]]);
        assert_eq!(*discord.pin_lookups.lock().unwrap(), [old]);
        let status = core.bot_status.read().await;
        assert_eq!(status.cleanup.deleted, 3);
        assert!(status.alert("cleanup").is_none());
    }
}

#[tokio::test]
async fn bulk_for_recent_single_for_old_and_pinned_messages_never_sent() {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    *core.config.write().await = config();
    core.bot_status.write().await.connected = true;
    let now = crate::clock::now_ms();
    let ids = [2, 3, 5, 15, 16].map(|days| at(now - days * 86_400_000));
    let discord = FakeDiscord {
        page: ids
            .iter()
            .enumerate()
            .map(|(i, &id)| Candidate { id, pinned: i == 2 })
            .collect(),
        pinned_since_page: Some(ids[4]),
        ..Default::default()
    };
    run_sweep(
        &core,
        &discord,
        ChannelKind::Media,
        &mut Scan::default(),
        None,
    )
    .await;
    assert_eq!(
        *discord.calls.lock().unwrap(),
        vec![vec![ids[0], ids[1]], vec![ids[3]]]
    );
    let status = core.bot_status.read().await;
    assert_eq!(status.cleanup.deleted, 3);
    assert!(status.cleanup.last_at_ms.is_some());
    assert!(status.alerts.is_empty());
}

#[tokio::test]
async fn refused_and_missing_messages_do_not_block_later_pages_and_alert_clears() {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    *core.config.write().await = config();
    core.bot_status.write().await.connected = true;
    let now = crate::clock::now_ms() - 2 * 86_400_000;
    let ids = (0..101).map(|i| at(now - i)).collect::<Vec<_>>();
    let mut discord = FakeDiscord {
        page: ids
            .iter()
            .map(|&id| Candidate { id, pinned: false })
            .collect(),
        refused: Some(ids[0]),
        gone: Some(ids[1]),
        ..Default::default()
    };
    let mut scan = Scan::default();
    run_sweep(&core, &discord, ChannelKind::Media, &mut scan, None).await;
    {
        let status = core.bot_status.read().await;
        assert_eq!(
            (
                status.cleanup.deleted,
                status.cleanup.already_gone,
                status.cleanup.refused
            ),
            (99, 1, 1)
        );
        assert_eq!(status.alert("cleanup"), Some("cleanupDeleteFailed"));
        assert!(scan.before.is_none());
        let calls = discord.calls.lock().unwrap();
        assert_eq!(calls[0].len(), 100);
        assert_eq!(calls.last(), Some(&vec![ids[100]]));
    }
    discord.refused = None;
    discord.gone = None;
    run_sweep(&core, &discord, ChannelKind::Media, &mut scan, None).await;
    assert!(core.bot_status.read().await.alert("cleanup").is_none());
}

#[tokio::test]
async fn manual_request_cannot_follow_a_changed_channel() {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    *core.config.write().await = config();
    core.bot_status.write().await.connected = true;
    let discord = FakeDiscord::default();
    run_sweep(
        &core,
        &discord,
        ChannelKind::Media,
        &mut Scan::default(),
        Some(3),
    )
    .await;
    assert!(core.bot_status.read().await.cleanup.last_at_ms.is_none());
}

#[tokio::test]
async fn first_sweep_follows_connection_manual_sweep_keeps_the_five_minute_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    *core.config.write().await = config();
    let (connection, watch) = watch::channel(None);
    let (trigger, requests) = mpsc::channel(1);
    let worker_core = core.clone();
    let worker = tokio::spawn(async move {
        let discord = FakeDiscord::default();
        schedule(&worker_core, &discord, watch, requests).await;
    });
    let next_in = |low, high| {
        let core = core.clone();
        async move {
            tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    let next = core.bot_status.read().await.cleanup.next_at_ms;
                    if next.is_some_and(|at| {
                        (low..=high).contains(&at.saturating_sub(crate::clock::now_ms()))
                    }) {
                        break;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap()
        }
    };
    assert!(core.bot_status.read().await.cleanup.next_at_ms.is_none());
    core.bot_status.write().await.connected = true;
    connection.send_replace(Some(Instant::now()));
    next_in(28_000, 30_050).await;
    assert!(core.bot_status.read().await.cleanup.last_at_ms.is_none());
    // Simulate the connection having been established 30 seconds ago.
    connection.send_replace(Some(Instant::now() - FIRST_DELAY));
    next_in(298_000, 300_050).await;
    let first = core.bot_status.read().await.cleanup.last_at_ms;
    assert!(first.is_some());
    tokio::time::sleep(Duration::from_millis(5)).await;
    trigger.send((0, 2)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while core.bot_status.read().await.cleanup.last_at_ms == first {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    next_in(298_000, 300_050).await;
    core.bot_status.write().await.connected = false;
    connection.send_replace(None);
    tokio::time::timeout(Duration::from_secs(2), async {
        while core.bot_status.read().await.cleanup.next_at_ms.is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    core.bot_status.write().await.connected = true;
    connection.send_replace(Some(Instant::now()));
    next_in(28_000, 30_050).await;
    drop(connection);
    worker.await.unwrap();
}

#[tokio::test]
async fn read_failure_preserves_the_cursor_and_another_channels_alert() {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    *core.config.write().await = config();
    core.bot_status.write().await.connected = true;
    core.set_alert("formerCleanup", Some("cleanupDeleteFailed".into()))
        .await;
    let before = Some(at(crate::clock::now_ms()));
    let mut scan = Scan {
        rule: rule(&config(), ChannelKind::Media),
        before,
    };
    let mut discord = FakeDiscord {
        read_fails: true,
        ..Default::default()
    };
    run_sweep(&core, &discord, ChannelKind::Media, &mut scan, None).await;
    assert_eq!(scan.before, before);
    assert_eq!(
        core.bot_status.read().await.alert("cleanup"),
        Some("cleanupReadFailed")
    );
    discord.read_fails = false;
    run_sweep(&core, &discord, ChannelKind::Media, &mut scan, None).await;
    let status = core.bot_status.read().await;
    assert!(status.alert("cleanup").is_none());
    assert_eq!(status.alert("formerCleanup"), Some("cleanupDeleteFailed"));
}

#[tokio::test]
async fn the_running_poll_message_is_never_swept() {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    *core.config.write().await = config();
    core.bot_status.write().await.connected = true;
    let now = crate::clock::now_ms();
    let ids = [2, 3].map(|days| at(now - days * 86_400_000));
    let draft = crate::poll::Draft::new("Q".into(), vec!["A".into(), "B".into()], 30).unwrap();
    let poll = crate::poll::Snapshot::new("id".into(), &draft, now);
    let _stop = core.poll.activate(0, poll, 2, ids[0].get()).unwrap();
    let discord = FakeDiscord {
        page: ids.map(|id| Candidate { id, pinned: false }).to_vec(),
        ..Default::default()
    };
    run_sweep(
        &core,
        &discord,
        ChannelKind::Media,
        &mut Scan::default(),
        None,
    )
    .await;
    assert_eq!(*discord.calls.lock().unwrap(), vec![vec![ids[1]]]);
}
