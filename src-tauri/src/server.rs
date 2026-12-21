use crate::clock::now_ms;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result};
use axum::{
    Router,
    body::Body,
    extract::{
        Path, Query, Request, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use subtle::ConstantTimeEq;
use tokio::{net::TcpListener, sync::oneshot};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::{
    config::{AppConfig, OutputGeometry},
    credentials::load_or_create_relay_secret,
    model::{
        AudioPlaybackState, MediaKind, MusicEndedEvent, MusicPlaybackEvent, NotificationEvent,
        OutputConnectionStatus, OutputStatuses, RelayEvent, ServerStatus,
    },
    state::{AppCore, ServerRuntime},
};

/// Display-only settings sent to overlay/notification/sticker clients.
/// The full AppConfig (channel IDs, lock snapshots, widget positions) is
/// reserved for the panel role.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct OverlayConfig {
    game_troll_enabled: bool,
    up_next_enabled: bool,
    poll_enabled: bool,
    notification_widget_max_height: u32,
    notification_widget_base_height: f64,
    obs_card_max_height: u32,
    reaction_geometry: OutputGeometry,
    port: u16,
    display_duration_ms: u64,
    gif_duration_ms: u64,
    sticker_duration_ms: u64,
    notification_duration_ms: u64,
    media_volume: u8,
    notification_queue_limit: u8,
    notifications_obs_enabled: bool,
    show_author: bool,
    show_media_text_obs: bool,
    show_media_text_widget: bool,
    clock_12h: bool,
    widget_sound_enabled: bool,
    notification_sound_enabled: bool,
    notification_sound_obs_enabled: bool,
    media_obs_geometry: OutputGeometry,
    media_widget_geometry: OutputGeometry,
    notification_obs_geometry: OutputGeometry,
    notification_widget_geometry: OutputGeometry,
    music_obs_geometry: OutputGeometry,
    music_video_obs_geometry: OutputGeometry,
    /// 0 = no limit; longer videos and sounds are cut on stream.
    max_media_seconds: u16,
    loudness_limiter: bool,
    /// Changes at each Relay start. An OBS page kept open across a restart
    /// (often an update) reconnects with its old code, so it reloads itself.
    relay_session: &'static str,
}

static RELAY_SESSION: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| now_ms().to_string());

impl From<&AppConfig> for OverlayConfig {
    fn from(config: &AppConfig) -> Self {
        Self {
            game_troll_enabled: config.game_troll.enabled,
            up_next_enabled: config.screen.up_next_enabled,
            poll_enabled: config.screen.poll_enabled,
            notification_widget_max_height: u32::from(config.screen.notification_widget_max_height),
            notification_widget_base_height: config.notification_widget_height,
            obs_card_max_height: u32::from(config.screen.obs_card_max_height),
            reaction_geometry: config.reactions.geometry,
            port: config.port,
            display_duration_ms: config.display_duration_ms,
            gif_duration_ms: config.gif_duration_ms,
            sticker_duration_ms: config.sticker_duration_ms,
            notification_duration_ms: config.notification_duration_ms,
            media_volume: config.media_volume,
            notification_queue_limit: config.notification_queue_limit,
            notifications_obs_enabled: config.notifications_obs_enabled,
            show_author: config.show_author,
            show_media_text_obs: config.show_media_text_obs,
            show_media_text_widget: config.show_media_text_widget,
            clock_12h: config.clock_12h,
            widget_sound_enabled: config.widget_sound_enabled,
            notification_sound_enabled: config.notification_sound_enabled,
            notification_sound_obs_enabled: config.notification_sound_obs_enabled,
            max_media_seconds: config.moderation.max_media_seconds,
            loudness_limiter: config.moderation.loudness_limiter,
            media_obs_geometry: config.media_obs_geometry,
            media_widget_geometry: config.media_widget_geometry,
            notification_obs_geometry: config.notification_obs_geometry,
            notification_widget_geometry: config.notification_widget_geometry,
            music_obs_geometry: config.music_obs_geometry,
            music_video_obs_geometry: config.music_video_obs_geometry,
            relay_session: RELAY_SESSION.as_str(),
        }
    }
}

const HOST: &str = "127.0.0.1";
const OVERLAY_HTML: &str = include_str!("../../overlay/index.html");
const OVERLAY_CSS: &str = include_str!("../../overlay/overlay.css");
const OVERLAY_JS: &str = include_str!("../../overlay/overlay.js");
const OBS_VISUAL_HTML: &str = include_str!("../../overlay/obs-visual.html");
const OBS_VISUAL_CSS: &str = include_str!("../../overlay/obs-visual.css");
const OBS_AUDIO_HTML: &str = include_str!("../../overlay/obs-audio.html");
const OBS_AUDIO_CSS: &str = include_str!("../../overlay/obs-audio.css");
const RADAR_PNG: &[u8] = include_bytes!("../../gui/assets/relay-radar.png");
const NOTIFICATIONS_HTML: &str = include_str!("../../notifications/index.html");
const NOTIFICATIONS_CSS: &str = include_str!("../../notifications/notifications.css");
const NOTIFICATIONS_JS: &str = include_str!("../../notifications/notifications.js");
const STICKERS_HTML: &str = include_str!("../../stickers/index.html");
const STICKERS_CSS: &str = include_str!("../../stickers/stickers.css");
const STICKERS_JS: &str = include_str!("../../stickers/stickers.js");

#[derive(Clone)]
struct RelayServerState {
    core: Arc<AppCore>,
    port: u16,
    relay_secret: Arc<String>,
    client_shutdown: tokio::sync::broadcast::Sender<()>,
    media_clock_tx: tokio::sync::watch::Sender<MediaClockState>,
    media_clock_counts: Arc<Mutex<MediaClockCounts>>,
    stage_clock_tx: tokio::sync::watch::Sender<StageClockState>,
    stage_clock_counts: Arc<Mutex<StageClockCounts>>,
    music_clock: Arc<Mutex<MusicClockState>>,
    music_players: Arc<Mutex<MusicPlayers>>,
}

/// Pages that load the YouTube player, and how many of them could not play
/// the current track (a failed embed in OBS while the widget plays it).
#[derive(Default)]
struct MusicPlayers {
    connected: usize,
    failed: Option<(String, usize)>,
}

impl MusicPlayers {
    /// One more page could not play the track: true once no page can.
    fn fail(&mut self, playback_id: &str) -> bool {
        match &mut self.failed {
            Some((id, count)) if id == playback_id => *count += 1,
            failed => *failed = Some((playback_id.to_owned(), 1)),
        }
        self.failed
            .as_ref()
            .is_some_and(|(_, count)| *count >= self.connected)
    }

