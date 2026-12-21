use super::*;
use crate::model::{AuthorIdentity, MediaEvent, MediaKind, StickerEvent};

#[tokio::test]
async fn pinned_messages_wait_in_a_bounded_lane_without_delaying_media() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    scheduler.set_messages_pinned(true, 2).await;
    for id in 1..=3 {
        scheduler
            .enqueue(
                RelayEvent::Notification(NotificationEvent {
                    game_troll_receipt: false,
                    reply: None,
                    id: id.to_string(),
                    text: "waiting".into(),
                    author: AuthorIdentity {
                        username: "user".into(),
                        display_avatar_url: String::new(),
                    },
                    guild_tag: None,
                    timestamp: id,
                    segments: vec![],
                }),
                StageLane::Notification,
            )
            .await;
    }
    scheduler.enqueue(media(4, "4"), StageLane::Media).await;
    assert!(matches!(rx.try_recv().unwrap(), RelayEvent::Media(_)));
    scheduler.stage_state(true, false, false).await;
    scheduler.stage_state(false, false, false).await;
    assert!(rx.try_recv().is_err());
    assert_eq!(scheduler.queue_snapshot().await.len(), 2);
    scheduler.set_messages_pinned(false, 2).await;
    assert!(matches!(rx.try_recv().unwrap(), RelayEvent::Notification(event) if event.id == "1"));
    scheduler.stage_state(false, false, true).await;
    scheduler.stage_state(false, false, false).await;
    assert!(matches!(rx.try_recv().unwrap(), RelayEvent::Notification(event) if event.id == "2"));
}

fn media(timestamp: u64, message_id: &str) -> RelayEvent {
    RelayEvent::Media(MediaEvent {
        display_ticket: None,
        ends_at: None,
        kind: MediaKind::Image,
        guild_tag: None,
        url: format!("https://cdn.discordapp.com/{message_id}.png"),
        proxy_url: String::new(),
        filename: format!("{message_id}.png"),
        content_type: "image/png".into(),
        artwork_id: None,
        audio_id: None,
        cached_media_id: None,
        title: None,
        artist: None,
        text: None,
        author: AuthorIdentity {
            username: "user".into(),
            display_avatar_url: String::new(),
        },
        timestamp,
        message_id: message_id.into(),
    })
}

fn music(playback_id: &str, title: &str) -> RelayEvent {
    RelayEvent::MusicPlay(crate::model::MusicPlaybackEvent {
        playback_id: playback_id.into(),
        video_id: format!("video-{playback_id}"),
        title: title.into(),
        channel_title: "Relay".into(),
        thumbnail: String::new(),
        duration_seconds: 30,
        mode: crate::model::MusicPlaybackMode::Full,
        start_seconds: 0,
        end_seconds: None,
        requested_by: "Listener".into(),
    })
}

fn notification(timestamp: u64, id: &str) -> RelayEvent {
    RelayEvent::Notification(NotificationEvent {
        game_troll_receipt: false,
        reply: None,
        id: id.into(),
        text: "text".into(),
        author: AuthorIdentity {
            username: "user".into(),
            display_avatar_url: String::new(),
        },
        guild_tag: None,
        timestamp,
        segments: Vec::new(),
    })
}

#[tokio::test]
async fn media_waits_for_its_own_text_but_not_for_another_message() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    let older_text = scheduler
        .reserve(22_000, "100", 0, StageLane::Notification)
        .await;
    let own_text = scheduler
        .reserve(22_001, "101", 0, StageLane::Notification)
        .await;
    let image = scheduler
        .reserve(22_001, "101", 200, StageLane::Media)
        .await;
    scheduler.ready(image, media(22_001, "101")).await;
    // Its own text is still being checked: the image waits.
    assert!(rx.try_recv().is_err());
    scheduler.ready(own_text, notification(22_001, "101")).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    // Texts keep the Discord order among themselves.
    assert!(rx.try_recv().is_err());
    scheduler
        .ready(older_text, notification(22_000, "100"))
        .await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Notification(event)) if event.id == "100"));
    scheduler.stage_state(true, false, true).await;
    scheduler.stage_state(true, false, false).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Notification(event)) if event.id == "101"));
}

#[tokio::test]
async fn cancelling_a_message_keeps_other_messages_and_what_is_on_screen() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    let on_screen = scheduler.reserve(10, "7", 200, StageLane::Media).await;
    scheduler.ready(on_screen, media(10, "7")).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    let text = scheduler.reserve(10, "7", 0, StageLane::Notification).await;
    let ready_image = scheduler.reserve(10, "7", 201, StageLane::Media).await;
    scheduler.ready(ready_image, media(10, "7")).await;
    let other = scheduler.reserve(11, "8", 200, StageLane::Media).await;
    scheduler.ready(other, media(11, "8")).await;

    scheduler.cancel_message(text).await;
    // The part already on screen ends normally; the next one is another message.
    scheduler.stage_state(true, false, false).await;
    scheduler.stage_state(false, false, false).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(event)) if event.message_id == "8"));
    assert!(rx.try_recv().is_err());
    assert!(scheduler.queue_snapshot().await.is_empty());
}

#[tokio::test]
async fn a_text_card_alone_is_not_media_on_screen() {
    let (tx, _rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    scheduler
        .enqueue(notification(1, "1"), StageLane::Notification)
        .await;
    scheduler.stage_state(false, false, true).await;
    assert!(!scheduler.media_on_screen().await);
    scheduler.stage_state(false, true, true).await;
    assert!(scheduler.media_on_screen().await);
}

#[tokio::test]
async fn text_cards_show_alongside_media_and_music() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    // A track plays: a text card still shows, an image waits for the track.
    scheduler.stage_state(false, true, false).await;
    scheduler.enqueue(media(1, "1"), StageLane::Media).await;
    scheduler
        .enqueue(notification(2, "2"), StageLane::Notification)
        .await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Notification(event)) if event.id == "2"));
    assert!(rx.try_recv().is_err());
    // The track ended: the image shows while the text card is on screen.
    scheduler.stage_state(false, false, true).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(event)) if event.message_id == "1"));
    // One item per place: the next text waits for the first card.
    scheduler
        .enqueue(notification(3, "3"), StageLane::Notification)
        .await;
    assert!(rx.try_recv().is_err());
    scheduler.stage_state(true, false, false).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Notification(event)) if event.id == "3"));
}

