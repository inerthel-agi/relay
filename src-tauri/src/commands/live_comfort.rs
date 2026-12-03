use crate::{
    config::{AppConfig, LiveComfortSettings},
    stage_scheduler::{DeferredKind, SoftPauseState},
    state::AppCore,
};
use serde::Deserialize;
use std::{collections::HashMap, sync::Arc};
use tauri::{AppHandle, State};
use tauri_plugin_global_shortcut::{GlobalShortcut, GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Skip,
    Panic,
    Approve,
    Reject,
    Pause,
}
const ACTIONS: [Action; 5] = [
    Action::Skip,
    Action::Panic,
    Action::Approve,
    Action::Reject,
    Action::Pause,
];
type Active = HashMap<&'static str, Shortcut>;
impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::Skip => "skipShortcut",
            Self::Panic => "panicShortcut",
            Self::Approve => "approveShortcut",
            Self::Reject => "rejectShortcut",
            Self::Pause => "pauseShortcut",
        }
    }
    fn value(self, config: &AppConfig) -> &str {
        match self {
            Self::Skip => &config.skip_shortcut,
            Self::Panic => &config.panic_shortcut,
            Self::Approve => &config.live_comfort.approve_shortcut,
            Self::Reject => &config.live_comfort.reject_shortcut,
            Self::Pause => &config.live_comfort.pause_shortcut,
        }
    }
    fn assign(self, config: &mut AppConfig, value: String) {
        *match self {
            Self::Skip => &mut config.skip_shortcut,
            Self::Panic => &mut config.panic_shortcut,
            Self::Approve => &mut config.live_comfort.approve_shortcut,
            Self::Reject => &mut config.live_comfort.reject_shortcut,
            Self::Pause => &mut config.live_comfort.pause_shortcut,
        } = value;
    }
    fn enabled(self, config: &AppConfig) -> bool {
        !matches!(self, Self::Approve | Self::Reject) || config.live_comfort.review_overlay_enabled
    }
    fn conflicts(self, config: &AppConfig, key: Shortcut) -> bool {
        ACTIONS.into_iter().any(|other| {
            other != self
                && other.enabled(config)
                && other.value(config).trim().parse::<Shortcut>().ok() == Some(key)
        })
    }
    fn register(
        self,
        manager: &GlobalShortcut<tauri::Wry>,
        key: Shortcut,
        core: Arc<AppCore>,
    ) -> Result<(), String> {
        manager
            .on_shortcut(key, move |app, _, event| {
                if event.state() != ShortcutState::Pressed {
                    return;
                }
                let core = core.clone();
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    match self {
                        Self::Skip => {
                            core.skip_playback().await;
                        }
                        Self::Panic => crate::panic::trigger(&app, &core).await,
                        Self::Approve | Self::Reject => {
                            crate::review_overlay::decide(&core, self == Self::Approve).await
                        }
                        Self::Pause => {
                            let _ = crate::reactions::change_soft_pause(&core, None).await;
                        }
                    }
                });
            })
            .map_err(|_| "liveShortcutUnavailable".into())
    }
}
pub(super) fn new_shortcut(value: &str) -> Result<Shortcut, String> {
    use tauri_plugin_global_shortcut::Code;
    let shortcut = value
        .trim()
        .parse::<Shortcut>()
        .map_err(|_| "Invalid shortcut.")?;
    let function_key = matches!(
        shortcut.key,
        Code::F1
            | Code::F2
            | Code::F3
            | Code::F4
            | Code::F5
            | Code::F6
            | Code::F7
            | Code::F8
            | Code::F9
            | Code::F10
            | Code::F11
            | Code::F12
            | Code::F13
            | Code::F14
            | Code::F15
            | Code::F16
            | Code::F17
            | Code::F18
            | Code::F19
            | Code::F20
            | Code::F21
            | Code::F22
            | Code::F23
            | Code::F24
    );
    if shortcut.key == Code::Tab || (shortcut.mods.is_empty() && !function_key) {
        return Err("Invalid shortcut.".into());
    }
    Ok(shortcut)
}

pub(crate) fn reconcile(
    manager: &GlobalShortcut<tauri::Wry>,
    core: &Arc<AppCore>,
    cfg: &AppConfig,
    active: &mut Active,
) {
    for action in ACTIONS {
        let name = action.name();
        if !action.enabled(cfg) || action.value(cfg).is_empty() {
            if let Some(key) = active.remove(name) {
                let _ = manager.unregister(key);
            }
        } else if !active.contains_key(name)
            && let Ok(key) = new_shortcut(action.value(cfg))
            && !active.values().any(|old| *old == key)
            && action.register(manager, key, core.clone()).is_ok()
        {
            active.insert(name, key);
        }
    }
}

pub(super) fn unavailable(cfg: &AppConfig, active: &Active) -> Vec<&'static str> {
    ACTIONS
        .into_iter()
        .filter(|a| a.enabled(cfg) && !a.value(cfg).is_empty() && !active.contains_key(a.name()))
        .map(Action::name)
        .collect()
}

