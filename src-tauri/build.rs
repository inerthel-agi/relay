// Discord and the OBS cards use the panel's translated strings. Bundle the same JSON
// properties so the bot can reply while the panel is closed.
fn bundle_discord_locales() -> std::io::Result<()> {
    use std::{fs, path::PathBuf};
    const KEYS: &[&str] = &[
        "liveShowOnStream",
        "liveFeaturedAccepted",
        "liveFeaturedDenied",
        "liveFeaturedRefused",
        "livePanicActive",
        "livePaused",
        "pollTitle",
        "pollQuestion",
        "pollAnswer",
        "pollDuration",
        "pollStart",
        "pollStarted",
        "pollInvalid",
        "pollBusy",
        "pollBlocked",
        "pollUnavailable",
        "pollPermission",
        "pollVoteSaved",
        "pollClosed",
        "pollWinner",
        "pollTie",
        "pollNoVotes",
        "screenUpNextCount",
        "screenPollVotes",
        "screenPollTimeLeft",
    ];
    let mut locales = Vec::new();
    for tag in [
        "en-US", "fr", "de", "es-ES", "id", "it", "ja", "ko", "pl", "pt-BR", "ru", "tr", "zh-CN",
    ] {
        let lang = tag.split('-').next().unwrap_or(tag);
        let path = format!("../gui/locales/{lang}.mjs");
        println!("cargo:rerun-if-changed={path}");
        let source = fs::read_to_string(path)?;
        let mut fields = Vec::new();
        for key in KEYS {
            let prefix = format!("\"{key}\":");
            let field = source
                .lines()
                .map(str::trim)
                .find(|line| line.starts_with(&prefix))
                .ok_or_else(|| {
                    std::io::Error::other(format!("Missing {lang} translation for {key}"))
                })?;
            fields.push(field.trim_end_matches(','));
        }
        locales.push(format!("\"{tag}\":{{{}}}", fields.join(",")));
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo build output directory"));
    fs::write(
        out.join("discord-locales.json"),
        format!("{{{}}}", locales.join(",")),
    )
}

fn main() {
    bundle_discord_locales().expect("failed to bundle Discord translations");
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_message_status",
            "pin_message",
            "unpin_message",
            "get_media_library",
            "import_library_media",
            "save_history_to_library",
            "rename_library_media",
            "delete_library_media",
            "play_library_media",
            "preview_library_asset",
            "get_music_queue",
            "move_music_queue",
            "remove_music_queue",
            "save_music_queue_settings",
            "get_reactions",
            "get_reaction_access_options",
            "save_reactions",
            "import_reaction_sound",
            "preview_reaction_trim",
            "finish_reaction_trim",
            "cancel_reaction_trim",
            "trigger_reaction",
            "stop_reaction",
            "preview_reaction_sound",
            "remove_queued_media",
            "preview_output_sample",
            "clean_channel_now",
            "preview_music_cleanup",
            "confirm_music_cleanup",
            "voice_scan_status",
            "download_voice_model",
            "get_bootstrap",
            "get_runtime_status",
            "dismiss_session_alert",
            "save_live_comfort",
            "start_live_poll",
            "save_screen_settings",
            "set_live_shortcut",
            "set_soft_pause",
            "get_review_overlay",
            "open_log_folder",
            "refresh_channels",
            "set_interface_preferences",
            "set_output_geometry",
            "save_credentials",
            "store_youtube_api_key",
            "store_ai_api_key",
            "test_ai_connection",
            "ai_review_text",
            "ai_review_media",
            "ai_suggest_settings",
            "ai_troubleshoot",
            "ai_help_asks",
            "apply_config",
            "choose_relay_channel",
            "set_media_caption_visibility",
            "save_command_settings",
            "save_custom_commands",
            "clear_overlay",
            "replay_media",
            "download_history_media",
            "set_skip_shortcut",
            "skip_media",
            "test_output",
            "control_audio",
            "get_media_artwork",
            "approve_pending_media",
            "reject_pending_media",
            "clear_pending_media",
            "regenerate_secret",
            "toggle_widget",
            "set_widget_locked",
            "set_notification_widget_visible",
            "set_notification_widget_locked",
            "fit_notification_widget",
            "set_notification_sound_enabled",
            "set_notification_sound_obs_enabled",
            "pick_notification_sound",
            "clear_notification_sound",
            "set_notification_sound",
            "preview_notification_sound",
            "tray_open_control_panel",
            "release_main_window",
            "tray_toggle_media_widget_lock",
            "tray_toggle_notification_widget",
            "tray_toggle_notification_widget_lock",
            "get_start_with_windows",
            "set_start_with_windows",
            "panic_stop",
            "check_discord_setup",
            "moderation_overview",
            "preview_moderation_preset",
            "apply_moderation_preset",
            "moderation_pack_words",
            "test_moderation_text",
            "clear_moderation_log",
            "approve_pending_text",
            "reject_pending_text",
            "moderate_pending",
            "sync_discord_automod",
            "remove_discord_automod",
            "obs_list_scenes",
            "obs_install_sources",
            "forget_obs_password",
            "resume_outputs",
            "set_panic_shortcut",
            "tray_quit",
            "set_window_theme",
            "open_help_link",
            "get_app_version",
            "get_changelog_markdown",
            "check_for_updates",
            "download_and_install_update",
        ]),
    ))
    .expect("failed to run tauri-build");
}