#[tokio::test]
async fn active_event_is_never_preempted_by_an_older_late_arrival() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    scheduler
        .enqueue(media(22_001, "101"), StageLane::Media)
        .await;
    assert!(matches!(rx.recv().await.unwrap(), RelayEvent::Media(_)));
    scheduler.stage_state(true, false, false).await;
    scheduler
        .enqueue(media(22_000, "100"), StageLane::Media)
        .await;
    assert!(rx.try_recv().is_err());
    scheduler.stage_state(false, false, false).await;
    assert!(matches!(rx.recv().await.unwrap(), RelayEvent::Media(_)));
}

#[tokio::test]
async fn slow_head_is_demoted_then_reinserted_without_being_lost() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler =
        StageScheduler::with_timeouts(tx, Duration::from_millis(20), Duration::from_millis(20));
    let slow_video = scheduler
        .reserve(22_000, "100", 200, StageLane::Media)
        .await;
    let image = scheduler
        .reserve(22_001, "101", 200, StageLane::Media)
        .await;
    scheduler.ready(image, media(22_001, "101")).await;

    assert!(
        tokio::time::timeout(Duration::from_millis(10), rx.recv())
            .await
            .is_err()
    );
    assert!(
        matches!(rx.recv().await.unwrap(), RelayEvent::Media(event) if event.message_id == "101")
    );
    scheduler.stage_state(true, false, false).await;
    scheduler.stage_state(false, false, false).await;

    scheduler.ready(slow_video, media(22_000, "100")).await;
    assert!(
        matches!(rx.recv().await.unwrap(), RelayEvent::Media(event) if event.message_id == "100")
    );
}

#[tokio::test]
async fn reinserts_a_demoted_message_in_its_original_part_order() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler =
        StageScheduler::with_timeouts(tx, Duration::from_millis(20), Duration::from_millis(20));
    let text = scheduler
        .reserve(22_000, "100", 0, StageLane::Notification)
        .await;
    let sticker = scheduler
        .reserve(22_000, "100", 100, StageLane::Media)
        .await;
    let newer_image = scheduler
        .reserve(22_001, "101", 200, StageLane::Media)
        .await;
    scheduler
        .ready(
            sticker,
            RelayEvent::Sticker(StickerEvent {
                display_ticket: None,
                ends_at: None,
                id: "sticker".into(),
                name: "sticker".into(),
                format: "png".into(),
                url: "https://cdn.discordapp.com/stickers/sticker.png".into(),
                cached_media_id: None,
                author: AuthorIdentity {
                    username: "user".into(),
                    display_avatar_url: String::new(),
                },
                timestamp: 22_000,
                message_id: "100".into(),
            }),
        )
        .await;
    scheduler.ready(newer_image, media(22_001, "101")).await;

    assert!(
        matches!(rx.recv().await.unwrap(), RelayEvent::Media(event) if event.message_id == "101")
    );
    scheduler.stage_state(true, false, false).await;
    scheduler.stage_state(false, false, false).await;

    scheduler
        .ready(
            text,
            RelayEvent::Notification(NotificationEvent {
                game_troll_receipt: false,
                reply: None,
                id: "100".into(),
                text: "slow text".into(),
                author: AuthorIdentity {
                    username: "user".into(),
                    display_avatar_url: String::new(),
                },
                guild_tag: None,
                timestamp: 22_000,
                segments: Vec::new(),
            }),
        )
        .await;
    assert!(
        matches!(rx.recv().await.unwrap(), RelayEvent::Notification(event) if event.id == "100")
    );
    scheduler.stage_state(false, false, true).await;
    scheduler.stage_state(false, false, false).await;
    assert!(
        matches!(rx.recv().await.unwrap(), RelayEvent::Sticker(event) if event.id == "sticker")
    );
}

#[tokio::test]
async fn queue_removal_preserves_active_playback_and_order() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    let active = scheduler.enqueue(media(1, "1"), StageLane::Media).await;
    let _ = rx.recv().await.unwrap();
    let waiting = scheduler.enqueue(media(2, "2"), StageLane::Media).await;
    let next = scheduler.enqueue(media(3, "3"), StageLane::Media).await;
    assert!(!scheduler.remove_queued(active.0).await);
    let snapshot = scheduler.queue_snapshot().await;
    assert_eq!(snapshot.len(), 2);
    assert_eq!(snapshot[0].id, format!("stage:{}", waiting.0));
    assert!(scheduler.remove_queued(waiting.0).await);
    assert_eq!(
        scheduler.queue_snapshot().await[0].id,
        format!("stage:{}", next.0)
    );
    scheduler.stage_state(true, false, false).await;
    scheduler.stage_state(false, false, false).await;
    assert!(
        matches!(rx.recv().await.unwrap(), RelayEvent::Media(value) if value.message_id == "3")
    );
}

#[tokio::test]
async fn queued_music_can_be_removed_but_dispatched_music_cannot() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    let event = RelayEvent::MusicPlay(crate::model::MusicPlaybackEvent {
        playback_id: "queued-song".into(),
        video_id: "sample".into(),
        title: "Sample".into(),
        channel_title: "Relay".into(),
        thumbnail: String::new(),
        duration_seconds: 30,
        mode: crate::model::MusicPlaybackMode::Full,
        start_seconds: 0,
        end_seconds: None,
        requested_by: "Listener".into(),
    });
    scheduler.stage_state(true, false, false).await;
    let queued = scheduler.enqueue(event.clone(), StageLane::Music).await;
    assert_eq!(scheduler.queue_snapshot().await[0].title, "Sample");
    assert_eq!(
        scheduler.remove_queued_music(queued.0).await.as_deref(),
        Some("queued-song")
    );
    scheduler.stage_state(false, false, false).await;
    let active = scheduler.enqueue(event, StageLane::Music).await;
    let _ = rx.recv().await.unwrap();
    assert_eq!(scheduler.remove_queued_music(active.0).await, None);
}

