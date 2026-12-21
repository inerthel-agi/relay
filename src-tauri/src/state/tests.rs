use super::*;

fn history_music_selection() -> MusicSelection {
    MusicSelection {
        owner_id: 42,
        owner_name: "Requester".into(),
        channel_id: 123,
        track: crate::youtube::YouTubeTrack {
            video_id: "dQw4w9WgXcQ".into(),
            title: "History track".into(),
            channel_title: "Artist".into(),
            thumbnail: String::new(),
            duration_seconds: 216,
        },
    }
}

#[tokio::test]
async fn youtube_history_replays_each_mode_without_duplicate_rows() {
    for mode in [
        MusicPlaybackMode::Preview,
        MusicPlaybackMode::Full,
        MusicPlaybackMode::Custom,
    ] {
        let directory = tempfile::tempdir().unwrap();
        let core = AppCore::load(directory.path().join("config.json")).unwrap();
        let mut events = core.relay_tx.subscribe();
        let result = if mode == MusicPlaybackMode::Custom {
            core.start_music_custom(history_music_selection(), 50, 95, 1, "1")
                .await
                .unwrap()
        } else {
            core.start_music(history_music_selection(), mode, 1, "1")
                .await
        };
        let crate::music::MusicStartResult::Started(original) = result else {
            panic!("not started")
        };
        let RelayEvent::MusicHistory(entry) = events.recv().await.unwrap() else {
            panic!("missing history update")
        };
        assert_eq!(entry.music, original);
        let serialized = serde_json::to_value(core.history.read().await.clone()).unwrap();
        assert_eq!(serialized[0]["music"]["videoId"], original.video_id);
        assert!(serialized[0].get("selection").is_none());
        core.stop_current_music().await;
        core.replay_music_history(&original.playback_id)
            .await
            .unwrap();
        let replay = core.current_music().await.unwrap();
        assert_ne!(replay.playback_id, original.playback_id);
        assert_eq!(replay.video_id, original.video_id);
        assert_eq!(replay.mode, mode);
        assert_eq!(replay.start_seconds, original.start_seconds);
        assert_eq!(replay.end_seconds, original.end_seconds);
        assert_eq!(replay.requested_by, original.requested_by);
        assert_eq!(core.history.read().await.len(), 1);
        // One replay can wait; a second must respect duplicate protection.
        core.replay_music_history(&original.playback_id)
            .await
            .unwrap();
        assert!(
            core.replay_music_history(&original.playback_id)
                .await
                .is_err()
        );
        assert_eq!(core.music.lock().await.pending_events().len(), 1);
        assert_eq!(core.history.read().await.len(), 1);
    }
}

#[tokio::test]
async fn youtube_history_records_queued_tracks_but_not_rejected_requests() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut selection = history_music_selection();
    core.start_music(selection.clone(), MusicPlaybackMode::Full, 1, "1")
        .await;
    selection.track.video_id = "abcdefghijk".into();
    assert!(matches!(
        core.start_music(selection.clone(), MusicPlaybackMode::Preview, 2, "2")
            .await,
        crate::music::MusicStartResult::Queued { .. }
    ));
    assert!(matches!(
        core.start_music(selection, MusicPlaybackMode::Full, 3, "3")
            .await,
        crate::music::MusicStartResult::DuplicatePending { .. }
    ));
    assert_eq!(core.history.read().await.len(), 2);
}

#[tokio::test]
async fn youtube_and_media_share_the_history_limit() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let crate::music::MusicStartResult::Started(original) = core
        .start_music(history_music_selection(), MusicPlaybackMode::Full, 1, "1")
        .await
    else {
        panic!("not started")
    };
    for index in 0..HISTORY_LIMIT {
        core.publish_media(media(MediaKind::Image, &format!("image-{index}")))
            .await;
    }
    assert_eq!(core.history.read().await.len(), HISTORY_LIMIT);
    assert!(
        core.replay_music_history(&original.playback_id)
            .await
            .is_err()
    );
    assert!(
        core.history
            .read()
            .await
            .iter()
            .all(|entry| entry.media().is_some())
    );
}

#[tokio::test]
async fn app_core_restores_persisted_interface_preferences() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let config = AppConfig {
        interface_preferences: InterfacePreferences {
            language: "ko".into(),
            theme: "light".into(),
            accent_rgb: [42, 84, 126],
            font_scale: 120,
            ..InterfacePreferences::default()
        },
        ..AppConfig::default()
    };
    ConfigStore::new(path.clone()).save(&config).unwrap();

    let core = AppCore::load(path).unwrap();

    assert_eq!(
        *core.interface_preferences.read().await,
        config.interface_preferences
    );
}

fn media(kind: MediaKind, message_id: &str) -> MediaEvent {
    MediaEvent {
        display_ticket: None,
        ends_at: None,
        kind,
        guild_tag: None,
        url: "https://cdn.discordapp.com/media".into(),
        proxy_url: "https://media.discordapp.net/media".into(),
        filename: "media.bin".into(),
        content_type: "application/octet-stream".into(),
        artwork_id: None,
        audio_id: None,
        cached_media_id: None,
        title: None,
        artist: None,
        text: None,
        author: crate::model::AuthorIdentity {
            username: "Moderator".into(),
            display_avatar_url: "https://cdn.discordapp.com/avatar.png".into(),
        },
        timestamp: 42,
        message_id: message_id.into(),
    }
}

fn sticker(message_id: &str) -> StickerEvent {
    StickerEvent {
        display_ticket: None,
        ends_at: None,
        id: format!("sticker-{message_id}"),
        name: "Test sticker".into(),
        format: "png".into(),
        url: "https://cdn.discordapp.com/stickers/test.png".into(),
        cached_media_id: None,
        author: crate::model::AuthorIdentity {
            username: "Moderator".into(),
            display_avatar_url: "https://cdn.discordapp.com/avatar.png".into(),
        },
        timestamp: 42,
        message_id: message_id.into(),
    }
}

