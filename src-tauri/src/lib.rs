// A panic ends the task it happens in, often with no visible trace: data from
// outside never unwraps, and each kept `unwrap`/`expect` says why it cannot fail.
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod ai;
mod app_log;
mod artwork;
mod bot;
mod changelog;
mod channel_cleanup;
mod clock;
mod commands;
mod config;
mod credentials;
mod custom_commands;
#[cfg(windows)]
mod diagnostic_pipe;
mod discord_check;
mod game_troll;
mod hidden_process;
mod media_compat;
mod media_library;
mod model;
mod moderation;
mod music;
mod music_cleanup;
mod music_i18n;
mod notification_widget;
mod obs;
mod panic;
mod poll;
mod privacy;
mod reaction_protection;
mod reaction_trim;
mod reactions;
mod reactions_messages;
mod review_overlay;
mod server;
mod stage_scheduler;
mod state;
mod updater;
mod voice_scan;
mod widget;
mod youtube;
mod youtube_download;

use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, Theme, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::{
    bot::start_bot,
    changelog::get_changelog_markdown,
    commands::{
        ai_help_asks, ai_review_media, ai_review_text, ai_suggest_settings, ai_troubleshoot,
        apply_config, approve_pending_media, check_discord_setup, choose_relay_channel,
        clear_notification_sound, clear_overlay, clear_pending_media, control_audio,
        download_history_media, forget_obs_password, get_bootstrap, get_media_artwork,
        get_runtime_status, obs_install_sources, obs_list_scenes, open_log_folder, panic_stop,
        pick_notification_sound, preview_notification_sound, preview_output_sample,
        refresh_channels, regenerate_secret, reject_pending_media, remove_queued_media,
        replay_media, resume_outputs, save_command_settings, save_credentials,
        save_custom_commands, set_interface_preferences, set_media_caption_visibility,
        set_notification_sound, set_notification_sound_enabled, set_notification_sound_obs_enabled,
        set_notification_widget_locked, set_notification_widget_visible, set_output_geometry,
        set_panic_shortcut, set_skip_shortcut, set_widget_locked, skip_media, store_ai_api_key,
        store_youtube_api_key, test_ai_connection, test_output, toggle_widget,
    },
    config::{
        APP_IDENTIFIER, PREVIOUS_APP_IDENTIFIER, WEBVIEW_STORAGE_PATH, copy_previous_app_folder,
        migrate_legacy_config,
    },
    model::{MediaKind, RelayEvent, ServerStatus},
    music_cleanup::{confirm_music_cleanup, preview_music_cleanup},
    notification_widget::restore as restore_notification_widget,
    server::start_server,
    state::{AppCore, MediaDeliveryRequest},
    updater::{check_for_updates, download_and_install_update, get_app_version},
    widget::restore as restore_widget,
};

const TRAY_PANEL_LABEL: &str = "tray-panel";
const TRAY_PANEL_WIDTH: f64 = 336.0;
const TRAY_PANEL_HEIGHT: f64 = 468.0;
const TRAY_PANEL_MARGIN: i32 = 10;
const MAIN_WINDOW_TITLE: &str = "Relay";
const MAIN_WINDOW_LABEL: &str = "main";
const MAIN_WINDOW_RELEASE_DELAY: Duration = Duration::from_secs(5);
const STARTUP_ARGUMENT: &str = "--startup";
/// `relay.exe --quit` closes the running Relay like its tray menu does. Closing the
/// window only hides it, so this is the clean way to stop Relay from a script.
const QUIT_ARGUMENT: &str = "--quit";
const WINDOWS_RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

#[cfg(windows)]
async fn run_diagnostic_pipe(
    name: &'static str,
    task: impl Future<Output = std::io::Result<()>>,
    warn: impl FnOnce(String),
) {
    if let Err(error) = task.await {
        // The raw OS message may contain a private path.
        warn(format!(
            "Diagnostic pipe stopped ({name}): {:?}",
            error.kind()
        ));
    }
}

async fn retry_auto_arm(
    interval: Duration,
    mut attempt: impl FnMut() -> Option<Result<game_troll::Status, game_troll::Error>>,
) -> &'static str {
    for _ in 0..60 {
        tokio::time::sleep(interval).await;
        if let Some(outcome) = auto_arm_retry_outcome(attempt()) {
            return outcome;
        }
    }
    "input unavailable after 60 retries"
}

fn auto_arm_retry_outcome(
    result: Option<Result<game_troll::Status, game_troll::Error>>,
) -> Option<&'static str> {
    match result {
        Some(Err(game_troll::Error::Key("trollInputUnavailable"))) => None,
        Some(Err(error)) => Some(error.key()),
        Some(Ok(_)) => Some("armed"),
        None => Some("stay armed disabled"),
    }
}