#[tokio::test]
async fn reorders_music_tickets_inside_their_existing_slots() {
    let (tx, _rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    scheduler.stage_state(true, false, false).await;

    let first = scheduler.reserve(10, "1", 300, StageLane::Music).await;
    scheduler.ready(first, music("first", "First")).await;
    let media_ticket = scheduler.reserve(11, "2", 200, StageLane::Media).await;
    scheduler.ready(media_ticket, media(11, "middle")).await;
    let second = scheduler.reserve(12, "3", 300, StageLane::Music).await;
    scheduler.ready(second, music("second", "Second")).await;

    let before = scheduler.queue_snapshot().await;
    assert_eq!(
        before
            .iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>(),
        vec!["First", "middle.png", "Second"]
    );
    assert!(scheduler.reorder_music(&[second, first]).await);
    let after = scheduler.queue_snapshot().await;
    assert_eq!(
        after
            .iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Second", "middle.png", "First"]
    );
}

#[tokio::test]
async fn pending_music_reorders_around_a_ready_current_ticket() {
    let (tx, _rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    scheduler.stage_state(true, false, false).await;

    // The first track is current in MusicState, but its stage ticket has not
    // dispatched yet because a media output is still busy.
    let current = scheduler.reserve(10, "1", 300, StageLane::Music).await;
    scheduler.ready(current, music("current", "Current")).await;
    let middle = scheduler.reserve(11, "2", 200, StageLane::Media).await;
    scheduler.ready(middle, media(11, "middle")).await;
    let first_pending = scheduler.reserve(12, "3", 300, StageLane::Music).await;
    let second_pending = scheduler.reserve(13, "4", 300, StageLane::Music).await;

    assert!(
        scheduler
            .reorder_music(&[second_pending, first_pending])
            .await
    );
    scheduler
        .ready(first_pending, music("first", "First"))
        .await;
    scheduler
        .ready(second_pending, music("second", "Second"))
        .await;
    let snapshot = scheduler.queue_snapshot().await;
    assert_eq!(
        snapshot
            .iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Current", "middle.png", "Second", "First"]
    );
}

/// A queued track keeps its reservation until its promotion: it can still be
/// moved after the reservation waited past the ready delay.
#[tokio::test]
async fn a_queued_track_can_still_be_moved_after_the_ready_delay() {
    let (tx, _rx) = broadcast::channel(16);
    let scheduler =
        StageScheduler::with_timeouts(tx, Duration::from_millis(20), Duration::from_secs(5));
    let first = scheduler.reserve(10, "1", 300, StageLane::Music).await;
    let second = scheduler.reserve(11, "2", 300, StageLane::Music).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(scheduler.reorder_music(&[second, first]).await);
    let third = scheduler.reserve(12, "3", 300, StageLane::Music).await;
    assert!(scheduler.reorder_music(&[third, first, second]).await);
}

#[tokio::test]
async fn scheduler_rejects_reordering_an_active_or_incomplete_music_set() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    let active = scheduler
        .enqueue(music("active", "Active"), StageLane::Music)
        .await;
    assert!(matches!(rx.recv().await.unwrap(), RelayEvent::MusicPlay(_)));
    assert!(!scheduler.reorder_music(&[active]).await);

    scheduler.stage_state(false, true, false).await;
    let waiting = scheduler.reserve(20, "2", 300, StageLane::Music).await;
    scheduler.ready(waiting, music("waiting", "Waiting")).await;
    assert!(!scheduler.reorder_music(&[]).await);
    assert_eq!(scheduler.queue_snapshot().await[0].title, "Waiting");
}

#[tokio::test]
async fn paused_scheduler_drops_ready_content_until_resumed() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    scheduler.set_paused(true);
    let dropped = scheduler
        .reserve(30_000, "300", 200, StageLane::Media)
        .await;
    scheduler.ready(dropped, media(30_000, "300")).await;
    assert!(rx.try_recv().is_err());
    assert!(scheduler.queue_snapshot().await.is_empty());

    scheduler.set_paused(false);
    let shown = scheduler
        .reserve(30_001, "301", 200, StageLane::Media)
        .await;
    scheduler.ready(shown, media(30_001, "301")).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
}

#[tokio::test]
async fn a_slow_message_keeps_every_part_when_a_gif_embed_arrives_late() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler =
        StageScheduler::with_timeouts(tx, Duration::from_millis(30), Duration::from_secs(5));
    let n = scheduler
        .reserve(1000, "7", 0, StageLane::Notification)
        .await;
    let a = scheduler.reserve(1000, "7", 200, StageLane::Media).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    scheduler.ready(a, media(1000, "7")).await;
    let g = scheduler.reserve(1000, "7", 200, StageLane::Media).await;
    scheduler.ready(g, media(1000, "7")).await;
    scheduler
        .ready(
            n,
            RelayEvent::Notification(NotificationEvent {
                game_troll_receipt: false,
                reply: None,
                id: "7".into(),
                text: "Hello world".into(),
                author: AuthorIdentity {
                    username: "u".into(),
                    display_avatar_url: String::new(),
                },
                guild_tag: None,
                timestamp: 1000,
                segments: vec![],
            }),
        )
        .await;
    let mut seen = Vec::new();
    for _ in 0..4 {
        match rx.try_recv() {
            Ok(RelayEvent::Media(_)) => {
                seen.push("media");
                scheduler.stage_state(true, false, false).await;
                scheduler.stage_state(false, false, false).await;
            }
            Ok(RelayEvent::Notification(_)) => {
                seen.push("notification");
                scheduler.stage_state(false, false, true).await;
                scheduler.stage_state(false, false, false).await;
            }
            _ => break,
        }
    }
    // The late embed plays first; the demoted notification and audio still follow.
    assert_eq!(seen, vec!["media", "notification", "media"]);
}