    fn leave(&mut self, failed_playback: Option<&str>) {
        self.connected = self.connected.saturating_sub(1);
        if let (Some(left), Some((id, count))) = (failed_playback, &mut self.failed)
            && left == id
        {
            *count = count.saturating_sub(1);
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MediaClockState {
    video_busy: bool,
    audio_busy: bool,
}

#[derive(Default)]
struct MediaClockCounts {
    video_busy: usize,
    audio_busy: usize,
}

/// Cross-output stage lock so media and YouTube never overlap. Text cards
/// have their own place and show alongside them.
#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StageClockState {
    media_busy: bool,
    /// Authoritative YouTube/jukebox occupancy from the server music queue.
    /// Clients must prefer this over local musicPlay/musicIdle flags so a
    /// lagged WebSocket cannot leave notifications blocked forever.
    music_busy: bool,
    notification_busy: bool,
    sticker_busy: bool,
}

#[derive(Default)]
struct StageClockCounts {
    media_busy: usize,
    notification_busy: usize,
    sticker_busy: usize,
    music_busy: bool,
}

const MUSIC_CLOCK_CACHE_LIMIT: usize = 64;

#[derive(Default)]
struct MusicClockState {
    anchors: VecDeque<(String, u64)>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum StageLane {
    Media,
    Notification,
    Sticker,
}

#[derive(Debug, Deserialize)]
struct AccessQuery {
    preview: Option<String>,
    target: Option<String>,
    legacy: Option<String>,
    deadlines: Option<u8>,
    role: Option<String>,
    secret: Option<String>,
    token: Option<String>,
    source: Option<String>,
    client: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutputSource {
    Reaction,
    Visual,
    Audio,
    Notification,
    Sticker,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutputClient {
    Obs,
    Widget,
    Preview,
    Probe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OutputConnection {
    legacy: bool,
    source: OutputSource,
    client: OutputClient,
}

impl OutputConnection {
    fn is_tracked(self) -> bool {
        !matches!(self.client, OutputClient::Probe)
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
enum OutputClientMessage {
    ReactionEnded(String),
    AudioPlayback(Box<AudioPlaybackState>),
    MusicEnded(MusicEndedEvent),
    NotificationState(Box<NotificationStateReport>),
    MediaClock(MediaClockReport),
    MediaDisplayed(u64),
    StageClock(StageClockReport),
    /// An uncaught error of the page, written to `relay.log`.
    ClientError(String),
}

/// A page error can quote its own URL: the output secret never reaches the log.
#[expect(
    clippy::expect_used,
    reason = "constant regex pattern, compiled once and covered by tests"
)]
fn redact_secrets(text: &str) -> String {
    static SECRET: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(secret|token)=[^&\s]+").expect("valid secret matcher")
    });
    SECRET.replace_all(text, "${1}=[redacted]").into_owned()
}

// Error messages can contain arbitrary page content, even after URL redaction.
fn page_error_for_log(text: &str) -> &'static str {
    if redact_secrets(text) != text {
        "sensitive details omitted"
    } else if text.starts_with("unhandled rejection:") {
        "unhandled rejection"
    } else {
        "script error"
    }
}

/// Page errors logged per connection: a page failing in a loop cannot fill the log.
const CLIENT_ERRORS_PER_CONNECTION: u32 = 20;

/// Largest message a page may send (a notification state with its card is a few KB).
const MAX_PAGE_MESSAGE_BYTES: usize = 256 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NotificationStateReport {
    visible: bool,
    #[serde(default)]
    notification: Option<NotificationEvent>,
    #[serde(default)]
    id: Option<String>,
}

#[derive(Deserialize)]
struct MediaClockReport {
    busy: bool,
}

#[derive(Deserialize)]
struct StageClockReport {
    lane: StageLane,
    busy: bool,
}

pub async fn start_server(core: Arc<AppCore>) -> Result<()> {
    let port = core.config.read().await.port;
    let running_port = core
        .server_runtime
        .lock()
        .await
        .as_ref()
        .map(|runtime| runtime.port);
    // When moving to a different port, bind it before stopping the running
    // server so a failed bind leaves the current server (and its clients) intact.
    let listener = if running_port == Some(port) {
        stop_server(&core).await;
        bind_after_stop(port).await?
    } else {
        let listener = TcpListener::bind((HOST, port))
            .await
            .with_context(|| format!("failed to bind {HOST}:{port}"))?;
        stop_server(&core).await;
        listener
    };
    let (client_shutdown, _) = tokio::sync::broadcast::channel(1);
    let (media_clock_tx, _) = tokio::sync::watch::channel(MediaClockState::default());
    let (stage_clock_tx, _) = tokio::sync::watch::channel(StageClockState::default());
    let state = RelayServerState {
        core: core.clone(),
        port,
        relay_secret: Arc::new(load_or_create_relay_secret()?),
        client_shutdown: client_shutdown.clone(),
        media_clock_tx,
        media_clock_counts: Arc::new(Mutex::new(MediaClockCounts::default())),
        stage_clock_tx,
        stage_clock_counts: Arc::new(Mutex::new(StageClockCounts::default())),
        music_clock: Arc::new(Mutex::new(MusicClockState::default())),
        music_players: Arc::new(Mutex::new(MusicPlayers::default())),
    };
    follow_music_events(state.clone());
    let router = Router::new()
        .route("/", get(root))
        .route("/reactions", get(reaction_routes::page))
        .route("/reaction-assets/reactions.js", get(reaction_routes::script))
        .route("/reaction-assets/reactions.css", get(reaction_routes::style))
        .route("/reaction-sound/{id}", get(reaction_routes::sound))
        .route("/library-asset/{id}", get(reaction_routes::library_asset))
        .route("/overlay", get(overlay))
        .route("/medias", get(visual_overlay))
        .route("/audios", get(audio_overlay))
        .route("/youtube", get(youtube_overlay))
        .route("/obs/visual", get(obs_visual_page))
        .route("/obs/audio", get(obs_audio_page))
        .route("/obs-assets/obs-visual.css", get(obs_visual_css))
        .route("/obs-assets/obs-audio.css", get(obs_audio_css))
        .route("/overlay-assets/overlay.css", get(overlay_css))
        .route("/overlay-assets/audio-card.css", get(audio_card_css))
        .route("/overlay-assets/overlay.js", get(overlay_js))
        .route("/output-layout.js", get(output_layout))
        .route("/output-connection.js", get(output_connection_script))
        .route("/output-theme.css", get(output_theme_css))
        .route("/output-theme.js", get(output_theme_js))
        .route("/output-fonts/{file}", get(output_font))
        .route("/output-samples/{sample}", get(output_sample))
        .route("/overlay-assets/relay-radar.png", get(radar_png))
        .route("/media-artwork/{id}", get(media_artwork))
        .route("/media-audio/{id}", get(media_audio))
        .route("/media-cache/{id}", get(cached_media))
        .route("/notifications", get(notifications_page))
        .route("/notification-sound", get(notification_sound))
        .route("/stickers", get(stickers_page))
        .route("/sticker-assets/stickers.css", get(stickers_css))
        .route("/sticker-assets/stickers.js", get(stickers_js))
        .route(
            "/notification-assets/notifications.css",
            get(notifications_css),
        )
        .route(
            "/notification-assets/notifications.js",
            get(notifications_js),
        )
        .route("/ws", get(websocket))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            // YouTube IFrame embeds require a referrer (error 150/153 if stripped).
            header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CONTENT_SECURITY_POLICY,
            // frame-src 'self' allows /obs/* composites to embed legacy short pages.
            HeaderValue::from_static(
                "default-src 'none'; script-src 'self' https://www.youtube.com https://www.youtube-nocookie.com; style-src 'self'; font-src 'self'; img-src 'self' https://cdn.discordapp.com https://media.discordapp.net https://*.discordapp.net https://*.klipy.com https://media.tenor.com https://i.ytimg.com data:; media-src 'self' https://cdn.discordapp.com https://media.discordapp.net https://*.discordapp.net https://*.klipy.com https://media.tenor.com; connect-src 'self' ws://127.0.0.1:* ws://localhost:* https://www.youtube.com https://www.youtube-nocookie.com https://*.googlevideo.com https://youtubei.googleapis.com; frame-src 'self' https://www.youtube.com https://www.youtube-nocookie.com; frame-ancestors 'self' tauri://localhost http://tauri.localhost",
            ),
        ))
        .layer(middleware::from_fn(move |request: Request, next: Next| async move {
            if !host_allowed(request.headers(), port) {
                return StatusCode::FORBIDDEN.into_response();
            }
            next.run(request).await
        }))
        .with_state(state);
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let status_core = core.clone();
    let task = tokio::spawn(async move {
        *status_core.server_status.write().await = ServerStatus {
            connected: true,
            overlay_clients: 0,
            legacy_obs_clients: 0,
            outputs: OutputStatuses::default(),
            error: None,
        };
        let result = axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            })
            .await;
        if let Err(error) = result {
            crate::app_log::error(format_args!("Local server stopped: {error}"));
            status_core.server_status.write().await.error = Some(error.to_string());
        }
        status_core.server_status.write().await.connected = false;
    });
    *core.server_runtime.lock().await = Some(ServerRuntime {
        shutdown: shutdown_tx,
        client_shutdown,
        task,
        port,
    });
    Ok(())
}