#[expect(
    clippy::expect_used,
    reason = "startup: without its icon or its event loop the app cannot run at all"
)]
pub fn run() {
    #[cfg(windows)]
    if privacy::image_worker::requested() {
        std::process::exit(privacy::image_worker::run().map_or(1, |()| 0));
    }
    app_log::start_clock();
    app_log::install_panic_hook();
    // Same folder as Tauri's app config dir; known before `setup`, so the
    // first steps of the launch are logged too.
    if let Some(app_data) = env::var_os("APPDATA") {
        app_log::init(&PathBuf::from(app_data).join(APP_IDENTIFIER));
    }
    if !env::args().any(|argument| argument == QUIT_ARGUMENT) {
        app_log::info(format_args!("Relay {} started", env!("CARGO_PKG_VERSION")));
    }
    copy_previous_webview_storage();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().any(|argument| argument == QUIT_ARGUMENT) {
                exit_application(|| app.exit(0));
            } else if !is_startup_launch(&args) {
                show_main_window(app, None);
            }
        }))
        .setup(|app| {
            // No Relay was running: there is nothing to close, and nothing to start.
            if env::args().any(|argument| argument == QUIT_ARGUMENT) {
                std::process::exit(0);
            }
            load_dotenv();
            let startup_launch = is_startup_launch(&env::args().collect::<Vec<_>>());
            let config_directory = app.path().app_config_dir()?;
            app_log::init(&config_directory);
            // 1.4.1 renamed the app identifier: bring the settings, decision
            // log, media library and reactions over before anything is created.
            if let Some(parent) = config_directory.parent() {
                copy_previous_app_folder(&parent.join(PREVIOUS_APP_IDENTIFIER), &config_directory)?;
            }
            // An unreadable file from an old version is skipped, never fatal.
            if let Err(error) = migrate_legacy_config(&config_directory) {
                app_log::warn(format_args!("Old settings not imported: {error:#}"));
            }
            let previous_unclean = match app_log::begin_session(&config_directory) {
                Ok(unclean) => unclean,
                Err(error) => {
                    app_log::warn(format_args!(
                        "Could not mark the session as running: {error}"
                    ));
                    false
                }
            };
            if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                configure_main_window(app.handle(), &window)?;
                if startup_launch {
                    release_main_window_later(window, false);
                } else {
                    present_main_window(&window);
                }
            }

            let config_path = config_directory.join("config.json");
            let core = AppCore::load(config_path)?;
            if let Some(notice) = core.config_store.notice() {
                core.bot_status
                    .try_write()?
                    .set_alert("settings", Some(notice.into()));
            }
            if previous_unclean {
                app_log::warn("The previous Relay session did not exit cleanly.");
                core.bot_status
                    .try_write()?
                    .set_alert("session", Some("previousUncleanExit".into()));
            }
            if !core
                .game_troll
                .install_native(Arc::new(game_troll::platform::NativePlatform::new(
                    app.handle().clone(),
                )))
            {
                app_log::warn(
                    "Game Troll unavailable: could not register process-exit key release.",
                );
            } else if let Some(result) = core.game_troll.auto_arm(|| core.outputs_paused()) {
                app_log::info(format_args!(
                    "Game Troll stay armed at startup: {}",
                    result.map_or_else(|e| e.key(), |_| "armed")
                ));
                if matches!(result, Err(game_troll::Error::Key("trollInputUnavailable"))) {
                    let core = core.clone();
                    tauri::async_runtime::spawn(async move {
                        let outcome = retry_auto_arm(Duration::from_secs(2), || {
                            core.game_troll.auto_arm(|| core.outputs_paused())
                        })
                        .await;
                        app_log::info(format_args!("Game Troll stay armed retry ended: {outcome}"));
                    });
                }
            }
            app.manage(core.clone());
            #[cfg(windows)]
            {
                tauri::async_runtime::spawn(run_diagnostic_pipe(
                    "cache usage",
                    core.clone().serve_cache_usage(),
                    app_log::warn,
                ));
                tauri::async_runtime::spawn(run_diagnostic_pipe(
                    "OBS stream clock",
                    obs::serve_stream_clock(core.clone()),
                    app_log::warn,
                ));
            }
            voice_scan::remove_old_models(&core.data_directory);
            updater::remove_old_installers();

            register_skip_shortcut(app, core.clone())?;
            tauri::async_runtime::spawn(review_overlay::run(app.handle().clone(), core.clone()));

            TrayIconBuilder::new()
                .icon(app.default_window_icon().expect("application icon").clone())
                .tooltip("Relay")
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        position,
                        button: MouseButton::Left | MouseButton::Right,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_tray_panel(tray.app_handle(), position);
                    }
                })
                .build(app)?;

            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(moderation::live::run(core.clone()));
            tauri::async_runtime::spawn(async move {
                let server_started = match start_server(core.clone()).await {
                    Ok(()) => true,
                    Err(error) => {
                        app_log::error(format_args!("Local server did not start: {error:#}"));
                        core.server_status.write().await.error = Some(error.to_string());
                        false
                    }
                };
                if server_started {
                    tauri::async_runtime::spawn(obs::refresh_on_start(core.clone()));
                    let (media_delivery, requests) = tokio::sync::mpsc::unbounded_channel();
                    core.set_media_delivery(media_delivery).await;
                    tauri::async_runtime::spawn(deliver_media_to_local_widget(
                        app_handle.clone(),
                        core.clone(),
                        requests,
                    ));
                    let music_events = core.relay_tx.subscribe();
                    tauri::async_runtime::spawn(manage_music_media_widget(
                        app_handle.clone(),
                        core.clone(),
                        music_events,
                    ));
                }
                let restore = async {
                    if server_started {
                        let _ = restore_widget(&app_handle, core.clone()).await;
                        let _ = restore_notification_widget(&app_handle, core.clone()).await;
                        notification_widget::keep_clear_of_media_widget(
                            app_handle.clone(),
                            core.clone(),
                        );
                        if let Err(error) =
                            commands::reactions::restore_audio(&app_handle, &core).await
                        {
                            app_log::error(format_args!("Reaction audio not restored: {error}"));
                            core.server_status.write().await.error = Some(error);
                        }
                    }
                };
                let connect = async {
                    if let Err(error) = start_bot(core.clone()).await {
                        app_log::error(format_args!("Discord bot did not start: {error:#}"));
                        core.set_alert("discord", Some(error.to_string())).await;
                    }
                };
                tokio::join!(connect, restore);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            review_overlay::get_review_overlay,
            game_troll::platform::visual::game_effect_ack,
            poll::start_live_poll,
            game_troll::get_game_troll_status,
            game_troll::set_game_troll_armed,
            commands::live_comfort::save_live_comfort,
            commands::screen::save_screen_settings,
            commands::game_troll::pick_game_troll_game,
            commands::game_troll::describe_game_troll_games,
            commands::game_troll::save_game_troll_settings,
            commands::game_troll::get_game_troll_emojis,
            commands::live_comfort::set_live_shortcut,
            commands::live_comfort::set_soft_pause,
            channel_cleanup::clean_channel_now,
            commands::music_queue::get_music_queue,
            commands::music_queue::move_music_queue,
            commands::music_queue::remove_music_queue,
            commands::music_queue::save_music_queue_settings,
            commands::media_library::get_media_library,
            commands::media_library::import_library_media,
            commands::media_library::save_history_to_library,
            commands::media_library::rename_library_media,
            commands::media_library::delete_library_media,
            commands::media_library::play_library_media,
            commands::media_library::preview_library_asset,
            commands::message_pin::get_message_status,
            commands::message_pin::pin_message,
            commands::message_pin::unpin_message,
            commands::reactions::get_reactions,
            commands::reactions::get_reaction_access_options,
            commands::reactions::resolve_discord_members,
            commands::reactions::search_discord_members,
            commands::reactions::save_reactions,
            commands::reactions::import_reaction_sound,
            commands::reactions::preview_reaction_trim,
            commands::reactions::finish_reaction_trim,
            commands::reactions::cancel_reaction_trim,
            commands::reactions::trigger_reaction,
            commands::reactions::stop_reaction,
            commands::reactions::preview_reaction_sound,
            preview_music_cleanup,
            confirm_music_cleanup,
            voice_scan::voice_scan_status,
            voice_scan::download_voice_model,
            get_bootstrap,
            get_runtime_status,
            commands::dismiss_session_alert,
            open_log_folder,
            remove_queued_media,
            preview_output_sample,
            refresh_channels,
            set_interface_preferences,
            set_output_geometry,
            save_credentials,
            store_youtube_api_key,
            store_ai_api_key,
            test_ai_connection,
            ai_review_text,
            ai_review_media,
            ai_suggest_settings,
            ai_troubleshoot,
            ai_help_asks,
            apply_config,
            choose_relay_channel,
            set_media_caption_visibility,
            save_command_settings,
            save_custom_commands,
            clear_overlay,
            replay_media,
            download_history_media,
            set_skip_shortcut,
            set_panic_shortcut,
            panic_stop,
            check_discord_setup,
            commands::moderation::moderation_overview,
            commands::moderation::preview_moderation_preset,
            commands::moderation::apply_moderation_preset,
            commands::moderation::moderation_pack_words,
            commands::moderation::test_moderation_text,
            commands::moderation::clear_moderation_log,
            commands::moderation::approve_pending_text,
            commands::moderation::reject_pending_text,
            commands::moderation::moderate_pending,
            commands::moderation::sync_discord_automod,
            commands::moderation::remove_discord_automod,
            obs_list_scenes,
            obs_install_sources,
            forget_obs_password,
            resume_outputs,
            skip_media,
            test_output,
            control_audio,
            get_media_artwork,
            approve_pending_media,
            reject_pending_media,
            clear_pending_media,
            regenerate_secret,
            toggle_widget,
            set_widget_locked,
            notification_widget::fit_notification_widget,
            set_notification_widget_visible,
            set_notification_widget_locked,
            set_notification_sound_enabled,
            set_notification_sound_obs_enabled,
            pick_notification_sound,
            clear_notification_sound,
            set_notification_sound,
            preview_notification_sound,
            tray_open_control_panel,
            release_main_window,
            tray_toggle_media_widget_lock,
            tray_toggle_notification_widget,
            tray_toggle_notification_widget_lock,
            get_start_with_windows,
            set_start_with_windows,
            tray_quit,
            set_window_theme,
            open_help_link,
            get_app_version,
            get_changelog_markdown,
            check_for_updates,
            download_and_install_update,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build Relay")
        .run(|app, event| {
            // The tray icon must stay usable even when the last webview is released.
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = &event
            {
                api.prevent_exit();
            }
            if let tauri::RunEvent::Exit = event {
                game_troll::release_process_input();
                let Some(core) = app.try_state::<Arc<AppCore>>() else {
                    return;
                };
                core.game_troll.shutdown();
                if let Some(saved) = core.poll.shutdown() {
                    let _ = tauri::async_runtime::block_on(async {
                        tokio::time::timeout(std::time::Duration::from_secs(2), saved).await
                    });
                }
                core.moderation_log
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .shutdown();
                if let Err(error) = app_log::end_session(&core.data_directory) {
                    app_log::warn(format_args!("Could not clear the session marker: {error}"));
                }
                app_log::info("Relay exited cleanly");
            }
        });
}

async fn deliver_media_to_local_widget(
    app: AppHandle,
    core: Arc<AppCore>,
    mut requests: tokio::sync::mpsc::UnboundedReceiver<MediaDeliveryRequest>,
) {
    while let Some(request) = requests.recv().await {
        let (should_wake, widget_connected) = {
            let widget_visible = core.config.read().await.widget_visible;
            let status = core.server_status.read().await;
            (
                should_wake_media_widget(&status, request.kind, widget_visible),
                media_widget_connected(&status),
            )
        };
        let has_ephemeral_ownership = core.widget_ephemeral_wake.load(Ordering::Relaxed);
        if should_show_media_widget(should_wake, has_ephemeral_ownership, widget_connected)
            && widget::show(&app, core.clone(), false).await.is_ok()
        {
            for _ in 0..40 {
                let connected = {
                    let status = core.server_status.read().await;
                    media_widget_connected(&status)
                };
                if connected {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        let _ = request.ready.send(());
    }
}

async fn manage_music_media_widget(
    app: AppHandle,
    core: Arc<AppCore>,
    mut events: tokio::sync::broadcast::Receiver<RelayEvent>,
) {
    loop {
        match events.recv().await {
            Ok(RelayEvent::MusicPlay(_)) => {
                let visible = widget::state(&app, &core).await.visible;
                if should_wake_music_widget(visible) {
                    if widget::wake_ephemeral(&app, core.clone()).await.is_err() {
                        continue;
                    }
                    for _ in 0..40 {
                        let connected = {
                            let status = core.server_status.read().await;
                            media_widget_connected(&status)
                        };
                        if connected {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
            Ok(RelayEvent::MusicIdle) | Ok(RelayEvent::Clear) => {
                dismiss_ephemeral_media_widget_with_retry(&app, core.clone()).await;
            }
            Ok(_) => {}
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
        }
    }
}

async fn dismiss_ephemeral_media_widget_with_retry(app: &AppHandle, core: Arc<AppCore>) {
    const ATTEMPTS: usize = 3;
    for attempt in 0..ATTEMPTS {
        if widget::dismiss_ephemeral_if_idle(app, core.clone())
            .await
            .is_ok()
        {
            return;
        }
        if attempt + 1 < ATTEMPTS {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

fn should_wake_music_widget(widget_visible: bool) -> bool {
    !widget_visible
}

fn should_show_media_widget(
    should_wake: bool,
    has_ephemeral_ownership: bool,
    widget_connected: bool,
) -> bool {
    should_wake || (has_ephemeral_ownership && widget_connected)
}

fn should_wake_media_widget(status: &ServerStatus, kind: MediaKind, widget_visible: bool) -> bool {
    if widget_visible && media_widget_connected(status) {
        return false;
    }
    match kind {
        MediaKind::Image | MediaKind::Gif | MediaKind::Video => {
            status.outputs.visual.obs_clients == 0
        }
        MediaKind::Audio => status.outputs.audio.obs_clients == 0,
    }
}

fn media_widget_connected(status: &ServerStatus) -> bool {
    status.outputs.visual.widget_clients > 0 || status.outputs.audio.widget_clients > 0
}

#[expect(
    clippy::expect_used,
    reason = "startup: nothing else holds the configuration or the shortcuts yet"
)]
fn register_skip_shortcut(app: &mut tauri::App, core: Arc<AppCore>) -> tauri::Result<()> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;

    app.handle()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())?;
    let config = core
        .config
        .try_read()
        .expect("startup owns the configuration");
    let mut active = core
        .global_shortcuts
        .try_lock()
        .expect("startup owns shortcuts");
    commands::live_comfort::reconcile(app.global_shortcut(), &core, &config, &mut active);
    Ok(())
}

fn build_tray_panel(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window =
        WebviewWindowBuilder::new(app, TRAY_PANEL_LABEL, WebviewUrl::App("tray.html".into()))
            .title("Relay - Tray")
            .inner_size(TRAY_PANEL_WIDTH, TRAY_PANEL_HEIGHT)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .minimizable(false)
            .maximizable(false)
            .visible(false)
            .focused(false)
            .build()?;

    let window_to_hide = window.clone();
    window.on_window_event(move |event| match event {
        tauri::WindowEvent::Focused(false) => {
            if window_to_hide.is_visible().unwrap_or(false)
                && let Ok(mut hidden_at) = TRAY_PANEL_FOCUS_HIDDEN_AT.lock()
            {
                *hidden_at = Some(Instant::now());
            }
            hide_tray_panel(&window_to_hide);
        }
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide_tray_panel(&window_to_hide);
        }
        tauri::WindowEvent::Destroyed => {
            let reopen = tray_transition().finish();
            if let Some(click) = reopen {
                create_tray_panel(window_to_hide.app_handle(), click);
            }
        }
        _ => {}
    });
    Ok(window)
}

// A click during creation or destruction toggles the pending show.
#[derive(Default)]
struct TrayTransition {
    busy: bool,
    pending: Option<PhysicalPosition<f64>>,
}

impl TrayTransition {
    fn queue_if_busy(&mut self, click: PhysicalPosition<f64>) -> bool {
        if self.busy {
            self.pending = self.pending.is_none().then_some(click);
        }
        self.busy
    }

    fn finish(&mut self) -> Option<PhysicalPosition<f64>> {
        self.busy = false;
        self.pending.take()
    }
}

fn tray_transition() -> std::sync::MutexGuard<'static, TrayTransition> {
    static TRANSITION: std::sync::Mutex<TrayTransition> = std::sync::Mutex::new(TrayTransition {
        busy: false,
        pending: None,
    });
    TRANSITION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

static TRAY_PANEL_SHOWN: AtomicU64 = AtomicU64::new(0);

fn hide_tray_panel(window: &WebviewWindow) {
    if window.hide().is_err() || window.label() != TRAY_PANEL_LABEL {
        return;
    }
    let shown = TRAY_PANEL_SHOWN.load(Ordering::SeqCst);
    let window = window.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(MAIN_WINDOW_RELEASE_DELAY).await;
        let panel = window.clone();
        let _ = window.run_on_main_thread(move || {
            if TRAY_PANEL_SHOWN.load(Ordering::SeqCst) != shown
                || panel.is_visible().unwrap_or(true)
                || tray_transition().busy
            {
                return;
            }
            tray_transition().busy = true;
            if panel.destroy().is_err() {
                tray_transition().finish();
            }
        });
    });
}

fn create_tray_panel(app: &AppHandle, click: PhysicalPosition<f64>) {
    *tray_transition() = TrayTransition {
        busy: true,
        pending: Some(click),
    };
    // Like the main panel, WebView2 must be built off the event thread.
    let app = app.clone();
    std::thread::spawn(move || {
        let result = build_tray_panel(&app);
        let _ = app.run_on_main_thread(move || {
            let click = tray_transition().finish();
            match (result, click) {
                (Ok(window), Some(click)) => present_tray_panel(&window, click),
                (Ok(window), None) => hide_tray_panel(&window),
                (Err(error), _) => app_log::warn(format_args!("Tray panel not built: {error}")),
            }
        });
    });
}

/// When the open panel lost focus and hid itself. Pressing the tray icon gives
/// the focus to the taskbar before the click (button up) reaches Relay: that
/// click was meant to close the panel, not to open it again.
static TRAY_PANEL_FOCUS_HIDDEN_AT: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
const TRAY_CLICK_AFTER_HIDE: Duration = Duration::from_millis(500);

fn tray_click_reopens(focus_hidden_at: Option<Instant>, now: Instant) -> bool {
    focus_hidden_at
        .is_none_or(|hidden| now.saturating_duration_since(hidden) >= TRAY_CLICK_AFTER_HIDE)
}

fn toggle_tray_panel(app: &AppHandle, click: PhysicalPosition<f64>) {
    if tray_transition().queue_if_busy(click) {
        return;
    }
    let Some(window) = app.get_webview_window(TRAY_PANEL_LABEL) else {
        create_tray_panel(app, click);
        return;
    };
    if window.is_visible().unwrap_or(false) {
        hide_tray_panel(&window);
        return;
    }
    let hidden_at = TRAY_PANEL_FOCUS_HIDDEN_AT
        .lock()
        .ok()
        .and_then(|mut hidden_at| hidden_at.take());
    if !tray_click_reopens(hidden_at, Instant::now()) {
        return;
    }
    present_tray_panel(&window, click);
}

fn present_tray_panel(window: &WebviewWindow, click: PhysicalPosition<f64>) {
    TRAY_PANEL_SHOWN.fetch_add(1, Ordering::SeqCst);
    if let Ok(position) = tray_panel_position(window.app_handle(), click) {
        let _ = window.set_position(position);
    }
    let _ = window.eval("window.refreshTray?.()");
    let _ = window.show();
    let _ = window.set_focus();
}

fn tray_panel_position(
    app: &AppHandle,
    click: PhysicalPosition<f64>,
) -> tauri::Result<PhysicalPosition<i32>> {
    let monitors = app.available_monitors()?;
    let click_x = click.x.round() as i32;
    let click_y = click.y.round() as i32;
    let monitor = monitors
        .iter()
        .find(|monitor| {
            let area = monitor.work_area();
            click_x >= area.position.x
                && click_y >= area.position.y
                && click_x < area.position.x + area.size.width as i32
                && click_y < area.position.y + area.size.height as i32
        })
        .cloned()
        .or(app.primary_monitor()?)
        .or_else(|| monitors.into_iter().next());
    let Some(monitor) = monitor else {
        return Ok(PhysicalPosition::new(click_x, click_y));
    };

    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let width = (TRAY_PANEL_WIDTH * scale).round() as i32;
    let height = (TRAY_PANEL_HEIGHT * scale).round() as i32;
    let min_x = area.position.x + TRAY_PANEL_MARGIN;
    let max_x = (area.position.x + area.size.width as i32 - width - TRAY_PANEL_MARGIN).max(min_x);
    let min_y = area.position.y + TRAY_PANEL_MARGIN;
    let max_y = (area.position.y + area.size.height as i32 - height - TRAY_PANEL_MARGIN).max(min_y);
    let x = (click_x - width / 2).clamp(min_x, max_x);
    let above = click_y - height - TRAY_PANEL_MARGIN;
    let y = if above >= min_y {
        above.min(max_y)
    } else {
        (click_y + TRAY_PANEL_MARGIN).clamp(min_y, max_y)
    };
    Ok(PhysicalPosition::new(x, y))
}

/// Bumped each time the panel is shown, so a pending release of an earlier
/// close never destroys a panel that was reopened meanwhile.
static MAIN_WINDOW_SHOWN: AtomicU64 = AtomicU64::new(0);
/// Where the panel reopens after a release, and the release under way.
struct MainWindowPlacement {
    /// Windows' placement of the released panel: its normal rectangle whatever
    /// its state, as a minimized window sits at -32000, -32000 and a maximized
    /// one has its full-screen size.
    placement: Option<windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT>,
    maximized: bool,
    /// The panel is being destroyed: a show asked meanwhile waits in `reopen`.
    releasing: bool,
    reopen: Option<Option<&'static str>>,
}
static MAIN_WINDOW_PLACEMENT: std::sync::Mutex<MainWindowPlacement> =
    std::sync::Mutex::new(MainWindowPlacement {
        placement: None,
        maximized: false,
        releasing: false,
        reopen: None,
    });

fn main_window_placement() -> std::sync::MutexGuard<'static, MainWindowPlacement> {
    MAIN_WINDOW_PLACEMENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[expect(
    clippy::expect_used,
    reason = "the application icon is bundled into the executable"
)]
fn configure_main_window(
    app: &AppHandle,
    window: &WebviewWindow,
) -> Result<(), Box<dyn std::error::Error>> {
    window.set_icon(app.default_window_icon().expect("application icon").clone())?;
    window.set_title(MAIN_WINDOW_TITLE)?;
    hide_main_titlebar_identity(window)?;
    schedule_main_titlebar_identity(window.clone());
    let panel = window.clone();
    let app = app.clone();
    window.on_window_event(move |event| match event {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if panel.hide().is_ok() {
                release_main_window_later(panel.clone(), true);
            }
        }
        tauri::WindowEvent::Destroyed => {
            let reopen = {
                let mut placement = main_window_placement();
                placement.releasing = false;
                placement.reopen.take()
            };
            // Once the window is gone, so the panel is rebuilt rather than shown dead.
            if let Some(page) = reopen {
                let reopened = app.clone();
                let _ = app.run_on_main_thread(move || show_main_window(&reopened, page));
            }
        }
        _ => {}
    });
    Ok(())
}

/// The panel's placement, made to reopen hidden: `show_main_window` shows it.
#[cfg(target_os = "windows")]
fn saved_window_placement(
    window: &WebviewWindow,
) -> Option<(
    windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT,
    bool,
)> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, SW_HIDE, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
    };
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(main_window_handle(window).ok()?, &mut placement) }.ok()?;
    // Minimized from maximized, it would have been restored maximized.
    let maximized =
        window.is_maximized().unwrap_or(false) || placement.flags.contains(WPF_RESTORETOMAXIMIZED);
    placement.showCmd = SW_HIDE.0 as u32;
    Some((placement, maximized))
}