#[tokio::test]
async fn moderates_allowed_media_and_rejects_disabled_types() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut events = core.relay_tx.subscribe();
    core.set_config(AppConfig {
        moderation_enabled: true,
        moderation_allow_videos: false,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let _ = events.recv().await.unwrap();

    core.submit_media(media(MediaKind::Image, "1")).await;
    core.submit_media(media(MediaKind::Video, "2")).await;
    assert_eq!(core.pending_media.read().await.len(), 1);
    assert!(events.try_recv().is_err());

    let id = core.pending_media.read().await[0].id;
    let (delivery, mut requests) = mpsc::unbounded_channel();
    core.set_media_delivery(delivery).await;
    let ready = tokio::spawn(async move {
        let request = requests.recv().await.unwrap();
        assert!(matches!(request.kind, MediaKind::Image));
        request.ready.send(()).unwrap();
    });
    assert!(core.approve_media(id).await);
    ready.await.unwrap();
    assert!(matches!(events.recv().await.unwrap(), RelayEvent::Media(_)));
    assert_eq!(core.history.read().await.len(), 1);
    assert!(!core.reject_media(id).await);
}

#[tokio::test]
async fn sensitive_media_never_reaches_history_or_relay() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();
    core.submit_analyzed_media(
        media(MediaKind::Image, "sensitive"),
        Some(PrivacyReport::sensitive("gps")),
    )
    .await;
    assert!(core.history.read().await.is_empty());
    assert!(core.pending_media.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn medium_privacy_risk_uses_existing_queue_before_publication() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        privacy_review_intermediate: true,
        moderation_enabled: false,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();

    core.submit_analyzed_media_with_text(
        media(MediaKind::Image, "medium-phone"),
        None,
        Some("Call 06 12 34 56 78"),
    )
    .await;

    let pending = core.pending_media.read().await;
    assert_eq!(pending.len(), 1);
    assert_eq!(
        pending[0].privacy_classification,
        Some(privacy::PrivacyClassification::Medium)
    );
    assert!(
        pending[0]
            .privacy_categories
            .contains(&privacy::PrivacyCategory::Phone)
    );
    assert!(core.history.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn custom_private_value_is_blocked_before_history_and_relay() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        privacy_custom_patterns: vec!["private-room-42".into()],
        moderation_enabled: false,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();

    core.submit_analyzed_media_with_text(
        media(MediaKind::Image, "custom-pattern"),
        None,
        Some("private room 42"),
    )
    .await;

    assert!(core.pending_media.read().await.is_empty());
    assert!(core.history.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn filter_words_block_without_scan_or_manual_moderation() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        moderation_enabled: false,
        privacy_scan_enabled: false,
        privacy_concepts: vec![privacy::ForbiddenConcept {
            canonical: "hitler".into(),
            aliases: Vec::new(),
            regexes: vec![r"\bsecret\b".into()],
        }],
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();

    core.submit_analyzed_media_with_text(
        media(MediaKind::Image, "filter-exact"),
        Some(PrivacyReport::safe()),
        Some("hitler"),
    )
    .await;
    core.submit_analyzed_media_with_text(
        media(MediaKind::Image, "filter-regex"),
        Some(PrivacyReport::safe()),
        Some("a SECRET message"),
    )
    .await;
    assert!(core.history.read().await.is_empty());
    assert!(core.pending_media.read().await.is_empty());
    assert!(events.try_recv().is_err());

    core.submit_analyzed_media_with_text(
        media(MediaKind::Image, "filter-safe"),
        None,
        Some("public monument"),
    )
    .await;
    assert_eq!(core.history.read().await.len(), 1);
    assert!(matches!(events.recv().await.unwrap(), RelayEvent::Media(_)));
}

#[tokio::test]
async fn exempt_role_publishes_filter_word_media_and_notifications_but_not_gps() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let role_id = "123456789012345678".to_owned();
    core.set_config(AppConfig {
        moderation_enabled: false,
        privacy_scan_enabled: false,
        privacy_concepts: vec![privacy::ForbiddenConcept {
            canonical: "hitler".into(),
            aliases: Vec::new(),
            regexes: vec![r"\bsecret\b".into()],
        }],
        privacy_filter_exempt_role_ids: vec![role_id.clone()],
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();

    core.submit_analyzed_media_with_text_and_roles(
        media(MediaKind::Image, "exempt-media"),
        Some(PrivacyReport::sensitive("forbidden_concept")),
        Some("hitler"),
        std::slice::from_ref(&role_id),
    )
    .await;
    assert_eq!(core.history.read().await.len(), 1);
    let RelayEvent::Media(first) = events.recv().await.unwrap() else {
        panic!("expected the exempt image")
    };
    assert_eq!(first.message_id, "exempt-media");

    core.submit_analyzed_media_with_text_and_roles(
        media(MediaKind::Image, "exempt-regex"),
        Some(PrivacyReport::sensitive("forbidden_regex")),
        Some("secret"),
        std::slice::from_ref(&role_id),
    )
    .await;
    assert_eq!(core.history.read().await.len(), 2);
    // No output claims the first image in this test, so Relay withdraws it before the second.
    assert!(
        matches!(events.recv().await.unwrap(), RelayEvent::MediaExpired(id) if Some(id) == first.display_ticket)
    );
    assert!(
        matches!(events.recv().await.unwrap(), RelayEvent::Media(item) if item.message_id == "exempt-regex")
    );

    assert!(
        core.publish_notification_card_if_allowed_with_roles(
            "exempt-notification".into(),
            "hitler".into(),
            crate::model::AuthorIdentity {
                username: "Moderator".into(),
                display_avatar_url: String::new(),
            },
            None,
            42,
            vec![VisualSegment {
                kind: "text".into(),
                value: "hitler".into(),
                url: None,
                animated: false,
            }],
            std::slice::from_ref(&role_id),
        )
        .await
    );
    assert!(matches!(
        events.recv().await.unwrap(),
        RelayEvent::Notification(_)
    ));

    core.update_config(|config| config.privacy_scan_enabled = true)
        .await
        .unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        RelayEvent::Config(_)
    ));
    core.submit_analyzed_media_with_text_and_roles(
        media(MediaKind::Image, "exempt-gps"),
        Some(PrivacyReport::sensitive("gps")),
        None,
        std::slice::from_ref(&role_id),
    )
    .await;
    assert_eq!(core.history.read().await.len(), 2);
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn pending_role_scope_is_kept_per_moderation_item() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let role_id = "123456789012345678".to_owned();
    core.set_config(AppConfig {
        moderation_enabled: true,
        privacy_scan_enabled: false,
        privacy_concepts: vec![privacy::ForbiddenConcept {
            canonical: "hitler".into(),
            aliases: Vec::new(),
            regexes: Vec::new(),
        }],
        privacy_filter_exempt_role_ids: vec![role_id.clone()],
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let roles = std::slice::from_ref(&role_id);
    core.submit_analyzed_media_with_text_and_roles(
        media(MediaKind::Image, "shared-message"),
        None,
        Some("hitler"),
        roles,
    )
    .await;
    core.submit_analyzed_media_with_text_and_roles(
        media(MediaKind::Image, "shared-message"),
        None,
        Some("hitler"),
        roles,
    )
    .await;
    let ids = core
        .pending_media
        .read()
        .await
        .iter()
        .map(|item| item.id)
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert!(core.approve_media(ids[0]).await);
    assert!(core.approve_media(ids[1]).await);
    assert_eq!(core.history.read().await.len(), 2);
}

#[tokio::test]
async fn state_gate_rechecks_text_before_publication() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        privacy_concepts: vec![privacy::ForbiddenConcept {
            canonical: "hitler".into(),
            aliases: Vec::new(),
            regexes: Vec::new(),
        }],
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut media = media(MediaKind::Image, "concept");
    media.text = Some("h1tl3r".into());
    let mut events = core.relay_tx.subscribe();
    core.submit_analyzed_media(media, Some(PrivacyReport::safe()))
        .await;
    assert!(core.history.read().await.is_empty());
    assert!(core.pending_media.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn state_gate_uses_full_discord_text_beyond_caption_limit() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        privacy_concepts: vec![privacy::ForbiddenConcept {
            canonical: "hitler".into(),
            aliases: Vec::new(),
            regexes: Vec::new(),
        }],
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut event = media(MediaKind::Image, "concept-after-caption");
    event.text = Some("a".repeat(180));
    let full_text = format!("{} h1tl3r", "a".repeat(180));
    let mut events = core.relay_tx.subscribe();
    core.submit_analyzed_media_with_text(event, Some(PrivacyReport::safe()), Some(&full_text))
        .await;
    assert!(core.history.read().await.is_empty());
    assert!(core.pending_media.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn state_gate_scans_untrusted_media_fields_for_concepts() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        privacy_concepts: vec![privacy::ForbiddenConcept {
            canonical: "hitler".into(),
            aliases: Vec::new(),
            regexes: Vec::new(),
        }],
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut filename_media = media(MediaKind::Image, "filename-concept");
    filename_media.filename = "h1tl3r.png".into();
    let mut title_media = media(MediaKind::Image, "title-concept");
    title_media.title = Some("h1tl3r".into());
    core.submit_analyzed_media(filename_media, Some(PrivacyReport::safe()))
        .await;
    core.submit_analyzed_media(title_media, Some(PrivacyReport::safe()))
        .await;
    core.submit_sticker(
        StickerEvent {
            name: "h1tl3r".into(),
            ..sticker("sticker-concept")
        },
        None,
        None,
        Some(PrivacyReport::safe()),
    )
    .await;
    assert!(core.history.read().await.is_empty());
    assert!(core.pending_media.read().await.is_empty());
}

#[tokio::test]
async fn approval_rechecks_sensitive_pending_entries() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut pending_media = media(MediaKind::Image, "pending-sensitive");
    pending_media.content_type = "image/png".into();
    core.pending_media.write().await.push_back(PendingMedia {
        ai_advice: None,
        id: 99,
        media: pending_media,
        sticker: None,
        sticker_bytes: Some(Arc::new(crate::privacy::tests::jpeg_with_gps_metadata())),
        privacy_classification: Some(privacy::PrivacyClassification::Sensitive),
        privacy_categories: vec![privacy::PrivacyCategory::GpsLocation],
        privacy_reason: Some("gps".into()),
        hold_reason: None,
        release_at: None,
        author_id: None,
        channel_id: None,
        queued_at: 0,
    });
    let mut events = core.relay_tx.subscribe();
    assert!(!core.approve_media(99).await);
    assert!(core.history.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn approval_rechecks_cached_audio_artwork_before_publication() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    core.cache_artwork(
        "audio-artwork".into(),
        EmbeddedArtwork {
            content_type: "image/jpeg".into(),
            bytes: crate::privacy::tests::jpeg_with_gps_metadata(),
        },
    )
    .await;
    let mut event = media(MediaKind::Audio, "pending-audio-artwork");
    event.artwork_id = Some("audio-artwork".into());
    core.pending_media.write().await.push_back(PendingMedia {
        ai_advice: None,
        id: 100,
        media: event,
        sticker: None,
        sticker_bytes: None,
        privacy_classification: Some(privacy::PrivacyClassification::Medium),
        privacy_categories: vec![privacy::PrivacyCategory::Ocr],
        privacy_reason: Some("ocr_text".into()),
        hold_reason: None,
        release_at: None,
        author_id: None,
        channel_id: None,
        queued_at: 0,
    });
    let mut events = core.relay_tx.subscribe();

    assert!(!core.approve_media(100).await);
    assert!(core.history.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn suspicious_media_uses_review_queue_even_when_manual_moderation_is_off() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        moderation_enabled: false,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();
    core.submit_analyzed_media(
        media(MediaKind::Image, "suspicious"),
        Some(PrivacyReport::suspicious("privacy_signal")),
    )
    .await;
    assert_eq!(core.pending_media.read().await.len(), 1);
    assert!(core.history.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn sensitive_sticker_never_reaches_cache_or_relay() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();
    core.submit_sticker(
        sticker("sensitive"),
        Some("h1tl3r"),
        Some(vec![1, 2, 3]),
        Some(PrivacyReport::sensitive("forbidden_concept")),
    )
    .await;
    assert!(core.pending_media.read().await.is_empty());
    assert!(core.cached_media.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn sticker_scan_review_uses_the_existing_queue() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        moderation_enabled: false,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();
    core.submit_sticker(
        sticker("review"),
        Some("safe caption"),
        Some(vec![1, 2, 3]),
        Some(PrivacyReport::suspicious("scan_incomplete")),
    )
    .await;
    let pending = core.pending_media.read().await;
    assert_eq!(pending.len(), 1);
    assert!(pending[0].sticker.is_some());
    assert!(pending[0].sticker_bytes.is_some());
    assert!(core.cached_media.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn privacy_review_pending_survives_manual_moderation_disable() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        moderation_enabled: true,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    core.submit_analyzed_media(
        media(MediaKind::Image, "privacy-review"),
        Some(PrivacyReport::suspicious("scan_incomplete")),
    )
    .await;
    assert_eq!(core.pending_media.read().await.len(), 1);
    core.update_config(|config| config.moderation_enabled = false)
        .await
        .unwrap();
    assert_eq!(core.pending_media.read().await.len(), 1);
}

#[tokio::test]
async fn replay_blocks_sensitive_media_when_filter_words_are_enabled() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: false,
        privacy_concepts: vec![privacy::ForbiddenConcept {
            canonical: "hitler".into(),
            aliases: Vec::new(),
            regexes: Vec::new(),
        }],
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut event = media(MediaKind::Video, "replay-sensitive");
    event.text = Some("h1tl3r".into());
    let mut events = core.relay_tx.subscribe();
    assert!(core.replay_media_event(event).await.is_err());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn replay_keeps_the_privacy_off_bypass() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut event = media(MediaKind::Video, "replay-disabled");
    event.text = Some("h1tl3r".into());
    let mut events = core.relay_tx.subscribe();
    core.replay_media_event(event).await.unwrap();
    assert!(matches!(events.recv().await.unwrap(), RelayEvent::Media(_)));
}

#[tokio::test]
async fn stale_safe_report_enters_the_current_privacy_policy() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let old_config = core.config.read().await.clone();
    let report = privacy::classify_text(Some("landscape"), &old_config);
    core.update_config(|config| config.privacy_similarity_boost = 3)
        .await
        .unwrap();
    core.submit_analyzed_media(media(MediaKind::Image, "stale-safe"), Some(report))
        .await;
    let pending = core.pending_media.read().await;
    assert_eq!(pending.len(), 1);
    assert_eq!(
        pending[0].privacy_reason.as_deref(),
        Some("scan_config_changed")
    );
}

#[tokio::test]
async fn disabled_privacy_scan_preserves_existing_immediate_flow() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: false,
        privacy_concepts: Vec::new(),
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();
    core.submit_analyzed_media(
        media(MediaKind::Image, "disabled"),
        Some(PrivacyReport::sensitive("forbidden_concept")),
    )
    .await;
    assert_eq!(core.history.read().await.len(), 1);
    assert!(matches!(events.recv().await.unwrap(), RelayEvent::Media(_)));
}

#[tokio::test]
async fn broadcasts_notifications_without_touching_the_audio_cache() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut events = core.relay_tx.subscribe();

    core.publish_notification_card(
        "123456789012345678".into(),
        "test".into(),
        crate::model::AuthorIdentity {
            username: "Silent tester".into(),
            display_avatar_url: "https://cdn.discordapp.com/avatar.png".into(),
        },
        Some(crate::model::GuildTagIdentity {
            name: "RE".into(),
            badge_url: None,
        }),
        42,
        vec![VisualSegment {
            kind: "text".into(),
            value: "test".into(),
            url: None,
            animated: false,
        }],
    )
    .await;

    let RelayEvent::Notification(event) = events.recv().await.unwrap() else {
        panic!("expected a notification relay event");
    };
    assert_eq!(event.text, "test");
    assert_eq!(event.guild_tag.unwrap().name, "RE");
    assert_eq!(event.segments.len(), 1);
}

#[tokio::test]
async fn notification_privacy_gate_blocks_filter_concepts_and_holds_medium_risk() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: false,
        privacy_concepts: vec![privacy::ForbiddenConcept {
            canonical: "hitler".into(),
            aliases: Vec::new(),
            regexes: Vec::new(),
        }],
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();
    let author = crate::model::AuthorIdentity {
        username: "Notification tester".into(),
        display_avatar_url: "https://cdn.discordapp.com/avatar.png".into(),
    };
    let blocked_concept = core
        .publish_notification_card_if_allowed(
            "notification-concept".into(),
            "sticker h1tl3r".into(),
            author.clone(),
            None,
            42,
            Vec::new(),
        )
        .await;
    assert!(!blocked_concept);
    let blocked_segment_concept = core
        .publish_notification_card_if_allowed(
            "notification-segment-concept".into(),
            "safe text".into(),
            author.clone(),
            None,
            42,
            vec![VisualSegment {
                kind: "text".into(),
                value: "h1tl3r".into(),
                url: None,
                animated: false,
            }],
        )
        .await;
    assert!(!blocked_segment_concept);
    assert!(events.try_recv().is_err());
    let blocked_cross_field_concept = core
        .publish_notification_card_if_allowed(
            "notification-cross-field-concept".into(),
            "hi".into(),
            author.clone(),
            None,
            42,
            vec![VisualSegment {
                kind: "sticker".into(),
                value: "tler".into(),
                url: None,
                animated: false,
            }],
        )
        .await;
    assert!(!blocked_cross_field_concept);
    assert!(events.try_recv().is_err());
    let blocked_cross_segment_concept = core
        .publish_notification_card_if_allowed(
            "notification-cross-segment-concept".into(),
            "safe".into(),
            author.clone(),
            None,
            42,
            vec![
                VisualSegment {
                    kind: "text".into(),
                    value: "hi".into(),
                    url: None,
                    animated: false,
                },
                VisualSegment {
                    kind: "text".into(),
                    value: "tler".into(),
                    url: None,
                    animated: false,
                },
            ],
        )
        .await;
    assert!(!blocked_cross_segment_concept);
    assert!(events.try_recv().is_err());
    let unrelated_split = core
        .publish_notification_card_if_allowed(
            "notification-unrelated-split".into(),
            "safe".into(),
            author.clone(),
            None,
            42,
            vec![VisualSegment {
                kind: "text".into(),
                value: "hello world".into(),
                url: None,
                animated: false,
            }],
        )
        .await;
    assert!(unrelated_split);
    assert!(matches!(events.try_recv(), Ok(RelayEvent::Notification(_))));
    core.update_config(|config| {
        config.privacy_scan_enabled = true;
        config.privacy_review_intermediate = true;
    })
    .await
    .unwrap();
    let held_for_review = core
        .publish_notification_card_if_allowed(
            "notification-medium".into(),
            "call 06 12 34 56 78".into(),
            author.clone(),
            None,
            42,
            Vec::new(),
        )
        .await;
    assert!(!held_for_review);

    core.update_config(|config| config.privacy_review_intermediate = false)
        .await
        .unwrap();
    let allowed_medium = core
        .publish_notification_card_if_allowed(
            "notification-medium-allowed".into(),
            "call 06 12 34 56 78".into(),
            author,
            None,
            42,
            Vec::new(),
        )
        .await;
    assert!(allowed_medium);
}

#[tokio::test]
async fn claims_delayed_embeds_only_once() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    // Looking does not claim: a failed download leaves the GIF to the embed update.
    assert!(!core.embed_claimed("message-embed-0").await);
    assert!(!core.embed_claimed("message-embed-0").await);
    assert!(core.claim_embed("message-embed-0".into()).await);
    assert!(core.embed_claimed("message-embed-0").await);
    assert!(!core.claim_embed("message-embed-0".into()).await);
}

#[tokio::test]
async fn explicit_stage_tickets_keep_delayed_text_ahead_of_newer_ready_media() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut events = core.relay_tx.subscribe();

    let video_ticket = core
        .register_stage_output(21_590, "100", 200, StageLane::Media)
        .await;
    let mut video = media(MediaKind::Video, "video");
    video.timestamp = 21_590;
    core.complete_media(video_ticket, video).await;
    assert!(
        matches!(events.recv().await.unwrap(), RelayEvent::Media(event) if event.message_id == "video")
    );
    core.stage_scheduler.stage_state(true, false, false).await;

    let text_ticket = core
        .register_stage_output(22_000, "101", 0, StageLane::Notification)
        .await;
    let image_ticket = core
        .register_stage_output(22_010, "102", 200, StageLane::Media)
        .await;
    let mut image = media(MediaKind::Image, "image");
    image.timestamp = 22_010;
    core.complete_media(image_ticket, image).await;
    core.complete_notification(
        text_ticket,
        NotificationEvent {
            game_troll_receipt: false,
            reply: None,
            id: "text".into(),
            text: "older text".into(),
            author: crate::model::AuthorIdentity {
                username: "tester".into(),
                display_avatar_url: String::new(),
            },
            guild_tag: None,
            timestamp: 22_000,
            segments: Vec::new(),
        },
    )
    .await;

    core.stage_scheduler.stage_state(false, false, false).await;
    assert!(
        matches!(events.recv().await.unwrap(), RelayEvent::Notification(event) if event.id == "text")
    );
    core.stage_scheduler.stage_state(false, false, true).await;
    core.stage_scheduler.stage_state(false, false, false).await;
    assert!(
        matches!(events.recv().await.unwrap(), RelayEvent::Media(event) if event.message_id == "image")
    );
}

#[tokio::test]
async fn a_held_text_withdraws_the_ready_media_of_its_message() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        privacy_review_intermediate: true,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let mut events = core.relay_tx.subscribe();
    let text_ticket = core
        .register_stage_output(42, "500", 0, StageLane::Notification)
        .await;
    let image_ticket = core
        .register_stage_output(42, "500", 200, StageLane::Media)
        .await;
    // The image passed its own checks first and waits behind its text.
    core.complete_media(image_ticket, media(MediaKind::Image, "500"))
        .await;
    assert!(events.try_recv().is_err());

    // The text holds for review (a phone number): the image must not show alone.
    assert!(
        !core
            .publish_notification_card_if_allowed_with_ticket_and_roles(
                text_ticket,
                "500".into(),
                "Call 06 12 34 56 78".into(),
                crate::model::AuthorIdentity {
                    username: "Member".into(),
                    display_avatar_url: String::new(),
                },
                None,
                42,
                Vec::new(),
                &[],
            )
            .await
    );
    assert_eq!(core.pending_texts.read().await.len(), 1);
    tokio::task::yield_now().await;
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(event, RelayEvent::Media(_)),
            "the held message's image reached the outputs"
        );
    }
    assert!(core.stage_scheduler.queue_snapshot().await.is_empty());
}