#[tokio::test]
async fn cancelling_a_message_never_lets_a_ready_part_reach_the_stage() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    let notification = scheduler
        .reserve(1000, "7", 0, StageLane::Notification)
        .await;
    let first = scheduler.reserve(1000, "7", 200, StageLane::Media).await;
    let second = scheduler.reserve(1000, "7", 201, StageLane::Media).await;
    scheduler.ready(first, media(1000, "7")).await;
    // The first part is ready but waits behind the notification: cancelling
    // the whole message in one step must not release it.
    scheduler.cancel_many(&[notification, first, second]).await;
    assert!(rx.try_recv().is_err());
    assert!(scheduler.queue_snapshot().await.is_empty());
}

#[tokio::test]
async fn a_late_part_does_not_strand_the_part_already_on_stage() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler =
        StageScheduler::with_timeouts(tx, Duration::from_millis(30), Duration::from_secs(5));
    let first = scheduler.reserve(1000, "9", 200, StageLane::Media).await;
    let second = scheduler.reserve(1000, "9", 201, StageLane::Media).await;
    scheduler.ready(first, media(1000, "9")).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    tokio::time::sleep(Duration::from_millis(80)).await;
    scheduler.ready(second, media(1000, "9")).await;
    scheduler.stage_state(true, false, false).await;
    scheduler.stage_state(false, false, false).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
}

#[tokio::test]
async fn cancelling_tickets_keeps_the_active_place_and_withdraws_its_siblings() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    let active = scheduler.reserve(10, "1", 0, StageLane::Media).await;
    let sibling = scheduler.reserve(10, "1", 1, StageLane::Media).await;
    let next = scheduler.reserve(11, "2", 0, StageLane::Media).await;
    scheduler.ready(active, media(10, "1")).await;
    scheduler.ready(sibling, media(10, "1")).await;
    scheduler.ready(next, media(11, "2")).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(event)) if event.message_id == "1"));
    scheduler.cancel_many(&[active, sibling]).await;
    assert!(rx.try_recv().is_err());
    scheduler.skip_active().await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(event)) if event.message_id == "2"));
}

#[tokio::test]
async fn a_reserved_part_never_completed_is_dropped_and_its_message_shows() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler =
        StageScheduler::with_timeouts(tx, Duration::from_millis(20), Duration::from_millis(20));
    // Part 100 is lost by its caller: never ready, never cancelled.
    let _lost = scheduler
        .reserve(23_000, "102", 100, StageLane::Media)
        .await;
    let image = scheduler
        .reserve(23_000, "102", 200, StageLane::Media)
        .await;
    scheduler.ready(image, media(23_000, "102")).await;
    // The image waits for its older part through the ready timeout...
    assert!(
        tokio::time::timeout(Duration::from_millis(150), rx.recv())
            .await
            .is_err()
    );
    // ...and shows once the lost part is dropped (15 × 20 ms).
    let shown = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await;
    assert!(matches!(shown, Ok(Ok(RelayEvent::Media(event))) if event.message_id == "102"));
    scheduler.stage_state(true, false, false).await;
    scheduler.stage_state(false, false, false).await;
    assert!(scheduler.inner.state.lock().await.entries.is_empty());
}

#[tokio::test]
async fn paused_time_adds_up_across_pauses() {
    let (tx, _rx) = broadcast::channel(4);
    let scheduler = StageScheduler::new(tx);
    assert_eq!(scheduler.paused_ms_total(), 0);
    scheduler.set_paused(true);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(scheduler.paused_ms_total() >= 50);
    scheduler.set_paused(false);
    let after_first = scheduler.paused_ms_total();
    tokio::time::sleep(Duration::from_millis(60)).await;
    // Not paused: the total stays.
    assert_eq!(scheduler.paused_ms_total(), after_first);
    scheduler.set_paused(true);
    scheduler.set_paused(true);
    tokio::time::sleep(Duration::from_millis(30)).await;
    scheduler.set_paused(false);
    assert!(scheduler.paused_ms_total() >= after_first + 25);
}

#[tokio::test]
async fn timing_requires_first_display_of_the_current_discord_part() {
    let (tx, mut rx) = broadcast::channel(16);
    let stage = StageScheduler::new(tx);
    // Posted before Relay reserved it, as on a PC whose clock agrees with Discord.
    let posted = now_ms() - 10_000;
    let id = ((posted - 1_420_070_400_000_u64) << 22).to_string();
    let ticket = stage.reserve(posted, &id, 200, StageLane::Media).await;
    let RelayEvent::Media(mut item) = media(posted, &id) else {
        unreachable!()
    };
    item.display_ticket = Some(ticket.0);
    stage.ready(ticket, RelayEvent::Media(item)).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    assert_eq!(
        stage.media_display_delay(ticket.0 + 1, posted + 20).await,
        None
    );
    assert_eq!(
        stage
            .media_display_delay(ticket.0, posted + 125)
            .await
            .map(|delay| delay.total_ms),
        Some(125)
    );
    assert_eq!(
        stage.media_display_delay(ticket.0, posted + 300).await,
        None
    );
    stage.skip_active().await;
    let replay = stage.enqueue(media(posted, &id), StageLane::Media).await;
    assert_eq!(
        stage.media_display_delay(replay.0, posted + 500).await,
        None
    );
}