#[cfg(target_os = "windows")]
fn restore_window_placement(
    window: &WebviewWindow,
    placement: &windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT,
) {
    if let Ok(hwnd) = main_window_handle(window) {
        let _ =
            unsafe { windows::Win32::UI::WindowsAndMessaging::SetWindowPlacement(hwnd, placement) };
    }
}

/// The closed panel is the largest page (60 to 110 MB): it stays hidden long
/// enough for its settings to save on hide, then its webview is destroyed.
/// After a close the panel is asked first, and keeps itself loaded while
/// something typed is not saved; a startup launch has nothing typed yet.
fn release_main_window_later(window: WebviewWindow, ask_panel: bool) {
    // Hiding the native window alone leaves the WebView2 controller visible.
    let _ = window.as_ref().hide();
    let shown = MAIN_WINDOW_SHOWN.load(Ordering::SeqCst);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(MAIN_WINDOW_RELEASE_DELAY).await;
        if MAIN_WINDOW_SHOWN.load(Ordering::SeqCst) != shown {
            return;
        }
        if ask_panel {
            let _ = window.emit_to(MAIN_WINDOW_LABEL, "relay-panel-release", ());
        } else {
            // Shows and releases all run on the main thread, one at a time.
            let panel = window.clone();
            let _ = window.run_on_main_thread(move || release_hidden_main_window(&panel));
        }
    });
}

