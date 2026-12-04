use super::*;
use crate::{
    game_troll::{Actor, Choice, Error, settings::Settings},
    poll::label,
};

/// The choices come from autocomplete, which follows the game in front; any typed value is still
/// parsed against the fixed effect ids and checked when the request runs.
pub(super) fn option(settings: &Settings, input: bool) -> Option<CreateCommandOption> {
    if crate::game_troll::command_effects(settings, input).is_empty() {
        return None;
    }
    let choice =
        super::locales::localized_option(CommandOptionType::String, "choice", "trollChoice")
            .required(true)
            .set_autocomplete(true);
    Some(
        super::locales::localized_option(CommandOptionType::SubCommand, "troll", "trollCommand")
            .add_sub_option(choice),
    )
}

/// Discord shows at most 25 suggestions.
fn suggestions(core: &AppCore, typed: &str, locale: &str) -> Vec<(String, &'static str)> {
    let typed = typed.to_lowercase();
    core.game_troll
        .suggestions()
        .into_iter()
        .map(|(name, id)| {
            if name.is_empty() {
                (label(locale, "trollRoulette").to_owned(), id)
            } else {
                (name, id)
            }
        })
        .filter(|(name, _)| name.to_lowercase().contains(&typed))
        .take(25)
        .collect()
}

/// Suggestions follow the game in front, so only a member who may troll sees them.
fn may_suggest(cfg: &AppConfig, user: u64, channel: &str, roles: Option<&[String]>) -> bool {
    roles.is_some_and(|roles| cfg.game_troll.authorize(channel, roles))
        && !cfg.moderation.blocked_user_ids.contains(&user.to_string())
}

pub(crate) async fn handle_autocomplete(
    core: &Arc<AppCore>,
    http: &Http,
    request: &CommandInteraction,
) {
    let roles = request
        .member
        .as_deref()
        .filter(|_| request.guild_id.is_some() && !request.user.bot)
        .map(|member| {
            member
                .roles
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        });
    let allowed = may_suggest(
        &*core.config.read().await,
        request.user.id.get(),
        &request.channel_id.to_string(),
        roles.as_deref(),
    );
    let typed = request.data.autocomplete().map_or("", |o| o.value);
    let offered = if allowed {
        suggestions(core, typed, &request.locale)
    } else {
        Vec::new()
    };
    let response = offered
        .into_iter()
        .fold(CreateAutocompleteResponse::new(), |r, (name, id)| {
            r.add_string_choice(name, id)
        });
    // Suggestions are a convenience: a lost reply only leaves Discord's list empty.
    let _ = request
        .create_response(http, CreateInteractionResponse::Autocomplete(response))
        .await;
}

fn choice(core: &AppCore, command: &CommandInteraction) -> Option<Choice> {
    let CommandDataOptionValue::SubCommand(args) = &command.data.options.first()?.value else {
        return None;
    };
    if args.len() != 1 || args[0].name != "choice" {
        return None;
    }
    let CommandDataOptionValue::String(token) = &args[0].value else {
        return None;
    };
    // Discord also sends text typed without picking a suggestion: accept an offered name.
    Choice::parse(token).or_else(|| {
        let typed = token.trim().to_lowercase();
        suggestions(core, "", &command.locale)
            .into_iter()
            .find(|(name, _)| name.to_lowercase() == typed)
            .and_then(|(_, id)| Choice::parse(id))
    })
}

