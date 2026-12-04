use std::collections::{BTreeMap, HashSet};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Forward,
    Back,
    StrafeLeft,
    StrafeRight,
    Jump,
    Dance,
    SurprisePause,
    WeaponSwap,
    DropItem,
    ExitVehicle,
    Shake,
    Look,
    UTurn,
    Spin,
    Wheel,
    Ink,
    EmojiRain,
    FakeAlert,
}

impl Kind {
    pub const ALL: [Self; 18] = [
        Self::Forward,
        Self::Back,
        Self::StrafeLeft,
        Self::StrafeRight,
        Self::Jump,
        Self::Dance,
        Self::SurprisePause,
        Self::WeaponSwap,
        Self::DropItem,
        Self::ExitVehicle,
        Self::Shake,
        Self::Look,
        Self::UTurn,
        Self::Spin,
        Self::Wheel,
        Self::Ink,
        Self::EmojiRain,
        Self::FakeAlert,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Forward => "forward",
            Self::Back => "back",
            Self::StrafeLeft => "strafeLeft",
            Self::StrafeRight => "strafeRight",
            Self::Jump => "jump",
            Self::Dance => "dance",
            Self::SurprisePause => "surprisePause",
            Self::WeaponSwap => "weaponSwap",
            Self::DropItem => "dropItem",
            Self::ExitVehicle => "exitVehicle",
            Self::Shake => "shake",
            Self::Look => "look",
            Self::UTurn => "uTurn",
            Self::Spin => "spin",
            Self::Wheel => "wheel",
            Self::Ink => "ink",
            Self::EmojiRain => "emojiRain",
            Self::FakeAlert => "fakeAlert",
        }
    }

    pub fn uses_key(self) -> bool {
        matches!(
            self,
            Self::Forward
                | Self::Back
                | Self::StrafeLeft
                | Self::StrafeRight
                | Self::Jump
                | Self::Dance
                | Self::SurprisePause
                | Self::DropItem
                | Self::ExitVehicle
        )
    }

    pub fn is_visual(self) -> bool {
        matches!(self, Self::Ink | Self::EmojiRain | Self::FakeAlert)
    }
}

