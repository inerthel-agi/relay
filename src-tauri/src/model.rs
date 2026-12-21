use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::config::AppConfig;
use crate::privacy::PrivacyClassification;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorIdentity {
    pub username: String,
    pub display_avatar_url: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuildTagIdentity {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badge_url: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    Image,
    Gif,
    Video,
    Audio,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaEvent {
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub display_ticket: Option<u64>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<u64>,
    pub kind: MediaKind,
    pub url: String,
    pub proxy_url: String,
    pub filename: String,
    pub content_type: String,
    #[serde(default)]
    pub artwork_id: Option<String>,
    #[serde(default)]
    pub audio_id: Option<String>,
    #[serde(default)]
    pub cached_media_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub author: AuthorIdentity,
    /// Discord server tag of the author, shown beside the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_tag: Option<GuildTagIdentity>,
    pub timestamp: u64,
    pub message_id: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioPlaybackStatus {
    Playing,
    Paused,
    Idle,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioPlaybackState {
    pub status: AudioPlaybackStatus,
    pub target: String,
    pub media: MediaEvent,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioControlAction {
    Pause,
    Resume,
    Skip,
    Previous,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioControlEvent {
    pub action: AudioControlAction,
    pub media: Option<MediaEvent>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MusicPlaybackMode {
    Preview,
    Full,
    Custom,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicPlaybackEvent {
    pub playback_id: String,
    pub video_id: String,
    pub title: String,
    pub channel_title: String,
    pub thumbnail: String,
    pub duration_seconds: u64,
    pub mode: MusicPlaybackMode,
    pub start_seconds: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_seconds: Option<u64>,
    pub requested_by: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicHistoryEntry {
    pub music: MusicPlaybackEvent,
    pub timestamp: u64,
    #[serde(skip)]
    pub selection: crate::music::MusicSelection,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum HistoryEntry {
    Media(MediaEvent),
    Music(MusicHistoryEntry),
}

impl HistoryEntry {
    pub fn media(&self) -> Option<&MediaEvent> {
        match self {
            Self::Media(media) => Some(media),
            Self::Music(_) => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicStopEvent {
    pub playback_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicEndedEvent {
    pub playback_id: String,
    #[serde(default)]
    pub completed: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingMedia {
    pub id: u64,
    pub media: MediaEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticker: Option<StickerEvent>,
    #[serde(skip)]
    pub sticker_bytes: Option<Arc<Vec<u8>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy_classification: Option<PrivacyClassification>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub privacy_categories: Vec<crate::privacy::PrivacyCategory>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy_reason: Option<String>,
    /// Why moderation held it: "new_account", "raid", "safety_delay"...
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold_reason: Option<String>,
    /// Safety delay: published automatically at this time unless rejected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    pub queued_at: u64,
    /// Advisory AI opinion, asked on demand; it never changes what is published.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_advice: Option<crate::ai::advice::AiAdvice>,
}

/// A notification message held for review instead of being dropped.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingText {
    pub id: u64,
    #[serde(skip)]
    pub(crate) is_reply: bool,
    pub message_id: String,
    pub text: String,
    pub author: AuthorIdentity,
    #[serde(skip)]
    pub guild_tag: Option<GuildTagIdentity>,
    #[serde(skip)]
    pub segments: Vec<VisualSegment>,
    pub timestamp: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    pub queued_at: u64,
    /// Advisory AI opinion for the moderator; it never changes what is published.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_advice: Option<crate::ai::advice::AiAdvice>,
    /// Trusted members and server staff are not sent to the AI.
    #[serde(skip)]
    pub trusted: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StickerEvent {
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub display_ticket: Option<u64>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<u64>,
    pub id: String,
    pub name: String,
    pub format: String,
    pub url: String,
    pub cached_media_id: Option<String>,
    pub author: AuthorIdentity,
    pub timestamp: u64,
    pub message_id: String,
}

impl StickerEvent {
    pub(crate) fn notification_segment(self) -> VisualSegment {
        let url = self
            .cached_media_id
            .map_or(self.url, |id| format!("/media-cache/{id}"));
        VisualSegment {
            kind: "sticker".into(),
            value: self.name,
            url: matches!(self.format.as_str(), "png" | "apng" | "gif").then_some(url),
            animated: matches!(self.format.as_str(), "apng" | "gif"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualSegment {
    pub kind: String,
    pub value: String,
    pub url: Option<String>,
    pub animated: bool,
}

/// An empty preview marks a reply whose original must stay private.
#[derive(Clone, Debug, Default, Serialize)]
pub struct NotificationReply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<AuthorIdentity>,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationEvent {
    #[serde(
        default,
        skip_deserializing,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub(crate) game_troll_receipt: bool,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub reply: Option<NotificationReply>,
    pub id: String,
    pub text: String,
    pub author: AuthorIdentity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guild_tag: Option<GuildTagIdentity>,
    pub timestamp: u64,
    pub segments: Vec<VisualSegment>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePinEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub featured_until_ms: Option<u64>,
    pub pinned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<NotificationEvent>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OutputTestTarget {
    Visual,
    Audio,
    Notification,
    Sticker,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputTestEvent {
    pub target: OutputTestTarget,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification: Option<NotificationEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticker: Option<StickerEvent>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotStatus {
    pub connected: bool,
    #[serde(skip)]
    pub connection_generation: u64,
    pub username: Option<String>,
    pub display_avatar_url: Option<String>,
    pub alerts: Vec<StatusAlert>,
    pub cleanup: crate::channel_cleanup::CleanupStatus,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusAlert {
    pub source: &'static str,
    pub message: String,
    pub at_ms: u64,
}

impl BotStatus {
    pub fn dismiss_session_alert(&mut self) {
        self.set_alert("session", None);
    }

    pub fn alert(&self, source: &str) -> Option<&str> {
        self.alerts
            .iter()
            .find(|alert| alert.source == source)
            .map(|alert| alert.message.as_str())
    }

    pub fn set_alert(&mut self, source: &'static str, message: Option<String>) {
        if self.alert(source) == message.as_deref() {
            return;
        }
        self.alerts.retain(|alert| alert.source != source);
        if let Some(message) = message {
            self.alerts.push(StatusAlert {
                source,
                message,
                at_ms: crate::clock::now_ms(),
            });
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelSummary {
    pub id: String,
    pub name: String,
    pub guild_name: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputConnectionStatus {
    pub obs_clients: usize,
    pub widget_clients: usize,
    pub preview_clients: usize,
    pub last_connected_at: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputStatuses {
    pub reaction: OutputConnectionStatus,
    pub visual: OutputConnectionStatus,
    pub audio: OutputConnectionStatus,
    pub notification: OutputConnectionStatus,
    pub sticker: OutputConnectionStatus,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub connected: bool,
    pub overlay_clients: usize,
    pub legacy_obs_clients: usize,
    pub outputs: OutputStatuses,
    pub error: Option<String>,
}

/// Panel designs; outputs mirror the active one when their style is "auto".
pub const INTERFACE_DESIGNS: [&str; 15] = [
    "graphite",
    "paper",
    "neo-brutalism",
    "gridline",
    "lumen",
    "signal",
    "midnight",
    "ember",
    "dawn",
    "cloud",
    "titanium",
    "aether",
    "orbital",
    "oled",
    "afterglow",
];
/// Styles available on stream without changing the panel design.
pub const OUTPUT_ONLY_STYLES: &[&str] = &["subtitle", "vice-city"];

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct InterfacePreferences {
    pub language: String,
    pub theme: String,
    pub accent_rgb: [u8; 3],
    pub font_scale: u8,
    pub design: String,
    /// "auto" follows `design`; otherwise a design or an output-only style.
    pub output_style: String,
    /// "auto" follows `theme` except for the light Vice City bubble.
    pub output_background: String,
}

impl Default for InterfacePreferences {
    fn default() -> Self {
        Self {
            language: "en".into(),
            theme: "dark".into(),
            accent_rgb: [88, 185, 137],
            font_scale: 100,
            design: "graphite".into(),
            output_style: "auto".into(),
            output_background: "auto".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum RelayEvent {
    MusicHistory(MusicHistoryEntry),
    Reaction(Option<crate::reactions::ReactionPlayback>),
    MessagePin(MessagePinEvent),
    Poll(Option<crate::poll::Snapshot>),
    Media(MediaEvent),
    MediaExpired(u64),
    AudioPlayback(AudioPlaybackState),
    AudioControl(AudioControlEvent),
    MusicPlay(MusicPlaybackEvent),
    MusicStop(MusicStopEvent),
    /// Nothing left in the music queue; overlays may resume media.
    MusicIdle,
    Sticker(StickerEvent),
    Notification(NotificationEvent),
    TestOutput(Box<OutputTestEvent>),
    Config(Box<AppConfig>),
    Clear,
    Skip,
    Appearance(InterfacePreferences),
    /// Panic button state; outputs ignore it, the panel and tray show it.
    OutputsPaused(bool),
    /// A Game Troll screen effect, mirrored on OBS: a game capture never shows Relay's popup.
    GameEffect(GameEffectEvent),
    /// Ends the mirrored Game Troll effect with this id.
    GameEffectEnd(u64),
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameEffectEvent {
    pub id: u64,
    pub kind: &'static str,
    pub seconds: u8,
    /// Fixed localized words for the alert and the countdown (with `{seconds}`).
    pub text: &'static str,
    /// Discord emoji images for the emoji rain; empty draws the standard emojis.
    pub emojis: Vec<String>,
}