#[tokio::test]
async fn delayed_display_still_counts_after_the_claim_timeout() {
    let (tx, mut rx) = broadcast::channel(16);
    let stage = StageScheduler::with_timeouts(tx, Duration::from_secs(1), Duration::from_millis(5));
    let now = crate::clock::now_ms();
    let id = ((now - 1_420_070_400_000) << 22).to_string();
    let ticket = stage.reserve(now, &id, 200, StageLane::Media).await;
    let RelayEvent::Media(mut item) = media(now, &id) else {
        unreachable!()
    };
    item.display_ticket = Some(ticket.0);
    stage.ready(ticket, RelayEvent::Media(item)).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    tokio::time::timeout(Duration::from_secs(2), async {
        while stage.media_on_screen().await {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        stage
            .media_display_delay(ticket.0, now + 5_000)
            .await
            .map(|delay| delay.total_ms),
        Some(5_000)
    );
}

#[tokio::test]
async fn soft_pause_delivers_by_arrival_across_lanes_after_checks_complete() {
    let (tx, mut rx) = broadcast::channel(16);
    let stage = StageScheduler::new(tx);
    stage.set_soft_paused(true).await.unwrap();
    let first = stage.reserve(20, "20", 0, StageLane::Notification).await;
    let second = stage.reserve(10, "10", 0, StageLane::Media).await;
    stage.ready(second, media(10, "10")).await;
    assert!(rx.try_recv().is_err());
    assert_eq!(
        stage.soft_state().await,
        SoftPauseState {
            paused: true,
            waiting: 2
        }
    );
    stage.set_soft_paused(false).await.unwrap();
    assert!(rx.try_recv().is_err());
    stage.ready(first, notification(20, "20")).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Notification(item)) if item.id == "20"));
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(item)) if item.message_id == "10"));
}

#[tokio::test]
async fn soft_pause_preserves_current_item_caps_at_fifty_and_panic_discards_the_buffer() {
    let (tx, mut rx) = broadcast::channel(64);
    let stage = StageScheduler::new(tx);
    stage.enqueue(media(1, "1"), StageLane::Media).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    stage.set_soft_paused(true).await.unwrap();
    assert!(stage.media_on_screen().await);
    for id in 2..52 {
        assert_ne!(
            stage
                .enqueue(media(id, &id.to_string()), StageLane::Media)
                .await
                .0,
            0
        );
    }
    let full = stage.reserve(52, "52", 1, StageLane::Media).await;
    assert_eq!(
        stage.ready(full, media(52, "52")).await,
        Readiness::Dropped("queue_full")
    );
    assert_eq!(stage.soft_state().await.waiting, 50);
    assert!(rx.try_recv().is_err());
    stage.set_paused(true);
    stage.drop_soft_for_panic().await;
    stage.clear().await;
    assert_eq!(stage.set_soft_paused(false).await, Err("livePanicActive"));
    stage.set_paused(false);
    assert_eq!(stage.soft_state().await, SoftPauseState::default());
    stage.pump().await;
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn a_paused_music_reservation_survives_the_abandonment_timeout() {
    let (tx, mut rx) = broadcast::channel(8);
    let stage = StageScheduler::with_timeouts(tx, Duration::from_millis(2), Duration::from_secs(2));
    stage.set_soft_paused(true).await.unwrap();
    let track = stage.reserve(1, "1", 300, StageLane::Music).await;
    tokio::time::sleep(Duration::from_millis(45)).await;
    assert!(stage.is_soft_ticket(track).await);
    stage.ready(track, music("track", "Track")).await;
    stage.set_soft_paused(false).await.unwrap();
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::MusicPlay(_))));
}

#[tokio::test]
async fn panic_invalidates_a_deferred_start_even_after_immediate_resume() {
    let (tx, _) = broadcast::channel(8);
    let stage = StageScheduler::new(tx);
    stage.set_soft_paused(true).await.unwrap();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (resume_tx, resume_rx) = tokio::sync::oneshot::channel();
    let (result_tx, result_rx) = tokio::sync::oneshot::channel();
    let copy = stage.clone();
    stage
        .start_or_defer(
            DeferredKind::Reaction,
            25,
            None,
            false,
            move |order| {
                Box::pin(async move {
                    started_tx.send(()).unwrap();
                    resume_rx.await.unwrap();
                    let result = copy
                        .start_or_defer(
                            DeferredKind::Reaction,
                            25,
                            Some(order),
                            true,
                            |_| Box::pin(async {}),
                            || panic!("discarded work replayed"),
                        )
                        .await;
                    result_tx.send(result).unwrap();
                })
            },
            || panic!("a paused item started"),
        )
        .await
        .unwrap();
    stage.set_soft_paused(false).await.unwrap();
    started_rx.await.unwrap();
    stage.set_paused(true);
    stage.drop_soft_for_panic().await;
    stage.clear().await;
    stage.set_paused(false);
    resume_tx.send(()).unwrap();
    assert_eq!(result_rx.await.unwrap(), Err("liveQueueCancelled"));
}

#[tokio::test]
async fn an_explicit_music_reorder_during_pause_keeps_the_promoted_track_playable() {
    let (tx, mut rx) = broadcast::channel(8);
    let stage = StageScheduler::new(tx);
    stage.set_soft_paused(true).await.unwrap();
    let a = stage.reserve(1, "1", 300, StageLane::Music).await;
    let b = stage.reserve(2, "2", 300, StageLane::Music).await;
    assert!(stage.reorder_music(&[b, a]).await);
    stage.ready(b, music("b", "Second")).await;
    stage.set_soft_paused(false).await.unwrap();
    assert!(matches!(rx.try_recv(),Ok(RelayEvent::MusicPlay(track)) if track.playback_id=="b"));
}

#[tokio::test]
async fn per_member_waiting_counts_visual_media_and_releases_the_slot_on_display() {
    let (tx, _) = broadcast::channel(16);
    let stage = StageScheduler::new(tx);
    stage.set_soft_paused(true).await.unwrap();
    let mut audio = media(1, "10");
    if let RelayEvent::Media(item) = &mut audio {
        item.kind = MediaKind::Audio;
    }
    stage.enqueue(audio, StageLane::Media).await;
    stage.enqueue(media(2, "20"), StageLane::Media).await;
    assert_eq!(stage.waiting_media().await, HashMap::from([(20, 1)]));
    stage.set_soft_paused(false).await.unwrap();
    stage.skip_active().await;
    assert!(stage.waiting_media().await.is_empty());
}