fn verdict(hold: Option<&'static str>, trusted: bool) -> crate::moderation::MessageVerdict {
    crate::moderation::MessageVerdict {
        hold,
        trusted,
        author_id: "123456789012345678".into(),
        channel_id: "223456789012345678".into(),
        ..crate::moderation::MessageVerdict::default()
    }
}

#[tokio::test]
async fn gate_holds_wait_in_the_queue_with_their_reason_and_author() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.remember_moderation_verdict("held", verdict(Some("new_account"), false));
    core.submit_media(media(MediaKind::Image, "held")).await;
    let pending = core.pending_media.read().await.clone();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].hold_reason.as_deref(), Some("new_account"));
    assert_eq!(pending[0].author_id.as_deref(), Some("123456789012345678"));
    assert!(core.history.read().await.is_empty());
    // A hold survives turning manual review off, like privacy reviews.
    core.set_config(AppConfig::default()).await.unwrap();
    assert_eq!(core.pending_media.read().await.len(), 1);
    let (entries, summary) = core.moderation_entries();
    assert_eq!(summary.held, 1);
    assert_eq!(entries[0].reason, "new_account");
}

#[tokio::test]
async fn trusted_members_skip_manual_review() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        moderation_enabled: true,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    core.remember_moderation_verdict("trusted", verdict(None, true));
    core.submit_media(media(MediaKind::Image, "trusted")).await;
    assert!(core.pending_media.read().await.is_empty());
    assert_eq!(core.history.read().await.len(), 1);
}