/// The panel's answer to `relay-panel-release` once nothing in it is unsaved.
#[tauri::command]
fn release_main_window(window: WebviewWindow) {
    if window.label() == MAIN_WINDOW_LABEL {
        release_hidden_main_window(&window);
    }
}

fn release_hidden_main_window(window: &WebviewWindow) {
    if window.is_visible().unwrap_or(true) {
        return;
    }
    let saved = saved_window_placement(window);
    {
        let mut placement = main_window_placement();
        if let Some((saved, maximized)) = saved {
            placement.placement = Some(saved);
            placement.maximized = maximized;
        }
        placement.releasing = true;
    }
    if window.destroy().is_err() {
        main_window_placement().releasing = false;
    }
}

/// Rebuilds the released panel from its configuration. It returns to its last
/// page, or opens `page`, one of `tray_panel_page`'s fixed names.
fn create_main_window(
    app: &AppHandle,
    page: Option<&'static str>,
) -> Result<WebviewWindow, Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW_LABEL)
        .ok_or("missing main window configuration")?
        .clone();
    let page = page.map_or_else(|| "null".to_owned(), |page| format!("{page:?}"));
    let window = WebviewWindowBuilder::from_config(app, &config)?
        .initialization_script(format!(
            "window.__RELAY_PANEL_REBUILT__ = true; window.__RELAY_OPEN_PAGE__ = {page};"
        ))
        .build()?;
    let (saved, maximized) = {
        let placement = main_window_placement();
        (placement.placement, placement.maximized)
    };
    if let Some(saved) = saved {
        restore_window_placement(&window, &saved);
    }
    if maximized {
        let _ = window.maximize();
    }
    configure_main_window(app, &window)?;
    Ok(window)
}

