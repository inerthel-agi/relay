use super::*;

use std::io::{Read, Write};

use crate::{
    config::AppConfig,
    credentials::load_or_create_relay_secret,
    model::{
        AuthorIdentity, MediaEvent, MediaKind, MusicPlaybackEvent, MusicPlaybackMode, RelayEvent,
    },
    state::{CachedMedia, MediaArtwork, MediaAudio},
};

#[test]
fn injects_hex_secret_into_html_head() {
    let html = "<html><head></head><body></body></html>";
    assert_eq!(
        inject_relay_secret(html, "abc123"),
        "<html><head><meta name=\"relay-secret\" content=\"abc123\"></head><body></body></html>"
    );
    assert_eq!(inject_relay_secret(html, "not hex!"), html);
    let already = "<html><head><meta name=\"relay-secret\" content=\"abc123\"></head></html>";
    assert_eq!(inject_relay_secret(already, "abc123"), already);
}

#[test]
fn compares_secrets_without_prefix_matches() {
    assert!(secret_matches(Some("private"), "private"));
    assert!(!secret_matches(Some("priv"), "private"));
    assert!(!secret_matches(None, "private"));

    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        HeaderValue::from_static("theme=dark; relay_secret=private"),
    );
    assert!(request_secret_matches(None, &headers, "private"));
}

#[test]
fn accepts_only_local_overlay_and_tauri_origins() {
    assert!(origin_allowed(None, 4590));
    assert!(origin_allowed(
        Some(&HeaderValue::from_static("http://127.0.0.1:4590")),
        4590
    ));
    assert!(origin_allowed(
        Some(&HeaderValue::from_static("http://localhost:4590")),
        4590
    ));
    assert!(origin_allowed(
        Some(&HeaderValue::from_static("http://tauri.localhost")),
        4590
    ));
    assert!(!origin_allowed(
        Some(&HeaderValue::from_static("https://example.com")),
        4590
    ));
    assert!(!origin_allowed(
        Some(&HeaderValue::from_static(
            "http://localhost:4590.attacker.test"
        )),
        4590
    ));
    assert!(!origin_allowed(
        Some(&HeaderValue::from_static("http://localhost:4591")),
        4590
    ));
}

#[test]
fn youtube_widget_pages_use_localhost_referrer_host() {
    // YouTube rejects embeds whose Referer is http://127.0.0.1 (error 150)
    // but accepts http://localhost on the same loopback interface.
    assert!(crate::widget::youtube_embed_host().starts_with("localhost"));
    assert_ne!(crate::widget::youtube_embed_host(), "127.0.0.1");
}

#[test]
fn youtube_loopback_ip_redirects_to_localhost() {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:4590"));
    let response = redirect_path_off_loopback_ip(&headers, "/youtube").expect("redirect");
    assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(
        response.headers().get(header::LOCATION).unwrap(),
        "http://localhost:4590/youtube"
    );

    let mut localhost = HeaderMap::new();
    localhost.insert(header::HOST, HeaderValue::from_static("localhost:4590"));
    assert!(redirect_path_off_loopback_ip(&localhost, "/youtube").is_none());
}

#[test]
fn music_clock_anchor_waits_for_dispatch_and_survives_idle() {
    let playback = MusicPlaybackEvent {
        playback_id: "queued-track".into(),
        video_id: "dQw4w9WgXcQ".into(),
        title: "Queued track".into(),
        channel_title: "Relay".into(),
        thumbnail: String::new(),
        duration_seconds: 120,
        mode: MusicPlaybackMode::Full,
        start_seconds: 0,
        end_seconds: None,
        requested_by: "tester".into(),
    };
    let mut clock = MusicClockState::default();
    assert_eq!(current_music_anchor(&clock, "queued-track"), None);
    assert!(music_play_payload(playback.clone(), None).is_none());

    let started_at_ms = mark_music_anchor(&mut clock, "queued-track");
    assert_eq!(
        current_music_anchor(&clock, "queued-track"),
        Some(started_at_ms)
    );
    assert_eq!(mark_music_anchor(&mut clock, "queued-track"), started_at_ms);

    // MusicIdle is a transport transition; a late bootstrap still uses the
    // authoritative dispatch anchor instead of resetting it per socket.
    let payload = music_play_payload(playback, Some(started_at_ms)).unwrap();
    assert_eq!(payload["payload"]["serverStartedAtMs"], started_at_ms);
}

#[test]
fn obs_visual_loopback_ip_redirects_to_localhost() {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:4590"));
    let response = redirect_path_off_loopback_ip(&headers, "/obs/visual").expect("redirect");
    assert_eq!(
        response.headers().get(header::LOCATION).unwrap(),
        "http://localhost:4590/obs/visual"
    );
}

#[test]
fn output_config_never_serializes_private_scanner_values() {
    let config = AppConfig {
        game_troll: crate::game_troll::settings::Settings {
            enabled: true,
            allowed_role_ids: vec!["123456789012345679".into()],
            allowed_channel_ids: vec!["923456789012345670".into()],
            games: vec![crate::game_troll::settings::Game {
                executable: "C:\\SecretGames\\owner-only.exe".into(),
                bindings: std::collections::BTreeMap::from([(
                    crate::game_troll::settings::Kind::Jump,
                    "F".into(),
                )]),
                ..Default::default()
            }],
            ..Default::default()
        },
        privacy_custom_patterns: vec!["private-value-marker".into()],
        privacy_allowlist: vec!["allowlist-value-marker".into()],
        ..AppConfig::default()
    };
    let serialized = serde_json::to_string(&OverlayConfig::from(&config)).unwrap();

    assert!(!serialized.contains("private-value-marker"));
    assert!(!serialized.contains("allowlist-value-marker"));
    assert!(!serialized.contains("privacyCustomPatterns"));
    assert!(!serialized.contains("privacyAllowlist"));
    let projection: serde_json::Value = serde_json::from_str(&serialized).unwrap();
    assert_eq!(projection["gameTrollEnabled"], true);
    for marker in [
        "SecretGames",
        "owner-only.exe",
        "123456789012345679",
        "923456789012345670",
        "bindings",
        "rouletteClosePercent",
        "weaponDigits",
        "allowedRoleIds",
    ] {
        assert!(
            !serialized.contains(marker),
            "private Game Troll settings reached a public output"
        );
    }
}

#[test]
fn output_config_carries_one_session_per_relay_start() {
    let first = serde_json::to_value(OverlayConfig::from(&AppConfig::default())).unwrap();
    let second = serde_json::to_value(OverlayConfig::from(&AppConfig::default())).unwrap();
    let session = first["relaySession"].as_str().expect("relay session");
    assert!(!session.is_empty());
    // Stable for the whole run: pages only reload after a real restart.
    assert_eq!(second["relaySession"], first["relaySession"]);
}