/// The server just stopped on this port: Windows may hold it for a moment, and
/// a failed bind here leaves no server at all, so it is tried a few times.
async fn bind_after_stop(port: u16) -> Result<TcpListener> {
    let mut attempt = 1;
    loop {
        match TcpListener::bind((HOST, port)).await {
            Ok(listener) => return Ok(listener),
            Err(error) if attempt < 5 => {
                crate::app_log::warn(format_args!(
                    "Local server: port {port} busy after restart (attempt {attempt}): {error}"
                ));
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
            Err(error) => {
                return Err(error).with_context(|| format!("failed to bind {HOST}:{port}"));
            }
        }
    }
}

pub async fn stop_server(core: &Arc<AppCore>) {
    if let Some(runtime) = core.server_runtime.lock().await.take() {
        let _ = runtime.client_shutdown.send(());
        let _ = runtime.shutdown.send(());
        let mut task = runtime.task;
        if tokio::time::timeout(Duration::from_secs(3), &mut task)
            .await
            .is_err()
        {
            task.abort();
        }
    }
    *core.server_status.write().await = ServerStatus::default();
}

mod http_routes;
mod reaction_routes;
use http_routes::*;

async fn websocket(
    upgrade: WebSocketUpgrade,
    State(state): State<RelayServerState>,
    Query(query): Query<AccessQuery>,
    headers: HeaderMap,
) -> Response {
    if !origin_allowed(headers.get(header::ORIGIN), state.port) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let role = query.role.as_deref().unwrap_or("overlay");
    let authorized = match role {
        "overlay" | "notification" | "sticker" | "reaction" => {
            request_secret_matches(query.secret.as_deref(), &headers, &state.relay_secret)
        }
        "panel" => secret_matches(query.token.as_deref(), &state.core.panel_token),
        _ => false,
    };
    if !authorized {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let output = match role {
        "overlay" | "notification" | "sticker" | "reaction" => {
            let Some(output) = output_connection(role, &query) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            Some(output)
        }
        "panel" => None,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let plays_music = output_plays_music(role, query.source.as_deref(), output);
    // Pages send small JSON reports; the library default (64 MiB) would let one
    // message hold that much memory.
    upgrade
        .max_message_size(MAX_PAGE_MESSAGE_BYTES)
        .on_upgrade(move |socket| {
            handle_socket(
                socket,
                state,
                output,
                plays_music,
                query.deadlines == Some(1),
            )
        })
}

const SOCKET_PING_INTERVAL: std::time::Duration = std::time::Duration::from_secs(20);
const SOCKET_PONG_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);

#[derive(Default)]
struct Heartbeat {
    unanswered_since: Option<tokio::time::Instant>,
    previous_tick: Option<tokio::time::Instant>,
}

impl Heartbeat {
    fn ping(&mut self, now: tokio::time::Instant) -> bool {
        // The PC itself may have slept. Give the peer a fresh probe on wake.
        if self
            .previous_tick
            .replace(now)
            .is_some_and(|last| now.duration_since(last) >= SOCKET_PONG_TIMEOUT)
        {
            self.unanswered_since = None;
        }
        now.duration_since(*self.unanswered_since.get_or_insert(now)) < SOCKET_PONG_TIMEOUT
    }
    fn pong(&mut self) {
        self.unanswered_since = None;
    }
}

#[expect(
    clippy::expect_used,
    reason = "music pages establish the clock, so a dispatched playback always has one"
)]
async fn handle_socket(
    socket: WebSocket,
    state: RelayServerState,
    output: Option<OutputConnection>,
    plays_music: bool,
    handles_deadlines: bool,
) {
    let is_output = output.is_some();
    let tracked_clock_source = match output {
        Some(OutputConnection {
            source: OutputSource::Visual,
            client: OutputClient::Obs,
            ..
        }) => Some(OutputSource::Visual),
        Some(OutputConnection {
            source: OutputSource::Audio,
            client: OutputClient::Obs,
            ..
        }) => Some(OutputSource::Audio),
        _ => None,
    };
    let screen = output
        .is_some_and(|o| o.source == OutputSource::Notification && o.client == OutputClient::Obs);
    // The owner's notification widget shows the live poll too, not the Up next chip.
    let poll_page = screen
        || output.is_some_and(|o| {
            o.source == OutputSource::Notification && o.client == OutputClient::Widget
        });
    let receives_music = output_receives_music(output);
    let receives_media_clock = tracked_clock_source.is_some();
    let receives_stage_clock = output_receives_stage_clock(output);
    let reports_stage_clock = output_reports_stage_clock(output);
    let mut reported_busy = false;
    let mut reported_stage_lane: Option<StageLane> = None;
    let mut relay_rx = state.core.relay_tx.subscribe();
    let mut media_clock_rx = state.media_clock_tx.subscribe();
    let mut stage_clock_rx = state.stage_clock_tx.subscribe();
    if let Some(output) = output {
        update_output_connection(&state, output, 1).await;
    }
    let (mut sender, mut receiver) = socket.split();
    let config = state.core.config.read().await.clone();
    let mut up_next = if screen && config.screen.up_next_enabled {
        Some(state.core.stage_scheduler.watch_up_next().await)
    } else {
        None
    };
    let mut screen_labels =
        (screen && config.screen.up_next_enabled) || (poll_page && config.screen.poll_enabled);
    let config_payload = if is_output {
        json!(OverlayConfig::from(&config))
    } else {
        json!(config)
    };
    if send_json(
        &mut sender,
        &json!({ "type": "config", "payload": config_payload }),
    )
    .await
    .is_err()
    {
        if let Some(output) = output {
            update_output_connection(&state, output, -1).await;
        }
        return;
    }
    let appearance = state.core.interface_preferences.read().await.clone();
    if send_json(&mut sender, &output_appearance(&appearance, screen_labels))
        .await
        .is_err()
    {
        if let Some(output) = output {
            update_output_connection(&state, output, -1).await;
        }
        return;
    }
    if !is_output {
        let history = state.core.history.read().await.clone();
        let _ = send_json(
            &mut sender,
            &json!({ "type": "history", "payload": history }),
        )
        .await;
    } else if receives_media_clock
        && send_json(
            &mut sender,
            &json!({ "type": "mediaClock", "payload": *media_clock_rx.borrow_and_update() }),
        )
        .await
        .is_err()
    {
        if let Some(output) = output {
            update_output_connection(&state, output, -1).await;
        }
        return;
    }

    if receives_stage_clock
        && send_json(
            &mut sender,
            &json!({ "type": "stageClock", "payload": *stage_clock_rx.borrow_and_update() }),
        )
        .await
        .is_err()
    {
        if let Some(output) = output {
            update_output_connection(&state, output, -1).await;
        }
        return;
    }

    if receives_music
        && let Some(playback) = state.core.current_music().await
        && let Some(message) = music_play_message(&state, playback, false)
        && send_json(&mut sender, &message).await.is_err()
    {
        if let Some(output) = output {
            update_output_connection(&state, output, -1).await;
        }
        return;
    }

    let mut shutdown_rx = state.client_shutdown.subscribe();
    let active_reaction = state.core.reactions.lock().await.active.clone();
    let _ = send_json(&mut sender, &RelayEvent::Reaction(active_reaction)).await;
    if output_is_notification(output)
        && send_json(
            &mut sender,
            &RelayEvent::MessagePin(state.core.message_pin_event().await),
        )
        .await
        .is_err()
    {
        if let Some(output) = output {
            update_output_connection(&state, output, -1).await;
        }
        return;
    }
    // Existing pages hydrate reaction playback and the current pin before any optional cards.
    let receives_poll = output.is_none() || poll_page;
    let mut poll_rx = state.core.poll.subscribe();
    let mut sent_active_poll = false;
    let mut screen_poll_enabled = config.screen.poll_enabled;
    if receives_poll && config.screen.poll_enabled {
        let poll = poll_rx.borrow_and_update().clone();
        sent_active_poll = poll.is_some();
        if send_json(&mut sender, &RelayEvent::Poll(poll))
            .await
            .is_err()
        {
            if let Some(output) = output {
                update_output_connection(&state, output, -1).await;
            }
            return;
        }
    }

    let notification_client_id = if output_is_notification(output) {
        Some(state.core.register_notification_output().await)
    } else {
        None
    };
    // The track this page could not play, counted once.
    let mut failed_music: Option<String> = None;
    let mut client_errors_logged = 0;
    if plays_music {
        music_players(&state).connected += 1;
    }
    let mut media_ticket = None;
    let mut claimed_ticket = None;
    let mut heartbeat = Heartbeat::default();
    let mut pings = tokio::time::interval_at(
        tokio::time::Instant::now() + SOCKET_PING_INTERVAL,
        SOCKET_PING_INTERVAL,
    );
    pings.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = pings.tick() => {
                if !heartbeat.ping(tokio::time::Instant::now()) {
                    let _ = send_message(&mut sender, Message::Close(None)).await;
                    break;
                }
                if send_message(&mut sender, Message::Ping(Default::default())).await.is_err() { break; }
            }
            _ = shutdown_rx.recv() => {
                let _ = send_message(&mut sender, Message::Close(None)).await;
                break;
            }
            event = relay_rx.recv() => {
                match event {
                    Ok(RelayEvent::MusicHistory(_)) if is_output => {}
                    Ok(RelayEvent::MusicPlay(playback)) if receives_music => {
                        (media_ticket, claimed_ticket) = (None, None);
                        let message = music_play_message(&state, playback, true)
                            .expect("music clock must be established for dispatched playback");
                        if send_json(&mut sender, &message).await.is_err() {
                            break;
                        }
                    }
                    Ok(RelayEvent::MusicIdle) => {
                        if send_json(&mut sender, &RelayEvent::MusicIdle).await.is_err() {
                            break;
                        }
                    }
                    Ok(RelayEvent::Clear) => {
                        (media_ticket, claimed_ticket) = (None, None);
                        if send_json(&mut sender, &RelayEvent::Clear).await.is_err() {
                            break;
                        }
                    }
                    Ok(RelayEvent::Appearance(preferences)) if screen_labels => {
                        if send_json(&mut sender, &output_appearance(&preferences, true)).await.is_err() { break; }
                    }
                    Ok(RelayEvent::Config(config)) if is_output => {
                        if screen && config.screen.up_next_enabled {
                            if let Some(rx) = &mut up_next { rx.mark_changed(); }
                            else { up_next = Some(state.core.stage_scheduler.watch_up_next().await); }
                        } else { up_next = None; }
                        let payload = json!({ "type": "config", "payload": OverlayConfig::from(config.as_ref()) });
                        if send_json(&mut sender, &payload).await.is_err() { break; }
                        let want_labels = (screen && config.screen.up_next_enabled) || (poll_page && config.screen.poll_enabled);
                        if want_labels && !screen_labels {
                            let preferences = state.core.interface_preferences.read().await.clone();
                            if send_json(&mut sender, &output_appearance(&preferences, true)).await.is_err() { break; }
                        }
                        screen_labels = want_labels;
                        if poll_page && config.screen.poll_enabled && !screen_poll_enabled && poll_rx.borrow().is_some() {
                            poll_rx.mark_changed();
                        }
                        screen_poll_enabled = config.screen.poll_enabled;
                    }
                    Ok(RelayEvent::MediaExpired(ticket)) => {
                        let owns = claimed_ticket == Some(ticket)
                            && matches!(reported_stage_lane, Some(StageLane::Media | StageLane::Sticker));
                        // Only the old page still claiming this ticket gets its legacy Skip.
                        let expiry = if handles_deadlines {
                            Some(RelayEvent::MediaExpired(ticket))
                        } else {
                            owns.then_some(RelayEvent::Skip)
                        };
                        if let Some(event) = expiry && send_json(&mut sender, &event).await.is_err() {
                            break;
                        }
                        if media_ticket == Some(ticket) { media_ticket = None; }
                        if owns {
                            claimed_ticket = None;
                            if let Some(lane) = reported_stage_lane {
                                apply_stage_clock_report(&state, lane, false, &mut reported_stage_lane);
                            }
                            if let Some(source) = tracked_clock_source {
                                release_output_lease(&state, source, &mut reported_busy);
                            }
                            sync_stage_scheduler(&state).await;
                        }
                    }
                    Ok(event) => {
                        media_ticket = delivered_media_ticket(&event, output, media_ticket);
                        if matches!(event, RelayEvent::Skip) { claimed_ticket = None; }
                        if send_json(&mut sender, &event).await.is_err() { break; }
                    }
                    // A lagging client only misses events; keep the socket
                    // alive instead of interrupting the media it displays.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            changed = poll_rx.changed(), if receives_poll => {
                if changed.is_err() { break; }
                let enabled = (!poll_page || screen_poll_enabled) && state.core.config.read().await.screen.poll_enabled;
                let poll = if enabled { poll_rx.borrow_and_update().clone() } else { None };
                if enabled || sent_active_poll {
                    sent_active_poll = poll.is_some();
                    if send_json(&mut sender, &RelayEvent::Poll(poll)).await.is_err() { break; }
                }
            }
            next = next_up_next(&mut up_next) => {
                let Some(next) = next else { break };
                let visible = {
                    let config = state.core.config.read().await;
                    config.screen.up_next_enabled.then(|| {
                        if state.core.outputs_paused() { Default::default() } else { next.for_output(config.show_author) }
                    })
                };
                if let Some(next) = visible
                    && send_json(&mut sender, &json!({ "type": "upNext", "payload": next })).await.is_err()
                {
                    break;
                }
            }
            changed = media_clock_rx.changed(), if receives_media_clock => {
                if changed.is_err() { break; }
                let clock = *media_clock_rx.borrow_and_update();
                if send_json(&mut sender, &json!({ "type": "mediaClock", "payload": clock })).await.is_err() { break; }
            }
            changed = stage_clock_rx.changed(), if receives_stage_clock => {
                if changed.is_err() { break; }
                let clock = *stage_clock_rx.borrow_and_update();
                if send_json(&mut sender, &json!({ "type": "stageClock", "payload": clock })).await.is_err() { break; }
            }
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(Message::Pong(_))) => heartbeat.pong(),
                    Some(Ok(Message::Ping(payload))) => {
                        if send_message(&mut sender, Message::Pong(payload)).await.is_err() { break; }
                    }
                    Some(Ok(Message::Text(text))) if is_output => {
                        let Ok(message) = serde_json::from_str(text.as_str()) else {
                            let _ = send_message(&mut sender, Message::Close(None)).await;
                            break;
                        };
                        match message {
                            OutputClientMessage::ReactionEnded(id) if output.is_some_and(|o| o.source == OutputSource::Reaction && matches!(o.client, OutputClient::Obs | OutputClient::Widget)) => {
                                crate::reactions::stop(&state.core, Some(&id)).await;
                            }
                            OutputClientMessage::AudioPlayback(playback)
                                if matches!(playback.media.kind, MediaKind::Audio)
                                    && matches!(playback.target.as_str(), "obs" | "widget") =>
                            {
                                let _ = state
                                    .core
                                    .relay_tx
                                    .send(RelayEvent::AudioPlayback(*playback));
                            }
                            OutputClientMessage::MusicEnded(event) if receives_music => {
                                if event.completed {
                                    let _ = state.core.finish_music(&event.playback_id).await;
                                } else if plays_music
                                    && failed_music.as_deref() != Some(event.playback_id.as_str())
                                {
                                    // This page could not play it: end it only when no page can.
                                    failed_music = Some(event.playback_id.clone());
                                    let none_can_play = music_players(&state).fail(&event.playback_id);
                                    if none_can_play {
                                        let _ = state.core.stop_music_if_current(&event.playback_id).await;
                                    }
                                }
                            }
                            OutputClientMessage::NotificationState(report)
                                if let Some(client_id) = notification_client_id =>
                            {
                                let report = *report;
                                if report.visible {
                                    if let Some(notification) = report.notification {
                                        state
                                            .core
                                            .report_notification_output(client_id, notification)
                                            .await;
                                    }
                                } else {
                                    state
                                        .core
                                        .clear_notification_output(client_id, report.id.as_deref())
                                        .await;
                                }
                            }
                            OutputClientMessage::MediaDisplayed(ticket) if output.is_some_and(|o|
                                matches!(o.client, OutputClient::Obs | OutputClient::Widget)
                                && matches!(o.source, OutputSource::Visual | OutputSource::Audio | OutputSource::All | OutputSource::Sticker)) => {
                                if let Some(delay) = state.core.stage_scheduler.media_display_delay(ticket, now_ms()).await {
                                    crate::app_log::info(format_args!("Discord media to first display: {delay}"));
                                }
                            }
                            OutputClientMessage::MediaClock(clock)
                                if let Some(source) = tracked_clock_source =>
                            {
                                if clock.busy {
                                    let granted = try_acquire_output_lease(
                                        &state,
                                        source,
                                        &mut reported_busy,
                                    );
                                    let clock = media_clock_state(&state);
                                    if send_json(
                                        &mut sender,
                                        &json!({
                                            "type": "mediaGrant",
                                            "payload": { "granted": granted, "clock": clock },
                                        }),
                                    )
                                    .await
                                    .is_err()
                                    {
                                        break;
                                    }
                                } else {
                                    release_output_lease(&state, source, &mut reported_busy);
                                }
                            }
                            OutputClientMessage::StageClock(report) if reports_stage_clock => {
                                let granted = apply_stage_clock_report(
                                    &state,
                                    report.lane,
                                    report.busy,
                                    &mut reported_stage_lane,
                                );
                                if granted && report.lane != StageLane::Notification {
                                    claimed_ticket = if report.busy { media_ticket } else { None };
                                }
                                sync_stage_scheduler(&state).await;
                                // Rejected busy claims do not change the watch value, so echo
                                // the clock to this claimant so pending UI can clear/retry.
                                if report.busy && !granted {
                                    let clock = stage_clock_state(&state);
                                    if send_json(
                                        &mut sender,
                                        &json!({
                                            "type": "stageClock",
                                            "payload": {
                                                "mediaBusy": clock.media_busy,
                                                "musicBusy": clock.music_busy,
                                                "notificationBusy": clock.notification_busy,
                                                "stickerBusy": clock.sticker_busy,
                                                "granted": false,
                                                "lane": match report.lane {
                                                    StageLane::Media => "media",
                                                    StageLane::Notification => "notification",
                                                    StageLane::Sticker => "sticker",
                                                },
                                            }
                                        }),
                                    )
                                    .await
                                    .is_err()
                                    {
                                        break;
                                    }
                                }
                            }
                            OutputClientMessage::ClientError(text) => {
                                if client_errors_logged < CLIENT_ERRORS_PER_CONNECTION {
                                    client_errors_logged += 1;
                                    let page = output.map_or_else(
                                        || "unknown page".to_owned(),
                                        |output| format!("{:?} {:?}", output.source, output.client),
                                    );
                                    let text = page_error_for_log(&text);
                                    crate::app_log::warn(format_args!("Output page error ({page}): {text}"));
                                }
                            }
                            _ => {
                                let _ = send_message(&mut sender, Message::Close(None)).await;
                                break;
                            }
                        }
                    }
                    Some(Ok(_)) => {
                        let _ = send_message(&mut sender, Message::Close(None)).await;
                        break;
                    }
                }
            }
        }
    }
    if let Some(source) = tracked_clock_source {
        release_output_lease(&state, source, &mut reported_busy);
    }
    if plays_music {
        music_players(&state).leave(failed_music.as_deref());
    }
    if let Some(lane) = reported_stage_lane {
        apply_stage_clock_report(&state, lane, false, &mut reported_stage_lane);
        sync_stage_scheduler(&state).await;
    }
    if let Some(client_id) = notification_client_id {
        state.core.clear_notification_output(client_id, None).await;
    }
    if let Some(output) = output {
        update_output_connection(&state, output, -1).await;
    }
}