fn show_main_window(app: &tauri::AppHandle, page: Option<&'static str>) {
    {
        let mut placement = main_window_placement();
        if placement.releasing {
            placement.reopen = Some(page);
            return;
        }
    }
    MAIN_WINDOW_SHOWN.fetch_add(1, Ordering::SeqCst);
    match app.get_webview_window(MAIN_WINDOW_LABEL) {
        Some(window) => {
            if let Some(page) = page {
                let _ = app.emit_to(MAIN_WINDOW_LABEL, "relay-open-page", page);
            }
            present_main_window(&window);
        }
        None => {
            // Building a webview on the main thread from a command or an event
            // handler deadlocks on Windows (tauri#4121): the panel stayed blank
            // and every later command hung. A thread lets the event loop build it.
            let app = app.clone();
            std::thread::spawn(move || match create_main_window(&app, page) {
                Ok(window) => present_main_window(&window),
                // A second click while it is being built: the label is taken.
                Err(error) => app_log::warn(format_args!("Control panel not rebuilt: {error}")),
            });
        }
    }
}

fn present_main_window(window: &WebviewWindow) {
    let _ = window.as_ref().show();
    let _ = window.unminimize();
    if window.show().is_ok() {
        app_log::window_shown();
    }
    let _ = window.set_focus();
}