/// Staff and trusted roles share the same verdict: `trusted`.
fn staff_verdict(hold: Option<&'static str>) -> crate::moderation::MessageVerdict {
    verdict(hold, true)
}

async fn reviewing_core(directory: &tempfile::TempDir) -> std::sync::Arc<AppCore> {
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        moderation_enabled: true,
        privacy_auto_delete_blocked_messages: false,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    core
}

#[tokio::test]
async fn staff_media_with_a_privacy_review_is_published_not_queued() {
    let directory = tempfile::tempdir().unwrap();
    let core = reviewing_core(&directory).await;
    core.remember_moderation_verdict("staff", staff_verdict(None));
    core.submit_analyzed_media(
        media(MediaKind::Image, "staff"),
        Some(PrivacyReport::suspicious("scan_incomplete")),
    )
    .await;
    core.submit_sticker(
        sticker("staff"),
        Some("safe caption"),
        Some(vec![1, 2, 3]),
        Some(PrivacyReport::suspicious("scan_incomplete")),
    )
    .await;
    assert!(core.pending_media.read().await.is_empty());
    assert_eq!(core.history.read().await.len(), 1);
    // A published sticker caches its bytes for the outputs.
    assert_eq!(core.cached_media.read().await.len(), 1);
}

#[tokio::test]
async fn only_untrusted_media_with_a_privacy_review_waits() {
    let directory = tempfile::tempdir().unwrap();
    let core = reviewing_core(&directory).await;
    core.remember_moderation_verdict("member", verdict(None, false));
    core.submit_analyzed_media(
        media(MediaKind::Image, "member"),
        Some(PrivacyReport::suspicious("scan_incomplete")),
    )
    .await;
    assert_eq!(core.pending_media.read().await.len(), 1);
    assert!(core.history.read().await.is_empty());
}