#[tokio::test]
async fn ingress_wait_does_not_spend_the_ready_timeout() {
    let (tx, mut rx) = broadcast::channel(8);
    let stage =
        StageScheduler::with_timeouts(tx, Duration::from_millis(25), Duration::from_secs(4));
    let first = stage.reserve_waiting(1, "10", 200, StageLane::Media).await;
    stage.enqueue(media(2, "20"), StageLane::Media).await;
    tokio::time::sleep(Duration::from_millis(75)).await;
    assert!(
        rx.try_recv().is_err(),
        "an item waiting for the ingest slot lost its place"
    );
    first.begin();
    let later = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(later,RelayEvent::Media(m) if m.message_id=="20"));
}

#[tokio::test]
async fn relay_assigns_a_fresh_deadline_on_dispatch_and_expires_only_that_ticket() {
    let (tx, mut rx) = broadcast::channel(8);
    let stage = StageScheduler::new(tx);
    stage.set_soft_paused(true).await.unwrap();
    let ticket = stage.reserve(1, "10", 200, StageLane::Media).await;
    stage.ready_timed(ticket, media(1, "10"), Some(100)).await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(rx.try_recv().is_err());
    let start = now_ms();
    stage.set_soft_paused(false).await.unwrap();
    let RelayEvent::Media(item) = rx.try_recv().unwrap() else {
        panic!("missing media")
    };
    assert!(
        serde_json::to_value(item).unwrap()["endsAt"]
            .as_u64()
            .unwrap()
            >= start + 100
    );
    assert!(
        matches!(tokio::time::timeout(Duration::from_secs(2),rx.recv()).await.unwrap().unwrap(),RelayEvent::MediaExpired(id) if id==ticket.0)
    );
}

#[tokio::test]
async fn cancelled_ingest_wait_returns_its_place_without_a_processing_timeout() {
    let (tx, mut rx) = broadcast::channel(8);
    let stage = StageScheduler::new(tx);
    let waiting = stage.reserve_waiting(1, "10", 200, StageLane::Media).await;
    stage.enqueue(media(2, "20"), StageLane::Media).await;
    assert!(rx.try_recv().is_err());
    drop(waiting);
    let next = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(next,RelayEvent::Media(m) if m.message_id=="20"));
}

#[tokio::test]
async fn local_sample_uses_the_server_clock_without_creating_a_discord_measurement() {
    let (tx, mut rx) = broadcast::channel(8);
    let stage = StageScheduler::new(tx);
    let RelayEvent::Media(sample) = media(10, "123456789012345678") else {
        unreachable!()
    };
    stage
        .send_test(
            crate::model::OutputTestEvent {
                target: crate::model::OutputTestTarget::Visual,
                media: Some(sample),
                notification: None,
                sticker: None,
            },
            Some(30),
        )
        .await
        .unwrap();
    let RelayEvent::TestOutput(sent) = rx.try_recv().unwrap() else {
        panic!("expected sample")
    };
    let card = sent.media.unwrap();
    let id = card.display_ticket.unwrap();
    assert!(card.ends_at.is_some());
    assert_eq!(stage.media_display_delay(id, now_ms()).await, None);
    assert!(
        matches!(tokio::time::timeout(Duration::from_secs(2),rx.recv()).await.unwrap().unwrap(),RelayEvent::MediaExpired(ticket) if ticket==id)
    );
}

#[tokio::test]
async fn up_next_projects_only_ready_waiting_media_in_resume_order_without_user_text() {
    let (tx, mut output) = broadcast::channel(16);
    let stage = StageScheduler::new(tx);
    let mut feed = stage.watch_up_next().await;
    assert_eq!(*feed.borrow_and_update(), UpNext::default());
    stage.set_soft_paused(true).await.unwrap();
    let unready = stage.reserve(1, "1", 200, StageLane::Media).await;
    let mut tickets = Vec::new();
    for (timestamp, avatar) in [(70, "a"), (50, "b"), (30, "a"), (10, "c"), (5, "d")] {
        let id = timestamp.to_string();
        let ticket = stage.reserve(timestamp, &id, 200, StageLane::Media).await;
        let RelayEvent::Media(mut item) = media(timestamp, &id) else {
            unreachable!()
        };
        item.author.display_avatar_url = format!("https://cdn.discordapp.com/avatars/{avatar}");
        stage.ready(ticket, RelayEvent::Media(item)).await;
        tickets.push(ticket);
    }
    let snapshot = feed.borrow_and_update().clone();
    assert_eq!(snapshot.count, 5);
    assert_eq!(
        snapshot.avatars,
        [
            "https://cdn.discordapp.com/avatars/a",
            "https://cdn.discordapp.com/avatars/b",
            "https://cdn.discordapp.com/avatars/c"
        ]
    );
    assert!(snapshot.for_output(false).avatars.is_empty());
    assert_eq!(snapshot.for_output(false).count, 5);
    assert!(stage.remove_queued(tickets[1].0).await);
    assert_eq!(feed.borrow_and_update().count, 4);
    stage.cancel(unready).await;
    stage.set_soft_paused(false).await.unwrap();
    assert!(matches!(output.try_recv(), Ok(RelayEvent::Media(_))));
    assert_eq!(feed.borrow_and_update().count, 3);
    let reconnected = stage.watch_up_next().await;
    assert_eq!(reconnected.borrow().count, 3);
    stage.set_paused(true);
    stage.drop_soft_for_panic().await;
    assert_eq!(*feed.borrow(), UpNext::default());
    stage.clear().await;
    assert_eq!(*feed.borrow(), UpNext::default());
}

#[tokio::test]
async fn up_next_does_not_announce_a_part_behind_its_own_unchecked_text() {
    let (tx, _) = broadcast::channel(8);
    let stage = StageScheduler::new(tx);
    stage.set_soft_paused(true).await.unwrap();
    let mut rx = stage.watch_up_next().await;
    let text = stage.reserve(1, "71", 0, StageLane::Notification).await;
    let picture = stage.reserve(1, "71", 200, StageLane::Media).await;
    stage.ready(picture, media(1, "71")).await;
    assert_eq!(rx.borrow_and_update().count, 0);
    stage.ready(text, notification(1, "71")).await;
    assert_eq!(rx.borrow_and_update().count, 1);
}