fn is_startup_launch(args: &[String]) -> bool {
    args.iter().any(|argument| argument == STARTUP_ARGUMENT)
}

fn registry_status(args: &[&str]) -> Result<bool, String> {
    let mut command = Command::new("reg.exe");
    hidden_process::hide_window(&mut command);
    command
        .args(args)
        .output()
        .map(|output| output.status.success())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_start_with_windows() -> Result<bool, String> {
    registry_status(&["query", WINDOWS_RUN_KEY, "/v", "Relay"])
}

#[tauri::command]
fn set_start_with_windows(enabled: bool) -> Result<bool, String> {
    let updated = if enabled {
        let executable = env::current_exe().map_err(|error| error.to_string())?;
        let value = format!("\"{}\" {STARTUP_ARGUMENT}", executable.display());
        registry_status(&[
            "add",
            WINDOWS_RUN_KEY,
            "/v",
            "Relay",
            "/t",
            "REG_SZ",
            "/d",
            &value,
            "/f",
        ])?
    } else if get_start_with_windows()? {
        registry_status(&["delete", WINDOWS_RUN_KEY, "/v", "Relay", "/f"])?
    } else {
        return Ok(false);
    };
    if updated {
        Ok(enabled)
    } else {
        Err("Windows refused to update the startup setting.".into())
    }
}

#[tauri::command]
fn set_window_theme(
    window: WebviewWindow,
    theme: String,
    caption: [u8; 3],
    text: [u8; 3],
    border: [u8; 3],
) -> Result<(), String> {
    let dark = match theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => return Err("Unsupported window theme.".into()),
    };
    window
        .set_theme(Some(if dark { Theme::Dark } else { Theme::Light }))
        .map_err(|error| error.to_string())?;
    apply_titlebar_theme(&window, caption, text, border).map_err(|error| error.to_string())?;
    hide_main_titlebar_identity(&window).map_err(|error| error.to_string())?;
    schedule_main_titlebar_identity(window);
    Ok(())
}

