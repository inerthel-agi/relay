use super::*;
use crate::config::LiveComfortSettings;
use crate::model::NotificationEvent;
use serenity::all::{CommandType, InteractionContext, ResolvedTarget};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Labels {
    live_show_on_stream: String,
    live_featured_accepted: String,
    live_featured_denied: String,
    live_featured_refused: String,
}

#[expect(
    clippy::expect_used,
    reason = "bundled locale data is validated in interface and command tests"
)]
static LABELS: std::sync::LazyLock<std::collections::BTreeMap<String, Labels>> =
    std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/featured-locales.json"
        )))
        .expect("bundled featured-message locales")
    });

pub(super) fn name() -> &'static str {
    &LABELS["en-US"].live_show_on_stream
}

enum Outcome {
    Accepted,
    Denied,
    Refused,
}

pub(super) fn commands(config: &AppConfig) -> Vec<CreateCommand> {
    let mut list = vec![relay_command(config)];
    if config.live_comfort.featured_message_enabled {
        let mut command = CreateCommand::new(name())
            .kind(CommandType::Message)
            .contexts(vec![InteractionContext::Guild]);
        for (locale, labels) in LABELS.iter() {
            command = command.name_localized(locale.as_str(), &labels.live_show_on_stream);
        }
        if config.live_comfort.featured_role_ids.is_empty() {
            command = command.default_member_permissions(Permissions::MANAGE_MESSAGES);
        }
        list.push(command);
    }
    list
}

fn authorized(
    settings: &LiveComfortSettings,
    owner: bool,
    permissions: Permissions,
    roles: &[serenity::all::RoleId],
) -> bool {
    settings.featured_message_enabled
        && (owner
            || if settings.featured_role_ids.is_empty() {
                permissions.intersects(Permissions::ADMINISTRATOR | Permissions::MANAGE_MESSAGES)
            } else {
                roles
                    .iter()
                    .any(|id| settings.featured_role_ids.contains(&id.to_string()))
            })
}

pub(super) async fn handle(core: &Arc<AppCore>, ctx: &Context, command: &CommandInteraction) {
    let defer =
        CreateInteractionResponse::Defer(CreateInteractionResponseMessage::new().ephemeral(true));
    if command.create_response(&ctx.http, defer).await.is_err() {
        report_action_result(core, true, "featuredMessage", "liveFeatureReplyFailed").await;
        return;
    }
    let outcome = select(core, ctx, command).await.unwrap_or(Outcome::Refused);
    let lang = command.locale.split('-').next();
    let labels = LABELS
        .iter()
        .find(|(code, _)| code.split('-').next() == lang)
        .map_or(&LABELS["en-US"], |(_, labels)| labels);
    let response = EditInteractionResponse::new()
        .content(match outcome {
            Outcome::Accepted => &labels.live_featured_accepted,
            Outcome::Denied => &labels.live_featured_denied,
            Outcome::Refused => &labels.live_featured_refused,
        })
        .allowed_mentions(CreateAllowedMentions::new());
    let failed = command.edit_response(&ctx.http, response).await.is_err();
    report_action_result(core, failed, "featuredMessage", "liveFeatureReplyFailed").await;
}