#[expect(
    clippy::expect_used,
    reason = "server events are plain data that always serialize"
)]
async fn send_json<T: serde::Serialize>(
    sender: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    value: &T,
) -> Result<(), axum::Error> {
    let serialized = serde_json::to_string(value).expect("serializable server event");
    send_message(sender, Message::Text(serialized.into())).await
}

/// A page that stops reading (a frozen OBS source whose socket stays open)
/// must not hold its connection, and the output leases it took, forever:
/// the send fails after a while so the connection ends and releases them.
const SEND_TIMEOUT: Duration = Duration::from_secs(5);

async fn send_message<S>(sender: &mut S, message: Message) -> Result<(), axum::Error>
where
    S: futures_util::Sink<Message, Error = axum::Error> + Unpin,
{
    send_within(sender, message, SEND_TIMEOUT).await
}

async fn send_within<S>(
    sender: &mut S,
    message: Message,
    limit: Duration,
) -> Result<(), axum::Error>
where
    S: futures_util::Sink<Message, Error = axum::Error> + Unpin,
{
    tokio::time::timeout(limit, sender.send(message))
        .await
        .unwrap_or_else(|_| Err(axum::Error::new("websocket send timed out")))
}

fn delivered_media_ticket(
    event: &RelayEvent,
    output: Option<OutputConnection>,
    previous: Option<u64>,
) -> Option<u64> {
    let source = output?.source;
    let accepts = |kind: MediaKind| {
        source == OutputSource::All
            || (source == OutputSource::Audio && matches!(kind, MediaKind::Audio))
            || (source == OutputSource::Visual && !matches!(kind, MediaKind::Audio))
    };
    match event {
        RelayEvent::Media(item) if accepts(item.kind) => item.display_ticket,
        RelayEvent::Sticker(item) if source == OutputSource::Sticker => item.display_ticket,
        RelayEvent::TestOutput(sample) => {
            if let Some(item) = &sample.media
                && accepts(item.kind)
            {
                item.display_ticket
            } else if let Some(sticker) = &sample.sticker
                && source == OutputSource::Sticker
            {
                sticker.display_ticket
            } else {
                previous
            }
        }
        RelayEvent::Skip => None,
        _ => previous,
    }
}