#[tokio::test]
async fn staff_media_with_personal_data_is_still_blocked() {
    let directory = tempfile::tempdir().unwrap();
    let core = reviewing_core(&directory).await;
    let mut events = core.relay_tx.subscribe();
    core.remember_moderation_verdict("staff", staff_verdict(None));
    core.submit_analyzed_media(
        media(MediaKind::Image, "staff"),
        Some(PrivacyReport::sensitive("forbidden_concept")),
    )
    .await;
    assert!(core.pending_media.read().await.is_empty());
    assert!(core.history.read().await.is_empty());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn a_hold_on_a_staff_message_does_not_queue_its_media() {
    let directory = tempfile::tempdir().unwrap();
    let core = reviewing_core(&directory).await;
    core.remember_moderation_verdict("staff", staff_verdict(None));
    core.hold_message_for_review("staff", crate::voice_scan::HOLD_UNCHECKED);
    core.submit_analyzed_media(media(MediaKind::Audio, "staff"), None)
        .await;
    assert!(core.pending_media.read().await.is_empty());
    assert_eq!(core.history.read().await.len(), 1);
}

#[tokio::test]
async fn a_staff_text_that_would_be_held_is_shown() {
    let directory = tempfile::tempdir().unwrap();
    let core = reviewing_core(&directory).await;
    let publish = |id: &'static str| {
        let core = &core;
        async move {
            let ticket = core
                .register_stage_output(42, id, 0, StageLane::Notification)
                .await;
            core.publish_notification_card_if_allowed_with_ticket_and_roles(
                ticket,
                id.into(),
                "Call 06 12 34 56 78".into(),
                crate::model::AuthorIdentity {
                    username: "Moderator".into(),
                    display_avatar_url: String::new(),
                },
                None,
                42,
                Vec::new(),
                &[],
            )
            .await
        }
    };
    // A privacy review of the text, with and without the text review queue.
    core.remember_moderation_verdict("review", staff_verdict(None));
    assert!(publish("review").await);
    core.update_config(|config| config.moderation.review_text = false)
        .await
        .unwrap();
    core.remember_moderation_verdict("ignored", staff_verdict(None));
    assert!(publish("ignored").await);
    // A hold set on the verdict.
    core.remember_moderation_verdict("held", staff_verdict(Some("ai_flagged")));
    assert!(publish("held").await);
    assert!(core.pending_texts.read().await.is_empty());
    // The same text from an ordinary member is still not shown.
    core.remember_moderation_verdict("member", verdict(None, false));
    assert!(!publish("member").await);
}

#[tokio::test]
async fn unchecked_types_can_pass_instead_of_being_dropped() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut config = AppConfig {
        moderation_enabled: true,
        moderation_allow_images: false,
        ..AppConfig::default()
    };
    core.set_config(config.clone()).await.unwrap();
    core.submit_media(media(MediaKind::Image, "dropped")).await;
    assert!(core.history.read().await.is_empty());
    config.moderation.review_only_selected = true;
    core.set_config(config).await.unwrap();
    core.submit_media(media(MediaKind::Image, "shown")).await;
    assert!(core.pending_media.read().await.is_empty());
    assert_eq!(core.history.read().await.len(), 1);
}

#[tokio::test]
async fn safety_delay_publishes_unless_rejected_and_expiry_cleans_the_queue() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut config = AppConfig::default();
    config.moderation.safety_delay_seconds = 5;
    core.set_config(config.clone()).await.unwrap();
    core.submit_media(media(MediaKind::Image, "delayed")).await;
    {
        let mut pending = core.pending_media.write().await;
        assert_eq!(pending[0].hold_reason.as_deref(), Some("safety_delay"));
        assert!(pending[0].release_at.is_some());
        pending[0].release_at = Some(1);
    }
    core.moderation_tick().await;
    assert!(core.pending_media.read().await.is_empty());
    assert_eq!(core.history.read().await.len(), 1);

    config.moderation.safety_delay_seconds = 0;
    config.moderation.pending_expiry_minutes = 1;
    core.set_config(config).await.unwrap();
    core.remember_moderation_verdict("old", verdict(Some("raid"), false));
    core.submit_media(media(MediaKind::Image, "old")).await;
    core.pending_media.write().await[0].queued_at = 1;
    core.moderation_tick().await;
    assert!(core.pending_media.read().await.is_empty());
    assert!(
        core.moderation_entries()
            .0
            .iter()
            .any(|entry| entry.reason == "expired")
    );
}

async fn hold_text_for(core: &AppCore, id: &str) {
    let ticket = core
        .register_stage_output(42, id, 0, StageLane::Notification)
        .await;
    let published = core
        .publish_notification_card_if_allowed_with_ticket_and_roles(
            ticket,
            id.into(),
            format!("message {id}"),
            crate::model::AuthorIdentity {
                username: "Viewer".into(),
                display_avatar_url: String::new(),
            },
            None,
            42,
            vec![],
            &[],
        )
        .await;
    assert!(!published);
}