async fn select(
    core: &Arc<AppCore>,
    ctx: &Context,
    command: &CommandInteraction,
) -> Result<Outcome> {
    let config = core.config.read().await.clone();
    let (Some(guild), Some(member)) = (command.guild_id, command.member.as_deref()) else {
        return Ok(Outcome::Denied);
    };
    if !config.live_comfort.featured_message_enabled {
        return Ok(Outcome::Denied);
    }
    let cached_owner = ctx.cache.guild(guild).map(|g| g.owner_id);
    let owner_id = match cached_owner {
        Some(id) => id,
        None => guild.to_partial_guild(&ctx.http).await?.owner_id,
    };
    let owner = owner_id == command.user.id;
    if !authorized(
        &config.live_comfort,
        owner,
        member.permissions.unwrap_or_default(),
        &member.roles,
    ) || config.relay_channel_conflict()
    {
        return Ok(Outcome::Denied);
    }
    let watched = config
        .watched_channel_id
        .parse::<u64>()
        .ok()
        .filter(|id| *id != 0)
        .context("missing Relay channel")?;
    channel_in_guild(&ctx.http, ChannelId::new(watched), guild).await?;
    let Some(ResolvedTarget::Message(original)) = command.data.target() else {
        return Ok(Outcome::Refused);
    };
    if original.channel_id != command.channel_id
        || original.guild_id.is_some_and(|id| id != guild)
        || original.author.bot
    {
        return Ok(Outcome::Refused);
    }
    let mut source = original.clone();
    source.guild_id = Some(guild);
    if source.member.is_none() {
        let author = guild.member(&ctx.http, source.author.id).await?;
        source.member = Some(Box::new(author.into()));
    }
    let roles = message_role_ids(&source);
    let staff = is_server_staff(&ctx.cache, &source);
    let lane = crate::moderation::Lane::Notifications;
    if !moderation_gate(core, &source, &roles, staff, &[lane], &config, false) {
        return Ok(Outcome::Refused);
    }
    let id = source.id.to_string();
    let verdict = core.moderation_verdict(&id);
    if verdict
        .as_ref()
        .is_none_or(|v| v.rejected || v.hold.is_some())
        || core
            .pending_media
            .read()
            .await
            .iter()
            .any(|item| item.media.message_id == id)
        || core
            .pending_texts
            .read()
            .await
            .iter()
            .any(|item| item.message_id == id)
    {
        return Ok(Outcome::Refused);
    }
    let Some(text) = notification_text(&source) else {
        return Ok(Outcome::Refused);
    };
    let visible = with_mention_names(&text, &source.mentions, &config);
    if !allowed_text(&config, &source.content, &visible)
        || core
            .notification_watch(&config, &visible, verdict.as_ref())
            .await
            .is_some()
        || *core.config.read().await != config
    {
        return Ok(Outcome::Refused);
    }
    let Some(text) = prepare_notification_text(&visible, config.notification_character_limit)
    else {
        return Ok(Outcome::Refused);
    };
    let event = NotificationEvent {
        id,
        text: text.clone(),
        author: message_author(&source, &config),
        guild_tag: None,
        timestamp: message_timestamp(&source),
        segments: plain_text_segments(text),
    };
    Ok(if core.feature_approved(event).await.is_ok() {
        Outcome::Accepted
    } else {
        Outcome::Refused
    })
}

fn allowed_text(config: &AppConfig, original: &str, visible: &str) -> bool {
    let config =
        crate::moderation::scope_config(config.clone(), crate::moderation::Lane::Notifications);
    [original, visible].into_iter().all(|text| {
        let report = crate::state::classify_notification_privacy(text, &[], &config);
        matches!(
            privacy::action_for(&report, &config),
            privacy::PrivacyAction::Allow
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_command_and_role_policy_are_opt_in_and_guild_only() {
        let mut cfg = AppConfig::default();
        assert_eq!(commands(&cfg).len(), 1);
        cfg.live_comfort.featured_message_enabled = true;
        let cmds = commands(&cfg);
        let wire = serde_json::to_value(&cmds[1]).unwrap();
        assert_eq!(wire["type"], 3);
        assert_eq!(wire["contexts"], serde_json::json!([0]));
        assert!(authorized(
            &cfg.live_comfort,
            true,
            Permissions::empty(),
            &[]
        ));
        assert!(authorized(
            &cfg.live_comfort,
            false,
            Permissions::MANAGE_MESSAGES,
            &[]
        ));
        cfg.live_comfort.featured_role_ids = vec!["7".into()];
        assert!(!authorized(
            &cfg.live_comfort,
            false,
            Permissions::MANAGE_MESSAGES,
            &[]
        ));
        assert!(authorized(
            &cfg.live_comfort,
            false,
            Permissions::empty(),
            &[serenity::all::RoleId::new(7)]
        ));
    }
    #[test]
    fn featured_text_checks_original_and_rendered_mentions_before_truncation() {
        let cfg = AppConfig {
            privacy_scan_enabled: true,
            privacy_concepts: vec![privacy::ForbiddenConcept {
                canonical: "PRIVATE-FIXTURE".into(),
                aliases: vec![],
                regexes: vec![],
            }],
            ..AppConfig::default()
        };
        assert!(allowed_text(&cfg, "ordinary", "ordinary"));
        assert!(!allowed_text(&cfg, "PRIVATE-FIXTURE", "short"));
        assert!(!allowed_text(&cfg, "<@123>", "PRIVATE-FIXTURE"));
        assert!(!allowed_text(&cfg, "contact card", "4242 4242 4242 4242"));
    }
}