async fn next_up_next(
    rx: &mut Option<tokio::sync::watch::Receiver<crate::stage_scheduler::UpNext>>,
) -> Option<crate::stage_scheduler::UpNext> {
    let Some(rx) = rx else {
        return std::future::pending().await;
    };
    rx.changed().await.ok()?;
    Some(rx.borrow_and_update().clone())
}

fn output_appearance(
    preferences: &crate::model::InterfacePreferences,
    screen: bool,
) -> serde_json::Value {
    let mut payload = json!(preferences);
    if screen {
        let mut labels = serde_json::Map::new();
        for key in [
            "screenUpNextCount",
            "screenPollVotes",
            "screenPollTimeLeft",
            "pollWinner",
            "pollTie",
            "pollNoVotes",
        ] {
            labels.insert(
                key.to_owned(),
                json!(crate::poll::label(&preferences.language, key)),
            );
        }
        payload["screenLabels"] = labels.into();
    }
    json!({"type":"appearance","payload":payload})
}

fn output_connection(role: &str, query: &AccessQuery) -> Option<OutputConnection> {
    let source = match (role, query.source.as_deref()) {
        ("reaction", None | Some("reaction")) => OutputSource::Reaction,
        ("overlay", None | Some("all")) => OutputSource::All,
        ("overlay", Some("visual")) => OutputSource::Visual,
        ("overlay", Some("audio") | Some("youtube")) => OutputSource::Audio,
        ("notification", None | Some("notification")) => OutputSource::Notification,
        ("sticker", None | Some("sticker")) => OutputSource::Sticker,
        _ => return None,
    };
    let client = match query.client.as_deref().unwrap_or("obs") {
        "obs" => OutputClient::Obs,
        "widget" => OutputClient::Widget,
        "preview" => OutputClient::Preview,
        "probe" => OutputClient::Probe,
        _ => return None,
    };
    if matches!(client, OutputClient::Widget | OutputClient::Preview)
        && !matches!(
            (source, client),
            (
                OutputSource::Visual
                    | OutputSource::Notification
                    | OutputSource::All
                    | OutputSource::Reaction,
                _
            ) | (OutputSource::Sticker, OutputClient::Preview)
        )
    {
        return None;
    }
    Some(OutputConnection {
        source,
        client,
        legacy: query.legacy.as_deref() == Some("1")
            && client == OutputClient::Obs
            && source != OutputSource::Reaction,
    })
}

