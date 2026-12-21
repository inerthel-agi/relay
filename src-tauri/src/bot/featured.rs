use super::*;
use crate::config::LiveComfortSettings;
use crate::model::NotificationEvent;
use serenity::all::{CommandType, InteractionContext, ResolvedTarget};

pub(super) fn name() -> &'static str {
    super::locales::label("en-US", "liveShowOnStream")
}

enum Outcome {
    Accepted,
    Denied,
    Refused,
}

pub(super) fn commands(config: &AppConfig, input_available: bool) -> Vec<CreateCommand> {
    let mut list = vec![relay_command(config, input_available)];
    if config.live_comfort.featured_message_enabled {
        let mut command = CreateCommand::new(name())
            .kind(CommandType::Message)
            .contexts(vec![InteractionContext::Guild]);
        for locale in super::locales::tags() {
            command =
                command.name_localized(locale, super::locales::label(locale, "liveShowOnStream"));
        }
        if config.live_comfort.featured_role_ids.is_empty() {
            command = command.default_member_permissions(Permissions::MANAGE_MESSAGES);
        }
        list.push(command);
    }
    list
}

/// An ignored member acts on nothing shown on stream, whatever their role.
fn authorized(
    settings: &LiveComfortSettings,
    ignored: bool,
    owner: bool,
    permissions: Permissions,
    roles: &[serenity::all::RoleId],
) -> bool {
    settings.featured_message_enabled
        && !ignored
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
    let key = match outcome {
        Outcome::Accepted => "liveFeaturedAccepted",
        Outcome::Denied => "liveFeaturedDenied",
        Outcome::Refused => "liveFeaturedRefused",
    };
    let response = EditInteractionResponse::new()
        .content(super::locales::label(&command.locale, key))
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
    let ignored = |user: UserId| {
        config
            .moderation
            .blocked_user_ids
            .contains(&user.to_string())
    };
    if !authorized(
        &config.live_comfort,
        ignored(command.user.id),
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
        || !source_allowed(&config, original.channel_id)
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
    let id = source.id.to_string();
    // A message already judged keeps its verdict: showing it is the
    // moderator's act, and must not count as a new post by its author.
    if ignored(source.author.id)
        || (core.moderation_verdict(&id).is_none()
            && !moderation_gate(core, &source, &roles, staff, &[lane], &config, false))
    {
        return Ok(Outcome::Refused);
    }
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
        game_troll_receipt: false,
        reply: None,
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

/// Only a message from a channel Relay shows as notifications can go on stream.
fn source_allowed(config: &AppConfig, channel: ChannelId) -> bool {
    config
        .channel_feeds(&channel.to_string())
        .is_some_and(|feeds| feeds.notifications)
}

pub(super) fn allowed_text(config: &AppConfig, original: &str, visible: &str) -> bool {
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
        assert_eq!(commands(&cfg, false).len(), 1);
        cfg.live_comfort.featured_message_enabled = true;
        let cmds = commands(&cfg, false);
        let wire = serde_json::to_value(&cmds[1]).unwrap();
        assert_eq!(wire["type"], 3);
        assert_eq!(wire["contexts"], serde_json::json!([0]));
        assert!(authorized(
            &cfg.live_comfort,
            false,
            true,
            Permissions::empty(),
            &[]
        ));
        assert!(authorized(
            &cfg.live_comfort,
            false,
            false,
            Permissions::MANAGE_MESSAGES,
            &[]
        ));
        cfg.live_comfort.featured_role_ids = vec!["7".into()];
        assert!(!authorized(
            &cfg.live_comfort,
            false,
            false,
            Permissions::MANAGE_MESSAGES,
            &[]
        ));
        assert!(authorized(
            &cfg.live_comfort,
            false,
            false,
            Permissions::empty(),
            &[serenity::all::RoleId::new(7)]
        ));
    }
    #[test]
    fn only_a_message_from_a_relayed_channel_can_go_on_stream() {
        let cfg = AppConfig {
            watched_channel_id: "10".into(),
            extra_relay_channel_ids: vec!["11".into()],
            ..AppConfig::default()
        };
        assert!(source_allowed(&cfg, ChannelId::new(10)));
        assert!(source_allowed(&cfg, ChannelId::new(11)));
        assert!(!source_allowed(&cfg, ChannelId::new(12)));
    }
    #[test]
    fn an_ignored_member_cannot_show_a_message_on_stream() {
        let mut cfg = AppConfig::default();
        cfg.live_comfort.featured_message_enabled = true;
        cfg.live_comfort.featured_role_ids = vec!["7".into()];
        let role = [serenity::all::RoleId::new(7)];
        assert!(authorized(
            &cfg.live_comfort,
            false,
            false,
            Permissions::empty(),
            &role
        ));
        assert!(!authorized(
            &cfg.live_comfort,
            true,
            false,
            Permissions::empty(),
            &role
        ));
        assert!(!authorized(
            &cfg.live_comfort,
            true,
            true,
            Permissions::empty(),
            &[]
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