pub fn allowed_key(key: &str) -> bool {
    matches!(
        key,
        "ArrowUp"
            | "ArrowDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "Space"
            | "Shift"
            | "Control"
            | "Tab"
            | "Escape"
    ) || (key.len() == 1
        && (key.as_bytes()[0].is_ascii_uppercase() || key.as_bytes()[0].is_ascii_digit()))
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Game {
    pub executable: String,
    pub bindings: BTreeMap<Kind, String>,
    pub weapon_digits: Vec<u8>,
    pub turn_distance: i32,
    pub look_distance: i32,
}

impl Game {
    fn validate(&self) -> Result<()> {
        if !valid_saved_path(&self.executable) {
            bail!("trollInvalidGame");
        }
        if self
            .bindings
            .iter()
            .any(|(kind, key)| !kind.uses_key() || !allowed_key(key))
        {
            bail!("trollInvalidKey");
        }
        let mut digits = HashSet::new();
        if self
            .weapon_digits
            .iter()
            .any(|n| *n > 9 || !digits.insert(*n))
        {
            bail!("trollInvalidDigits");
        }
        if !(-2000..=2000).contains(&self.turn_distance)
            || !(-2000..=2000).contains(&self.look_distance)
        {
            bail!("trollInvalidDistance");
        }
        Ok(())
    }
}

fn saved_path_key(path: &str) -> String {
    let path = path.replace('/', "\\");
    path.strip_prefix("\\\\?\\").unwrap_or(&path).to_lowercase()
}

fn valid_saved_path(path: &str) -> bool {
    if path.encode_utf16().count() > 32767 || path.chars().any(char::is_control) {
        return false;
    }
    let path = saved_path_key(path);
    let bytes = path.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || !path.ends_with(".exe")
    {
        return false;
    }
    path[3..].split('\\').all(|part| {
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part.contains(['<', '>', '"', '|', ':', '*', '?'])
    })
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Effect {
    pub kind: Kind,
    pub enabled: bool,
    pub name: String,
    pub duration_seconds: u8,
    pub cooldown_seconds: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Settings {
    pub enabled: bool,
    pub live_only: bool,
    pub allowed_channel_ids: Vec<String>,
    pub allowed_role_ids: Vec<String>,
    pub global_cooldown_seconds: u32,
    pub member_cooldown_seconds: u32,
    pub roulette_enabled: bool,
    pub roulette_name: String,
    pub roulette_global_cooldown_seconds: u32,
    pub roulette_member_cooldown_seconds: u32,
    pub roulette_close_percent: f64,
    pub games: Vec<Game>,
    pub effects: Vec<Effect>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            live_only: false,
            allowed_channel_ids: Vec::new(),
            allowed_role_ids: Vec::new(),
            global_cooldown_seconds: 10,
            member_cooldown_seconds: 30,
            roulette_enabled: false,
            roulette_name: String::new(),
            roulette_global_cooldown_seconds: 60,
            roulette_member_cooldown_seconds: 120,
            roulette_close_percent: 1.0,
            games: Vec::new(),
            effects: Vec::new(),
        }
    }
}

fn valid_name(name: &str) -> bool {
    name == name.trim() && name.encode_utf16().count() <= 80 && !name.chars().any(char::is_control)
}

impl Settings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub fn authorize(&self, channel: &str, roles: &[String]) -> bool {
        self.enabled
            && self.allowed_channel_ids.iter().any(|id| id == channel)
            && roles
                .iter()
                .any(|role| self.allowed_role_ids.contains(role))
    }

    pub fn validate(&self) -> Result<()> {
        if !valid_name(&self.roulette_name)
            || !(0.0..=1.0).contains(&self.roulette_close_percent)
            || [
                self.global_cooldown_seconds,
                self.member_cooldown_seconds,
                self.roulette_global_cooldown_seconds,
                self.roulette_member_cooldown_seconds,
            ]
            .iter()
            .any(|seconds| *seconds > 86400)
        {
            bail!("trollInvalidSettings");
        }
        for ids in [&self.allowed_channel_ids, &self.allowed_role_ids] {
            let mut used = HashSet::new();
            if ids.len() > 100
                || ids.iter().any(|id| {
                    crate::config::validate_snowflake_id(id, "access").is_err() || !used.insert(id)
                })
            {
                bail!("trollInvalidAccess");
            }
        }
        let mut paths = HashSet::new();
        for game in &self.games {
            game.validate()?;
            if !paths.insert(saved_path_key(&game.executable)) {
                bail!("trollInvalidGame");
            }
        }
        let mut kinds = HashSet::new();
        let mut labels = HashSet::new();
        if self.roulette_enabled {
            labels.insert(if self.roulette_name.is_empty() {
                "roulette".into()
            } else {
                self.roulette_name.to_lowercase()
            });
        }
        for effect in &self.effects {
            if !kinds.insert(effect.kind)
                || !valid_name(&effect.name)
                || !(1..=5).contains(&effect.duration_seconds)
                || effect.cooldown_seconds > 86400
                || (effect.enabled
                    && (effect.name.is_empty() || !labels.insert(effect.name.to_lowercase())))
            {
                bail!("trollInvalidEffect");
            }
        }
        Ok(())
    }

    fn command_signature(&self, input_available: bool) -> Vec<(&str, &str)> {
        let mut choices: Vec<_> = super::command_effects(self, input_available)
            .into_iter()
            .map(|effect| (effect.kind.id(), effect.name.as_str()))
            .collect();
        if self.roulette_enabled && !choices.is_empty() {
            choices.push(("roulette", self.roulette_name.as_str()));
        }
        choices
    }

    pub(crate) fn omits_input_choices(&self, input_available: bool) -> bool {
        !input_available
            && super::command_effects(self, true)
                .iter()
                .any(|e| !e.kind.is_visual())
    }

    pub fn changes_command(&self, other: &Self, input_available: bool) -> bool {
        self.command_signature(input_available) != other.command_signature(input_available)
            || (!input_available && self.command_signature(true) != other.command_signature(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_and_keys_are_closed_sets() {
        for kind in Kind::ALL {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.id());
        }
        for id in ["roulette", "altF4", "mouseClick", "shell", "custom"] {
            assert!(serde_json::from_value::<Kind>(serde_json::json!(id)).is_err());
        }
        for key in [
            "A",
            "9",
            "Shift",
            "Space",
            "Control",
            "Tab",
            "Escape",
            "ArrowRight",
        ] {
            assert!(allowed_key(key));
        }
        for key in [
            "Alt",
            "F4",
            "Alt+Tab",
            "Control+X",
            "Win",
            "KeyA",
            "leftClick",
            "é",
            "a",
            "",
        ] {
            assert!(!allowed_key(key));
        }
    }

    #[test]
    fn saved_game_paths_are_structural_and_game_bindings_cannot_be_chords() {
        for s in [r"C:\Games\Example.exe", r"\\?\D:\Game Folder\Example.EXE"] {
            assert!(valid_saved_path(s));
        }
        for s in [
            "game.exe",
            r"C:game.exe",
            r"\\server\share\game.exe",
            r"C:\Games\..\x.exe",
            r"C:\game:other.exe",
            r"C:\game.lnk",
        ] {
            assert!(!valid_saved_path(s));
        }
        let mut game = Game {
            executable: r"C:\Games\Example.exe".into(),
            ..Default::default()
        };
        game.bindings.insert(Kind::Jump, "Space".into());
        game.validate().unwrap();
        game.bindings.insert(Kind::Jump, "Alt+F4".into());
        assert!(game.validate().is_err());
        game.bindings.clear();
        game.weapon_digits = vec![2, 2];
        assert!(game.validate().is_err());
        game.weapon_digits = vec![1, 10];
        assert!(game.validate().is_err());
        game.weapon_digits = vec![0, 9];
        game.look_distance = -2001;
        assert!(game.validate().is_err());
        game.look_distance = -2000;
        game.validate().unwrap();
    }
    #[test]
    fn every_permission_needs_both_lists_and_enabled_settings() {
        let mut settings = Settings::default();
        settings.allowed_role_ids.push("234567890123456789".into());
        settings
            .allowed_channel_ids
            .push("345678901234567890".into());
        let roles = settings.allowed_role_ids.clone();
        let channel = settings.allowed_channel_ids[0].clone();
        assert!(!settings.authorize(&channel, &roles));
        settings.enabled = true;
        assert!(settings.authorize(&channel, &roles));
        assert!(!settings.authorize("456789012345678901", &roles));
        assert!(!settings.authorize(&channel, &[]));
        settings.allowed_role_ids.push("bad ID".into());
        assert_eq!(
            settings.validate().unwrap_err().to_string(),
            "trollInvalidAccess"
        );
    }

    #[test]
    fn roulette_cannot_be_a_named_effect_and_invalid_owner_limits_are_rejected() {
        let mut settings = Settings::default();
        for pct in [0.0, 0.125, 1.0] {
            settings.roulette_close_percent = pct;
            settings.validate().unwrap();
        }
        for pct in [-0.001, 1.0001, f64::NAN, f64::INFINITY] {
            settings.roulette_close_percent = pct;
            assert!(settings.validate().is_err());
        }
        settings.roulette_close_percent = 1.0;
        settings.effects = vec![Effect {
            kind: Kind::Ink,
            name: "Ink".into(),
            enabled: true,
            duration_seconds: 5,
            cooldown_seconds: 86400,
        }];
        settings.validate().unwrap();
        settings.effects[0].duration_seconds = 6;
        assert!(settings.validate().is_err());
        settings.effects[0].duration_seconds = 1;
        settings.effects[0].cooldown_seconds = 86401;
        assert!(settings.validate().is_err());
        settings.effects[0].cooldown_seconds = 0;
        settings.roulette_enabled = true;
        settings.roulette_name = "Ink".into();
        assert!(settings.validate().is_err());
        settings.roulette_name = "Spin a wheel".into();
        settings.validate().unwrap();
        let duplicate = settings.effects[0].clone();
        settings.effects.push(duplicate);
        assert!(settings.validate().is_err());
    }
    #[test]
    fn registration_depends_on_actual_available_choices_and_custom_labels() {
        let mut settings = Settings {
            enabled: true,
            allowed_channel_ids: vec!["345678901234567890".into()],
            allowed_role_ids: vec!["234567890123456789".into()],
            roulette_enabled: true,
            ..Default::default()
        };
        settings.effects = vec![Effect {
            kind: Kind::Jump,
            enabled: true,
            name: "Owner jump".into(),
            duration_seconds: 1,
            cooldown_seconds: 10,
        }];
        let mut game = Game {
            executable: r"C:\Games\Fixture.exe".into(),
            ..Default::default()
        };
        settings.games.push(game.clone());
        let without_binding = settings.clone();
        assert!(settings.command_signature(true).is_empty());
        game.bindings.insert(Kind::Jump, "Space".into());
        settings.games[0] = game;
        assert!(settings.changes_command(&without_binding, false));
        assert!(settings.changes_command(&without_binding, true));
        assert!(settings.omits_input_choices(false));
        assert!(!settings.omits_input_choices(true));
        assert!(!without_binding.omits_input_choices(false));
        assert!(settings.command_signature(false).is_empty());
        assert_eq!(
            settings.command_signature(true),
            vec![("jump", "Owner jump"), ("roulette", "")]
        );
        settings.effects.push(Effect {
            kind: Kind::Ink,
            enabled: true,
            name: "Ink".into(),
            duration_seconds: 5,
            cooldown_seconds: 0,
        });
        assert_eq!(
            settings.command_signature(false),
            vec![("ink", "Ink"), ("roulette", "")]
        );
    }
}