fn output_receives_music(output: Option<OutputConnection>) -> bool {
    matches!(
        output,
        Some(OutputConnection {
            // Visual OBS (/medias) needs MusicPlay/Idle hints so GIFs wait for
            // the jukebox even before the stageClock watch updates arrive.
            source: OutputSource::Audio
                | OutputSource::Visual
                | OutputSource::All
                | OutputSource::Notification,
            client: OutputClient::Obs | OutputClient::Widget,
            ..
        })
    )
}

/// Pages that load the YouTube player: OBS `/youtube`, the combined `/overlay`
/// and the Windows widget (`/audios` connects as `audio` and never plays it).
fn output_plays_music(role: &str, source: Option<&str>, output: Option<OutputConnection>) -> bool {
    role == "overlay"
        && matches!(source, None | Some("all" | "youtube"))
        && output_receives_music(output)
}

fn music_players(state: &RelayServerState) -> std::sync::MutexGuard<'_, MusicPlayers> {
    state
        .music_players
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn output_is_notification(output: Option<OutputConnection>) -> bool {
    matches!(
        output,
        Some(OutputConnection {
            source: OutputSource::Notification,
            client: OutputClient::Obs | OutputClient::Widget,
            ..
        })
    )
}

fn output_receives_stage_clock(output: Option<OutputConnection>) -> bool {
    matches!(
        output,
        Some(OutputConnection {
            source: OutputSource::Visual
                | OutputSource::Audio
                | OutputSource::All
                | OutputSource::Notification
                | OutputSource::Sticker,
            client: OutputClient::Obs | OutputClient::Widget,
            ..
        })
    )
}