fn sticker(timestamp: u64, message_id: &str) -> RelayEvent {
    RelayEvent::Sticker(StickerEvent {
        display_ticket: None,
        ends_at: None,
        id: message_id.into(),
        name: message_id.into(),
        format: "png".into(),
        url: format!("https://cdn.discordapp.com/stickers/{message_id}.png"),
        cached_media_id: None,
        author: AuthorIdentity {
            username: "user".into(),
            display_avatar_url: String::new(),
        },
        timestamp,
        message_id: message_id.into(),
    })
}

#[tokio::test]
async fn a_sticker_shows_at_once_beside_media_and_music_and_waits_only_for_stickers() {
    let (tx, mut rx) = broadcast::channel(16);
    let scheduler = StageScheduler::new(tx);
    scheduler.enqueue(media(1, "1"), StageLane::Media).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    scheduler.lanes_state(true, true, false, false).await;
    // Reserved as media: becoming a sticker moves it to the sticker place.
    let first = scheduler.reserve(2, "2", 100, StageLane::Media).await;
    scheduler.ready(first, sticker(2, "2")).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Sticker(event)) if event.id == "2"));
    assert_eq!(scheduler.lane_of(first).await, Some(StageLane::Sticker));
    scheduler.lanes_state(true, true, false, true).await;
    scheduler.enqueue(sticker(3, "3"), StageLane::Sticker).await;
    assert!(rx.try_recv().is_err());
    // A newer media still waits for the media place, not for stickers.
    scheduler.enqueue(media(4, "4"), StageLane::Media).await;
    assert!(rx.try_recv().is_err());
    scheduler.lanes_state(true, true, false, false).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Sticker(event)) if event.id == "3"));
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn the_display_delay_splits_into_steps_without_content() {
    let (tx, mut rx) = broadcast::channel(16);
    let stage = StageScheduler::new(tx);
    let posted = now_ms() - 1_000;
    let message_id = |posted: u64| ((posted - 1_420_070_400_000_u64) << 22).to_string();
    let (first_id, second_id) = (message_id(posted), message_id(posted + 1));
    let first = stage
        .reserve(posted, &first_id, 200, StageLane::Media)
        .await;
    let second = stage
        .reserve_waiting(posted + 1, &second_id, 200, StageLane::Media)
        .await;
    // The second media waits for a download slot, then for the first one to leave the screen.
    tokio::time::sleep(Duration::from_millis(30)).await;
    let second = second.begin();
    for (ticket, id, kind) in [
        (first, &first_id, MediaKind::Video),
        (second, &second_id, MediaKind::Gif),
    ] {
        let RelayEvent::Media(mut item) = media(posted, id) else {
            unreachable!()
        };
        item.kind = kind;
        item.display_ticket = Some(ticket.0);
        stage.ready(ticket, RelayEvent::Media(item)).await;
    }
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    tokio::time::sleep(Duration::from_millis(30)).await;
    stage.skip_active().await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));

    let delay = stage
        .media_display_delay(second.0, now_ms() + 40)
        .await
        .unwrap();
    assert_eq!((delay.what, delay.ready_behind), ("gif", Some("media")));
    assert!(delay.to_relay_ms >= 999, "{delay:?}");
    assert!(delay.slot_ms >= 25, "{delay:?}");
    assert!(delay.queue_ms >= 25, "{delay:?}");
    assert!(delay.page_ms >= 40, "{delay:?}");
    assert_eq!(
        delay.to_relay_ms + delay.slot_ms + delay.checks_ms + delay.queue_ms + delay.page_ms,
        delay.total_ms
    );
    let line = delay.to_string();
    assert!(
        line.starts_with(&format!(
            "{} ms (gif, media place; to Relay ",
            delay.total_ms
        )),
        "{line}"
    );
    assert!(
        !line.contains(&second_id) && !line.contains("cdn.discordapp.com"),
        "{line}"
    );
}

#[tokio::test]
async fn a_small_image_is_timed_on_the_sticker_place() {
    let (tx, mut rx) = broadcast::channel(16);
    let stage = StageScheduler::new(tx);
    let posted = now_ms();
    let id = ((posted - 1_420_070_400_000_u64) << 22).to_string();
    let ticket = stage.reserve(posted, &id, 200, StageLane::Sticker).await;
    let RelayEvent::Sticker(mut item) = sticker(posted, &id) else {
        unreachable!()
    };
    item.format = "image".into();
    item.display_ticket = Some(ticket.0);
    stage.ready(ticket, RelayEvent::Sticker(item)).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Sticker(_))));
    let delay = stage.media_display_delay(ticket.0, now_ms()).await.unwrap();
    assert_eq!(
        (delay.what, delay.lane),
        ("small image", StageLane::Sticker)
    );
    assert!(delay.to_string().contains("(small image, sticker place;"));
}

#[tokio::test]
async fn a_discord_clock_ahead_of_this_pc_still_adds_up() {
    let (tx, mut rx) = broadcast::channel(16);
    let stage = StageScheduler::new(tx);
    let posted = now_ms() + 400;
    let id = ((posted - 1_420_070_400_000_u64) << 22).to_string();
    let ticket = stage.reserve(posted, &id, 200, StageLane::Media).await;
    let RelayEvent::Media(mut item) = media(posted, &id) else {
        unreachable!()
    };
    item.display_ticket = Some(ticket.0);
    stage.ready(ticket, RelayEvent::Media(item)).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    let delay = stage
        .media_display_delay(ticket.0, now_ms() + 60)
        .await
        .unwrap();
    assert_eq!(delay.to_relay_ms, 0);
    assert_eq!(
        delay.slot_ms + delay.checks_ms + delay.queue_ms + delay.page_ms,
        delay.total_ms
    );
}

