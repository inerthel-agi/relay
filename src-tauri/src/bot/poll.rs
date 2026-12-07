use super::locales::localized_option;
use super::*;
use crate::{
    moderation::MessageVerdict,
    poll::{Draft, MAX_SECONDS, Snapshot, WINNER_MS, label},
};
use serenity::all::{CreateEmbed, Nonce};
use std::time::Duration;

pub(super) const VOTE_PREFIX: &str = "relay:poll:";

pub(super) fn option() -> CreateCommandOption {
    let answer = |n, required| {
        localized_option(
            CommandOptionType::String,
            &format!("answer{n}"),
            "pollAnswer",
        )
        .min_length(1)
        .max_length(80)
        .required(required)
    };
    localized_option(CommandOptionType::SubCommand, "poll", "pollStart")
        .add_sub_option(
            localized_option(CommandOptionType::String, "question", "pollQuestion")
                .min_length(1)
                .max_length(256)
                .required(true),
        )
        .add_sub_option(answer(1, true))
        .add_sub_option(answer(2, true))
        .add_sub_option(
            localized_option(CommandOptionType::Integer, "duration", "pollDuration")
                .min_int_value(1)
                .max_int_value(u64::from(MAX_SECONDS))
                .required(true),
        )
        .add_sub_option(answer(3, false))
        .add_sub_option(answer(4, false))
}

fn draft_from(command: &CommandInteraction) -> Result<Draft, &'static str> {
    let Some(CommandDataOptionValue::SubCommand(args)) =
        command.data.options.first().map(|o| &o.value)
    else {
        return Err("pollInvalid");
    };
    let text = |name: &str| {
        args.iter().find_map(|arg| match &arg.value {
            CommandDataOptionValue::String(value) if arg.name == name => Some(value.clone()),
            _ => None,
        })
    };
    let question = text("question").ok_or("pollInvalid")?;
    let mut answers = vec![
        text("answer1").ok_or("pollInvalid")?,
        text("answer2").ok_or("pollInvalid")?,
    ];
    answers.extend((3..=4).filter_map(|n| text(&format!("answer{n}"))));
    let seconds = args
        .iter()
        .find_map(|arg| match arg.value {
            CommandDataOptionValue::Integer(value) if arg.name == "duration" => {
                u32::try_from(value).ok()
            }
            _ => None,
        })
        .ok_or("pollInvalid")?;
    Draft::new(question, answers, seconds)
}

fn acknowledge() -> CreateInteractionResponse {
    CreateInteractionResponse::Defer(
        CreateInteractionResponseMessage::new()
            .ephemeral(true)
            .allowed_mentions(CreateAllowedMentions::new()),
    )
}
fn reply(lang: &str, key: &'static str) -> EditInteractionResponse {
    EditInteractionResponse::new()
        .content(label(lang, key))
        .allowed_mentions(CreateAllowedMentions::new())
}

pub(super) async fn handle_command(
    core: &Arc<AppCore>,
    http: &Arc<Http>,
    command: &CommandInteraction,
) {
    if command.create_response(http, acknowledge()).await.is_err() {
        report_action_result(core, true, "pollResponse", "pollUnavailable").await;
        return;
    }
    // Any member may start a poll; staff and trusted members skip the AI watch's member checks.
    let key = if let Some(guild) = command.guild_id
        && !command.user.bot
        && let Some(member) = command.member.as_deref()
    {
        let trusted = {
            let cfg = core.config.read().await;
            member.permissions.is_some_and(|p| staff_member(false, p))
                || cfg
                    .moderation
                    .trusted_user_ids
                    .contains(&command.user.id.to_string())
                || member
                    .roles
                    .iter()
                    .any(|r| cfg.moderation.trusted_role_ids.contains(&r.to_string()))
        };
        match draft_from(command) {
            Ok(draft) => start(
                core.clone(),
                http.clone(),
                draft,
                Some((guild, command.user.id, trusted)),
            )
            .await
            .map_or_else(|e| e, |_| "pollStarted"),
            Err(key) => key,
        }
    } else {
        "pollPermission"
    };
    let failed = command
        .edit_response(http, reply(&command.locale, key))
        .await
        .is_err();
    report_action_result(core, failed, "pollResponse", "pollUnavailable").await;
}

