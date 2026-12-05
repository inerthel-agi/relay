use super::*;
use axum::{
    Json, Router,
    http::{Method, StatusCode, Uri},
    response::IntoResponse,
};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;

const CHANNEL: u64 = 100_000_000_000_000_001;
const MESSAGE: u64 = 100_000_000_000_000_002;
type Recorded = (Method, String, Value);

type Fixture = (
    tempfile::TempDir,
    Arc<AppCore>,
    Arc<Http>,
    UnboundedReceiver<Recorded>,
    tokio::task::JoinHandle<()>,
);

async fn fixture() -> Fixture {
    fixture_with_gates(None, None).await
}
async fn fixture_with_gates(
    post_gate: Option<Arc<tokio::sync::Semaphore>>,
    edit_gate: Option<Arc<tokio::sync::Semaphore>>,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    {
        let mut cfg = core.config.write().await;
        cfg.screen.poll_enabled = true;
        cfg.watched_channel_id = CHANNEL.to_string();
    }
    let (observed, requests) = unbounded_channel();
    let router =
        Router::new().fallback(move |method: Method, uri: Uri, Json(body): Json<Value>| {
            let observed = observed.clone();
            let post_gate = post_gate.clone();
            let edit_gate = edit_gate.clone();
            async move {
                let path = uri.path().to_owned();
                let callback = path.ends_with("/callback");
                let creating = method == Method::POST && path.ends_with("/messages");
                let gate = if creating {
                    post_gate
                } else if method == Method::PATCH && path.contains("/messages/") {
                    edit_gate
                } else {
                    None
                };
                let _ = observed.send((method, path, body));
                if let Some(gate) = gate {
                    let _permit = gate.acquire().await;
                }
                if callback {
                    StatusCode::NO_CONTENT.into_response()
                } else {
                    let mut message = Message::default();
                    message.channel_id = ChannelId::new(CHANNEL);
                    message.id = MessageId::new(MESSAGE);
                    Json(message).into_response()
                }
            }
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = Arc::new(
        serenity::http::HttpBuilder::new("offline-poll")
            .proxy(format!("http://{address}"))
            .ratelimiter_disabled(true)
            .application_id(serenity::all::ApplicationId::new(50))
            .build(),
    );
    (dir, core, http, requests, server)
}

async fn next(requests: &mut UnboundedReceiver<Recorded>) -> Recorded {
    timeout(Duration::from_secs(3), requests.recv())
        .await
        .unwrap()
        .unwrap()
}

fn draft(seconds: u32) -> Draft {
    Draft::new(
        "Next round?".into(),
        vec!["Blue".into(), "Gold".into()],
        seconds,
    )
    .unwrap()
}
fn vote_click(poll: &Snapshot) -> ComponentInteraction {
    let mut message = Message::default();
    message.channel_id = ChannelId::new(CHANNEL);
    message.id = MessageId::new(MESSAGE);
    let mut member = serenity::all::Member::default();
    member.user.id = UserId::new(27);
    serde_json::from_value(json!({"id":"100","application_id":"50","guild_id":"59","member":member,
        "channel_id":CHANNEL.to_string(),"token":"fixture","version":1,"locale":"en-US","entitlements":[],"attachment_size_limit":1024,
        "message":message,"data":{"component_type":2,"custom_id":format!("{VOTE_PREFIX}{}:1",poll.id)}})).unwrap()
}

#[tokio::test]
async fn discord_poll_posts_votes_and_keeps_final_result_without_mentions_or_voter_names() {
    let (_dir, core, http, mut requests, server) = fixture().await;
    let active = start(core.clone(), http.clone(), draft(1), None)
        .await
        .unwrap();
    let (method, path, message) = next(&mut requests).await;
    assert_eq!(method, Method::POST);
    assert!(path.ends_with("/messages"));
    assert_eq!(message["embeds"][0]["title"], "Next round?");
    assert_eq!(message["allowed_mentions"]["parse"], json!([]));
    let buttons = &message["components"][0]["components"];
    assert_eq!(buttons.as_array().unwrap().len(), 2);
    assert_eq!(buttons[1]["label"], "Gold");
    assert_eq!(
        start(core.clone(), http.clone(), draft(1), None).await,
        Err("pollBusy")
    );
    let mut feed = core.poll.subscribe();
    assert_eq!(feed.borrow_and_update().as_ref().unwrap(), &active);
    handle_vote(&core, &http, &vote_click(&active)).await;
    let (method, path, ack) = next(&mut requests).await;
    assert_eq!(method, Method::POST);
    assert!(path.ends_with("/callback"));
    assert_eq!(ack["type"], 5);
    assert_eq!(ack["data"]["flags"], 64);
    assert_eq!(ack["data"]["allowed_mentions"]["parse"], json!([]));
    let (method, _, reply) = next(&mut requests).await;
    assert_eq!(method, Method::PATCH);
    assert_eq!(reply["allowed_mentions"]["parse"], json!([]));
    assert_eq!(
        feed.borrow_and_update().as_ref().unwrap().answers[1].votes,
        1
    );
    let (method, path, final_post) = next(&mut requests).await;
    assert_eq!(method, Method::PATCH);
    assert!(path.ends_with(&format!("/messages/{MESSAGE}")));
    assert_eq!(
        final_post["components"][0]["components"][1]["disabled"],
        true
    );
    assert_eq!(final_post["allowed_mentions"]["parse"], json!([]));
    assert_eq!(final_post["embeds"][0]["fields"][2]["value"], "Gold");
    assert!(feed.borrow_and_update().as_ref().unwrap().finished);
    assert_eq!(
        start(core.clone(), http, draft(1), None).await,
        Err("pollBusy")
    );
    assert_eq!(WINNER_MS, 10000);
    timeout(Duration::from_secs(12), feed.wait_for(Option::is_none))
        .await
        .unwrap()
        .unwrap();
    assert!(core.poll.generation_if_free().is_ok());
    server.abort();
}

#[tokio::test]
async fn an_ignored_member_cannot_change_the_tally() {
    let (_dir, core, http, _requests, server) = fixture().await;
    let active = start(core.clone(), http.clone(), draft(30), None)
        .await
        .unwrap();
    let feed = core.poll.subscribe();
    core.config
        .write()
        .await
        .moderation
        .blocked_user_ids
        .push("27".into());
    handle_vote(&core, &http, &vote_click(&active)).await;
    assert_eq!(feed.borrow().as_ref().unwrap().total_votes, 0);
    core.config
        .write()
        .await
        .moderation
        .blocked_user_ids
        .clear();
    handle_vote(&core, &http, &vote_click(&active)).await;
    assert_eq!(feed.borrow().as_ref().unwrap().total_votes, 1);
    server.abort();
}

#[tokio::test]
async fn poll_text_and_all_answers_pass_the_actual_notification_filters_before_discord() {
    use crate::ai::advice::{AiAdvice, AiVerdict};
    let (_dir, core, http, mut requests, server) = fixture().await;
    let mut cfg = core.config.read().await.clone();
    cfg.privacy_scan_enabled = true;
    cfg.privacy_concepts = vec![crate::privacy::ForbiddenConcept {
        canonical: "fixturesecret".into(),
        aliases: vec![],
        regexes: vec![],
    }];
    *core.config.write().await = cfg.clone();
    let bad = Draft::new(
        "Ordinary?".into(),
        vec!["safe".into(), "fixturesecret".into()],
        10,
    )
    .unwrap();
    assert_eq!(
        start(core.clone(), http.clone(), bad, None).await,
        Err("pollBlocked")
    );
    let personal = Draft::new(
        "4242 4242 4242 4242".into(),
        vec!["A".into(), "B".into()],
        10,
    )
    .unwrap();
    assert_eq!(
        start(core.clone(), http.clone(), personal, None).await,
        Err("pollBlocked")
    );
    assert!(requests.try_recv().is_err());
    assert!(core.poll.subscribe().borrow().is_none());
    cfg.ai.watch_messages = true;
    cfg.ai.provider = Some(crate::ai::AiProvider::Anthropic);
    core.ai_watch_stub.lock().unwrap().answer = Some(AiAdvice::Done {
        verdict: AiVerdict::ClearProblem,
        categories: vec![],
        reason: "Fixture".into(),
    });
    let member = MessageVerdict {
        author_id: "42".into(),
        ..Default::default()
    };
    assert!(!draft(10).allowed(&core, &cfg, Some(&member)).await);
    assert_eq!(core.ai_watch_stub.lock().unwrap().sent.len(), 1);
    let trusted = MessageVerdict {
        trusted: true,
        ..member
    };
    assert!(draft(10).allowed(&core, &cfg, Some(&trusted)).await);
    assert!(draft(10).allowed(&core, &cfg, None).await);
    assert_eq!(core.ai_watch_stub.lock().unwrap().sent.len(), 1);
    core.config.write().await.screen.poll_enabled = false;
    assert_eq!(
        start(core.clone(), http.clone(), draft(5), None).await,
        Err("pollUnavailable")
    );
    core.config.write().await.screen.poll_enabled = true;
    core.set_outputs_paused(true).await;
    assert_eq!(
        start(core.clone(), http, draft(5), None).await,
        Err("livePanicActive")
    );
    assert!(requests.try_recv().is_err());
    server.abort();
}

#[tokio::test]
async fn soft_pause_invalidates_new_starts_while_panic_or_disabling_closes_discord_buttons() {
    let (_dir, core, http, mut requests, server) = fixture().await;
    let cfg = core.config.read().await.clone();
    let epoch = core.poll.generation_if_free().unwrap();
    crate::reactions::change_soft_pause(&core, Some(true))
        .await
        .unwrap();
    assert_ne!(core.poll.generation_if_free().unwrap(), epoch);
    assert_eq!(
        start(core.clone(), http.clone(), draft(100), None).await,
        Err("livePaused")
    );
    crate::reactions::change_soft_pause(&core, Some(false))
        .await
        .unwrap();
    for panic in [false, true] {
        let poll = start(core.clone(), http.clone(), draft(100), None)
            .await
            .unwrap();
        next(&mut requests).await;
        crate::reactions::change_soft_pause(&core, Some(true))
            .await
            .unwrap();
        assert_eq!(core.poll.subscribe().borrow().as_ref().unwrap().id, poll.id);
        crate::reactions::change_soft_pause(&core, Some(false))
            .await
            .unwrap();
        if panic {
            core.set_outputs_paused(true).await;
        } else {
            let mut off = cfg.clone();
            off.screen.poll_enabled = false;
            core.poll.settings_changed(&cfg, &off);
        }
        let (method, _, closed) = next(&mut requests).await;
        assert_eq!(method, Method::PATCH);
        assert_eq!(closed["components"], json!([]));
        assert_eq!(closed["embeds"], json!([]));
        assert_eq!(closed["allowed_mentions"]["parse"], json!([]));
        assert!(core.poll.subscribe().borrow().is_none());
    }
    server.abort();
}

#[test]
fn guild_only_start_and_slash_choices_are_scoped_without_displacing_a_users_custom_command() {
    let mut cfg = AppConfig::default();
    let schema = |cfg: &AppConfig| {
        serde_json::to_value(relay_command(cfg, false)).unwrap()["options"]
            .as_array()
            .unwrap()
            .clone()
    };
    assert!(!schema(&cfg).iter().any(|o| o["name"] == "poll"));
    cfg.screen.poll_enabled = true;
    let poll = schema(&cfg)
        .into_iter()
        .find(|o| o["name"] == "poll")
        .unwrap();
    let options = poll["options"].as_array().unwrap();
    assert!(options[..4].iter().all(|o| o["required"] == true));
    assert_eq!(options.len(), 6);
    assert_eq!(options[3]["max_value"], MAX_SECONDS);
    assert!(!default_command_authorized(
        None,
        Some(Permissions::ADMINISTRATOR)
    ));
    assert!(!default_command_authorized(
        Some(GuildId::new(1)),
        Some(Permissions::MANAGE_MESSAGES)
    ));
    let custom = crate::custom_commands::CustomCommandDefinition {
        name: "poll".into(),
        ..Default::default()
    };
    cfg.screen.poll_enabled = false;
    cfg.custom_commands.push(custom);
    assert!(!crate::poll::Runtime::new(&cfg).handles_name());
    assert!(cfg.validate().is_ok());
    cfg.screen.poll_enabled = true;
    assert!(cfg.validate().is_err());
}

#[tokio::test]
async fn clean_exit_records_a_final_tally_and_a_stale_button_after_restart_is_acknowledged_closed()
{
    let (_dir, core, http, mut requests, server) = fixture().await;
    let active = start(core.clone(), http.clone(), draft(3600), None)
        .await
        .unwrap();
    next(&mut requests).await;
    assert!(core.poll.vote(&active.id, 0, 9, CHANNEL, MESSAGE, now_ms()));
    let saved = core.poll.shutdown().unwrap();
    timeout(Duration::from_secs(2), saved).await.unwrap();
    let (method, _, body) = next(&mut requests).await;
    assert_eq!(method, Method::PATCH);
    assert_eq!(body["embeds"][0]["fields"][2]["value"], "Blue");
    let new_dir = tempfile::tempdir().unwrap();
    let restarted = AppCore::load(new_dir.path().join("config.json")).unwrap();
    handle_vote(&restarted, &http, &vote_click(&active)).await;
    let (method, path, _) = next(&mut requests).await;
    assert_eq!(method, Method::POST);
    assert!(path.ends_with("/callback"));
    let (method, _, reply) = next(&mut requests).await;
    assert_eq!(method, Method::PATCH);
    assert_eq!(reply["content"], label("en", "pollClosed"));
    assert!(restarted.poll.subscribe().borrow().is_none());
    server.abort();
}

#[tokio::test]
async fn unrelated_settings_leave_a_poll_running_but_newly_blocked_text_is_removed() {
    let (_dir, core, http, mut requests, server) = fixture().await;
    let active = start(core.clone(), http, draft(100), None).await.unwrap();
    next(&mut requests).await;
    let before = core.config.read().await.clone();
    let mut changed = before.clone();
    changed.ai.image_guard = !before.ai.image_guard;
    changed.privacy_allowlist.push("test".into());
    core.poll.settings_changed(&before, &changed);
    assert_eq!(
        core.poll.subscribe().borrow().as_ref().unwrap().id,
        active.id
    );
    let mut blocked = changed.clone();
    blocked
        .privacy_concepts
        .push(crate::privacy::ForbiddenConcept {
            canonical: "blue".into(),
            aliases: vec![],
            regexes: vec![],
        });
    core.poll.settings_changed(&changed, &blocked);
    assert!(core.poll.subscribe().borrow().is_none());
    let (_, _, edit) = next(&mut requests).await;
    assert_eq!(edit["embeds"], json!([]));
    server.abort();
}

#[tokio::test]
async fn a_discord_post_already_in_flight_cannot_start_after_a_pause_and_resume() {
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let (_dir, core, http, mut requests, server) =
        fixture_with_gates(Some(gate.clone()), None).await;
    let pending = tokio::spawn(start(core.clone(), http.clone(), draft(60), None));
    let (method, path, _) = next(&mut requests).await;
    assert_eq!(method, Method::POST);
    assert!(path.ends_with("/messages"));
    assert_eq!(
        start(core.clone(), http, draft(5), None).await,
        Err("pollBusy")
    );
    crate::reactions::change_soft_pause(&core, Some(true))
        .await
        .unwrap();
    crate::reactions::change_soft_pause(&core, Some(false))
        .await
        .unwrap();
    gate.add_permits(1);
    let (method, _, closed) = next(&mut requests).await;
    assert_eq!(method, Method::PATCH);
    assert_eq!(closed["components"], json!([]));
    assert_eq!(pending.await.unwrap(), Err("pollUnavailable"));
    assert!(core.poll.subscribe().borrow().is_none());
    server.abort();
}

#[tokio::test]
async fn clean_exit_waits_for_an_in_flight_post_and_for_discord_to_remove_its_buttons() {
    let post = Arc::new(tokio::sync::Semaphore::new(0));
    let patch = Arc::new(tokio::sync::Semaphore::new(0));
    let (_dir, core, http, mut requests, server) =
        fixture_with_gates(Some(post.clone()), Some(patch.clone())).await;
    let starting = tokio::spawn(start(core.clone(), http, draft(300), None));
    let (method, _, _) = next(&mut requests).await;
    assert_eq!(method, Method::POST);
    let shutdown = core
        .poll
        .shutdown()
        .expect("a Discord POST has already started");
    tokio::pin!(shutdown);
    assert!(
        timeout(Duration::from_millis(25), &mut shutdown)
            .await
            .is_err()
    );
    post.add_permits(1);
    let (method, _, body) = next(&mut requests).await;
    assert_eq!(method, Method::PATCH);
    assert_eq!(body["components"], json!([]));
    assert!(
        timeout(Duration::from_millis(25), &mut shutdown)
            .await
            .is_err()
    );
    patch.add_permits(1);
    timeout(Duration::from_secs(2), shutdown).await.unwrap();
    assert_eq!(starting.await.unwrap(), Err("pollUnavailable"));
    assert!(core.poll.subscribe().borrow().is_none());
    server.abort();
}

#[tokio::test]
async fn clean_exit_waits_for_cleanup_already_started_by_panic() {
    let patch = Arc::new(tokio::sync::Semaphore::new(0));
    let (_dir, core, http, mut requests, server) =
        fixture_with_gates(None, Some(patch.clone())).await;
    start(core.clone(), http, draft(300), None).await.unwrap();
    next(&mut requests).await;
    core.set_outputs_paused(true).await;
    let (method, _, _) = next(&mut requests).await;
    assert_eq!(method, Method::PATCH);
    let shutdown = core
        .poll
        .shutdown()
        .expect("Panic's Discord edit is still in flight");
    tokio::pin!(shutdown);
    assert!(
        timeout(Duration::from_millis(25), &mut shutdown)
            .await
            .is_err()
    );
    patch.add_permits(1);
    timeout(Duration::from_secs(2), shutdown).await.unwrap();
    server.abort();
}