#[tauri::command]
fn open_help_link(link: String) -> Result<(), String> {
    let url = resolve_external_link(&link)?;
    Command::new("rundll32.exe")
        .arg("url.dll,FileProtocolHandler")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn resolve_external_link(link: &str) -> Result<String, String> {
    let url = match link {
        "discord" => "https://discord.com/developers/applications",
        "obs" => "https://obsproject.com/kb/browser-source",
        "github" => "https://github.com/inerthel-agi",
        "relay-releases" => "https://github.com/inerthel-agi/relay/releases/latest",
        "relay-changelog" => "https://github.com/inerthel-agi/relay/blob/main/CHANGELOG.md",
        "google-cloud" => "https://console.cloud.google.com/",
        "youtube-api-library" => {
            "https://console.cloud.google.com/apis/library/youtube.googleapis.com"
        }
        "google-credentials" => "https://console.cloud.google.com/apis/credentials",
        "privacy-global" => {
            "https://unctad.org/page/data-protection-and-privacy-legislation-worldwide"
        }
        _ if is_discord_invite_url(link) => return Ok(link.to_owned()),
        _ => return Err("Unsupported external link.".into()),
    };
    Ok(url.to_owned())
}

/// Discord's ADMINISTRATOR permission bit; an invite must never request it.
const ADMINISTRATOR_PERMISSION: u64 = 1 << 3;

fn is_discord_invite_url(link: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(link) else {
        return false;
    };
    if url.scheme() != "https"
        || url.host_str() != Some("discord.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/oauth2/authorize"
        || url.fragment().is_some()
    {
        return false;
    }

    let mut client_id = false;
    let mut permissions = false;
    let mut scope = false;
    let mut query_count = 0;
    for (key, value) in url.query_pairs() {
        query_count += 1;
        match key.as_ref() {
            "client_id" => {
                client_id = (17..=20).contains(&value.len())
                    && value.chars().all(|character| character.is_ascii_digit());
            }
            // The value changes with enabled features; any bitfield without ADMINISTRATOR is fine.
            "permissions" => {
                permissions = value.len() <= 20
                    && value
                        .parse::<u64>()
                        .is_ok_and(|bits| bits & ADMINISTRATOR_PERMISSION == 0);
            }
            "scope" => scope = value == "bot applications.commands",
            _ => return false,
        }
    }
    query_count == 3 && client_id && permissions && scope
}

#[cfg(test)]
mod tray_page_tests {
    use super::tray_panel_page;

    #[test]
    fn tray_opens_only_known_panel_pages() {
        assert_eq!(tray_panel_page("moderation"), Some("moderation"));
        assert_eq!(tray_panel_page("discord"), Some("discord"));
        assert_eq!(tray_panel_page("live"), Some("live"));
        assert_eq!(tray_panel_page("liveReview"), Some("liveReview"));
        assert_eq!(tray_panel_page("about"), None);
        assert_eq!(tray_panel_page("../moderation"), None);
    }

    #[test]
    fn clicks_during_tray_creation_or_release_toggle_the_pending_show() {
        use super::{PhysicalPosition, TrayTransition};
        let click = PhysicalPosition::new(10.0, 20.0);
        let mut transition = TrayTransition::default();
        assert!(!transition.queue_if_busy(click));
        transition.busy = true;
        assert!(transition.queue_if_busy(click));
        assert_eq!(transition.finish(), Some(click));
        transition.busy = true;
        transition.pending = Some(click);
        assert!(transition.queue_if_busy(click));
        assert_eq!(transition.finish(), None);
        assert!(!transition.busy);
    }

    /// The click that took the focus from the open panel closes it for good.
    #[test]
    fn a_tray_click_right_after_a_focus_hide_does_not_reopen() {
        use super::{TRAY_CLICK_AFTER_HIDE, tray_click_reopens};
        use std::time::{Duration, Instant};
        let hidden = Instant::now();
        assert!(tray_click_reopens(None, hidden));
        assert!(!tray_click_reopens(
            Some(hidden),
            hidden + Duration::from_millis(120)
        ));
        assert!(tray_click_reopens(
            Some(hidden),
            hidden + TRAY_CLICK_AFTER_HIDE
        ));
    }
}

#[cfg(test)]
mod media_widget_wake_tests {
    use super::{should_show_media_widget, should_wake_music_widget};

    #[test]
    fn music_wakes_only_a_hidden_media_widget() {
        assert!(should_wake_music_widget(false));
        assert!(!should_wake_music_widget(true));
    }

    #[test]
    fn normal_media_fallback_wakes_the_widget() {
        assert!(should_show_media_widget(true, false, false));
    }

    #[test]
    fn connected_ephemeral_widget_becomes_persistent_even_with_obs() {
        assert!(should_show_media_widget(false, true, true));
    }

    #[test]
    fn connected_non_ephemeral_widget_is_not_shown_redundantly() {
        assert!(!should_show_media_widget(false, false, true));
    }
}

#[cfg(test)]
mod external_link_tests {
    use super::{
        MAIN_WINDOW_TITLE, is_discord_invite_url, is_startup_launch, resolve_external_link,
    };

    const INVITE: &str = "https://discord.com/oauth2/authorize?client_id=123456789012345678&permissions=268510208&scope=bot%20applications.commands";

    #[test]
    fn accepts_the_generated_discord_invite_url() {
        assert_eq!(resolve_external_link(INVITE), Ok(INVITE.to_owned()));
    }

    #[test]
    fn opens_releases_on_the_current_github_account() {
        assert_eq!(
            resolve_external_link("relay-releases"),
            Ok("https://github.com/inerthel-agi/relay/releases/latest".to_owned())
        );
    }

    #[test]
    fn opens_the_bundled_changelog_on_github() {
        assert_eq!(
            resolve_external_link("relay-changelog"),
            Ok("https://github.com/inerthel-agi/relay/blob/main/CHANGELOG.md".to_owned())
        );
    }

    #[test]
    fn opens_the_creator_profile_on_github() {
        assert_eq!(
            resolve_external_link("github"),
            Ok("https://github.com/inerthel-agi".to_owned())
        );
    }

    #[test]
    fn accepts_the_invite_relay_generates() {
        let mut config = crate::config::AppConfig::default();
        assert!(is_discord_invite_url(&crate::bot::invite_url(
            "123456789012345678",
            &config
        )));
        config.honeypot_channel_id = "1".into();
        assert!(is_discord_invite_url(&crate::bot::invite_url(
            "123456789012345678",
            &config
        )));
    }

    #[test]
    fn rejects_untrusted_or_modified_discord_invite_urls() {
        for link in [
            "https://discord.com.evil.example/oauth2/authorize?client_id=123456789012345678&permissions=268510208&scope=bot%20applications.commands",
            "https://discord.com/oauth2/authorize?client_id=123456789012345678&permissions=8&scope=bot%20applications.commands",
            "https://discord.com/oauth2/authorize?client_id=123456789012345678&permissions=268510208&scope=bot%20applications.commands&redirect_uri=https://example.com",
        ] {
            assert!(!is_discord_invite_url(link));
        }
    }

    #[test]
    fn detects_the_startup_launch() {
        assert!(is_startup_launch(&["Relay.exe".into(), "--startup".into()]));
    }

    #[test]
    fn main_window_keeps_the_relay_title_and_default_icon() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["app"]["windows"][0]["title"], MAIN_WINDOW_TITLE);
        let source = include_str!("lib.rs");
        assert!(source.contains("window.set_icon(app.default_window_icon()"));
        assert!(source.contains("hide_main_titlebar_identity(&window)"));
        assert!(source.contains("schedule_main_titlebar_identity(window.clone())"));
        assert!(source.contains("ExtractIconExW"));
        assert!(source.contains("SetClassLongPtrW(hwnd, GCLP_HICON"));
        assert!(source.contains("SetClassLongPtrW(hwnd, GCLP_HICONSM"));
        assert!(source.contains("for icon_type in [ICON_SMALL, ICON_BIG]"));
        // WM_SETICON with ICON_SMALL2 erases the big icon and blanks taskbar previews.
        let invalid_clear = ["ICON_BIG, ", "ICON_SMALL2]"].concat();
        assert!(!source.contains(&invalid_clear));
        assert!(!source.contains(&["[ICON_SMALL, ", "ICON_SMALL2]"].concat()));
        assert!(source.contains("SetWindowSubclass(hwnd, Some(taskbar_icon_proc)"));
        assert!(source.contains("(DWMWA_TEXT_COLOR, colorref(caption))"));
        assert!(include_str!("../Cargo.toml").contains("\"Win32_UI_Shell\""));
        assert!(!include_bytes!("../icons/icon.ico").is_empty());
    }
}

#[cfg(target_os = "windows")]
fn hide_main_titlebar_identity(window: &WebviewWindow) -> windows::core::Result<()> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::Shell::SetWindowSubclass;
    use windows::Win32::UI::WindowsAndMessaging::{
        GCLP_HICON, GCLP_HICONSM, GWL_EXSTYLE, GetWindowLongPtrW, ICON_BIG, ICON_SMALL,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW,
        SetClassLongPtrW, SetWindowLongPtrW, SetWindowPos, WM_SETICON, WS_EX_DLGMODALFRAME,
    };

    let hwnd = main_window_handle(window)?;
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_DLGMODALFRAME.0 as isize);
        // The caption draws any icon stored on the window, so none is stored.
        // The taskbar and its previews ask through WM_GETICON instead: the
        // subclass answers with the Relay icon (1.4.1 left previews blank).
        let _ = SetWindowSubclass(hwnd, Some(taskbar_icon_proc), TASKBAR_ICON_SUBCLASS, 0);
        if let Some((large, _)) = executable_icons() {
            SetClassLongPtrW(hwnd, GCLP_HICON, large);
        }
        if let Some(icon) = transparent_titlebar_icon() {
            SetClassLongPtrW(hwnd, GCLP_HICONSM, icon.0 as isize);
        }
        // WM_SETICON only knows ICON_SMALL and ICON_BIG; ICON_SMALL2 is for WM_GETICON.
        for icon_type in [ICON_SMALL, ICON_BIG] {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(icon_type as usize)),
                Some(LPARAM(0)),
            );
        }
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        )?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn transparent_titlebar_icon() -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    use windows::Win32::UI::WindowsAndMessaging::{CreateIcon, HICON};

    static ICON: OnceLock<isize> = OnceLock::new();
    let handle = *ICON.get_or_init(|| {
        let and_mask = [0xff_u8; 32];
        let xor_mask = [0_u8; 32];
        unsafe { CreateIcon(None, 16, 16, 1, 1, and_mask.as_ptr(), xor_mask.as_ptr()) }
            .map_or(0, |icon| icon.0 as isize)
    });
    (handle != 0).then_some(HICON(handle as *mut _))
}