pub(super) async fn handle_vote(core: &AppCore, http: &Http, click: &ComponentInteraction) {
    if click.create_response(http, acknowledge()).await.is_err() {
        report_action_result(core, true, "pollVote", "pollUnavailable").await;
        return;
    }
    let choice = click
        .data
        .custom_id
        .strip_prefix(VOTE_PREFIX)
        .and_then(|part| part.split_once(':'))
        .and_then(|(id, index)| Some((id, index.parse::<usize>().ok()?)));
    let accepted = if let Some((id, index)) = choice {
        click.guild_id.is_some()
            && click.member.is_some()
            && !click.user.bot
            && !core.outputs_paused()
            && !core
                .config
                .read()
                .await
                .moderation
                .blocked_user_ids
                .contains(&click.user.id.to_string())
            && core.poll.vote(
                id,
                index,
                click.user.id.get(),
                click.channel_id.get(),
                click.message.id.get(),
            )
    } else {
        false
    };
    let failed = click
        .edit_response(
            http,
            reply(
                &click.locale,
                if accepted {
                    "pollVoteSaved"
                } else {
                    "pollClosed"
                },
            ),
        )
        .await
        .is_err();
    report_action_result(core, failed, "pollVote", "pollUnavailable").await;
}

fn buttons(poll: &Snapshot, disabled: bool) -> Vec<CreateActionRow> {
    vec![CreateActionRow::Buttons(
        poll.answers
            .iter()
            .enumerate()
            .map(|(i, a)| {
                CreateButton::new(format!("{VOTE_PREFIX}{}:{i}", poll.id))
                    .label(&a.text)
                    .style(ButtonStyle::Primary)
                    .disabled(disabled)
            })
            .collect(),
    )]
}

fn result_embed(poll: &Snapshot, language: &str) -> CreateEmbed {
    let mut embed = CreateEmbed::new().title(&poll.question);
    for a in &poll.answers {
        embed = embed.field(&a.text, a.votes.to_string(), false);
    }
    let winners = poll.winners();
    if winners.is_empty() {
        embed.description(label(language, "pollNoVotes"))
    } else {
        embed.field(
            label(
                language,
                if winners.len() == 1 {
                    "pollWinner"
                } else {
                    "pollTie"
                },
            ),
            winners.join(" · "),
            false,
        )
    }
}

pub(crate) async fn start(
    core: Arc<AppCore>,
    http: Arc<Http>,
    draft: Draft,
    origin: Option<(GuildId, UserId, bool)>,
) -> Result<Snapshot, &'static str> {
    // Closing the panel while Discord is accepting the post must not abandon its buttons.
    tokio::spawn(async move { publish(core, http, draft, origin).await })
        .await
        .map_err(|_| "pollUnavailable")?
}