fn output_reports_stage_clock(output: Option<OutputConnection>) -> bool {
    output_receives_stage_clock(output)
}

async fn update_output_connection(
    state: &RelayServerState,
    connection: OutputConnection,
    delta: isize,
) {
    if !connection.is_tracked() {
        return;
    }
    let mut status = state.core.server_status.write().await;
    if connection.legacy {
        adjust_count(&mut status.legacy_obs_clients, delta);
    }
    if matches!(connection.client, OutputClient::Obs) {
        adjust_count(&mut status.overlay_clients, delta);
    }
    for source in output_sources(connection.source) {
        let output = output_status_mut(&mut status.outputs, *source);
        let count = match connection.client {
            OutputClient::Obs => &mut output.obs_clients,
            OutputClient::Widget => &mut output.widget_clients,
            OutputClient::Preview => &mut output.preview_clients,
            OutputClient::Probe => continue,
        };
        adjust_count(count, delta);
        if delta > 0 {
            output.last_connected_at = Some(now_ms());
        }
    }
    drop(status);
    if delta < 0 && connection.source == OutputSource::Reaction {
        crate::reactions::stop_without_outputs(&state.core).await;
    }
}

fn try_acquire_output_lease(
    state: &RelayServerState,
    source: OutputSource,
    reported_busy: &mut bool,
) -> bool {
    if *reported_busy {
        return true;
    }
    let mut counts = state
        .media_clock_counts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let blocked = match source {
        OutputSource::Visual => counts.audio_busy > 0,
        OutputSource::Audio => counts.video_busy > 0,
        _ => return false,
    };
    if blocked {
        return false;
    }
    match source {
        OutputSource::Visual => counts.video_busy = counts.video_busy.saturating_add(1),
        OutputSource::Audio => counts.audio_busy = counts.audio_busy.saturating_add(1),
        _ => unreachable!("only split media outputs can acquire a lease"),
    }
    *reported_busy = true;
    drop(counts);
    broadcast_media_clock(state);
    true
}

fn release_output_lease(state: &RelayServerState, source: OutputSource, reported_busy: &mut bool) {
    if !*reported_busy {
        return;
    }
    let mut counts = state
        .media_clock_counts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match source {
        OutputSource::Visual => adjust_count(&mut counts.video_busy, -1),
        OutputSource::Audio => adjust_count(&mut counts.audio_busy, -1),
        _ => return,
    }
    *reported_busy = false;
    drop(counts);
    broadcast_media_clock(state);
}

fn media_clock_state(state: &RelayServerState) -> MediaClockState {
    let counts = state
        .media_clock_counts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    MediaClockState {
        video_busy: counts.video_busy > 0,
        audio_busy: counts.audio_busy > 0,
    }
}

fn broadcast_media_clock(state: &RelayServerState) {
    let next = media_clock_state(state);
    state.media_clock_tx.send_if_modified(|current| {
        let changed = *current != next;
        *current = next;
        changed
    });
}

fn stage_clock_state(state: &RelayServerState) -> StageClockState {
    let counts = state
        .stage_clock_counts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    StageClockState {
        media_busy: counts.media_busy > 0,
        music_busy: counts.music_busy,
        notification_busy: counts.notification_busy > 0,
        sticker_busy: counts.sticker_busy > 0,
    }
}

async fn sync_stage_scheduler(state: &RelayServerState) {
    let clock = stage_clock_state(state);
    state
        .core
        .stage_scheduler
        .lanes_state(
            clock.media_busy,
            clock.music_busy,
            clock.notification_busy,
            clock.sticker_busy,
        )
        .await;
}

fn broadcast_stage_clock(state: &RelayServerState) {
    let next = stage_clock_state(state);
    // Every ownership change must wake claimants. The public booleans can stay
    // identical when OBS and the Windows widget overlap on the same media lane.
    state.stage_clock_tx.send_replace(next);
}

fn mark_music_clock(state: &RelayServerState, playback_id: &str) -> u64 {
    let mut clock = state
        .music_clock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    mark_music_anchor(&mut clock, playback_id)
}

fn mark_music_anchor(clock: &mut MusicClockState, playback_id: &str) -> u64 {
    if let Some((_, started_at_ms)) = clock
        .anchors
        .iter()
        .find(|(known_id, _)| known_id == playback_id)
    {
        return *started_at_ms;
    }
    let started_at_ms = now_ms();
    if clock.anchors.len() >= MUSIC_CLOCK_CACHE_LIMIT {
        clock.anchors.pop_front();
    }
    clock
        .anchors
        .push_back((playback_id.to_owned(), started_at_ms));
    started_at_ms
}

fn music_play_message(
    state: &RelayServerState,
    playback: MusicPlaybackEvent,
    establish_clock: bool,
) -> Option<serde_json::Value> {
    let started_at_ms = if establish_clock {
        Some(mark_music_clock(state, &playback.playback_id))
    } else {
        current_music_clock(state, &playback.playback_id)
    }?;
    music_play_payload(playback, Some(started_at_ms))
}

#[expect(
    clippy::expect_used,
    reason = "music events are plain data that always serialize"
)]
fn music_play_payload(
    playback: MusicPlaybackEvent,
    started_at_ms: Option<u64>,
) -> Option<serde_json::Value> {
    let started_at_ms = started_at_ms?;
    let mut payload = serde_json::to_value(playback).expect("serializable music event");
    if let serde_json::Value::Object(object) = &mut payload {
        object.insert("serverStartedAtMs".into(), json!(started_at_ms));
    }
    Some(json!({ "type": "musicPlay", "payload": payload }))
}