#[tokio::test]
async fn ai_advice_annotates_held_texts_without_publishing_or_releasing_them() {
    use crate::ai::advice::{AiAdvice, AiCategory, AiVerdict};
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut events = core.relay_tx.subscribe();
    core.remember_moderation_verdict("new", verdict(Some("new_account"), false));
    core.remember_moderation_verdict("staff", verdict(Some("raid"), true));
    hold_text_for(&core, "new").await;
    let ticket = core
        .register_stage_output(42, "staff", 0, StageLane::Notification)
        .await;
    assert!(
        core.publish_notification_card_if_allowed_with_ticket_and_roles(
            ticket,
            "staff".into(),
            "message staff".into(),
            crate::model::AuthorIdentity {
                username: "Moderator".into(),
                display_avatar_url: String::new(),
            },
            None,
            42,
            vec![],
            &[],
        )
        .await
    );

    // A trusted member's text is shown, never held: only the other one is handed out, once.
    let taken = core.take_texts_for_advice().await;
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].1, "message new");
    assert!(core.take_texts_for_advice().await.is_empty());
    let held = core.pending_texts.read().await.clone();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].ai_advice, Some(AiAdvice::Pending));
    while events.try_recv().is_ok() {}

    // A "nothing spotted" advice changes nothing: the message still waits.
    core.set_text_advice(
        taken[0].0,
        AiAdvice::Done {
            verdict: AiVerdict::NoIssueSeen,
            categories: vec![],
            reason: String::new(),
        },
    )
    .await;
    assert_eq!(core.pending_texts.read().await.len(), 1);
    assert!(events.try_recv().is_err());
    // A "clear problem" advice does not reject it either.
    core.set_text_advice(
        taken[0].0,
        AiAdvice::Done {
            verdict: AiVerdict::ClearProblem,
            categories: vec![AiCategory::Threat],
            reason: "Menace.".into(),
        },
    )
    .await;
    assert_eq!(core.pending_texts.read().await.len(), 1);

    // Advice for an item already decided is dropped.
    assert!(core.reject_text(taken[0].0).await.is_some());
    core.set_text_advice(taken[0].0, AiAdvice::Pending).await;
    assert!(core.pending_texts.read().await.is_empty());
}

#[tokio::test]
async fn the_advice_tick_does_nothing_while_the_feature_is_off_or_unconfigured() {
    let directory = tempfile::tempdir().unwrap();
    let core = std::sync::Arc::new(AppCore::load(directory.path().join("config.json")).unwrap());
    core.remember_moderation_verdict("held", verdict(Some("new_account"), false));
    hold_text_for(&core, "held").await;
    let mut config = AppConfig::default();
    config.ai.provider = Some(crate::ai::AiProvider::Anthropic);
    core.set_config(config.clone()).await.unwrap();
    crate::ai::advice::advise_held_texts(&core).await;
    assert_eq!(core.pending_texts.read().await[0].ai_advice, None);
    config.ai.provider = None;
    config.ai.message_advice = true;
    core.set_config(config).await.unwrap();
    crate::ai::advice::advise_held_texts(&core).await;
    assert_eq!(core.pending_texts.read().await[0].ai_advice, None);
}

#[tokio::test]
async fn flagged_notifications_wait_for_review_instead_of_disappearing() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        privacy_scan_enabled: true,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    let text = "Contact: someone@example.com, +33 6 12 34 56 78".to_owned();
    let ticket = core
        .register_stage_output(42, "flagged", 0, StageLane::Notification)
        .await;
    let published = core
        .publish_notification_card_if_allowed_with_ticket_and_roles(
            ticket,
            "flagged".into(),
            text.clone(),
            crate::model::AuthorIdentity {
                username: "Viewer".into(),
                display_avatar_url: String::new(),
            },
            None,
            42,
            vec![],
            &[],
        )
        .await;
    assert!(!published);
    let held = core.pending_texts.read().await.clone();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].text, text);
    let id = held[0].id;
    assert!(core.reject_text(id).await.is_some());
    assert!(core.pending_texts.read().await.is_empty());
}

#[tokio::test]
async fn ai_advice_on_a_held_media_never_publishes_rejects_or_releases_it() {
    use crate::ai::advice::{AiAdvice, AiVerdict};
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut events = core.relay_tx.subscribe();
    core.remember_moderation_verdict("held", verdict(Some("new_account"), false));
    core.submit_media(media(MediaKind::Video, "held")).await;
    let id = core.pending_media.read().await[0].id;

    let (taken, bytes) = core.media_for_advice(id).await.unwrap();
    assert_eq!(taken.message_id, "held");
    assert!(bytes.is_none());
    assert_eq!(
        core.pending_media.read().await[0].ai_advice,
        Some(AiAdvice::Pending)
    );
    assert!(core.media_for_advice(id + 100).await.is_none());

    core.set_media_advice(
        id,
        AiAdvice::Done {
            verdict: AiVerdict::NoIssueSeen,
            categories: vec![],
            reason: String::new(),
        },
    )
    .await;
    let pending = core.pending_media.read().await.clone();
    assert_eq!(pending.len(), 1);
    assert!(matches!(pending[0].ai_advice, Some(AiAdvice::Done { .. })));
    assert!(core.history.read().await.is_empty());
    assert!(events.try_recv().is_err());

    // Advice for an item already decided is dropped.
    assert!(core.reject_media(id).await);
    core.set_media_advice(id, AiAdvice::Pending).await;
    assert!(core.pending_media.read().await.is_empty());
}

#[tokio::test]
async fn asking_about_a_video_says_it_is_not_analysed_without_sending_anything() {
    use crate::ai::advice::{AiAdvice, NotSentCause};
    let directory = tempfile::tempdir().unwrap();
    let core = std::sync::Arc::new(AppCore::load(directory.path().join("config.json")).unwrap());
    let mut config = AppConfig::default();
    config.ai.provider = Some(crate::ai::AiProvider::OpenAi);
    core.set_config(config).await.unwrap();
    core.remember_moderation_verdict("clip", verdict(Some("new_account"), false));
    core.submit_media(media(MediaKind::Video, "clip")).await;
    let id = core.pending_media.read().await[0].id;
    let advice = crate::ai::advice::advise_media(&core, id).await;
    assert_eq!(
        advice,
        Some(AiAdvice::NotSent {
            cause: NotSentCause::NotAnImage
        })
    );
    assert_eq!(core.pending_media.read().await[0].ai_advice, advice);
    // An unknown or already decided item gets nothing.
    assert_eq!(crate::ai::advice::advise_media(&core, id + 1).await, None);
}

async fn post_text(core: &AppCore, id: &str, text: &str) -> bool {
    let ticket = core
        .register_stage_output(42, id, 0, StageLane::Notification)
        .await;
    core.publish_notification_card_if_allowed_with_ticket_and_roles(
        ticket,
        id.into(),
        text.into(),
        crate::model::AuthorIdentity {
            username: "Viewer".into(),
            display_avatar_url: String::new(),
        },
        None,
        42,
        vec![],
        &[],
    )
    .await
}

#[tokio::test]
async fn the_ai_watch_only_holds_publishable_member_messages_and_failures_publish() {
    use crate::ai::advice::{AiAdvice, AiVerdict};
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    {
        let mut config = core.config.write().await;
        config.ai.provider = Some(crate::ai::AiProvider::Anthropic);
        config.ai.watch_messages = true;
    }
    let clear = AiAdvice::Done {
        verdict: AiVerdict::ClearProblem,
        categories: Vec::new(),
        reason: "Menace directe.".into(),
    };
    core.ai_watch_stub.lock().unwrap().answer = Some(clear.clone());
    core.remember_moderation_verdict("member", verdict(None, false));
    core.remember_moderation_verdict("staff", verdict(None, true));
    core.remember_moderation_verdict("held", verdict(Some("new_account"), false));

    assert!(!post_text(&core, "member", "je vais te trouver").await);
    assert!(post_text(&core, "staff", "je vais te trouver").await);
    assert!(!post_text(&core, "held", "déjà retenu").await);
    // Staff and an already held message never reach the AI.
    assert_eq!(
        core.ai_watch_stub.lock().unwrap().sent[0].0.as_deref(),
        Some("123456789012345678")
    );
    assert_eq!(core.ai_watch_stub.lock().unwrap().sent.len(), 1);

    let held = core.pending_texts.read().await.clone();
    assert_eq!(held.len(), 2);
    assert_eq!(held[0].text, "je vais te trouver");
    assert_eq!(held[0].reason.as_deref(), Some("ai_flagged"));
    assert_eq!(held[0].ai_advice, Some(clear));
    assert_eq!(held[1].reason.as_deref(), Some("new_account"));
    assert!(
        core.moderation_entries()
            .0
            .iter()
            .any(|entry| entry.reason == "ai_flagged")
    );

    // Any failure publishes the message as Relay would without AI.
    core.ai_watch_stub.lock().unwrap().answer = Some(AiAdvice::Failed {
        cause: crate::ai::AiError::Unavailable,
    });
    core.remember_moderation_verdict("other", verdict(None, false));
    assert!(post_text(&core, "other", "je vais te trouver").await);
}