#[tokio::test]
async fn a_media_ready_during_music_is_logged_behind_music() {
    let (tx, mut rx) = broadcast::channel(16);
    let stage = StageScheduler::new(tx);
    stage.stage_state(false, true, false).await;
    let posted = now_ms();
    let id = ((posted - 1_420_070_400_000_u64) << 22).to_string();
    let ticket = stage.reserve(posted, &id, 200, StageLane::Media).await;
    let RelayEvent::Media(mut item) = media(posted, &id) else {
        unreachable!()
    };
    item.display_ticket = Some(ticket.0);
    stage.ready(ticket, RelayEvent::Media(item)).await;
    assert!(rx.try_recv().is_err());
    tokio::time::sleep(Duration::from_millis(20)).await;
    stage.stage_state(false, false, false).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    let delay = stage.media_display_delay(ticket.0, now_ms()).await.unwrap();
    assert!(delay.queue_ms >= 15, "{delay:?}");
    assert!(
        delay.to_string().contains(" behind music, page "),
        "{delay}"
    );
}

#[tokio::test]
async fn a_waiting_start_that_panics_or_hangs_does_not_stop_the_stage() {
    for hangs in [false, true] {
        let (tx, mut rx) = broadcast::channel(16);
        let stage =
            StageScheduler::with_timeouts(tx, Duration::from_millis(50), Duration::from_millis(50));
        stage.set_soft_paused(true).await.unwrap();
        stage
            .start_or_defer(
                DeferredKind::Reaction,
                25,
                None,
                false,
                move |_| {
                    Box::pin(async move {
                        if hangs {
                            std::future::pending::<()>().await;
                        }
                        panic!("the start failed");
                    })
                },
                || panic!("a paused item started"),
            )
            .await
            .unwrap();
        stage.set_soft_paused(false).await.unwrap();
        stage.enqueue(media(1, "1"), StageLane::Media).await;
        let shown = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await;
        assert!(
            matches!(shown, Ok(Ok(RelayEvent::Media(_)))),
            "hangs: {hangs}"
        );
    }
}

#[tokio::test]
async fn a_held_item_whose_check_is_slow_does_not_keep_the_others_waiting() {
    let (tx, mut rx) = broadcast::channel(16);
    // Demoted after 100 ms, abandoned after 1.5 s.
    let stage =
        StageScheduler::with_timeouts(tx, Duration::from_millis(100), Duration::from_millis(100));
    stage.set_soft_paused(true).await.unwrap();
    let _slow = stage.reserve(10, "10", 0, StageLane::Media).await;
    let image = stage.reserve(20, "20", 0, StageLane::Media).await;
    stage.ready(image, media(20, "20")).await;
    stage.set_soft_paused(false).await.unwrap();
    let shown = tokio::time::timeout(Duration::from_millis(700), rx.recv()).await;
    assert!(matches!(shown, Ok(Ok(RelayEvent::Media(item))) if item.message_id == "20"));
}

#[tokio::test]
async fn panic_admission_cannot_become_ready_after_resume() {
    let (tx, mut rx) = broadcast::channel(16);
    let stage = StageScheduler::new(tx);
    stage.set_paused(true);
    let pending = stage.reserve_waiting(1, "10", 0, StageLane::Media).await;
    stage.set_paused(false);
    stage.ready(pending.begin(), media(1, "10")).await;
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn unclaimed_video_is_revoked_before_dispatching_the_next_ticket() {
    let (tx, mut rx) = broadcast::channel(16);
    let stage =
        StageScheduler::with_timeouts(tx, Duration::from_secs(2), Duration::from_millis(40));
    let video = |ticket: StageTicket| {
        let RelayEvent::Media(mut item) = media(1, "10") else {
            unreachable!()
        };
        item.kind = MediaKind::Video;
        item.display_ticket = Some(ticket.0);
        RelayEvent::Media(item)
    };
    let first = stage.reserve(1, "10", 0, StageLane::Media).await;
    let second = stage.reserve(2, "11", 0, StageLane::Media).await;
    stage.ready(first, video(first)).await;
    stage.ready(second, video(second)).await;
    assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(_))));
    assert!(
        matches!(tokio::time::timeout(Duration::from_secs(1), rx.recv()).await.unwrap(),
        Ok(RelayEvent::MediaExpired(id)) if id == first.0)
    );
    assert!(
        matches!(rx.recv().await, Ok(RelayEvent::Media(item)) if item.display_ticket == Some(second.0))
    );
    stage.stage_state(true, false, false).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(stage.media_on_screen().await);
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn unclaimed_images_and_gifs_expire_while_claimed_ones_keep_their_deadline() {
    for kind in [MediaKind::Image, MediaKind::Gif] {
        let (tx, mut rx) = broadcast::channel(16);
        let stage =
            StageScheduler::with_timeouts(tx, Duration::from_secs(2), Duration::from_millis(40));
        let timed = |id| {
            let RelayEvent::Media(mut item) = media(1, id) else {
                unreachable!()
            };
            item.kind = kind;
            RelayEvent::Media(item)
        };
        let a = stage.reserve(1, "10", 0, StageLane::Media).await;
        let b = stage.reserve(2, "11", 0, StageLane::Media).await;
        stage.ready_timed(a, timed("10"), Some(180)).await;
        stage.ready_timed(b, timed("11"), Some(300)).await;
        assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(m)) if m.display_ticket == Some(a.0)));
        assert!(
            matches!(tokio::time::timeout(Duration::from_secs(1), rx.recv()).await.unwrap(),
            Ok(RelayEvent::MediaExpired(id)) if id == a.0)
        );
        assert!(matches!(rx.try_recv(), Ok(RelayEvent::Media(m)) if m.display_ticket == Some(b.0)));
        stage.stage_state(true, false, false).await;
        tokio::time::sleep(Duration::from_millis(220)).await;
        assert!(stage.inner.state.lock().await.is_active(b));
        while let Ok(event) = rx.try_recv() {
            assert!(matches!(event, RelayEvent::MediaExpired(id) if id == a.0));
        }
        assert!(
            matches!(tokio::time::timeout(Duration::from_secs(1), rx.recv()).await.unwrap(),
            Ok(RelayEvent::MediaExpired(id)) if id == b.0)
        );
    }
}