fn current_music_clock(state: &RelayServerState, playback_id: &str) -> Option<u64> {
    let clock = state
        .music_clock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    current_music_anchor(&clock, playback_id)
}

fn current_music_anchor(clock: &MusicClockState, playback_id: &str) -> Option<u64> {
    clock
        .anchors
        .iter()
        .find(|(known_id, _)| known_id == playback_id)
        .map(|(_, started_at_ms)| *started_at_ms)
}

fn follow_music_events(music_clock_state: RelayServerState) {
    // Keep musicBusy on the stage clock in sync with the server jukebox so
    // lagged overlay/notification sockets cannot strand musicActive=true.
    let mut music_events = music_clock_state.core.relay_tx.subscribe();
    let mut shutdown = music_clock_state.client_shutdown.subscribe();
    tokio::spawn(async move {
        loop {
            let event = tokio::select! {
                biased;
                _ = shutdown.recv() => break,
                event = music_events.recv() => event,
            };
            match event {
                Ok(RelayEvent::MusicPlay(playback)) => {
                    let started_at_ms = mark_music_clock(&music_clock_state, &playback.playback_id);
                    watch_music_end(&music_clock_state, playback, started_at_ms);
                    set_stage_music_busy(&music_clock_state, true);
                    sync_stage_scheduler(&music_clock_state).await;
                }
                Ok(RelayEvent::MusicIdle) | Ok(RelayEvent::Clear) => {
                    set_stage_music_busy(&music_clock_state, false);
                    sync_stage_scheduler(&music_clock_state).await;
                }
                Ok(RelayEvent::MusicStop(_)) => {
                    // Next event is MusicPlay (still busy) or MusicIdle/Clear.
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let current = music_clock_state.core.current_music().await;
                    // A missed MusicPlay still gets its watch once it is on the clock.
                    if let Some(playback) = current.clone()
                        && let Some(started_at_ms) =
                            current_music_clock(&music_clock_state, &playback.playback_id)
                    {
                        watch_music_end(&music_clock_state, playback, started_at_ms);
                    }
                    set_stage_music_busy(&music_clock_state, current.is_some());
                    sync_stage_scheduler(&music_clock_state).await;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

/// Ends a track no output reported as ended (see `AppCore::end_unreported_music`).
fn watch_music_end(state: &RelayServerState, playback: MusicPlaybackEvent, started_at_ms: u64) {
    let core = state.core.clone();
    tokio::spawn(async move {
        core.end_unreported_music(&playback, started_at_ms).await;
    });
}

fn set_stage_music_busy(state: &RelayServerState, busy: bool) {
    let changed = {
        let mut counts = state
            .stage_clock_counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if counts.music_busy == busy {
            false
        } else {
            counts.music_busy = busy;
            true
        }
    };
    if changed {
        broadcast_stage_clock(state);
    }
}

fn apply_stage_clock_report(
    state: &RelayServerState,
    lane: StageLane,
    busy: bool,
    reported_lane: &mut Option<StageLane>,
) -> bool {
    let mut counts = state
        .stage_clock_counts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if busy {
        if *reported_lane == Some(lane) {
            return true;
        }
        // Media and YouTube never overlap; text cards and stickers have their own place.
        if lane == StageLane::Media && counts.music_busy {
            return false;
        }
        if let Some(previous) = reported_lane.take() {
            adjust_count(lane_count(&mut counts, previous), -1);
        }
        let count = lane_count(&mut counts, lane);
        *count = count.saturating_add(1);
        *reported_lane = Some(lane);
    } else {
        let Some(previous) = *reported_lane else {
            return true;
        };
        if previous != lane {
            return true;
        }
        adjust_count(lane_count(&mut counts, previous), -1);
        *reported_lane = None;
    }
    drop(counts);
    broadcast_stage_clock(state);
    true
}

fn lane_count(counts: &mut StageClockCounts, lane: StageLane) -> &mut usize {
    match lane {
        StageLane::Media => &mut counts.media_busy,
        StageLane::Notification => &mut counts.notification_busy,
        StageLane::Sticker => &mut counts.sticker_busy,
    }
}

fn output_sources(source: OutputSource) -> &'static [OutputSource] {
    match source {
        OutputSource::Reaction => &[OutputSource::Reaction],
        OutputSource::All => &[OutputSource::Visual, OutputSource::Audio],
        OutputSource::Visual => &[OutputSource::Visual],
        OutputSource::Audio => &[OutputSource::Audio],
        OutputSource::Notification => &[OutputSource::Notification],
        OutputSource::Sticker => &[OutputSource::Sticker],
    }
}

fn output_status_mut(
    statuses: &mut OutputStatuses,
    source: OutputSource,
) -> &mut OutputConnectionStatus {
    match source {
        OutputSource::Reaction => &mut statuses.reaction,
        OutputSource::Visual => &mut statuses.visual,
        OutputSource::Audio => &mut statuses.audio,
        OutputSource::Notification => &mut statuses.notification,
        OutputSource::Sticker => &mut statuses.sticker,
        OutputSource::All => unreachable!("combined output sources are expanded before tracking"),
    }
}

fn adjust_count(count: &mut usize, delta: isize) {
    if delta > 0 {
        *count = count.saturating_add(delta as usize);
    } else {
        *count = count.saturating_sub((-delta) as usize);
    }
}

pub(crate) fn secret_matches(candidate: Option<&str>, expected: &str) -> bool {
    candidate.is_some_and(|candidate| {
        candidate.len() == expected.len()
            && bool::from(candidate.as_bytes().ct_eq(expected.as_bytes()))
    })
}

fn request_secret_matches(candidate: Option<&str>, headers: &HeaderMap, expected: &str) -> bool {
    secret_matches(candidate, expected)
        || secret_matches(cookie_value(headers, "relay_secret"), expected)
}

fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

fn host_allowed(headers: &HeaderMap, port: u16) -> bool {
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    host.eq_ignore_ascii_case(&format!("127.0.0.1:{port}"))
        || host.eq_ignore_ascii_case(&format!("localhost:{port}"))
}

fn origin_allowed(origin: Option<&HeaderValue>, port: u16) -> bool {
    let Some(origin) = origin.and_then(|value| value.to_str().ok()) else {
        return true;
    };
    if origin == "tauri://localhost" || origin == "http://tauri.localhost" {
        return true;
    }
    let Ok(url) = reqwest::Url::parse(origin) else {
        return false;
    };
    url.scheme() == "http"
        && matches!(url.host_str(), Some("127.0.0.1" | "localhost"))
        && url.port() == Some(port)
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
}

#[cfg(test)]
mod tests;