/// Log lines with this reason: (lane, action, author).
fn logged(
    core: &AppCore,
    reason: &str,
) -> Vec<(
    Option<crate::moderation::Lane>,
    crate::moderation::log::LogAction,
    Option<String>,
)> {
    core.moderation_entries()
        .0
        .into_iter()
        .filter(|entry| entry.reason == reason)
        .map(|entry| (entry.lane, entry.action, entry.author_id))
        .collect()
}

const MEMBER_ID: &str = "123456789012345678";

#[tokio::test]
async fn media_removed_from_review_by_a_setting_change_is_logged() {
    use crate::moderation::{Lane, log::LogAction};
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let reviewing = AppConfig {
        moderation_enabled: true,
        ..AppConfig::default()
    };
    core.set_config(reviewing.clone()).await.unwrap();
    core.remember_moderation_verdict("member", verdict(None, false));
    core.submit_media(media(MediaKind::Video, "member")).await;
    assert_eq!(core.pending_media.read().await.len(), 1);
    core.set_config(AppConfig {
        moderation_allow_videos: false,
        ..reviewing
    })
    .await
    .unwrap();
    assert!(core.pending_media.read().await.is_empty());
    assert_eq!(
        logged(&core, "setting_changed"),
        vec![(
            Some(Lane::Media),
            LogAction::Ignored,
            Some(MEMBER_ID.into())
        )]
    );
}

#[tokio::test]
async fn a_media_type_left_out_of_review_is_logged_when_dropped() {
    use crate::moderation::{Lane, log::LogAction};
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        moderation_enabled: true,
        moderation_allow_images: false,
        moderation_allow_videos: false,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    core.remember_moderation_verdict("member", verdict(None, false));
    core.submit_media(media(MediaKind::Video, "member")).await;
    core.submit_sticker(sticker("member"), None, Some(vec![1, 2, 3]), None)
        .await;
    assert!(core.pending_media.read().await.is_empty());
    assert!(core.history.read().await.is_empty());
    let dropped = (
        Some(Lane::Media),
        LogAction::Ignored,
        Some(MEMBER_ID.to_owned()),
    );
    assert_eq!(
        logged(&core, "type_not_reviewed"),
        vec![dropped.clone(), dropped]
    );
}

#[tokio::test]
async fn media_dropped_during_a_pause_is_logged_and_kept_out_of_history() {
    use crate::moderation::{Lane, log::LogAction};
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let mut events = core.relay_tx.subscribe();
    core.set_outputs_paused(true).await;
    core.remember_moderation_verdict("member", verdict(None, false));
    core.submit_media(media(MediaKind::Video, "member")).await;
    assert!(core.history.read().await.is_empty());
    assert!(
        std::iter::from_fn(|| events.try_recv().ok())
            .all(|event| !matches!(event, RelayEvent::Media(_)))
    );
    assert_eq!(
        logged(&core, "outputs_paused"),
        vec![(
            Some(Lane::Media),
            LogAction::Ignored,
            Some(MEMBER_ID.into())
        )]
    );
    // Once resumed, what reaches the outputs is in the history again.
    core.set_outputs_paused(false).await;
    core.submit_media(media(MediaKind::Video, "member")).await;
    assert_eq!(core.history.read().await.len(), 1);
}

#[tokio::test]
async fn a_text_the_full_pinned_queue_drops_is_logged() {
    use crate::moderation::{Lane, log::LogAction};
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.stage_scheduler.set_messages_pinned(true, 1).await;
    for id in ["first", "second"] {
        core.remember_moderation_verdict(id, verdict(None, false));
        core.publish_notification_card(
            id.into(),
            "hello".into(),
            crate::model::AuthorIdentity {
                username: "viewer".into(),
                display_avatar_url: String::new(),
            },
            None,
            42,
            Vec::new(),
        )
        .await;
    }
    assert_eq!(core.stage_scheduler.queue_snapshot().await.len(), 1);
    assert_eq!(
        logged(&core, "queue_full"),
        vec![(
            Some(Lane::Notifications),
            LogAction::Ignored,
            Some(MEMBER_ID.into())
        )]
    );
}

#[tokio::test]
async fn an_evicted_held_text_is_logged() {
    use crate::moderation::{Lane, log::LogAction};
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.remember_moderation_verdict("0", verdict(None, false));
    for index in 0..=MODERATION_QUEUE_LIMIT {
        core.hold_text(
            index.to_string(),
            "held".into(),
            crate::model::AuthorIdentity {
                username: "viewer".into(),
                display_avatar_url: String::new(),
            },
            None,
            42,
            Vec::new(),
            false,
            "manual_review",
            None,
        )
        .await;
    }
    assert_eq!(
        core.pending_texts.read().await.len(),
        MODERATION_QUEUE_LIMIT
    );
    assert_eq!(
        logged(&core, "queue_full"),
        vec![(
            Some(Lane::Notifications),
            LogAction::Evicted,
            Some(MEMBER_ID.into())
        )]
    );
}

/// The server ends a track nobody reported only after its length plus the
/// grace, counted from its start on the server clock, and never while paused.
#[test]
fn an_unreported_track_is_overdue_only_after_its_length_and_grace() {
    use music_playback::{MUSIC_END_GRACE_SECONDS, music_length_seconds, music_overdue};
    let started = 1_000_000;
    let length = 180;
    let grace_end = started + (length + MUSIC_END_GRACE_SECONDS) * 1_000;
    assert!(!music_overdue(started, length, started, false));
    // Still playing, or ending late after buffering: not cut.
    assert!(!music_overdue(
        started,
        length,
        started + length * 1_000,
        false
    ));
    assert!(!music_overdue(started, length, grace_end - 1, false));
    assert!(music_overdue(started, length, grace_end, false));
    assert!(!music_overdue(started, length, grace_end + 60_000, true));

    let mut playback = MusicPlaybackEvent {
        playback_id: "p1".into(),
        video_id: "aaaaaaaaaaa".into(),
        title: "Track".into(),
        channel_title: "Channel".into(),
        thumbnail: String::new(),
        duration_seconds: 240,
        mode: MusicPlaybackMode::Custom,
        start_seconds: 30,
        end_seconds: Some(90),
        requested_by: "owner".into(),
    };
    assert_eq!(music_length_seconds(&playback), 60);
    playback.end_seconds = None;
    assert_eq!(music_length_seconds(&playback), 210);
    playback.duration_seconds = 0;
    playback.start_seconds = 0;
    assert_eq!(music_length_seconds(&playback), 600);
}

#[tokio::test]
async fn the_artwork_cache_stays_under_its_byte_limit() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    let cover = |index: usize| crate::artwork::EmbeddedArtwork {
        content_type: "image/png".into(),
        bytes: vec![0; 12 * 1024 * 1024 + index],
    };
    for index in 0..6 {
        core.cache_artwork(format!("cover-{index}"), cover(index))
            .await;
    }
    let cache = core.media_artwork.read().await;
    let total: usize = cache.iter().map(|item| item.bytes.len()).sum();
    assert!(total <= ARTWORK_CACHE_BYTE_LIMIT, "{total}");
    // The newest covers are the ones kept.
    assert_eq!(cache.front().unwrap().id, "cover-5");
}

