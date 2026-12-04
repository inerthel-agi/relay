use super::*;
use crate::{
    game_troll::{Actor, Choice, Error, settings::Settings},
    poll::label,
};

pub(super) fn option(settings: &Settings) -> Option<CreateCommandOption> {
    option_for(settings, crate::game_troll::platform::INPUT_AVAILABLE)
}

fn option_for(settings: &Settings, input: bool) -> Option<CreateCommandOption> {
    let effects = crate::game_troll::command_effects(settings, input);
    if effects.is_empty() {
        return None;
    }
    let mut choice =
        super::locales::localized_option(CommandOptionType::String, "choice", "trollChoice")
            .required(true);
    for effect in effects {
        choice = choice.add_string_choice(&effect.name, effect.kind.id());
    }
    if settings.roulette_enabled {
        if settings.roulette_name.is_empty() {
            choice = choice.add_string_choice_localized(
                label("en", "trollRoulette"),
                "roulette",
                super::locales::tags().map(|locale| (locale, label(locale, "trollRoulette"))),
            );
        } else {
            choice = choice.add_string_choice(&settings.roulette_name, "roulette");
        }
    }
    Some(
        super::locales::localized_option(CommandOptionType::SubCommand, "troll", "trollCommand")
            .add_sub_option(choice),
    )
}

fn choice(command: &CommandInteraction) -> Option<Choice> {
    let CommandDataOptionValue::SubCommand(args) = &command.data.options.first()?.value else {
        return None;
    };
    if args.len() != 1 || args[0].name != "choice" {
        return None;
    }
    let CommandDataOptionValue::String(token) = &args[0].value else {
        return None;
    };
    Choice::parse(token)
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
            choice(command).map(Choice::id).unwrap_or("unknown")
        ));
        report_action_result(core, true, "gameTrollResponse", "trollReplyFailed").await;
        return;
    }
    let requested = choice(command);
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

    #[test]
    fn schema_never_allows_free_text_or_an_unnamed_close_and_preserves_a_legacy_custom_command() {
        let mut cfg = AppConfig::default();
        assert!(option(&cfg.game_troll).is_none());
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
            option(&cfg.game_troll).is_none(),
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
        cfg.game_troll.roulette_name = "Wheel of surprises".into();
        let value = serde_json::to_value(option(&cfg.game_troll).unwrap()).unwrap();
        let choices = value["options"][0]["choices"].as_array().unwrap();
        assert_eq!(choices.len(), 2);
        assert_eq!(
            (choices[0]["name"].as_str(), choices[0]["value"].as_str()),
            (Some("Ink on stream"), Some("ink"))
        );
        assert_eq!(
            (choices[1]["name"].as_str(), choices[1]["value"].as_str()),
            (Some("Wheel of surprises"), Some("roulette"))
        );
        cfg.game_troll.roulette_enabled = false;
        assert_eq!(serde_json::to_value(option(&cfg.game_troll).unwrap()).unwrap()["options"][0]["choices"].as_array().unwrap().len(),1);
        cfg.game_troll.effects[0].enabled = false;
        cfg.game_troll.effects[1].enabled = true;
        cfg.game_troll.roulette_enabled = true;
        assert!(option_for(&cfg.game_troll, false).is_none());
        let available = serde_json::to_value(option_for(&cfg.game_troll, true).unwrap()).unwrap();
        assert_eq!(available["options"][0]["choices"][0]["value"], "jump");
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
        assert!(choice(&command).is_none());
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