pub(super) async fn save_global_shortcut(
    app: &AppHandle,
    core: &Arc<AppCore>,
    value: &str,
    action: Action,
) -> Result<AppConfig, String> {
    let manager = app.global_shortcut();
    let mut active = core.global_shortcuts.lock().await;
    let config = core.config.read().await.clone();
    let name = action.name();
    let key = if value.trim().is_empty() && !matches!(action, Action::Panic | Action::Skip) {
        None
    } else {
        Some(new_shortcut(value).map_err(|_| "shortcutInvalid")?)
    };
    if key.is_some_and(|key| action.conflicts(&config, key) && active.get(name) != Some(&key)) {
        return Err("liveShortcutUnavailable".into());
    }
    let register = key.filter(|key| action.enabled(&config) && active.get(name) != Some(key));
    if let Some(key) = register {
        action.register(manager, key, core.clone())?;
    }
    match core
        .update_config(|cfg| action.assign(cfg, key.map(|key| key.to_string()).unwrap_or_default()))
        .await
    {
        Ok(config) => {
            if let Some(old) = active.remove(name)
                && Some(old) != key
            {
                let _ = manager.unregister(old);
            }
            if action.enabled(&config)
                && let Some(key) = key
            {
                active.insert(name, key);
            }
            reconcile(manager, core, &config, &mut active);
            Ok(config)
        }
        Err(error) => {
            if let Some(key) = register {
                let _ = manager.unregister(key);
            }
            Err(error.to_string())
        }
    }
}

#[tauri::command]
pub async fn set_live_shortcut(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    action: String,
    shortcut: String,
) -> Result<AppConfig, String> {
    let action = match action.as_str() {
        "approve" => Action::Approve,
        "reject" => Action::Reject,
        "pause" => Action::Pause,
        _ => return Err("shortcutInvalid".into()),
    };
    save_global_shortcut(&app, &core, &shortcut, action).await
}

#[tauri::command]
pub async fn set_soft_pause(
    core: State<'_, Arc<AppCore>>,
    paused: bool,
) -> Result<SoftPauseState, String> {
    crate::reactions::change_soft_pause(&core, Some(paused))
        .await
        .map_err(str::to_owned)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSettings {
    review_overlay_enabled: Option<bool>,
    media_member_cooldown_seconds: Option<u32>,
    media_member_max_pending: Option<u16>,
    featured_message_enabled: Option<bool>,
    featured_duration_seconds: Option<u16>,
    featured_role_ids: Option<Vec<String>>,
}
impl LiveSettings {
    fn apply(&self, settings: &mut LiveComfortSettings) {
        if let Some(value) = self.review_overlay_enabled {
            settings.review_overlay_enabled = value;
        }
        if let Some(value) = self.media_member_cooldown_seconds {
            settings.media_member_cooldown_seconds = value;
        }
        if let Some(value) = self.media_member_max_pending {
            settings.media_member_max_pending = value;
        }
        if let Some(value) = self.featured_message_enabled {
            settings.featured_message_enabled = value;
        }
        if let Some(value) = self.featured_duration_seconds {
            settings.featured_duration_seconds = value;
        }
        if let Some(roles) = &self.featured_role_ids {
            settings.featured_role_ids.clone_from(roles);
        }
    }
}

#[tauri::command]
pub async fn save_live_comfort(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    settings: LiveSettings,
) -> Result<AppConfig, String> {
    let _sync = core.custom_command_sync.lock().await;
    let previous = core.config.read().await.clone();
    let mut candidate = previous.clone();
    settings.apply(&mut candidate.live_comfort);
    candidate.validate().map_err(super::display_error)?;
    let roles_changed =
        previous.live_comfort.featured_role_ids != candidate.live_comfort.featured_role_ids;
    let schema_changed = previous.live_comfort.featured_message_enabled
        != candidate.live_comfort.featured_message_enabled
        || (candidate.live_comfort.featured_message_enabled && roles_changed);
    let online = schema_changed && core.bot_status.read().await.connected;
    if online {
        super::sync_relay_command_schema(&core, &candidate)
            .await
            .map_err(|_| "errDiscordSync")?;
    }
    let config = match core
        .update_config(|cfg| settings.apply(&mut cfg.live_comfort))
        .await
    {
        Ok(cfg) => cfg,
        Err(error) => {
            if online {
                let _ = super::sync_relay_command_schema(&core, &previous).await;
            }
            return Err(error.to_string());
        }
    };
    if previous.live_comfort.review_overlay_enabled != config.live_comfort.review_overlay_enabled {
        let mut active = core.global_shortcuts.lock().await;
        let latest = core.config.read().await.clone();
        reconcile(app.global_shortcut(), &core, &latest, &mut active);
        core.review_changed.notify_one();
    }
    if roles_changed
        || (previous.live_comfort.featured_message_enabled
            && !config.live_comfort.featured_message_enabled)
    {
        core.stage_scheduler
            .cancel_deferred(DeferredKind::Featured)
            .await;
        core.skip_featured().await;
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_keys_win_and_review_shortcuts_only_activate_on_opt_in() {
        let mut cfg = AppConfig::default();
        let panic = new_shortcut("ctrl+alt+KeyP").unwrap();
        assert!(Action::Pause.conflicts(&cfg, panic));
        assert!(Action::Panic.conflicts(&cfg, new_shortcut("ctrl+alt+KeyS").unwrap()));
        assert!(!Action::Skip.conflicts(&cfg, new_shortcut("ctrl+alt+KeyA").unwrap()));
        cfg.skip_shortcut = "ctrl+alt+KeyA".into();
        cfg.live_comfort.review_overlay_enabled = true;
        assert!(Action::Approve.conflicts(&cfg, new_shortcut("alt+ctrl+KeyA").unwrap()));
        let mut active = Active::new();
        active.insert("skipShortcut", new_shortcut(&cfg.skip_shortcut).unwrap());
        active.insert("panicShortcut", panic);
        assert_eq!(
            unavailable(&cfg, &active),
            ["approveShortcut", "rejectShortcut"]
        );
        cfg.live_comfort.review_overlay_enabled = false;
        assert!(unavailable(&cfg, &active).is_empty());
    }
}
