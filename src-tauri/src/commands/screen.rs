use crate::{
    config::{AppConfig, ScreenSettings},
    state::AppCore,
};
use serde::Deserialize;
use std::sync::Arc;
use tauri::State;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ScreenPatch {
    up_next_enabled: Option<bool>,
    poll_enabled: Option<bool>,
    notification_widget_max_height: Option<u16>,
    obs_card_max_height: Option<u16>,
    check_trusted_images: Option<bool>,
    trace_accepted_images: Option<bool>,
    legacy_warnings_enabled: Option<bool>,
}

impl ScreenPatch {
    fn apply(&self, screen: &mut ScreenSettings) {
        if let Some(value) = self.up_next_enabled {
            screen.up_next_enabled = value;
        }
        if let Some(value) = self.poll_enabled {
            screen.poll_enabled = value;
        }
        if let Some(value) = self.notification_widget_max_height {
            screen.notification_widget_max_height = value;
        }
        if let Some(value) = self.obs_card_max_height {
            screen.obs_card_max_height = value;
        }
        if let Some(value) = self.check_trusted_images {
            screen.check_trusted_images = value;
        }
        if let Some(value) = self.trace_accepted_images {
            screen.trace_accepted_images = value;
        }
        if let Some(value) = self.legacy_warnings_enabled {
            screen.legacy_warnings_enabled = value;
        }
    }
}

#[tauri::command]
pub async fn save_screen_settings(
    core: State<'_, Arc<AppCore>>,
    settings: ScreenPatch,
) -> Result<AppConfig, String> {
    let _sync = core.custom_command_sync.lock().await;
    let previous = core.config.read().await.clone();
    let mut candidate = previous.clone();
    settings.apply(&mut candidate.screen);
    candidate.validate().map_err(super::display_error)?;
    let online = candidate.screen.poll_enabled != previous.screen.poll_enabled
        && core.bot_status.read().await.connected;
    if online {
        super::sync_relay_command_schema(&core, &candidate)
            .await
            .map_err(|_| "errDiscordSync")?;
    }
    match core
        .update_config(|cfg| settings.apply(&mut cfg.screen))
        .await
    {
        Ok(config) => Ok(config),
        Err(error) => {
            if online {
                let _ = super::sync_relay_command_schema(&core, &previous).await;
            }
            Err(error.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screen_patches_preserve_sibling_settings_and_validate_limits() {
        let mut cfg = AppConfig::default();
        for update in [
            serde_json::json!({"obsCardMaxHeight":16384, "upNextEnabled":true}),
            serde_json::json!({"notificationWidgetMaxHeight":120}),
        ] {
            serde_json::from_value::<ScreenPatch>(update)
                .unwrap()
                .apply(&mut cfg.screen);
            cfg.validate().unwrap();
        }
        assert_eq!(cfg.screen.obs_card_max_height, 16384);
        assert!(cfg.screen.up_next_enabled);
        assert_eq!(cfg.screen.notification_widget_max_height, 120);
        assert!(!cfg.screen.poll_enabled);
        let invalid =
            serde_json::from_value::<ScreenPatch>(serde_json::json!({"obsCardMaxHeight":16385}))
                .unwrap();
        invalid.apply(&mut cfg.screen);
        assert_eq!(
            cfg.validate().unwrap_err().to_string(),
            "screenHeightInvalid"
        );
        assert!(
            serde_json::from_value::<ScreenPatch>(serde_json::json!({"obsCardMaxHeight":-1}))
                .is_err()
        );
        for height in [1, 89] {
            cfg.screen.obs_card_max_height = 0;
            cfg.screen.notification_widget_max_height = height;
            assert_eq!(
                cfg.validate().unwrap_err().to_string(),
                "screenHeightInvalid"
            );
        }
        cfg.screen.notification_widget_max_height = 90;
        cfg.validate().unwrap();
        cfg.screen.notification_widget_max_height = 16384;
        cfg.validate().unwrap();
    }
}