pub(crate) async fn handle_command(core: &Arc<AppCore>, http: &Http, command: &CommandInteraction) {
    let received = core.game_troll.received();
    let ack = CreateInteractionResponse::Defer(
        CreateInteractionResponseMessage::new()
            .ephemeral(true)
            .allowed_mentions(CreateAllowedMentions::new()),
    );
    if command.create_response(http, ack).await.is_err() {
        crate::app_log::warn(format_args!(
            "Game Troll actor={} request={} outcome=ack_failed",
            command.user.id,
            choice(core, command).map(Choice::id).unwrap_or("unknown")
        ));
        report_action_result(core, true, "gameTrollResponse", "trollReplyFailed").await;
        return;
    }
    let requested = choice(core, command);
    let result = if command.guild_id.is_some()
        && !command.user.bot
        && let Some(member) = command.member.as_deref()
    {
        let actor = Actor {
            id: command.user.id.get(),
            channel: command.channel_id.to_string(),
            roles: member.roles.iter().map(ToString::to_string).collect(),
            staff: member.permissions.map(|p| staff_member(false, p)),
            identity: AuthorIdentity {
                username: command.user.name.clone(),
                display_avatar_url: command
                    .user
                    .avatar_url()
                    .unwrap_or_else(|| command.user.default_avatar_url()),
            },
        };
        crate::game_troll::trigger(core, actor, requested, received).await
    } else {
        crate::app_log::info(format_args!(
            "Game Troll actor={} request={} outcome=denied",
            command.user.id,
            requested.map(Choice::id).unwrap_or("unknown")
        ));
        Err(Error::Key("trollAccess"))
    };
    let (key, next) = match result {
        Ok(done) => ("trollDone", Some(done.next)),
        Err(Error::Cooldown(until)) => ("trollCooldown", Some(until)),
        Err(Error::Key(key)) => (key, None),
    };
    let text = match next {
        Some(until) => label(&command.locale, key).replace(
            "{time}",
            &format!("<t:{}:R>", core.game_troll.wall_seconds(until)),
        ),
        None => label(&command.locale, key).to_owned(),
    };
    let failed = command
        .edit_response(
            http,
            EditInteractionResponse::new()
                .content(text)
                .allowed_mentions(CreateAllowedMentions::new()),
        )
        .await
        .is_err();
    report_action_result(core, failed, "gameTrollResponse", "trollReplyFailed").await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_troll::settings::{Effect, Kind};

    #[tokio::test]
    async fn suggestions_name_the_default_roulette_and_follow_what_is_typed() {
        let dir = tempfile::tempdir().unwrap();
        let core = AppCore::load(dir.path().join("config.json")).unwrap();
        let mut troll = AppConfig::default().game_troll;
        troll.enabled = true;
        troll.allowed_channel_ids = vec!["100000000000001144".into()];
        troll.allowed_role_ids = vec!["100000000000001133".into()];
        troll.games = vec![crate::game_troll::settings::Game {
            executable: "C:\\Games\\fixture-game.exe".into(),
            ..Default::default()
        }];
        troll.roulette_enabled = true;
        troll.effects = [(Kind::Ink, "Ink on stream"), (Kind::Jump, "Jump")]
            .map(|(kind, name)| Effect {
                kind,
                enabled: true,
                name: name.into(),
                duration_seconds: *kind.seconds().start(),
                cooldown_seconds: 0,
            })
            .into();
        core.update_config(|c| c.game_troll = troll).await.unwrap();
        // No input and no key for Jump: only the screen effect and roulette are offered.
        assert_eq!(
            suggestions(&core, "", "en-US"),
            [
                ("Ink on stream".to_owned(), "ink"),
                (label("en", "trollRoulette").to_owned(), "roulette")
            ]
        );
        assert_eq!(
            suggestions(&core, "INK", "en-US"),
            [("Ink on stream".to_owned(), "ink")]
        );
        // A name typed without picking a suggestion still selects that effect, and only it.
        let typed = |value: &str| -> CommandInteraction {
            serde_json::from_value(serde_json::json!({"id":"71","application_id":"72","guild_id":"59",
              "channel_id":"100000000000001144","token":"fixture","version":1,"locale":"en-US","entitlements":[],
              "attachment_size_limit":1024,"data":{"id":"73","name":"relay","type":1,"options":[{"name":"troll",
              "type":1,"options":[{"name":"choice","type":3,"value":value}]}]}}))
            .unwrap()
        };
        assert_eq!(
            choice(&core, &typed(" ink ON stream ")),
            Some(Choice::Named(Kind::Ink))
        );
        assert_eq!(
            choice(&core, &typed(label("en", "trollRoulette"))),
            Some(Choice::Roulette)
        );
        assert_eq!(choice(&core, &typed("Jump")), None, "not offered: no key");
        assert_eq!(choice(&core, &typed("ink on")), None);

        // Only a member allowed to troll sees the suggestions.
        let mut cfg = core.config.read().await.clone();
        let role = ["100000000000001133".to_owned()];
        let channel = "100000000000001144";
        assert!(may_suggest(&cfg, 5, channel, Some(&role)));
        assert!(!may_suggest(&cfg, 5, channel, None), "not a guild member");
        assert!(!may_suggest(&cfg, 5, "100000000000009999", Some(&role)));
        assert!(!may_suggest(&cfg, 5, channel, Some(&[])));
        cfg.moderation.blocked_user_ids.push("5".into());
        assert!(!may_suggest(&cfg, 5, channel, Some(&role)), "blocked user");
    }

    #[test]
    fn schema_never_lists_choices_and_preserves_a_legacy_custom_command() {
        let mut cfg = AppConfig::default();
        assert!(option(&cfg.game_troll, false).is_none());
        cfg.game_troll.allowed_channel_ids = vec!["100000000000001144".into()];
        cfg.game_troll.allowed_role_ids = vec!["100000000000001133".into()];
        let mut game = crate::game_troll::settings::Game {
            executable: "C:\\Games\\fixture-game.exe".into(),
            ..Default::default()
        };
        game.bindings.insert(Kind::Jump, "Space".into());
        cfg.game_troll.games = vec![game];
        cfg.game_troll.enabled = true;
        cfg.game_troll.roulette_enabled = true;
        assert!(
            option(&cfg.game_troll, false).is_none(),
            "no enabled effect must not produce an unrestricted string option"
        );
        cfg.game_troll.effects = vec![
            Effect {
                kind: Kind::Ink,
                enabled: true,
                name: "Ink on stream".into(),
                duration_seconds: 5,
                cooldown_seconds: 20,
            },
            Effect {
                kind: Kind::Jump,
                enabled: false,
                name: "Private".into(),
                duration_seconds: 1,
                cooldown_seconds: 0,
            },
        ];
        let value = serde_json::to_value(option(&cfg.game_troll, false).unwrap()).unwrap();
        let choice = &value["options"][0];
        assert_eq!(choice["autocomplete"], true);
        assert_eq!(choice["required"], true);
        assert!(choice["choices"].as_array().is_none_or(Vec::is_empty));
        cfg.game_troll.effects[0].enabled = false;
        cfg.game_troll.effects[1].enabled = true;
        assert!(option(&cfg.game_troll, false).is_none());
        assert!(option(&cfg.game_troll, true).is_some());
        cfg.game_troll.enabled = false;
        cfg.custom_commands
            .push(crate::custom_commands::CustomCommandDefinition {
                name: "troll".into(),
                ..Default::default()
            });
        assert!(cfg.validate().is_ok());
        assert!(!crate::game_troll::Runtime::new(&cfg).handles_name());
    }

    #[tokio::test]
    async fn forged_troll_request_gets_an_empty_mentions_private_ack_and_never_acts() {
        use axum::{
            Json, Router,
            http::{Method, StatusCode, Uri},
            response::IntoResponse,
        };
        use serde_json::{Value, json};
        let (seen, mut requests) = tokio::sync::mpsc::unbounded_channel();
        let app =
            Router::new().fallback(move |method: Method, uri: Uri, Json(body): Json<Value>| {
                let seen = seen.clone();
                async move {
                    let ack = uri.path().ends_with("/callback");
                    seen.send((method, ack, body)).unwrap();
                    if ack {
                        StatusCode::NO_CONTENT.into_response()
                    } else {
                        Json(Message::default()).into_response()
                    }
                }
            });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = serenity::http::HttpBuilder::new("offline-troll")
            .application_id(serenity::all::ApplicationId::new(72))
            .proxy(format!("http://{addr}"))
            .ratelimiter_disabled(true)
            .build();
        let dir = tempfile::tempdir().unwrap();
        let core = AppCore::load(dir.path().join("config.json")).unwrap();
        let mut member = serenity::all::Member::default();
        member.user.id = UserId::new(456);
        let command:CommandInteraction=serde_json::from_value(json!({"id":"71","application_id":"72","guild_id":"59","member":member,
          "channel_id":"100000000000001144","token":"fixture","version":1,"locale":"en-US","entitlements":[],"attachment_size_limit":1024,
          "data":{"id":"73","name":"relay","type":1,"options":[{"name":"troll","type":1,"options":[{"name":"choice","type":3,"value":"Alt+F4"}]}]}})).unwrap();
        assert!(choice(&core, &command).is_none());
        handle_command(&core, &http, &command).await;
        let (method, is_callback, body) = requests.try_recv().unwrap();
        assert_eq!(method, Method::POST);
        assert!(is_callback);
        assert_eq!(body["type"], 5);
        assert_eq!(body["data"]["flags"], 64);
        assert_eq!(body["data"]["allowed_mentions"]["parse"], json!([]));
        let (method, is_callback, body) = requests.try_recv().unwrap();
        assert_eq!(method, Method::PATCH);
        assert!(!is_callback);
        assert_eq!(body["content"], label("en", "trollUnavailable"));
        assert_eq!(body["allowed_mentions"]["parse"], json!([]));
        assert!(!core.game_troll.status().busy);
        assert!(!core.game_troll.status().armed);
        server.abort();
    }
}