async fn publish(
    core: Arc<AppCore>,
    http: Arc<Http>,
    draft: Draft,
    origin: Option<(GuildId, UserId, bool)>,
) -> Result<Snapshot, &'static str> {
    let _start = core.poll.starting.try_lock().map_err(|_| "pollBusy")?;
    let generation = core.poll.generation_if_free()?;
    let cfg = core.config.read().await.clone();
    if !cfg.screen.poll_enabled || cfg.relay_channel_conflict() {
        return Err("pollUnavailable");
    }
    let channel = cfg
        .watched_channel_id
        .parse::<u64>()
        .ok()
        .filter(|id| *id != 0)
        .map(ChannelId::new)
        .ok_or("pollUnavailable")?;
    if core.outputs_paused() {
        return Err("livePanicActive");
    }
    if core.stage_scheduler.soft_state().await.paused {
        return Err("livePaused");
    }
    let author = if let Some((guild, user, trusted)) = origin {
        channel_in_guild(&http, channel, guild)
            .await
            .map_err(|_| "pollPermission")?;
        if cfg.moderation.blocked_user_ids.contains(&user.to_string()) {
            return Err("pollBlocked");
        }
        Some(MessageVerdict {
            trusted,
            author_id: user.to_string(),
            channel_id: channel.to_string(),
            ..Default::default()
        })
    } else {
        None
    };
    if !draft.allowed(&core, &cfg, author.as_ref()).await {
        return Err("pollBlocked");
    }
    let discord_work = core.poll.track_discord()?;
    if core.poll.generation_if_free()? != generation || core.outputs_paused() {
        return Err("pollUnavailable");
    }
    let id = format!("{:016x}", rand::random::<u64>());
    let mut snapshot = Snapshot::new(id.clone(), &draft, now_ms());
    let message = CreateMessage::new()
        .embed(CreateEmbed::new().title(&snapshot.question))
        .components(buttons(&snapshot, false))
        .nonce(Nonce::String(id.clone()))
        .enforce_nonce(true)
        .allowed_mentions(CreateAllowedMentions::new());
    let sent = channel
        .send_message(&http, message)
        .await
        .map_err(|_| "pollUnavailable")?;
    let language = core.interface_preferences.read().await.language.clone();
    snapshot.ends_at = now_ms().saturating_add(u64::from(draft.duration_seconds) * 1000);
    let cancel = if !core.stage_scheduler.soft_state().await.paused && !core.outputs_paused() {
        core.poll
            .activate(generation, snapshot.clone(), channel.get(), sent.id.get())
    } else {
        None
    };
    let Some(stop) = cancel else {
        close_message(&core, &http, channel, sent.id, None, &language).await;
        return Err("pollUnavailable");
    };
    let weak = Arc::downgrade(&core);
    // Monotonic: a step of the wall clock neither closes the poll early nor keeps it on screen.
    let deadline =
        tokio::time::Instant::now() + Duration::from_secs(u64::from(draft.duration_seconds));
    tokio::spawn(async move {
        let stopped = tokio::select! {
            biased;
            stopped=stop=>Some(stopped.ok().flatten()),
            _=tokio::time::sleep_until(deadline)=>None,
        };
        let Some(core) = weak.upgrade() else { return };
        let natural_end = stopped.is_none();
        let result = stopped.unwrap_or_else(|| core.poll.finish(&id));
        let save = async {
            close_message(&core, &http, channel, sent.id, result.as_ref(), &language).await;
            drop(discord_work);
        };
        if natural_end && result.is_some() {
            let hide = async {
                tokio::time::sleep_until(deadline + Duration::from_millis(WINNER_MS)).await;
                core.poll.hide_finished(&id);
            };
            tokio::join!(hide, save);
        } else {
            save.await;
        }
    });
    Ok(snapshot)
}

async fn close_message(
    core: &AppCore,
    http: &Http,
    channel: ChannelId,
    message: MessageId,
    poll: Option<&Snapshot>,
    language: &str,
) {
    let edit = EditMessage::new().allowed_mentions(CreateAllowedMentions::new());
    let edit = match poll {
        Some(poll) => edit
            .embed(result_embed(poll, language))
            .components(buttons(poll, true)),
        None => edit
            .content(label(language, "pollClosed"))
            .embeds(vec![])
            .components(vec![]),
    };
    // A disconnected gateway does not prevent the original HTTP client from recording the final tally.
    let mut result = channel.edit_message(http, message, edit.clone()).await;
    if matches!(&result,Err(error) if !is_unknown_message(error)) {
        tokio::time::sleep(Duration::from_secs(2)).await;
        result = channel.edit_message(http, message, edit).await;
    }
    let failed = matches!(result,Err(error) if !is_unknown_message(&error));
    report_action_result(core, failed, "pollResult", "pollUnavailable").await;
}

#[cfg(test)]
mod tests;