#[test]
fn classifies_valid_output_sources_and_client_contexts() {
    let visual_preview =
        output_connection("overlay", &access_query(Some("visual"), Some("preview")))
            .expect("visual preview should be accepted");
    assert_eq!(visual_preview.source, OutputSource::Visual);
    assert_eq!(visual_preview.client, OutputClient::Preview);

    let sticker_preview =
        output_connection("sticker", &access_query(Some("sticker"), Some("preview")))
            .expect("sticker preview should be accepted");
    assert_eq!(sticker_preview.source, OutputSource::Sticker);
    assert_eq!(sticker_preview.client, OutputClient::Preview);
    assert!(!output_reports_stage_clock(Some(sticker_preview)));
    assert!(output_connection("sticker", &access_query(Some("sticker"), Some("widget"))).is_none());

    let combined = output_connection("overlay", &access_query(None, None))
        .expect("legacy overlay should remain supported");
    assert_eq!(combined.source, OutputSource::All);
    assert_eq!(combined.client, OutputClient::Obs);
    let widget = output_connection("overlay", &access_query(None, Some("widget")))
        .expect("the Windows widget should be accepted for the combined overlay");
    assert!(output_receives_music(Some(widget)));

    assert!(output_connection("tts", &access_query(Some("audio"), None)).is_none());
    assert!(output_connection("tts", &access_query(None, Some("widget"))).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn serves_authenticated_overlay_and_broadcasts_under_load() {
    let port = free_local_port();
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        port,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    start_server(core.clone()).await.unwrap();
    let secret = load_or_create_relay_secret().unwrap();

    assert!(http_status(port, "/overlay").starts_with("HTTP/1.1 401"));
    assert!(http_status(port, &format!("/overlay?secret={secret}")).starts_with("HTTP/1.1 200"));
    let visual_response = http_response(port, "/medias");
    assert!(visual_response.starts_with("HTTP/1.1 200"));
    assert!(visual_response.contains(&format!(
        "<meta name=\"relay-secret\" content=\"{secret}\">"
    )));
    let rebound = http_response_with_host(port, "/medias", "attacker.test");
    assert!(rebound.starts_with("HTTP/1.1 403"));
    assert!(!rebound.contains(&secret));
    assert!(!visual_response.contains(&format!("relay_secret={secret}")));
    assert!(
        visual_response
            .to_ascii_lowercase()
            .contains("cache-control: private, no-store")
    );
    assert!(
        visual_response
            .to_ascii_lowercase()
            .contains("set-cookie: relay_secret=; path=/; httponly; samesite=strict; max-age=0")
    );
    assert!(visual_response.contains("content=\"visual\""));
    assert!(visual_response.contains("https://*.discordapp.net"));
    assert!(visual_response.contains("https://*.klipy.com"));
    assert!(visual_response.contains("https://media.tenor.com"));
    assert!(visual_response.contains("https://i.ytimg.com"));
    let visual_headers = visual_response.to_ascii_lowercase();
    assert!(visual_headers.contains("referrer-policy: strict-origin-when-cross-origin"));
    assert!(!visual_headers.contains("referrer-policy: no-referrer"));
    let audio_response = http_response(port, "/audios");
    assert!(audio_response.starts_with("HTTP/1.1 200"));
    assert!(audio_response.contains("content=\"audio\""));
    let root = http_response(port, "/");
    assert!(root.starts_with("HTTP/1.1 302"));
    assert!(root.contains("location: /obs/visual"));
    assert!(http_status(port, "/health").starts_with("HTTP/1.1 404"));
    // /youtube on 127.0.0.1 must redirect: YouTube rejects that Referer (error 150).
    let youtube_redirect = http_response(port, "/youtube");
    assert!(youtube_redirect.starts_with("HTTP/1.1 307"));
    assert!(youtube_redirect.contains(&format!("location: http://localhost:{port}/youtube")));
    let youtube_response = http_response_with_host(port, "/youtube", "localhost");
    assert!(youtube_response.starts_with("HTTP/1.1 200"));
    assert!(youtube_response.contains("content=\"youtube\""));
    let obs_visual_redirect = http_response(port, "/obs/visual");
    assert!(obs_visual_redirect.starts_with("HTTP/1.1 307"));
    assert!(obs_visual_redirect.contains(&format!("location: http://localhost:{port}/obs/visual")));
    let obs_visual = http_response_with_host(port, "/obs/visual", "localhost");
    assert!(obs_visual.starts_with("HTTP/1.1 200"));
    assert!(obs_visual.contains("src=\"/medias\""));
    assert!(obs_visual.contains("src=\"/stickers\""));
    assert!(obs_visual.contains("src=\"/notifications\""));
    assert!(obs_visual.contains("src=\"/youtube\""));
    assert!(obs_visual.contains("allowtransparency=\"true\""));
    assert!(!obs_visual.contains("color-scheme\" content=\"light only\""));
    let obs_audio = http_response(port, "/obs/audio");
    assert!(obs_audio.starts_with("HTTP/1.1 200"));
    assert!(obs_audio.contains("src=\"/audios\""));
    assert!(!obs_audio.contains("src=\"/tts\""));
    assert!(http_status(port, "/tts").starts_with("HTTP/1.1 404"));
    assert!(http_status(port, "/notifications").starts_with("HTTP/1.1 200"));
    assert!(http_status(port, "/notifications?secret=wrong").starts_with("HTTP/1.1 401"));
    assert!(
        http_status(port, &format!("/notifications?secret={secret}")).starts_with("HTTP/1.1 200")
    );
    // Notifications are visual only: the former speech audio route is gone.
    assert!(
        http_status(
            port,
            &format!("/tts-audio/123456789012345678?secret={secret}")
        )
        .starts_with("HTTP/1.1 404")
    );
    core.media_artwork.write().await.push_front(MediaArtwork {
        id: "223456789012345678".into(),
        content_type: "image/png".into(),
        bytes: axum::body::Bytes::from_static(b"PNG-test"),
        buffer_capacity: 0,
    });
    assert!(http_status(port, "/media-artwork/223456789012345678").starts_with("HTTP/1.1 401"));
    assert!(
        http_status(
            port,
            &format!("/media-artwork/223456789012345678?secret={secret}")
        )
        .starts_with("HTTP/1.1 200")
    );
    core.media_audio.write().await.push_front(MediaAudio {
        id: "323456789012345678".into(),
        content_type: "audio/mpeg".into(),
        bytes: axum::body::Bytes::from_static(b"ID3-original-audio"),
        buffer_capacity: 0,
    });
    assert!(http_status(port, "/media-audio/323456789012345678").starts_with("HTTP/1.1 401"));
    assert!(
        http_status(
            port,
            &format!("/media-audio/323456789012345678?secret={secret}")
        )
        .starts_with("HTTP/1.1 200")
    );
    core.cached_media.write().await.push_front(CachedMedia {
        id: "423456789012345678-embed-0".into(),
        content_type: "video/mp4".into(),
        bytes: axum::body::Bytes::from_static(b"0123456789"),
        buffer_capacity: 0,
    });
    assert!(
        http_status(port, "/media-cache/423456789012345678-embed-0").starts_with("HTTP/1.1 401")
    );
    assert!(
        http_status(
            port,
            &format!("/media-cache/423456789012345678-embed-0?secret={secret}")
        )
        .starts_with("HTTP/1.1 200")
    );

    let mut clients = Vec::new();
    for _ in 0..8 {
        let (mut client, _) = tokio_tungstenite::connect_async(format!(
            "ws://127.0.0.1:{port}/ws?role=overlay&source=visual&client=obs&secret={secret}"
        ))
        .await
        .unwrap();
        let initial = client.next().await.unwrap().unwrap();
        assert!(initial.to_text().unwrap().contains("\"type\":\"config\""));
        let appearance = client.next().await.unwrap().unwrap();
        assert!(
            appearance
                .to_text()
                .unwrap()
                .contains("\"type\":\"appearance\"")
        );
        let clock = client.next().await.unwrap().unwrap();
        assert!(clock.to_text().unwrap().contains("\"type\":\"mediaClock\""));
        let stage = client.next().await.unwrap().unwrap();
        assert!(stage.to_text().unwrap().contains("\"type\":\"stageClock\""));
        let reaction = client.next().await.unwrap().unwrap();
        assert!(
            reaction
                .to_text()
                .unwrap()
                .contains("\"type\":\"reaction\"")
        );
        clients.push(client);
    }
    let (mut preview_client, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=overlay&source=visual&client=preview&secret={secret}"
    ))
    .await
    .unwrap();
    let initial = preview_client.next().await.unwrap().unwrap();
    assert!(initial.to_text().unwrap().contains("\"type\":\"config\""));
    let appearance = preview_client.next().await.unwrap().unwrap();
    assert!(
        appearance
            .to_text()
            .unwrap()
            .contains("\"type\":\"appearance\"")
    );
    let reaction = preview_client.next().await.unwrap().unwrap();
    assert!(
        reaction
            .to_text()
            .unwrap()
            .contains("\"type\":\"reaction\"")
    );
    clients.push(preview_client);
    let (mut widget_client, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=overlay&source=visual&client=widget&secret={secret}"
    ))
    .await
    .unwrap();
    let initial = widget_client.next().await.unwrap().unwrap();
    assert!(initial.to_text().unwrap().contains("\"type\":\"config\""));
    let appearance = widget_client.next().await.unwrap().unwrap();
    assert!(
        appearance
            .to_text()
            .unwrap()
            .contains("\"type\":\"appearance\"")
    );
    let stage = widget_client.next().await.unwrap().unwrap();
    assert!(stage.to_text().unwrap().contains("\"type\":\"stageClock\""));
    let reaction = widget_client.next().await.unwrap().unwrap();
    assert!(
        reaction
            .to_text()
            .unwrap()
            .contains("\"type\":\"reaction\"")
    );
    clients.push(widget_client);
    // The former speech page role is refused: notifications use role=notification.
    assert!(
        tokio_tungstenite::connect_async(format!(
            "ws://127.0.0.1:{port}/ws?role=tts&source=tts&client=obs&secret={secret}"
        ))
        .await
        .is_err()
    );
    let (mut notification_client, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=notification&source=notification&client=obs&secret={secret}"
    ))
    .await
    .unwrap();
    let initial = notification_client.next().await.unwrap().unwrap();
    assert!(initial.to_text().unwrap().contains("\"type\":\"config\""));
    let appearance = notification_client.next().await.unwrap().unwrap();
    assert!(
        appearance
            .to_text()
            .unwrap()
            .contains("\"type\":\"appearance\"")
    );
    let stage = notification_client.next().await.unwrap().unwrap();
    assert!(stage.to_text().unwrap().contains("\"type\":\"stageClock\""));
    let reaction = notification_client.next().await.unwrap().unwrap();
    assert!(
        reaction
            .to_text()
            .unwrap()
            .contains("\"type\":\"reaction\"")
    );
    let pin = notification_client.next().await.unwrap().unwrap();
    assert!(pin.to_text().unwrap().contains("\"type\":\"messagePin\""));
    clients.push(notification_client);

    for index in 0..300 {
        let event = MediaEvent {
            display_ticket: None,
            ends_at: None,
            kind: MediaKind::Image,
            guild_tag: None,
            url: format!("https://cdn.discordapp.com/test/{index}.png"),
            proxy_url: format!("https://media.discordapp.net/test/{index}.png"),
            filename: format!("{index}.png"),
            content_type: "image/png".into(),
            artwork_id: None,
            audio_id: None,
            cached_media_id: None,
            title: None,
            artist: None,
            text: None,
            author: AuthorIdentity {
                username: "stability".into(),
                display_avatar_url: "https://cdn.discordapp.com/avatar.png".into(),
            },
            timestamp: index,
            message_id: format!("10000000000000{index:04}"),
        };
        {
            let mut history = core.history.write().await;
            history.push_front(crate::model::HistoryEntry::Media(event.clone()));
            history.truncate(crate::state::HISTORY_LIMIT);
        }
        let _ = core.relay_tx.send(RelayEvent::Media(event));
    }

    for client in &mut clients {
        for _ in 0..300 {
            let message = tokio::time::timeout(Duration::from_secs(5), client.next())
                .await
                .expect("broadcast timed out")
                .expect("socket closed")
                .expect("websocket error");
            assert!(message.to_text().unwrap().contains("\"type\":\"media\""));
        }
    }
    assert_eq!(core.history.read().await.len(), 50);
    let status = core.server_status.read().await.clone();
    assert_eq!(status.overlay_clients, 9);
    assert_eq!(status.outputs.visual.obs_clients, 8);
    assert_eq!(status.outputs.visual.preview_clients, 1);
    assert_eq!(status.outputs.visual.widget_clients, 1);
    assert!(status.outputs.visual.last_connected_at.is_some());
    assert_eq!(status.outputs.notification.obs_clients, 1);

    start_server(core.clone()).await.unwrap();
    for client in &mut clients {
        let closed = tokio::time::timeout(Duration::from_secs(5), client.next())
            .await
            .expect("old socket did not close after restart");
        assert!(
            closed.is_none()
                || closed.is_some_and(|message| message.is_ok_and(|value| value.is_close()))
        );
    }
    drop(clients);
    stop_server(&core).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn serves_the_shared_output_style_and_only_bundled_fonts() {
    let port = free_local_port();
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        port,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    start_server(core.clone()).await.unwrap();

    let css = http_response(port, "/output-theme.css");
    assert!(css.starts_with("HTTP/1.1 200"));
    assert!(css.contains("data-output-style=\"signal\""));
    // Fonts come from Relay itself; the policy allows no other font host.
    assert!(
        css.to_ascii_lowercase()
            .contains("font-src 'self'; img-src")
    );
    assert!(http_response(port, "/output-theme.js").contains("relayOutputTheme"));
    // Shared reconnect, port move and restart reload for every output page.
    assert!(http_response(port, "/output-connection.js").contains("const RelayConnection"));
    // Font bodies are binary, so read raw bytes instead of a UTF-8 string.
    let mut stream = std::net::TcpStream::connect((HOST, port)).unwrap();
    write!(
        stream,
        "GET /output-fonts/Inter.woff2 HTTP/1.1\r\nHost: {HOST}:{port}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    let font = String::from_utf8_lossy(&bytes);
    assert!(font.starts_with("HTTP/1.1 200"), "{font}");
    assert!(
        font.to_ascii_lowercase()
            .contains("content-type: font/woff2")
    );
    assert!(http_status(port, "/output-fonts/OFL-1.1.txt").starts_with("HTTP/1.1 404"));
    assert!(http_status(port, "/output-fonts/..%2Fconfig.json").starts_with("HTTP/1.1 404"));

    stop_server(&core).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reaction_and_library_routes_keep_assets_private() {
    let port = free_local_port();
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        port,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    start_server(core.clone()).await.unwrap();
    let secret = load_or_create_relay_secret().unwrap();

    let reactions = http_response(port, "/reactions");
    assert!(reactions.starts_with("HTTP/1.1 200"));
    assert!(reactions.contains(&format!(
        "<meta name=\"relay-secret\" content=\"{secret}\">"
    )));
    assert!(
        reactions
            .to_ascii_lowercase()
            .contains("set-cookie: relay_secret=; path=/; httponly; samesite=strict; max-age=0")
    );

    assert!(http_status(port, "/reaction-sound/bad").starts_with("HTTP/1.1 401"));
    assert!(http_status(port, "/reaction-sound/bad?secret=wrong").starts_with("HTTP/1.1 401"));
    assert!(
        http_status(port, &format!("/reaction-sound/bad?secret={secret}"))
            .starts_with("HTTP/1.1 404")
    );

    assert!(http_status(port, "/library-asset/bad").starts_with("HTTP/1.1 401"));
    assert!(http_status(port, "/library-asset/bad?secret=wrong").starts_with("HTTP/1.1 401"));
    assert!(
        http_status(port, &format!("/library-asset/bad?secret={secret}"))
            .starts_with("HTTP/1.1 404")
    );

    let (mut reaction_client, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=reaction&source=reaction&client=obs&secret={secret}"
    ))
    .await
    .unwrap();
    assert!(
        reaction_client
            .next()
            .await
            .unwrap()
            .unwrap()
            .to_text()
            .unwrap()
            .contains("\"type\":\"config\"")
    );
    assert!(
        reaction_client
            .next()
            .await
            .unwrap()
            .unwrap()
            .to_text()
            .unwrap()
            .contains("\"type\":\"appearance\"")
    );
    assert!(
        reaction_client
            .next()
            .await
            .unwrap()
            .unwrap()
            .to_text()
            .unwrap()
            .contains("\"type\":\"reaction\"")
    );

    stop_server(&core).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn coordinates_split_video_and_audio_outputs() {
    let port = free_local_port();
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        port,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    start_server(core.clone()).await.unwrap();
    let secret = load_or_create_relay_secret().unwrap();

    let mut audio = connect_test_output(port, &secret, "audio").await;
    let initial_audio_clock = next_test_event(&mut audio, "mediaClock").await;
    assert_eq!(initial_audio_clock["payload"]["videoBusy"], false);
    assert_eq!(initial_audio_clock["payload"]["audioBusy"], false);

    let mut visual = connect_test_output(port, &secret, "visual").await;
    let initial_visual_clock = next_test_event(&mut visual, "mediaClock").await;
    assert_eq!(initial_visual_clock["payload"]["videoBusy"], false);
    assert_eq!(initial_visual_clock["payload"]["audioBusy"], false);

    send_test_clock(&mut visual, true).await;
    let visual_grant = next_test_event(&mut visual, "mediaGrant").await;
    assert_eq!(visual_grant["payload"]["granted"], true);
    let visual_busy = next_test_event(&mut visual, "mediaClock").await;
    assert_eq!(visual_busy["payload"]["videoBusy"], true);
    let visual_busy = next_test_event(&mut audio, "mediaClock").await;
    assert_eq!(visual_busy["payload"]["videoBusy"], true);

    send_test_clock(&mut audio, true).await;
    let audio_grant = next_test_event(&mut audio, "mediaGrant").await;
    assert_eq!(audio_grant["payload"]["granted"], false);

    core.publish_media(test_media(MediaKind::Video, "video"))
        .await;
    let video_event = next_test_event(&mut audio, "media").await;
    assert_eq!(video_event["payload"]["kind"], "video");
    let video_event = next_test_event(&mut visual, "media").await;
    assert_eq!(video_event["payload"]["kind"], "video");

    core.publish_media(test_media(MediaKind::Audio, "audio"))
        .await;
    let audio_event = next_test_event(&mut visual, "media").await;
    assert_eq!(audio_event["payload"]["kind"], "audio");
    let audio_event = next_test_event(&mut audio, "media").await;
    assert_eq!(audio_event["payload"]["kind"], "audio");

    drop(visual);
    let video_idle = next_test_event(&mut audio, "mediaClock").await;
    assert_eq!(video_idle["payload"]["videoBusy"], false);

    send_test_clock(&mut audio, true).await;
    let audio_grant = next_test_event(&mut audio, "mediaGrant").await;
    assert_eq!(audio_grant["payload"]["granted"], true);
    let audio_busy = next_test_event(&mut audio, "mediaClock").await;
    assert_eq!(audio_busy["payload"]["audioBusy"], true);

    send_test_clock(&mut audio, false).await;
    let audio_idle = next_test_event(&mut audio, "mediaClock").await;
    assert_eq!(audio_idle["payload"]["audioBusy"], false);

    stop_server(&core).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn coordinates_media_and_notification_stage_clock() {
    let port = free_local_port();
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        port,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    start_server(core.clone()).await.unwrap();
    let secret = load_or_create_relay_secret().unwrap();

    let mut overlay = connect_test_output(port, &secret, "all").await;
    let overlay_stage = next_test_event(&mut overlay, "stageClock").await;
    assert_eq!(overlay_stage["payload"]["mediaBusy"], false);
    assert_eq!(overlay_stage["payload"]["musicBusy"], false);
    assert_eq!(overlay_stage["payload"]["notificationBusy"], false);

    let (mut notification, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=notification&source=notification&client=widget&secret={secret}"
    ))
    .await
    .unwrap();
    assert_eq!(
        next_test_event(&mut notification, "config").await["type"],
        "config"
    );
    assert_eq!(
        next_test_event(&mut notification, "appearance").await["type"],
        "appearance"
    );
    let notification_stage = next_test_event(&mut notification, "stageClock").await;
    assert_eq!(notification_stage["payload"]["mediaBusy"], false);
    assert_eq!(notification_stage["payload"]["musicBusy"], false);
    assert_eq!(notification_stage["payload"]["notificationBusy"], false);

    notification
        .send(tokio_tungstenite::tungstenite::Message::Text(
            json!({ "type": "stageClock", "payload": { "lane": "notification", "busy": true } })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let busy = next_test_event(&mut overlay, "stageClock").await;
    assert_eq!(busy["payload"]["notificationBusy"], true);
    assert_eq!(busy["payload"]["mediaBusy"], false);
    let busy = next_test_event(&mut notification, "stageClock").await;
    assert_eq!(busy["payload"]["notificationBusy"], true);

    overlay
        .send(tokio_tungstenite::tungstenite::Message::Text(
            json!({ "type": "stageClock", "payload": { "lane": "media", "busy": true } })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    // Text cards have their own place: media is granted while one shows.
    let both = next_test_event(&mut overlay, "stageClock").await;
    assert_eq!(both["payload"]["mediaBusy"], true);
    assert_eq!(both["payload"]["notificationBusy"], true);
    assert!(both["payload"]["granted"].is_null());
    let both = next_test_event(&mut notification, "stageClock").await;
    assert_eq!(both["payload"]["mediaBusy"], true);

    notification
        .send(tokio_tungstenite::tungstenite::Message::Text(
            json!({ "type": "stageClock", "payload": { "lane": "notification", "busy": false } })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let media_only = next_test_event(&mut overlay, "stageClock").await;
    assert_eq!(media_only["payload"]["mediaBusy"], true);
    assert_eq!(media_only["payload"]["notificationBusy"], false);
    let media_only = next_test_event(&mut notification, "stageClock").await;
    assert_eq!(media_only["payload"]["mediaBusy"], true);
    assert_eq!(media_only["payload"]["notificationBusy"], false);

    let mut peer_overlay = connect_test_output(port, &secret, "all").await;
    let peer_initial = next_test_event(&mut peer_overlay, "stageClock").await;
    assert_eq!(peer_initial["payload"]["mediaBusy"], true);
    peer_overlay
        .send(tokio_tungstenite::tungstenite::Message::Text(
            json!({ "type": "stageClock", "payload": { "lane": "media", "busy": true } })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    // A same-lane grant must wake the claimant even though the global
    // mediaBusy boolean was already true because another output owns it.
    let peer_grant = next_test_event(&mut peer_overlay, "stageClock").await;
    assert_eq!(peer_grant["payload"]["mediaBusy"], true);
    assert_eq!(peer_grant["payload"]["notificationBusy"], false);

    stop_server(&core).await;
}

/// A track waiting in the queue was requested before the image: skipping the
/// current track must still show the image first, then start the next track.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_skipped_track_lets_media_sent_meanwhile_play_before_the_next_one() {
    let port = free_local_port();
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        port,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    start_server(core.clone()).await.unwrap();
    let secret = load_or_create_relay_secret().unwrap();
    let mut overlay = connect_test_output(port, &secret, "all").await;
    next_test_event(&mut overlay, "stageClock").await;

    let selection = |video_id: &str| crate::music::MusicSelection {
        owner_id: 7,
        owner_name: "owner".into(),
        channel_id: 9,
        track: crate::youtube::YouTubeTrack {
            video_id: video_id.into(),
            title: "Track".into(),
            channel_title: "Channel".into(),
            thumbnail: "https://i.ytimg.com/vi/test/default.jpg".into(),
            duration_seconds: 180,
        },
    };
    // Discord times, all a few seconds before the skip.
    let sent_at = crate::clock::now_ms() - 3_000;
    core.start_music(
        selection("aaaaaaaaaaa"),
        MusicPlaybackMode::Full,
        sent_at,
        "900",
    )
    .await;
    next_test_event(&mut overlay, "musicPlay").await;
    core.start_music(
        selection("bbbbbbbbbbb"),
        MusicPlaybackMode::Full,
        sent_at + 1_000,
        "901",
    )
    .await;
    let mut image = test_media(MediaKind::Image, "sent-during-music");
    image.timestamp = sent_at + 2_000;
    core.stage_scheduler
        .enqueue(
            RelayEvent::Media(image),
            crate::stage_scheduler::StageLane::Media,
        )
        .await;
    core.skip_playback().await;

    let outputs = ["media", "musicPlay"];
    let first = next_test_event_of(&mut overlay, &outputs).await;
    assert_eq!(first["type"], "media", "{first}");
    assert_eq!(first["payload"]["messageId"], "sent-during-music");
    // Nobody claims the image here: the stage moves on after the claim delay.
    let second = next_test_event_of(&mut overlay, &outputs).await;
    assert_eq!(second["type"], "musicPlay");
    assert_eq!(second["payload"]["videoId"], "bbbbbbbbbbb");
    stop_server(&core).await;
}

fn test_selection(video_id: &str) -> crate::music::MusicSelection {
    crate::music::MusicSelection {
        owner_id: 7,
        owner_name: "owner".into(),
        channel_id: 9,
        track: crate::youtube::YouTubeTrack {
            video_id: video_id.into(),
            title: "Track".into(),
            channel_title: "Channel".into(),
            thumbnail: "https://i.ytimg.com/vi/test/default.jpg".into(),
            duration_seconds: 180,
        },
    }
}

async fn start_test_server() -> (tempfile::TempDir, Arc<AppCore>, u16, String) {
    let port = free_local_port();
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.set_config(AppConfig {
        port,
        ..AppConfig::default()
    })
    .await
    .unwrap();
    start_server(core.clone()).await.unwrap();
    (
        directory,
        core,
        port,
        load_or_create_relay_secret().unwrap(),
    )
}

/// No output reported the end of the track (failed embed everywhere, page
/// gone): once its length and grace passed, the next track plays.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unreported_track_ends_and_the_next_one_plays() {
    let (_directory, core, port, secret) = start_test_server().await;
    let mut overlay = connect_test_output(port, &secret, "all").await;
    next_test_event(&mut overlay, "stageClock").await;
    let now = crate::clock::now_ms();
    core.start_music(
        test_selection("aaaaaaaaaaa"),
        MusicPlaybackMode::Full,
        now,
        "900",
    )
    .await;
    next_test_event(&mut overlay, "musicPlay").await;
    core.start_music(
        test_selection("bbbbbbbbbbb"),
        MusicPlaybackMode::Full,
        now,
        "901",
    )
    .await;
    let first = core.current_music().await.unwrap();

    // Started an hour ago on the server clock: well past 180 s plus the grace.
    let ended = tokio::time::timeout(
        Duration::from_secs(5),
        core.end_unreported_music(&first, now - 3_600_000),
    )
    .await
    .expect("an overdue track ends at once");
    assert!(ended);
    let next = next_test_event(&mut overlay, "musicPlay").await;
    assert_eq!(next["payload"]["videoId"], "bbbbbbbbbbb");
    stop_server(&core).await;
}

/// An embed that fails in OBS ends the track only once no other YouTube
/// player (here the combined page) can play it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_embed_ends_the_track_only_when_no_player_can_play_it() {
    let (_directory, core, port, secret) = start_test_server().await;
    let mut youtube = connect_test_output(port, &secret, "youtube").await;
    let mut combined = connect_test_output(port, &secret, "all").await;
    let now = crate::clock::now_ms();
    core.start_music(
        test_selection("aaaaaaaaaaa"),
        MusicPlaybackMode::Full,
        now,
        "900",
    )
    .await;
    let first = next_test_event(&mut youtube, "musicPlay").await;
    next_test_event(&mut combined, "musicPlay").await;
    core.start_music(
        test_selection("bbbbbbbbbbb"),
        MusicPlaybackMode::Full,
        now,
        "901",
    )
    .await;
    let failed = json!({
        "type": "musicEnded",
        "payload": { "playbackId": first["payload"]["playbackId"], "completed": false },
    })
    .to_string();

    youtube
        .send(tokio_tungstenite::tungstenite::Message::Text(
            failed.clone().into(),
        ))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        core.current_music().await.unwrap().video_id,
        "aaaaaaaaaaa",
        "the combined page still plays it"
    );

    combined
        .send(tokio_tungstenite::tungstenite::Message::Text(failed.into()))
        .await
        .unwrap();
    let next = next_test_event(&mut youtube, "musicPlay").await;
    assert_eq!(next["payload"]["videoId"], "bbbbbbbbbbb");
    stop_server(&core).await;
}

type TestWebSocket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect_test_output(port: u16, secret: &str, source: &str) -> TestWebSocket {
    let (mut client, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=overlay&source={source}&client=obs&secret={secret}"
    ))
    .await
    .unwrap();
    assert_eq!(
        next_test_event(&mut client, "config").await["type"],
        "config"
    );
    assert_eq!(
        next_test_event(&mut client, "appearance").await["type"],
        "appearance"
    );
    client
}

async fn next_test_event(client: &mut TestWebSocket, expected_type: &str) -> serde_json::Value {
    next_test_event_of(client, &[expected_type]).await
}

async fn next_test_event_of(client: &mut TestWebSocket, types: &[&str]) -> serde_json::Value {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(5), client.next())
            .await
            .expect("websocket event timed out")
            .expect("websocket closed")
            .expect("websocket error");
        if let tokio_tungstenite::tungstenite::Message::Ping(payload) = message {
            client
                .send(tokio_tungstenite::tungstenite::Message::Pong(payload))
                .await
                .unwrap();
            continue;
        }
        let event: serde_json::Value =
            serde_json::from_str(message.to_text().expect("text websocket event")).unwrap();
        if types.iter().any(|kind| event["type"] == *kind) {
            return event;
        }
    }
}

async fn send_test_clock(client: &mut TestWebSocket, busy: bool) {
    client
        .send(tokio_tungstenite::tungstenite::Message::Text(
            json!({ "type": "mediaClock", "payload": { "busy": busy } })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
}

fn test_media(kind: MediaKind, id: &str) -> MediaEvent {
    MediaEvent {
        display_ticket: None,
        ends_at: None,
        kind,
        guild_tag: None,
        url: format!("https://cdn.discordapp.com/{id}"),
        proxy_url: format!("https://media.discordapp.net/{id}"),
        filename: id.into(),
        content_type: "application/octet-stream".into(),
        artwork_id: None,
        audio_id: None,
        cached_media_id: None,
        title: None,
        artist: None,
        text: None,
        author: AuthorIdentity {
            username: "clock-test".into(),
            display_avatar_url: "https://cdn.discordapp.com/avatar.png".into(),
        },
        timestamp: 1,
        message_id: id.into(),
    }
}

fn free_local_port() -> u16 {
    std::net::TcpListener::bind((HOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn access_query(source: Option<&str>, client: Option<&str>) -> AccessQuery {
    AccessQuery {
        preview: None,
        target: None,
        legacy: None,
        deadlines: None,
        role: None,
        secret: None,
        token: None,
        source: source.map(str::to_owned),
        client: client.map(str::to_owned),
    }
}

#[test]
fn serves_cached_video_byte_ranges_inline() {
    let response = ranged_media_response(
        CachedMedia {
            id: "gif".into(),
            content_type: "video/mp4".into(),
            bytes: axum::body::Bytes::from_static(b"0123456789"),
            buffer_capacity: 0,
        },
        Some(&HeaderValue::from_static("bytes=2-5")),
    );
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 2-5/10");
    assert_eq!(response.headers()[header::CONTENT_TYPE], "video/mp4");
    assert!(
        response
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .is_none()
    );
}

fn http_status(port: u16, path: &str) -> String {
    http_response(port, path)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn http_response(port: u16, path: &str) -> String {
    http_response_with_host(port, path, HOST)
}

fn http_response_with_host(port: u16, path: &str, hostname: &str) -> String {
    let mut stream = std::net::TcpStream::connect((HOST, port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {hostname}:{port}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn notifications_use_the_notification_protocol_names() {
    let event = RelayEvent::Notification(crate::model::NotificationEvent {
        game_troll_receipt: false,
        reply: None,
        id: "1".into(),
        text: "Hello".into(),
        author: AuthorIdentity {
            username: "Relay".into(),
            display_avatar_url: String::new(),
        },
        guild_tag: None,
        timestamp: 1,
        segments: Vec::new(),
    });
    assert_eq!(
        serde_json::to_value(&event).unwrap()["type"],
        "notification"
    );
    // Output pages claim the notification lane and read notificationBusy.
    let lane: StageLane = serde_json::from_value(serde_json::json!("notification")).unwrap();
    assert_eq!(lane, StageLane::Notification);
    assert!(serde_json::from_value::<StageLane>(serde_json::json!("tts")).is_err());
    let clock = serde_json::to_value(StageClockState::default()).unwrap();
    assert!(clock.get("notificationBusy").is_some());
    assert!(clock.get("ttsBusy").is_none());
}

#[tokio::test]
async fn music_event_loop_ends_an_overdue_dispatched_track() {
    let directory = tempfile::tempdir().unwrap();
    let core = AppCore::load(directory.path().join("config.json")).unwrap();
    core.start_music(
        test_selection("aaaaaaaaaaa"),
        MusicPlaybackMode::Full,
        0,
        "900",
    )
    .await;
    let track = core.current_music().await.unwrap();
    let state = RelayServerState {
        core: core.clone(),
        port: 0,
        relay_secret: Arc::new(String::new()),
        client_shutdown: tokio::sync::broadcast::channel(1).0,
        media_clock_tx: tokio::sync::watch::channel(Default::default()).0,
        stage_clock_tx: tokio::sync::watch::channel(Default::default()).0,
        media_clock_counts: Default::default(),
        stage_clock_counts: Default::default(),
        music_players: Default::default(),
        music_clock: Default::default(),
    };
    state
        .music_clock
        .lock()
        .unwrap()
        .anchors
        .push_back((track.playback_id.clone(), now_ms() - 3_600_000));
    follow_music_events(state);
    let mut events = core.relay_tx.subscribe();
    core.relay_tx.send(RelayEvent::MusicPlay(track)).unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !matches!(events.recv().await.unwrap(), RelayEvent::MusicIdle) {}
    })
    .await
    .expect("the server must watch the dispatched track");
    assert!(core.current_music().await.is_none());
}

#[test]
fn output_pages_can_report_their_errors() {
    let message: OutputClientMessage = serde_json::from_str(
        r#"{"type":"clientError","payload":"boom (/overlay-assets/overlay.js:12)"}"#,
    )
    .unwrap();
    assert!(matches!(
        message,
        OutputClientMessage::ClientError(text) if text == "boom (/overlay-assets/overlay.js:12)"
    ));
}

#[tokio::test]
async fn a_page_that_stops_reading_fails_the_send_instead_of_blocking() {
    // A sink that never accepts the message, like a frozen OBS page.
    let mut frozen = Box::pin(futures_util::sink::unfold((), |(), _: Message| async {
        std::future::pending::<Result<(), axum::Error>>().await
    }));
    let started = std::time::Instant::now();
    let sent = send_within(
        &mut frozen,
        Message::Text("ping".into()),
        Duration::from_millis(50),
    )
    .await;
    assert!(sent.is_err());
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn a_restart_on_a_port_held_a_moment_still_binds() {
    let holder = std::net::TcpListener::bind((HOST, 0)).unwrap();
    let port = holder.local_addr().unwrap().port();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        drop(holder);
    });
    assert!(bind_after_stop(port).await.is_ok());
    release.join().unwrap();
}

/// Soak test, run by hand: `cargo test --lib soak -- --ignored --nocapture`,
/// `RELAY_SOAK_SECONDS` sets its length (60 s by default; 3600 for an hour).
/// A steady flow of media and text cards through the real server, shown by a
/// page that reconnects now and then, beside a page that connects and leaves
/// in a loop and a page that never reads. At the end the queue must drain and
/// the stage must be free.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "long: run by hand"]
async fn soak_the_stage_with_reconnecting_and_frozen_pages() {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use tokio_tungstenite::tungstenite::Message as WsMessage;

    let seconds = std::env::var("RELAY_SOAK_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(60);
    let (_directory, core, port, secret) = start_test_server().await;
    let running = Arc::new(AtomicBool::new(true));
    let shown = Arc::new(AtomicU64::new(0));

    // The page that shows everything: claims the right place, then frees it.
    let worker = {
        let (running, shown, secret) = (running.clone(), shown.clone(), secret.clone());
        tokio::spawn(async move {
            while running.load(Ordering::SeqCst) {
                let mut page = connect_test_output(port, &secret, "all").await;
                let reconnect_at = std::time::Instant::now() + Duration::from_secs(20);
                while running.load(Ordering::SeqCst) && std::time::Instant::now() < reconnect_at {
                    let Ok(Some(Ok(message))) =
                        tokio::time::timeout(Duration::from_millis(200), page.next()).await
                    else {
                        continue;
                    };
                    let Ok(event) = serde_json::from_str::<serde_json::Value>(
                        message.to_text().unwrap_or_default(),
                    ) else {
                        continue;
                    };
                    let lane = match event["type"].as_str() {
                        Some("media") => "media",
                        Some("notification") => "notification",
                        _ => continue,
                    };
                    for busy in [true, false] {
                        let report = json!({ "type": "stageClock", "payload": { "lane": lane, "busy": busy } });
                        let _ = page.send(WsMessage::Text(report.to_string().into())).await;
                    }
                    shown.fetch_add(1, Ordering::SeqCst);
                }
            }
        })
    };
    // A page that connects and leaves again and again (an OBS scene switch loop).
    let flapping = {
        let (running, secret) = (running.clone(), secret.clone());
        tokio::spawn(async move {
            while running.load(Ordering::SeqCst) {
                let page = connect_test_output(port, &secret, "all").await;
                tokio::time::sleep(Duration::from_millis(300)).await;
                drop(page);
            }
        })
    };
    // A page that never reads anything (a frozen browser source).
    let (frozen, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=overlay&source=all&client=obs&secret={secret}"
    ))
    .await
    .unwrap();

    let started = std::time::Instant::now();
    let mut sent = 0_u64;
    while started.elapsed() < Duration::from_secs(seconds) {
        if core.stage_scheduler.queue_snapshot().await.len() >= 20 {
            tokio::time::sleep(Duration::from_millis(5)).await;
            continue;
        }
        sent += 1;
        let id = (1_000_000 + sent).to_string();
        let now = crate::clock::now_ms();
        let event = if sent.is_multiple_of(3) {
            RelayEvent::Notification(crate::model::NotificationEvent {
                game_troll_receipt: false,
                reply: None,
                id,
                text: "soak".into(),
                author: AuthorIdentity {
                    username: "soak".into(),
                    display_avatar_url: String::new(),
                },
                guild_tag: None,
                timestamp: now,
                segments: vec![],
            })
        } else {
            let mut media = test_media(MediaKind::Image, &id);
            media.timestamp = now;
            RelayEvent::Media(media)
        };
        let lane = match event {
            RelayEvent::Notification(_) => crate::stage_scheduler::StageLane::Notification,
            _ => crate::stage_scheduler::StageLane::Media,
        };
        core.stage_scheduler.enqueue(event, lane).await;
    }

    // Everything sent drains within the claim delays.
    let drain_started = std::time::Instant::now();
    while !core.stage_scheduler.queue_snapshot().await.is_empty() {
        assert!(
            drain_started.elapsed() < Duration::from_secs(30),
            "the queue did not drain: {} left",
            core.stage_scheduler.queue_snapshot().await.len()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    running.store(false, Ordering::SeqCst);
    let _ = tokio::time::timeout(Duration::from_secs(5), worker).await;
    let _ = tokio::time::timeout(Duration::from_secs(5), flapping).await;
    drop(frozen);

    // Every page left: a new page finds the stage free.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut check = connect_test_output(port, &secret, "all").await;
    let stage = next_test_event(&mut check, "stageClock").await;
    let shown = shown.load(Ordering::SeqCst);
    println!(
        "soak: {seconds} s, {sent} items sent, {shown} shown, drained in {} ms, {:.0} items/s",
        drain_started.elapsed().as_millis(),
        sent as f64 / seconds as f64
    );
    assert_eq!(stage["payload"]["mediaBusy"], false, "{stage}");
    assert_eq!(stage["payload"]["notificationBusy"], false, "{stage}");
    assert!(shown * 10 >= sent * 9, "{shown} of {sent} shown");
    stop_server(&core).await;
}

#[test]
fn http_ranges_pick_one_inclusive_part_or_the_whole_body() {
    let header = |value: &'static str| HeaderValue::from_static(value);
    assert_eq!(
        requested_range(Some(&header("bytes=0-99")), 1_000),
        Some((0, 99))
    );
    assert_eq!(
        requested_range(Some(&header("bytes=900-")), 1_000),
        Some((900, 999))
    );
    // An end past the body is clamped; a start past it is not served as a part.
    assert_eq!(
        requested_range(Some(&header("bytes=990-5000")), 1_000),
        Some((990, 999))
    );
    assert_eq!(requested_range(Some(&header("bytes=1000-")), 1_000), None);
    assert_eq!(requested_range(Some(&header("items=0-1")), 1_000), None);
    assert_eq!(requested_range(None, 1_000), None);
    assert_eq!(requested_range(Some(&header("bytes=0-")), 0), None);
}

#[test]
fn websocket_heartbeat_keeps_a_slow_responding_page_and_expires_an_unanswered_ping() {
    let first = tokio::time::Instant::now();
    let mut heartbeat = Heartbeat::default();
    assert!(heartbeat.ping(first));
    assert!(heartbeat.ping(first + SOCKET_PING_INTERVAL));
    assert!(heartbeat.ping(first + SOCKET_PONG_TIMEOUT - std::time::Duration::from_secs(1)));
    heartbeat.pong();
    assert!(heartbeat.ping(first + SOCKET_PONG_TIMEOUT));
    for tick in 1..5 {
        assert!(heartbeat.ping(first + SOCKET_PONG_TIMEOUT + SOCKET_PING_INTERVAL * tick));
    }
    assert!(!heartbeat.ping(first + 2 * SOCKET_PONG_TIMEOUT));
    assert!(
        heartbeat.ping(first + 4 * SOCKET_PONG_TIMEOUT),
        "probe again after system sleep"
    );
}

#[tokio::test]
async fn relay_expires_current_and_legacy_pages_without_a_browser_timer() {
    let (_directory, core, port, secret) = start_test_server().await;
    let mut legacy = connect_test_output(port, &secret, "visual").await;
    let (mut current, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=overlay&source=visual&client=obs&deadlines=1&secret={secret}"
    ))
    .await
    .unwrap();
    next_test_event(&mut current, "config").await;
    let ticket = core
        .stage_scheduler
        .reserve(1, "10", 200, crate::stage_scheduler::StageLane::Media)
        .await;
    let mut media = test_media(MediaKind::Image, "10");
    media.display_ticket = Some(ticket.0);
    core.stage_scheduler
        .ready_timed(ticket, RelayEvent::Media(media), Some(750))
        .await;
    let old = next_test_event(&mut legacy, "media").await;
    let modern = next_test_event(&mut current, "media").await;
    assert_eq!(old["payload"]["endsAt"], modern["payload"]["endsAt"]);
    assert!(modern["payload"]["endsAt"].as_u64().is_some());
    legacy
        .send(tokio_tungstenite::tungstenite::Message::text(
            json!({"type":"stageClock","payload":{"lane":"media","busy":true}}).to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(next_test_event(&mut legacy, "skip").await["type"], "skip");
    assert_eq!(
        next_test_event(&mut current, "mediaExpired").await["payload"],
        ticket.0
    );
}

#[tokio::test]
async fn standalone_legacy_sources_count_until_the_last_socket_closes() {
    let (_dir, core, port, secret) = start_test_server().await;
    let connect = |role: &str, source: &str, client: &str, legacy: u8| {
        let url = format!(
            "ws://127.0.0.1:{port}/ws?role={role}&source={source}&client={client}&legacy={legacy}&secret={secret}"
        );
        async move {
            let (mut socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
            next_test_event(&mut socket, "config").await;
            socket
        }
    };
    let mut first = connect("notification", "notification", "obs", 1).await;
    let mut second = connect("overlay", "visual", "obs", 1).await;
    let _frame = connect("overlay", "visual", "obs", 0).await;
    let _widget = connect("notification", "notification", "widget", 1).await;
    let _probe = connect("sticker", "sticker", "probe", 1).await;
    assert_eq!(core.server_status.read().await.legacy_obs_clients, 2);
    first.close(None).await.unwrap();
    second.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while core.server_status.read().await.legacy_obs_clients > 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn obs_hydrates_up_next_and_drops_cached_avatars_when_author_display_turns_off() {
    let (_dir, core, port, secret) = start_test_server().await;
    core.update_config(|cfg| {
        cfg.screen.up_next_enabled = true;
        cfg.show_author = true;
    })
    .await
    .unwrap();
    core.stage_scheduler.set_soft_paused(true).await.unwrap();
    let mut media = test_media(MediaKind::Image, "17");
    media.author.display_avatar_url = "https://cdn.discordapp.com/avatars/fixture".into();
    let slot = core
        .stage_scheduler
        .reserve(1, "17", 200, crate::stage_scheduler::StageLane::Media)
        .await;
    core.stage_scheduler
        .ready(slot, RelayEvent::Media(media))
        .await;
    let url = format!(
        "ws://127.0.0.1:{port}/ws?role=notification&source=notification&client=obs&secret={secret}"
    );
    let (mut obs, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let first = next_test_event(&mut obs, "upNext").await;
    assert_eq!(first["payload"]["count"], 1);
    assert_eq!(first["payload"]["avatars"].as_array().unwrap().len(), 1);
    core.update_config(|cfg| cfg.show_author = false)
        .await
        .unwrap();
    let hidden = next_test_event(&mut obs, "upNext").await;
    assert_eq!(hidden["payload"]["count"], 1);
    assert_eq!(hidden["payload"]["avatars"], json!([]));
    core.stage_scheduler.clear().await;
    assert_eq!(
        next_test_event(&mut obs, "upNext").await["payload"]["count"],
        0
    );
}

#[tokio::test]
async fn the_owner_widget_gets_the_live_poll_and_its_labels_but_not_up_next() {
    let (_dir, core, port, secret) = start_test_server().await;
    core.update_config(|cfg| {
        cfg.screen.poll_enabled = true;
        cfg.screen.up_next_enabled = true;
    })
    .await
    .unwrap();
    let url = format!(
        "ws://127.0.0.1:{port}/ws?role=notification&source=notification&client=widget&secret={secret}"
    );
    let (mut widget, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let appearance = next_test_event(&mut widget, "appearance").await;
    assert!(
        appearance["payload"]["screenLabels"]["screenPollVotes"]
            .as_str()
            .is_some_and(|label| !label.is_empty())
    );
    assert_eq!(
        next_test_event(&mut widget, "poll").await["payload"],
        json!(null)
    );
    let mut kinds = Vec::new();
    while let Ok(Some(Ok(frame))) =
        tokio::time::timeout(Duration::from_millis(100), widget.next()).await
    {
        let event: serde_json::Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        kinds.push(event["type"].as_str().unwrap_or_default().to_owned());
    }
    assert!(!kinds.iter().any(|kind| kind == "upNext"), "{kinds:?}");
}

#[tokio::test]
async fn only_authenticated_widget_html_allows_the_native_ipc_transport() {
    let (_dir, _core, port, secret) = start_test_server().await;
    tokio::task::spawn_blocking(move || {
        let csp = |path: &str| {
            http_response_with_host(port, path, "localhost")
                .lines()
                .find(|line| {
                    line.to_ascii_lowercase()
                        .starts_with("content-security-policy:")
                })
                .unwrap_or_default()
                .to_owned()
        };
        let widget = csp(&format!("/notifications?target=widget&secret={secret}"));
        assert!(widget.contains("ipc: http://ipc.localhost"));
        assert!(widget.contains("frame-ancestors 'none'"));
        assert!(!csp("/notifications?target=widget").contains("ipc.localhost"));
        assert!(
            !csp(&format!(
                "/notifications?target=widget&preview=1&secret={secret}"
            ))
            .contains("ipc.localhost")
        );
        assert!(!csp("/notifications").contains("ipc.localhost"));
        assert!(!csp("/obs/visual").contains("ipc.localhost"));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn disabled_screen_features_add_no_legacy_hydration_frames_and_live_enable_delivers_labels() {
    let (_dir, core, port, secret) = start_test_server().await;
    let url = format!(
        "ws://127.0.0.1:{port}/ws?role=notification&source=notification&client=obs&secret={secret}"
    );
    let (mut client, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    for kind in [
        "config",
        "appearance",
        "stageClock",
        "reaction",
        "messagePin",
    ] {
        let frame = tokio::time::timeout(Duration::from_secs(2), client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let event: serde_json::Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        assert_eq!(event["type"], kind);
        if kind == "appearance" {
            assert!(event["payload"].get("screenLabels").is_none());
        }
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(100), client.next())
            .await
            .is_err()
    );
    core.update_config(|cfg| cfg.screen.up_next_enabled = true)
        .await
        .unwrap();
    next_test_event(&mut client, "config").await;
    let appearance = next_test_event(&mut client, "appearance").await;
    assert!(
        appearance["payload"]["screenLabels"]["screenUpNextCount"]
            .as_str()
            .unwrap()
            .contains("{count}")
    );
    assert_eq!(
        next_test_event(&mut client, "upNext").await["payload"]["count"],
        0
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sticker_claims_its_own_place_while_media_plays() {
    let (_dir, core, port, secret) = start_test_server().await;
    let claim = |lane: &str| {
        tokio_tungstenite::tungstenite::Message::Text(
            json!({ "type": "stageClock", "payload": { "lane": lane, "busy": true } })
                .to_string()
                .into(),
        )
    };
    let mut overlay = connect_test_output(port, &secret, "all").await;
    next_test_event(&mut overlay, "stageClock").await;
    let (mut sticker, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=sticker&source=sticker&client=obs&secret={secret}&deadlines=1"
    ))
    .await
    .unwrap();
    assert_eq!(
        next_test_event(&mut sticker, "stageClock").await["payload"]["stickerBusy"],
        false
    );
    overlay.send(claim("media")).await.unwrap();
    assert_eq!(
        next_test_event(&mut sticker, "stageClock").await["payload"]["mediaBusy"],
        true
    );
    sticker.send(claim("sticker")).await.unwrap();
    let both = next_test_event(&mut sticker, "stageClock").await;
    assert_eq!(both["payload"]["stickerBusy"], true);
    assert_eq!(both["payload"]["mediaBusy"], true);
    assert!(both["payload"]["granted"].is_null());
    stop_server(&core).await;
}

#[test]
fn page_errors_are_logged_without_the_output_secret() {
    assert_eq!(
        redact_secrets(
            "fetch ws://127.0.0.1:4590/ws?source=overlay&secret=private&x=1 failed, Token=abc"
        ),
        "fetch ws://127.0.0.1:4590/ws?source=overlay&secret=[redacted]&x=1 failed, Token=[redacted]"
    );
}

#[tokio::test]
async fn music_listener_exits_with_its_server() {
    let (_dir, core, _port, _) = start_test_server().await;
    stop_server(&core).await;
    tokio::time::timeout(Duration::from_secs(1), async {
        while core.relay_tx.receiver_count() != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the old server still receives music events");
}

#[test]
fn page_log_does_not_repeat_arbitrary_client_text() {
    for msg in [
        "private-fixture",
        "unhandled rejection: private-fixture",
        "private-fixture?secret=fixture",
    ] {
        assert!(!page_error_for_log(msg).contains("private-fixture"));
    }
}

#[tokio::test]
async fn late_page_has_to_discard_its_unclaimed_video_before_the_next_one() {
    check_late_page_revocation(MediaKind::Video).await;
}

#[tokio::test]
async fn late_pages_discard_unclaimed_images_and_gifs() {
    tokio::join!(
        check_late_page_revocation(MediaKind::Image),
        check_late_page_revocation(MediaKind::Gif)
    );
}

async fn check_late_page_revocation(kind: MediaKind) {
    use crate::stage_scheduler::StageLane;
    let (_dir, core, port, secret) = start_test_server().await;
    let (mut delayed, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws?role=overlay&source=visual&client=obs&deadlines=1&secret={secret}"
    ))
    .await
    .unwrap();
    next_test_event(&mut delayed, "config").await;
    let first = core
        .register_stage_output(1, "100", 0, StageLane::Media)
        .await;
    core.complete_media(first, test_media(kind, "100")).await;
    let first_event = next_test_event(&mut delayed, "media").await;
    assert_eq!(first_event["payload"]["displayTicket"], first.0);
    // A second output connects before the first acknowledges this item.
    let mut fresh = connect_test_output(port, &secret, "visual").await;
    let second = core
        .register_stage_output(2, "101", 0, StageLane::Media)
        .await;
    core.complete_media(second, test_media(MediaKind::Video, "101"))
        .await;
    assert_eq!(
        next_test_event(&mut fresh, "media").await["payload"]["displayTicket"],
        second.0
    );
    let next = next_test_event_of(&mut delayed, &["media", "mediaExpired"]).await;
    assert_eq!(next["type"], "mediaExpired");
    assert_eq!(next["payload"], first.0);
    assert_eq!(
        next_test_event(&mut delayed, "media").await["payload"]["displayTicket"],
        second.0
    );
    stop_server(&core).await;
}