#[tokio::test]
async fn unchanged_config_neither_writes_nor_broadcasts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let core = AppCore::load(path.clone()).unwrap();
    let mut events = core.relay_tx.subscribe();
    core.update_config(|cfg| cfg.show_author = !cfg.show_author)
        .await
        .unwrap();
    let saved = std::fs::read(&path).unwrap();
    assert!(matches!(events.try_recv(), Ok(RelayEvent::Config(_))));
    // An attempted write cannot succeed at this path, even on a fast filesystem.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let current = core.config.read().await.clone();
    assert_eq!(core.update_config(|_| {}).await.unwrap(), current);
    assert!(events.try_recv().is_err());
    assert!(
        core.update_config(|cfg| cfg.show_author = !cfg.show_author)
            .await
            .is_err()
    );
    assert_eq!(
        *core.config.read().await,
        serde_json::from_slice::<AppConfig>(&saved).unwrap()
    );
}

#[tokio::test]
async fn global_review_decisions_only_act_on_the_displayed_head_and_use_the_moderation_queue() {
    use crate::review_overlay::{decide, snapshot};
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    {
        let mut cfg = core.config.write().await;
        cfg.moderation_enabled = true;
        cfg.live_comfort.review_overlay_enabled = true;
    }
    core.submit_media(media(MediaKind::Image, "1")).await;
    core.submit_media(media(MediaKind::Image, "2")).await;
    let ids: Vec<_> = core
        .pending_media
        .read()
        .await
        .iter()
        .map(|item| item.id)
        .collect();
    snapshot(&core, Some(ids[1])).await;
    decide(&core, true).await;
    assert_eq!(core.pending_media.read().await.len(), 2);
    snapshot(&core, Some(ids[0])).await;
    decide(&core, false).await;
    decide(&core, true).await;
    assert_eq!(core.pending_media.read().await.front().unwrap().id, ids[1]);
    snapshot(&core, Some(ids[1])).await;
    core.config
        .write()
        .await
        .live_comfort
        .review_overlay_enabled = false;
    decide(&core, true).await;
    assert!(core.history.read().await.is_empty());
    core.config
        .write()
        .await
        .live_comfort
        .review_overlay_enabled = true;
    snapshot(&core, Some(ids[1])).await;
    decide(&core, true).await;
    assert!(core.pending_media.read().await.is_empty());
    assert_eq!(core.history.read().await.len(), 1);
}

#[tokio::test]
async fn pause_filters_on_arrival_and_releases_only_the_accepted_text() {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    let mut rx = core.relay_tx.subscribe();
    core.stage_scheduler.set_soft_paused(true).await.unwrap();
    let author = media(MediaKind::Image, "fixture").author;
    core.config.write().await.privacy_concepts = vec![crate::privacy::ForbiddenConcept {
        canonical: "privatefixture".into(),
        aliases: vec![],
        regexes: vec![],
    }];
    assert!(
        !core
            .publish_notification_card_if_allowed(
                "1".into(),
                "privatefixture".into(),
                author.clone(),
                None,
                1,
                vec![]
            )
            .await
    );
    assert!(
        core.publish_notification_card_if_allowed(
            "2".into(),
            "ordinary".into(),
            author,
            None,
            2,
            vec![]
        )
        .await
    );
    assert!(rx.try_recv().is_err());
    assert_eq!(core.stage_scheduler.soft_state().await.waiting, 1);
    core.config.write().await.privacy_concepts[0].canonical = "ordinary".into();
    core.stage_scheduler.set_soft_paused(false).await.unwrap();
    assert!(matches!(rx.try_recv(),Ok(RelayEvent::Notification(event)) if event.id=="2"));
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn history_replays_get_a_deadline_without_a_second_discord_arrival_measurement() {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    let mut events = core.relay_tx.subscribe();
    core.replay_media_event(media(MediaKind::Image, "123456789012345678"))
        .await
        .unwrap();
    let RelayEvent::Media(replay) = events.try_recv().unwrap() else {
        panic!("expected a replay")
    };
    assert!(replay.ends_at.unwrap() > crate::clock::now_ms());
    assert_eq!(
        core.stage_scheduler
            .media_display_delay(replay.display_ticket.unwrap(), crate::clock::now_ms())
            .await,
        None
    );
}

#[tokio::test]
async fn a_track_started_during_panic_is_refused_and_leaves_nothing_behind() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_outputs_paused(true).await;
    assert!(matches!(
        core.start_music(history_music_selection(), MusicPlaybackMode::Full, 1, "1")
            .await,
        crate::music::MusicStartResult::QueueFull
    ));
    assert!(matches!(
        core.start_music_custom(history_music_selection(), 50, 95, 2, "2")
            .await,
        Ok(crate::music::MusicStartResult::QueueFull)
    ));
    assert!(core.current_music().await.is_none());
    assert!(core.history.read().await.is_empty());
}

/// Three queued tracks (A current, B and C waiting) where A loops: after A ends,
/// B plays and A waits again behind C.
async fn looped_track_waiting_behind_another(core: &AppCore) -> String {
    let selection = |owner: u64, video: &str| MusicSelection {
        owner_id: owner,
        track: crate::youtube::YouTubeTrack {
            video_id: video.into(),
            ..history_music_selection().track
        },
        ..history_music_selection()
    };
    let crate::music::MusicStartResult::Started(first) = core
        .start_music(
            selection(42, "aaaaaaaaaaa"),
            MusicPlaybackMode::Full,
            1,
            "1",
        )
        .await
    else {
        panic!("the first track did not start");
    };
    for (owner, video, order) in [(43, "bbbbbbbbbbb", "2"), (44, "ccccccccccc", "3")] {
        assert!(matches!(
            core.start_music(selection(owner, video), MusicPlaybackMode::Full, 2, order)
                .await,
            crate::music::MusicStartResult::Queued { .. }
        ));
    }
    assert_eq!(
        core.music.lock().await.toggle_loop(&first.playback_id, 42),
        Ok(true)
    );
    assert!(core.finish_music(&first.playback_id).await);
    first.playback_id
}

#[tokio::test]
async fn a_looped_track_waiting_again_can_be_moved_in_the_queue() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    looped_track_waiting_behind_another(&core).await;
    let waiting = core.music.lock().await.pending_playback_ids();
    assert_eq!(waiting.len(), 2);
    assert!(matches!(
        core.move_pending_music(&waiting[1], crate::music::MusicQueueDirection::Up)
            .await,
        crate::music::MusicQueueMove::Moved { position: 1 }
    ));
    assert_eq!(
        core.music.lock().await.pending_playback_ids(),
        [waiting[1].clone(), waiting[0].clone()]
    );
}

#[tokio::test]
async fn local_stop_never_waits_for_discord_card_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("fixture.json")).unwrap();
    core.start_music(history_music_selection(), MusicPlaybackMode::Full, 1, "1")
        .await;
    let id = core.current_music().await.unwrap().playback_id;
    assert!(core.music.lock().await.set_now_playing_message_id(&id, 123));
    let mut events = core.relay_tx.subscribe();
    let _discord = core.bot_runtime.lock().await;
    tokio::time::timeout(Duration::from_secs(1), core.clear_all_music())
        .await
        .unwrap();
    assert!(core.current_music().await.is_none());
    assert!(matches!(events.try_recv(), Ok(RelayEvent::MusicStop(_))));
    assert!(matches!(events.try_recv(), Ok(RelayEvent::MusicIdle)));
}