#[cfg(target_os = "windows")]
fn schedule_main_titlebar_identity(window: WebviewWindow) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let _ = hide_main_titlebar_identity(&window);
    });
}

#[cfg(target_os = "windows")]
const TASKBAR_ICON_SUBCLASS: usize = 0x5245_4c59;

#[cfg(target_os = "windows")]
unsafe extern "system" fn taskbar_icon_proc(
    hwnd: windows::Win32::Foundation::HWND,
    message: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _subclass: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::{
        Foundation::LRESULT,
        UI::{
            Shell::DefSubclassProc,
            WindowsAndMessaging::{ICON_BIG, WM_GETICON},
        },
    };

    if message == WM_GETICON
        && let Some((large, small)) = executable_icons()
    {
        return LRESULT(if wparam.0 == ICON_BIG as usize {
            large
        } else {
            small
        });
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

/// Large and small icons embedded in relay.exe, loaded once.
#[cfg(target_os = "windows")]
fn executable_icons() -> Option<(isize, isize)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::UI::{Shell::ExtractIconExW, WindowsAndMessaging::HICON},
        core::PCWSTR,
    };

    static ICONS: OnceLock<Option<(isize, isize)>> = OnceLock::new();
    *ICONS.get_or_init(|| {
        let executable = env::current_exe().ok()?;
        let path = executable
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let mut large = HICON(std::ptr::null_mut());
        let mut small = HICON(std::ptr::null_mut());
        let extracted = unsafe {
            ExtractIconExW(
                PCWSTR(path.as_ptr()),
                0,
                Some(&mut large),
                Some(&mut small),
                1,
            )
        };
        (extracted > 0 && !large.is_invalid() && !small.is_invalid())
            .then_some((large.0 as isize, small.0 as isize))
    })
}

#[cfg(target_os = "windows")]
fn main_window_handle(
    window: &WebviewWindow,
) -> windows::core::Result<windows::Win32::Foundation::HWND> {
    window.hwnd().map_err(|error| {
        windows::core::Error::new(
            windows::core::HRESULT(0x80004005_u32 as i32),
            error.to_string(),
        )
    })
}

#[cfg(target_os = "windows")]
fn apply_titlebar_theme(
    window: &WebviewWindow,
    caption: [u8; 3],
    _text: [u8; 3],
    border: [u8; 3],
) -> windows::core::Result<()> {
    use std::{ffi::c_void, mem::size_of};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
    };

    let hwnd = main_window_handle(window)?;
    for (attribute, color) in [
        (DWMWA_CAPTION_COLOR, colorref(caption)),
        (DWMWA_TEXT_COLOR, colorref(caption)),
        (DWMWA_BORDER_COLOR, colorref(border)),
    ] {
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute,
                (&color as *const u32).cast::<c_void>(),
                size_of::<u32>() as u32,
            )?;
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
const fn colorref([red, green, blue]: [u8; 3]) -> u32 {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}

#[tauri::command]
fn tray_open_control_panel(app: AppHandle, window: WebviewWindow, page: Option<String>) {
    hide_tray_panel(&window);
    show_main_window(&app, page.as_deref().and_then(tray_panel_page));
}

/// Panel pages the tray may open directly; anything else just shows the panel.
fn tray_panel_page(page: &str) -> Option<&'static str> {
    [
        "overview",
        "discord",
        "live",
        "liveReview",
        "moderation",
        "overlay",
    ]
    .into_iter()
    .find(|allowed| *allowed == page)
}

#[tauri::command]
async fn tray_toggle_media_widget_lock(
    app: AppHandle,
    core: tauri::State<'_, Arc<AppCore>>,
) -> Result<widget::WidgetState, String> {
    widget::toggle_lock(&app, core.inner().clone())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn tray_toggle_notification_widget(
    app: AppHandle,
    core: tauri::State<'_, Arc<AppCore>>,
) -> Result<notification_widget::NotificationWidgetState, String> {
    let current = notification_widget::state(&app, &core).await;
    notification_widget::set_visible(&app, core.inner().clone(), !current.visible)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn tray_toggle_notification_widget_lock(
    app: AppHandle,
    core: tauri::State<'_, Arc<AppCore>>,
) -> Result<notification_widget::NotificationWidgetState, String> {
    let current = notification_widget::state(&app, &core).await;
    notification_widget::set_locked(&app, core.inner().clone(), !current.locked)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn tray_quit(app: AppHandle) {
    exit_application(|| app.exit(0));
}

pub(crate) fn exit_application(quit: impl FnOnce()) {
    game_troll::release_process_input();
    quit();
}

/// WebView2 opens its profile before `setup` runs, so the panel preferences of
/// the previous identifier are copied first. Only localStorage is copied, not
/// the browser caches. A failure only resets those interface preferences.
fn copy_previous_webview_storage() {
    let Some(local_data) = env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return;
    };
    let storage = |identifier: &str| {
        WEBVIEW_STORAGE_PATH
            .iter()
            .fold(local_data.join(identifier), |path, part| path.join(part))
    };
    let target = storage(APP_IDENTIFIER);
    if let Some(parent) = target.parent()
        && fs::create_dir_all(parent).is_ok()
        && copy_previous_app_folder(&storage(PREVIOUS_APP_IDENTIFIER), &target).is_err()
    {
        app_log::warn("[startup] Previous interface preferences could not be copied.");
    }
}

fn load_dotenv() {
    let mut candidates = Vec::<PathBuf>::new();
    if let Ok(executable) = env::current_exe()
        && let Some(parent) = executable.parent()
    {
        candidates.push(parent.join(".env"));
    }
    if let Ok(current_directory) = env::current_dir() {
        candidates.push(current_directory.join(".env"));
    }
    for candidate in candidates {
        if candidate.is_file() {
            let _ = dotenvy::from_path(candidate);
            break;
        }
    }
}

#[cfg(all(test, windows))]
#[tokio::test]
async fn diagnostic_pipe_failures_report_only_the_pipe_and_error_kind() {
    for name in ["cache usage", "OBS stream clock"] {
        let mut warning = None;
        let failure = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "private-fixture");
        run_diagnostic_pipe(name, async { Err(failure) }, |message| {
            warning = Some(message)
        })
        .await;
        assert_eq!(
            warning,
            Some(format!(
                "Diagnostic pipe stopped ({name}): PermissionDenied"
            ))
        );
        run_diagnostic_pipe(name, async { Ok(()) }, |_| panic!("unexpected warning")).await;
    }
}
