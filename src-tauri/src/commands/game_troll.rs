use crate::{
    config::AppConfig,
    game_troll::{
        game_info::{GameInfo, MAX_GAMES, describe},
        platform::canonical_game,
        settings::{Game, Settings},
    },
    state::AppCore,
};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn pick_game_troll_game() -> Result<Option<String>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .add_filter("*.exe", &["exe"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    tokio::task::spawn_blocking(move || {
        canonical_game(&path)
            .and_then(|path| path.to_str().map(str::to_owned))
            .map(Some)
            .ok_or_else(|| "trollInvalidGame".to_owned())
    })
    .await
    .map_err(|_| "trollInvalidGame".to_owned())?
}

#[tauri::command]
pub async fn describe_game_troll_games(executables: Vec<String>) -> Result<Vec<GameInfo>, String> {
    if executables.len() > MAX_GAMES {
        return Err("trollInvalidGame".to_owned());
    }
    tokio::task::spawn_blocking(move || executables.iter().map(|path| describe(path)).collect())
        .await
        .map_err(|_| "trollInvalidGame".to_owned())
}

/// Custom emojis of Relay's servers, for picking the emoji rain.
#[tauri::command]
pub async fn get_game_troll_emojis(core: State<'_, Arc<AppCore>>) -> Result<Vec<String>, String> {
    crate::bot::server_emojis(&core)
        .await
        .map_err(|error| error.to_string())
}

fn resolve_new_games(
    mut settings: Settings,
    saved: &[Game],
    resolve: impl Fn(&std::path::Path) -> Option<std::path::PathBuf>,
) -> Result<Settings, &'static str> {
    for game in &mut settings.games {
        // A disconnected drive never invalidates an already saved profile.
        if !saved.iter().any(|old| old.executable == game.executable) {
            game.executable = resolve(std::path::Path::new(&game.executable))
                .and_then(|path| path.to_str().map(str::to_owned))
                .ok_or("trollInvalidGame")?;
        }
    }
    Ok(settings)
}

#[tauri::command]
pub async fn save_game_troll_settings(
    core: State<'_, Arc<AppCore>>,
    settings: Settings,
    previous: Settings,
) -> Result<AppConfig, String> {
    let _sync = core.custom_command_sync.lock().await;
    let saved = core.config.read().await.clone();
    if saved.game_troll != previous {
        return Err("trollSettingsChanged".into());
    }
    settings.validate().map_err(super::display_error)?;
    let settings = tokio::task::spawn_blocking(move || {
        resolve_new_games(settings, &previous.games, canonical_game)
    })
    .await
    .map_err(|_| "trollInvalidGame")??;
    let mut candidate = saved.clone();
    candidate.game_troll = settings.clone();
    candidate.validate().map_err(super::display_error)?;
    let sync = core.bot_status.read().await.connected
        && saved
            .game_troll
            .changes_command(&settings, core.game_troll.status().input_available);
    if sync {
        super::sync_relay_command_schema(&core, &candidate)
            .await
            .map_err(|_| "errDiscordSync")?;
    }
    match core
        .update_config(move |config| config.game_troll = settings)
        .await
    {
        Ok(config) => Ok(config),
        Err(error) => {
            if sync {
                let _ = super::sync_relay_command_schema(&core, &saved).await;
            }
            Err(error.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_newly_added_game_requires_a_current_allowed_executable() {
        let old = Game {
            executable: r"D:\Unmounted\Existing.exe".into(),
            ..Default::default()
        };
        let mut settings = Settings {
            games: vec![old.clone()],
            ..Default::default()
        };
        let saved = vec![old];
        assert!(
            resolve_new_games(settings.clone(), &saved, |_| panic!(
                "reopened the missing drive"
            ))
            .is_ok()
        );
        let added = Game {
            executable: r"C:\Games\New.exe".into(),
            ..Default::default()
        };
        settings.games.push(added.clone());
        assert_eq!(
            resolve_new_games(settings.clone(), &saved, |_| None).unwrap_err(),
            "trollInvalidGame"
        );
        let result = resolve_new_games(settings, &saved, |path| {
            assert_eq!(path.to_str(), Some(added.executable.as_str()));
            Some(std::path::PathBuf::from(r"\\?\C:\Games\New.exe"))
        })
        .unwrap();
        assert_eq!(result.games[0], saved[0]);
        assert_eq!(result.games[1].executable, r"\\?\C:\Games\New.exe");
    }
}
