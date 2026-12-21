use super::settings::{Effect, Game, Kind};
use super::*;
use futures_util::future::BoxFuture;
use rand::Rng;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use tokio::sync::mpsc;

const MEMBER: u64 = 100_000_000_000_001_122;
const ROLE: &str = "100000000000001133";
const CHANNEL: &str = "100000000000001144";

fn game() -> Game {
    let mut game = Game {
        executable: "C:\\Games\\fixture-game.exe".into(),
        weapon_digits: vec![2, 6],
        turn_distance: -420,
        look_distance: 99,
        ..Default::default()
    };
    for kind in Kind::ALL.into_iter().filter(|k| k.uses_key()) {
        game.bindings.insert(kind, "A".into());
    }
    game
}
fn settings(kinds: &[Kind]) -> Settings {
    Settings {
        enabled: true,
        allowed_channel_ids: vec![CHANNEL.into()],
        allowed_role_ids: vec![ROLE.into()],
        games: vec![game()],
        effects: kinds
            .iter()
            .map(|&kind| Effect {
                kind,
                enabled: true,
                name: format!("Fixture {}", kind.id()),
                duration_seconds: 2.max(*kind.seconds().start()),
                cooldown_seconds: 0,
            })
            .collect(),
        roulette_enabled: true,
        ..Default::default()
    }
}
fn actor() -> Actor {
    Actor {
        id: MEMBER,
        channel: CHANNEL.into(),
        roles: vec![ROLE.into()],
        staff: Some(false),
        identity: AuthorIdentity {
            username: "Test viewer".into(),
            display_avatar_url: String::new(),
        },
    }
}
fn seed(close: bool) -> u64 {
    (0..10_000)
        .find(|seed| (StdRng::seed_from_u64(*seed).random::<f64>() < 0.01) == close)
        .unwrap()
}

#[test]
fn catalogue_has_only_fixed_actions_and_named_choices_can_never_close_a_game() {
    let settings = settings(&Kind::ALL);
    settings.validate().unwrap();
    let mut book = Ledger::default();
    let game = &settings.games[0];
    for kind in Kind::ALL {
        let c = Choice::parse(kind.id()).unwrap();
        assert_eq!(c, Choice::Named(kind));
        for seed in [0, 1, 2, 3, seed(true), seed(false)] {
            let plan = book
                .select(
                    Catalogue {
                        settings: &settings,
                        game,
                        input: true,
                    },
                    c,
                    MEMBER,
                    0,
                    &mut StdRng::seed_from_u64(seed),
                )
                .unwrap();
            assert_eq!(plan.kind, Some(kind));
            assert_ne!(plan.action, Action::CloseGame);
            assert_ne!(plan.action, Action::CloseCountdown);
            match plan.action {
                Action::Hold { key, seconds } => {
                    assert_eq!(key, "A");
                    assert_eq!(seconds, 2);
                }
                Action::Tap { key } if kind == Kind::WeaponSwap => {
                    assert!(["2", "6"].contains(&key.as_str()))
                }
                Action::Tap { key } | Action::Dance { key, .. } => assert_eq!(key, "A"),
                Action::Look { dy } => assert_eq!(dy, 99),
                Action::UTurn { dx } | Action::Spin { dx, .. } => assert_eq!(dx, -420),
                Action::Shake { strength, .. } => assert_eq!(strength, 105),
                Action::BlackScreen { seconds } => assert_eq!(seconds, 5),
                _ => {}
            }
        }
    }
    for bad in [
        "Alt+F4",
        "closeGame",
        "CloseCountdown",
        "alt+tab",
        "A",
        "ink;quit",
        "",
    ] {
        assert!(Choice::parse(bad).is_none());
    }
    let mut invalid = game.clone();
    for bad in ["Alt+Tab", "Win", "F4", "A+B", "mouseLeft"] {
        invalid.bindings.insert(Kind::Jump, bad.into());
        assert!(
            book.select(
                Catalogue {
                    settings: &settings,
                    game: &invalid,
                    input: true
                },
                Choice::Named(Kind::Jump),
                MEMBER,
                0,
                &mut StdRng::seed_from_u64(0)
            )
            .is_err()
        );
    }
}

#[test]
fn roulette_probabilities_have_the_rolling_window_and_no_stream_cap() {
    for (n, denominator) in [
        (0, 100.0),
        (1, 200.0),
        (2, 400.0),
        (3, 800.0),
        (5, 3200.0),
        (10, 102400.0),
    ] {
        assert_eq!(policy::close_chance(1.0, n), 1.0 / denominator);
    }
    assert_eq!(policy::close_chance(0.0, 0), 0.0);
    let ten = 1.0
        - (0..10)
            .map(|n| 1.0 - policy::close_chance(1.0, n))
            .product::<f64>();
    assert!(ten > 0.019 && ten < 0.02);
    for (seconds, expected) in [
        (600_u64, 16.548623855),
        (300, 16.930227573),
        (60, 2.309694972),
    ] {
        let mut history = Vec::new();
        let mut none = 1.0;
        for at in (0..10_800_u64).step_by(seconds as usize) {
            history.retain(|before| at - *before < policy::WINDOW_MS / 1000);
            none *= 1.0 - policy::close_chance(1.0, history.len());
            history.push(at);
        }
        assert!(((1.0 - none) * 100.0 - expected).abs() < 0.000001);
    }
    let mut cfg = settings(&[Kind::Ink]);
    cfg.global_cooldown_seconds = 0;
    cfg.member_cooldown_seconds = 0;
    cfg.roulette_global_cooldown_seconds = 0;
    cfg.roulette_member_cooldown_seconds = 0;
    let mut ledger = Ledger::default();
    for n in 0..200 {
        let at = n * policy::WINDOW_MS;
        let mut rng = StdRng::seed_from_u64(seed(true));
        let p = ledger
            .select(
                Catalogue {
                    settings: &cfg,
                    game: &cfg.games[0],
                    input: true,
                },
                Choice::Roulette,
                MEMBER,
                at,
                &mut rng,
            )
            .unwrap();
        assert_eq!(p.action, Action::CloseGame);
        ledger.charge(
            Catalogue {
                settings: &cfg,
                game: &cfg.games[0],
                input: true,
            },
            Choice::Roulette,
            p.kind,
            MEMBER,
            at,
        );
    }
}

#[test]
fn roulette_and_regular_limits_cover_members_global_time_and_the_chosen_effect() {
    let mut cfg = settings(&[Kind::Ink, Kind::EmojiRain]);
    cfg.roulette_close_percent = 0.0;
    let game = &cfg.games[0];
    let mut book = Ledger::default();
    let mut rng = StdRng::seed_from_u64(42);
    for (at, next) in [(0, 120000), (120000, 360000), (360000, 840000)] {
        let plan = book
            .select(
                Catalogue {
                    settings: &cfg,
                    game,
                    input: true,
                },
                Choice::Roulette,
                MEMBER,
                at,
                &mut rng,
            )
            .unwrap();
        assert_eq!(
            book.charge(
                Catalogue {
                    settings: &cfg,
                    game,
                    input: true
                },
                Choice::Roulette,
                plan.kind,
                MEMBER,
                at
            ),
            next
        );
        assert!(
            matches!(book.select(Catalogue{settings:&cfg,game,input:true}, Choice::Roulette, MEMBER, at+1, &mut rng),Err(Error::Cooldown(t)) if t==next)
        );
        assert!(
            matches!(book.select(Catalogue{settings:&cfg,game,input:true}, Choice::Roulette, MEMBER+1, at+1, &mut rng),Err(Error::Cooldown(t)) if t==at+60000)
        );
    }
    let mut game = game.clone();
    game.bindings.remove(&Kind::Jump);
    let mut cfg = settings(&[Kind::Ink, Kind::Jump]);
    cfg.global_cooldown_seconds = 0;
    cfg.member_cooldown_seconds = 0;
    cfg.effects[0].cooldown_seconds = 80;
    let mut book = Ledger::default();
    book.charge(
        Catalogue {
            settings: &cfg,
            game: &game,
            input: false,
        },
        Choice::Named(Kind::Ink),
        Some(Kind::Ink),
        MEMBER,
        0,
    );
    assert!(matches!(
        book.select(
            Catalogue {
                settings: &cfg,
                game: &game,
                input: false
            },
            Choice::Roulette,
            77,
            5000,
            &mut rng
        ),
        Err(Error::Cooldown(80000))
    ));
    cfg.effects[0].enabled = false;
    assert!(matches!(
        book.select(
            Catalogue {
                settings: &cfg,
                game: &game,
                input: false
            },
            Choice::Roulette,
            77,
            90000,
            &mut rng
        ),
        Err(Error::Key("trollInputUnavailable"))
    ));
}

struct Fake {
    target: Mutex<Option<Target>>,
    input: AtomicBool,
    early: bool,
    gate: Option<Arc<tokio::sync::Semaphore>>,
    calls: mpsc::UnboundedSender<Action>,
    stops: AtomicUsize,
    observable: AtomicBool,
    preparation: Mutex<Option<Arc<tokio::sync::Semaphore>>>,
    entered: tokio::sync::Notify,
    full_screen: AtomicBool,
}
impl Platform for Fake {
    fn foreground(&self) -> Option<Target> {
        self.target.lock().unwrap().clone()
    }
    fn full_screen(&self, _: &Target) -> bool {
        self.full_screen.load(AtomicOrdering::SeqCst)
    }
    fn input_available(&self) -> bool {
        self.input.load(AtomicOrdering::SeqCst)
    }
    fn started(&self) -> bool {
        self.observable.load(AtomicOrdering::Acquire)
    }
    fn stop(&self) {
        self.observable.store(false, AtomicOrdering::Release);
        self.stops.fetch_add(1, AtomicOrdering::Relaxed);
    }
    fn run<'a>(
        &'a self,
        target: &'a Target,
        action: &'a Action,
        mut cancel: watch::Receiver<bool>,
        _: &'a str,
    ) -> BoxFuture<'a, Result<(), &'static str>> {
        Box::pin(async move {
            self.eligible(target, action)?;
            self.observable.store(false, AtomicOrdering::Release);
            let preparation = self.preparation.lock().unwrap().clone();
            if let Some(gate) = preparation {
                self.entered.notify_one();
                tokio::select! { biased; _=cancel.wait_for(|b|*b)=>return Err("trollCancelled"), _=gate.acquire()=>{} }
            }
            self.observable.store(true, AtomicOrdering::Release);
            self.calls.send(action.clone()).unwrap();
            if action == &Action::CloseCountdown && !self.early {
                tokio::select! {biased;_=cancel.wait_for(|b|*b)=>return Err("trollCancelled"),_=tokio::time::sleep(Duration::from_secs(5))=>{}}
            }
            if let Some(gate) = &self.gate {
                tokio::select! {biased;_=cancel.wait_for(|b|*b)=>return Err("trollCancelled"),_=gate.acquire()=>{}}
            }
            self.eligible(target, action)?;
            Ok(())
        })
    }
}
type Fixture = (
    tempfile::TempDir,
    Arc<AppCore>,
    Arc<Fake>,
    mpsc::UnboundedReceiver<Action>,
);
async fn fixture(
    mut cfg: Settings,
    input: bool,
    early: bool,
    gate: Option<Arc<tokio::sync::Semaphore>>,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fictional-game.exe");
    std::fs::write(&path, b"fixture").unwrap();
    cfg.games[0].executable = path.to_string_lossy().to_string();
    let target = Target {
        full_screen_only: false,
        hwnd: 10,
        pid: 11,
        started: 12,
        exe: std::fs::canonicalize(path).unwrap(),
    };
    let (calls, rx) = mpsc::unbounded_channel();
    let fake = Arc::new(Fake {
        target: Mutex::new(Some(target)),
        input: AtomicBool::new(input),
        early,
        gate,
        calls,
        stops: AtomicUsize::new(0),
        observable: AtomicBool::new(false),
        preparation: Mutex::new(None),
        entered: Default::default(),
        full_screen: AtomicBool::new(false),
    });
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    core.update_config(|c| c.game_troll = cfg).await.unwrap();
    core.game_troll.install(fake.clone());
    (dir, core, fake, rx)
}
async fn attempt(
    core: &Arc<AppCore>,
    actor: &Actor,
    choice: Choice,
    seed: u64,
    live: Option<bool>,
) -> Result<Receipt, Error> {
    run(
        core,
        actor,
        choice,
        core.game_troll.received(),
        seed,
        |_| std::future::ready(live),
        &mut "unknown",
    )
    .await
}
#[tokio::test]
async fn suggestions_follow_the_allowed_game_in_front_and_keep_general_effects() {
    let mut cfg = settings(&[
        Kind::Ink,
        Kind::Shake,
        Kind::Jump,
        Kind::UTurn,
        Kind::DropItem,
    ]);
    // The game in front has only a jump key; another allowed game sets the U-turn.
    cfg.games[0].bindings = [(Kind::Jump, "Space".to_owned())].into();
    cfg.games[0].turn_distance = 0;
    let mut other = game();
    other.executable = "C:\\Games\\other-game.exe".into();
    other.bindings.clear();
    cfg.games.push(other);
    let (_dir, core, fake, _rx) = fixture(cfg, true, false, None).await;
    let ids = || -> Vec<_> {
        core.game_troll
            .suggestions()
            .into_iter()
            .map(|(_, id)| id)
            .collect()
    };
    assert_eq!(ids(), ["ink", "shake", "jump", "roulette"]);
    // Nothing allowed in front: everything some allowed game can run.
    *fake.target.lock().unwrap() = None;
    assert_eq!(ids(), ["ink", "shake", "jump", "uTurn", "roulette"]);
    core.update_config(|c| c.game_troll.roulette_enabled = false)
        .await
        .unwrap();
    assert_eq!(ids(), ["ink", "shake", "jump", "uTurn"]);
}

#[tokio::test]
async fn an_unlisted_full_screen_game_uses_standard_keys_only_when_allowed_and_is_never_closed() {
    let mut cfg = settings(&[Kind::Jump]);
    cfg.global_cooldown_seconds = 0;
    cfg.member_cooldown_seconds = 0;
    cfg.roulette_global_cooldown_seconds = 0;
    cfg.roulette_member_cooldown_seconds = 0;
    cfg.roulette_close_percent = 1.0;
    let (_dir, core, fake, mut calls) = fixture(cfg, true, false, None).await;
    fake.target.lock().unwrap().as_mut().unwrap().exe = "C:\\Games\\unlisted-game.exe".into();
    core.game_troll.arm(true, || false).unwrap();
    let member = actor();
    let jump = || attempt(&core, &member, Choice::Named(Kind::Jump), 0, Some(true));
    fake.full_screen.store(true, AtomicOrdering::SeqCst);
    assert!(matches!(jump().await, Err(Error::Key("trollForeground"))));
    core.update_config(|c| c.game_troll.any_full_screen_game = true)
        .await
        .unwrap();
    core.game_troll.arm(true, || false).unwrap();
    fake.full_screen.store(false, AtomicOrdering::SeqCst);
    assert!(matches!(jump().await, Err(Error::Key("trollForeground"))));
    assert!(calls.try_recv().is_err());
    fake.full_screen.store(true, AtomicOrdering::SeqCst);
    jump().await.unwrap();
    assert_eq!(
        calls.try_recv().unwrap(),
        Action::Dance {
            key: "Space".into(),
            seconds: 2
        }
    );
    // A seed that closes a listed game only picks an effect here.
    attempt(&core, &actor(), Choice::Roulette, seed(true), Some(true))
        .await
        .unwrap();
    assert!(!matches!(
        calls.try_recv().unwrap(),
        Action::CloseCountdown | Action::CloseGame
    ));
}

#[tokio::test]
async fn stay_armed_survives_a_save_and_arms_at_start_but_never_through_panic() {
    let (_dir, core, _fake, _rx) = fixture(settings(&[Kind::Ink]), true, false, None).await;
    let armed = || core.game_troll.status().armed;
    let save = |seconds| {
        let core = core.clone();
        async move {
            core.update_config(|c| c.game_troll.global_cooldown_seconds = seconds)
                .await
                .unwrap()
        }
    };
    assert!(core.game_troll.auto_arm(|| false).is_none());
    core.game_troll.arm(true, || false).unwrap();
    save(11).await;
    assert!(!armed(), "a save disarms by default");
    core.update_config(|c| c.game_troll.stay_armed = true)
        .await
        .unwrap();
    assert!(armed(), "choosing to stay armed arms a ready profile");
    save(12).await;
    assert!(armed(), "stays armed across a save");
    core.set_outputs_paused(true).await;
    assert!(!armed());
    save(13).await;
    assert!(!armed(), "a save never re-arms after Panic");
    assert!(core.game_troll.auto_arm(|| true).unwrap().is_err());
    core.set_outputs_paused(false).await;
    save(14).await;
    assert!(!armed(), "clearing Panic does not undo its disarm");
    core.game_troll.arm(true, || false).unwrap();
    save(15).await;
    assert!(armed());
    core.game_troll.arm(false, || false).unwrap();
    save(16).await;
    assert!(!armed(), "a manual stop survives saves");
    core.game_troll.arm(true, || false).unwrap();
    core.update_config(|c| c.game_troll.enabled = false)
        .await
        .unwrap();
    assert!(
        !armed(),
        "turning Game Troll off disarms even when staying armed"
    );
}

#[tokio::test]
async fn stay_armed_retries_only_ready_input_and_respects_stop() {
    let mut cfg = settings(&[]);
    cfg.stay_armed = true;
    let (_dir, core, fake, _rx) = fixture(cfg, false, false, None).await;
    let runtime = &core.game_troll;
    let retry = || runtime.auto_arm(|| false).unwrap();
    let outcome = || crate::auto_arm_retry_outcome(runtime.auto_arm(|| false));
    assert_eq!(
        crate::auto_arm_retry_outcome(None),
        Some("stay armed disabled")
    );
    assert_eq!(retry(), Err(Error::Key("trollUnavailable")));
    core.update_config(|c| c.game_troll.effects = settings(&[Kind::Jump]).effects)
        .await
        .unwrap();
    assert_eq!(retry(), Err(Error::Key("trollInputUnavailable")));
    assert_eq!(outcome(), None);
    fake.input.store(true, AtomicOrdering::SeqCst);
    assert_eq!(outcome(), Some("armed"));
    assert!(retry().unwrap().armed);
    runtime.disarm();
    assert_eq!(outcome(), Some("trollDisarmed"));
    assert_eq!(retry(), Err(Error::Key("trollDisarmed")));
    assert!(!runtime.status().armed);
}

#[tokio::test]
async fn stay_armed_arms_when_the_first_effect_is_saved() {
    let mut cfg = settings(&[]);
    cfg.stay_armed = true;
    let (_dir, core, _, _rx) = fixture(cfg, false, false, None).await;
    assert!(!core.game_troll.status().armed);
    core.update_config(|c| c.game_troll.effects = settings(&[Kind::Ink]).effects)
        .await
        .unwrap();
    assert!(core.game_troll.status().armed);
}

#[tokio::test]
async fn disarmed_wrong_roles_and_windows_offline_or_unavailable_input_never_act_or_charge() {
    let mut cfg = settings(&[Kind::Ink, Kind::Jump]);
    cfg.live_only = true;
    let (dir, core, fake, mut calls) = fixture(cfg, false, false, None).await;
    assert!(!core.game_troll.status().armed);
    assert!(matches!(
        attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Key("trollDisarmed"))
    ));
    core.game_troll.arm(true, || false).unwrap();
    let mut denied = actor();
    denied.roles.clear();
    assert!(matches!(
        attempt(&core, &denied, Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Key("trollAccess"))
    ));
    let mut denied = actor();
    denied.channel = "999".into();
    assert!(matches!(
        attempt(&core, &denied, Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Key("trollAccess"))
    ));
    let t = fake.target.lock().unwrap().take();
    assert!(matches!(
        attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Key("trollForeground"))
    ));
    *fake.target.lock().unwrap() = t;
    for offline in [None, Some(false)] {
        assert!(matches!(
            attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, offline).await,
            Err(Error::Key("trollLiveRequired"))
        ));
    }
    assert!(matches!(
        attempt(&core, &actor(), Choice::Named(Kind::Jump), 0, Some(true)).await,
        Err(Error::Key("trollInputUnavailable"))
    ));
    assert!(calls.try_recv().is_err());
    let mut cards = core.relay_tx.subscribe();
    let ok = attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true))
        .await
        .unwrap();
    assert!(ok.next >= 30000);
    assert_eq!(calls.try_recv().unwrap(), Action::Ink { seconds: 2 });
    let crate::model::RelayEvent::Notification(card) = cards.try_recv().unwrap() else {
        panic!("missing completed action");
    };
    assert_eq!(card.author.username, "Test viewer");
    assert!(card.text.contains("Fixture ink"));
    assert!(!card.text.contains("Test viewer"));
    assert!(matches!(
        attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Cooldown(_))
    ));
    assert!(
        !AppCore::load(dir.path().join("config.json"))
            .unwrap()
            .game_troll
            .status()
            .armed
    );
}

#[tokio::test]
async fn panic_or_early_countdown_cannot_execute_close_and_no_cancelled_spin_is_charged() {
    let (_dir, core, fake, mut calls) = fixture(settings(&[Kind::Ink]), true, false, None).await;
    core.game_troll.arm(true, || false).unwrap();
    let mut cards = core.relay_tx.subscribe();
    let close = tokio::spawn({
        let core = core.clone();
        async move { attempt(&core, &actor(), Choice::Roulette, seed(true), Some(true)).await }
    });
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), calls.recv())
            .await
            .unwrap()
            .unwrap(),
        Action::CloseCountdown
    );
    assert!(cards.try_recv().is_err());
    assert!(matches!(
        attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Key("trollBusy"))
    ));
    core.set_outputs_paused(true).await;
    assert!(matches!(
        close.await.unwrap(),
        Err(Error::Key("trollCancelled"))
    ));
    assert!(calls.try_recv().is_err());
    assert!(fake.stops.load(AtomicOrdering::Relaxed) > 0);
    assert!(!core.game_troll.status().armed);
    core.set_outputs_paused(false).await;
    core.game_troll.arm(true, || false).unwrap();
    assert!(
        attempt(&core, &actor(), Choice::Roulette, seed(false), Some(true))
            .await
            .is_ok()
    );
    let (_dir, early_core, _, mut calls) = fixture(settings(&[Kind::Ink]), true, true, None).await;
    early_core.game_troll.arm(true, || false).unwrap();
    assert!(matches!(
        attempt(
            &early_core,
            &actor(),
            Choice::Roulette,
            seed(true),
            Some(true)
        )
        .await,
        Err(Error::Key("trollCancelled"))
    ));
    assert_eq!(calls.try_recv().unwrap(), Action::CloseCountdown);
    assert!(calls.try_recv().is_err());
}
#[tokio::test]
async fn only_a_full_countdown_and_the_same_foreground_identity_can_precede_a_fake_close() {
    let (_dir, core, _fake, mut calls) = fixture(settings(&[Kind::Ink]), true, false, None).await;
    core.game_troll.arm(true, || false).unwrap();
    let started = tokio::time::Instant::now();
    assert!(
        attempt(&core, &actor(), Choice::Roulette, seed(true), Some(true))
            .await
            .is_ok()
    );
    assert!(started.elapsed() >= Duration::from_secs(5));
    assert_eq!(calls.try_recv().unwrap(), Action::CloseCountdown);
    assert_eq!(calls.try_recv().unwrap(), Action::CloseGame);
}
#[tokio::test]
async fn focus_loss_disarm_and_shutdown_interrupt_work_and_leave_other_members_cooldowns_untouched()
{
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let (_dir, core, fake, mut calls) =
        fixture(settings(&[Kind::Ink]), true, false, Some(gate.clone())).await;
    for exit in [false, true] {
        core.game_troll.arm(true, || false).unwrap();
        let action = tokio::spawn({
            let core = core.clone();
            async move { attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await }
        });
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), calls.recv())
                .await
                .unwrap()
                .unwrap(),
            Action::Ink { seconds: 2 }
        );
        if exit {
            core.game_troll.shutdown();
            assert!(matches!(
                action.await.unwrap(),
                Err(Error::Key("trollCancelled"))
            ));
            assert!(core.game_troll.arm(true, || false).is_err());
        } else {
            let target = fake.target.lock().unwrap().take();
            gate.add_permits(1);
            assert!(matches!(
                action.await.unwrap(),
                Err(Error::Key("trollForeground"))
            ));
            *fake.target.lock().unwrap() = target;
            gate.acquire().await.unwrap().forget();
            // The effect reached the game before it failed: it still costs its cooldown.
            assert!(matches!(
                attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await,
                Err(Error::Cooldown(_))
            ));
            core.game_troll.lock().ledger = Default::default();
            core.game_troll.arm(false, || false).unwrap();
        }
    }
}

#[test]
fn the_reply_deadline_outlasts_the_longest_effect() {
    // A live test cut a 20-second jump after 6 seconds.
    for kind in Kind::ALL {
        let longest = Duration::from_secs((*kind.seconds().end()).into());
        assert!(REPLY_DEADLINE > longest, "{kind:?}");
    }
}

#[tokio::test]
async fn action_names_and_original_author_obey_notification_filters_before_any_effect() {
    let (_dir, core, _, mut calls) = fixture(settings(&[Kind::Ink]), true, false, None).await;
    core.config.write().await.privacy_concepts = vec![crate::privacy::ForbiddenConcept {
        canonical: "fixture".into(),
        aliases: vec![],
        regexes: vec![],
    }];
    core.game_troll.arm(true, || false).unwrap();
    assert!(matches!(
        attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Key("trollFiltered"))
    ));
    assert!(calls.try_recv().is_err());
    core.config.write().await.privacy_concepts.clear();
    core.config.write().await.show_author = false;
    let mut cards = core.relay_tx.subscribe();
    attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true))
        .await
        .unwrap();
    let crate::model::RelayEvent::Notification(card) = cards.try_recv().unwrap() else {
        panic!("missing anonymous card")
    };
    assert_eq!(card.author.username, "Anonymous");
    assert!(!card.text.contains("Test viewer"));
}

#[tokio::test]
async fn soft_pause_cancels_preflight_and_rejects_new_actions_without_replay_or_disarm() {
    let mut cfg = settings(&[Kind::Ink]);
    cfg.live_only = true;
    let (_dir, core, _, mut calls) = fixture(cfg, true, false, None).await;
    core.game_troll.arm(true, || false).unwrap();
    let (observed, mut probes) = mpsc::unbounded_channel();
    let pending = tokio::spawn({
        let core = core.clone();
        async move {
            run(
                &core,
                &actor(),
                Choice::Named(Kind::Ink),
                core.game_troll.received(),
                0,
                |_| {
                    observed.send(()).unwrap();
                    std::future::pending::<Option<bool>>()
                },
                &mut "unknown",
            )
            .await
        }
    });
    tokio::time::timeout(Duration::from_secs(2), probes.recv())
        .await
        .unwrap()
        .unwrap();
    crate::reactions::change_soft_pause(&core, Some(true))
        .await
        .unwrap();
    assert!(matches!(
        pending.await.unwrap(),
        Err(Error::Key("trollCancelled"))
    ));
    assert!(core.game_troll.status().armed);
    assert!(matches!(
        attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Key("livePaused"))
    ));
    crate::reactions::change_soft_pause(&core, Some(false))
        .await
        .unwrap();
    assert!(calls.try_recv().is_err());
    attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true))
        .await
        .unwrap();
    assert_eq!(calls.try_recv().unwrap(), Action::Ink { seconds: 2 });
}

#[tokio::test]
async fn soft_pause_allows_an_action_already_started_to_finish_and_filters_private_overlay_text() {
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let (_dir, core, _, mut calls) = fixture(
        settings(&[Kind::FakeAlert]),
        true,
        false,
        Some(gate.clone()),
    )
    .await;
    core.game_troll.arm(true, || false).unwrap();
    core.config.write().await.privacy_concepts = vec![crate::privacy::ForbiddenConcept {
        canonical: "connection lost".into(),
        aliases: vec![],
        regexes: vec![],
    }];
    assert!(matches!(
        attempt(
            &core,
            &actor(),
            Choice::Named(Kind::FakeAlert),
            0,
            Some(true)
        )
        .await,
        Err(Error::Key("trollFiltered"))
    ));
    assert!(calls.try_recv().is_err());
    core.config.write().await.privacy_concepts.clear();
    let mut events = core.relay_tx.subscribe();
    let active = tokio::spawn({
        let core = core.clone();
        async move {
            attempt(
                &core,
                &actor(),
                Choice::Named(Kind::FakeAlert),
                0,
                Some(true),
            )
            .await
        }
    });
    assert_eq!(
        calls.recv().await.unwrap(),
        Action::FakeAlert { seconds: 2 }
    );
    crate::reactions::change_soft_pause(&core, Some(true))
        .await
        .unwrap();
    gate.add_permits(1);
    assert!(active.await.unwrap().is_ok());
    assert!(core.game_troll.status().armed);
    assert!(events.try_recv().is_err());
    crate::reactions::change_soft_pause(&core, Some(false))
        .await
        .unwrap();
    let crate::model::RelayEvent::Notification(card) = events.try_recv().unwrap() else {
        panic!("expected completed receipt");
    };
    assert!(card.game_troll_receipt);
    let restored: crate::model::NotificationEvent =
        serde_json::from_value(serde_json::to_value(card).unwrap()).unwrap();
    assert!(
        !restored.game_troll_receipt,
        "incoming JSON cannot grant the server-only receipt marker"
    );
}

#[tokio::test]
async fn soft_pause_also_discards_a_dispatched_but_unpainted_visual() {
    let (_dir, core, fake, mut visible) = fixture(settings(&[Kind::Ink]), false, false, None).await;
    core.game_troll.arm(true, || false).unwrap();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    *fake.preparation.lock().unwrap() = Some(gate.clone());
    let pending = tokio::spawn({
        let core = core.clone();
        async move { attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await }
    });
    tokio::time::timeout(Duration::from_secs(2), fake.entered.notified())
        .await
        .unwrap();
    crate::reactions::change_soft_pause(&core, Some(true))
        .await
        .unwrap();
    crate::reactions::change_soft_pause(&core, Some(false))
        .await
        .unwrap();
    gate.add_permits(1);
    assert!(matches!(
        pending.await.unwrap(),
        Err(Error::Key("trollCancelled"))
    ));
    assert!(visible.try_recv().is_err());
    assert!(
        attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn the_announcement_privacy_and_ai_checks_can_refuse_before_an_action() {
    use crate::ai::advice::{AiAdvice, AiVerdict};
    let (_dir, core, _, mut calls) = fixture(settings(&[Kind::Ink]), false, false, None).await;
    core.game_troll.arm(true, || false).unwrap();
    core.config.write().await.privacy_scan_enabled = true;
    let mut private = actor();
    private.identity.username = "4242 4242 4242 4242".into();
    assert!(matches!(
        attempt(&core, &private, Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Key("trollFiltered"))
    ));
    {
        let mut cfg = core.config.write().await;
        cfg.ai.watch_messages = true;
        cfg.ai.provider = Some(crate::ai::AiProvider::Anthropic);
    }
    core.ai_watch_stub.lock().unwrap().answer = Some(AiAdvice::Done {
        verdict: AiVerdict::ClearProblem,
        categories: vec![],
        reason: "Fixture".into(),
    });
    assert!(matches!(
        attempt(&core, &actor(), Choice::Named(Kind::Ink), 0, Some(true)).await,
        Err(Error::Key("trollFiltered"))
    ));
    assert!(calls.try_recv().is_err());
    assert_eq!(core.ai_watch_stub.lock().unwrap().sent.len(), 1);
    let mut unknown = actor();
    unknown.staff = None;
    assert!(
        attempt(&core, &unknown, Choice::Named(Kind::Ink), 0, Some(true))
            .await
            .is_ok()
    );
    assert_eq!(
        core.ai_watch_stub.lock().unwrap().sent.len(),
        1,
        "unknown senders must stay off external AI providers"
    );
}

#[test]
fn the_strict_visual_only_pool_omits_close_before_even_a_zero_roll() {
    struct Zero;
    impl rand::RngCore for Zero {
        fn next_u32(&mut self) -> u32 {
            0
        }
        fn next_u64(&mut self) -> u64 {
            0
        }
        fn fill_bytes(&mut self, data: &mut [u8]) {
            data.fill(0);
        }
    }
    let cfg = settings(&[Kind::Jump, Kind::Ink]);
    let mut book = Ledger::default();
    let result = book
        .select(
            Catalogue {
                settings: &cfg,
                game: &cfg.games[0],
                input: false,
            },
            Choice::Roulette,
            MEMBER,
            0,
            &mut Zero,
        )
        .unwrap();
    assert_eq!(cfg.roulette_close_percent, 1.0);
    assert_eq!(result.kind, Some(Kind::Ink));
    assert_eq!(result.action, Action::Ink { seconds: 2 });
    assert_eq!(
        book.select(
            Catalogue {
                settings: &cfg,
                game: &cfg.games[0],
                input: true
            },
            Choice::Roulette,
            MEMBER,
            0,
            &mut Zero
        )
        .unwrap()
        .action,
        Action::CloseGame
    );
}

#[tokio::test]
async fn closing_roulette_rechecks_live_after_the_countdown_without_charging_a_refusal() {
    let mut cfg = settings(&[Kind::Ink]);
    cfg.live_only = true;
    let (_dir, core, _, mut calls) = fixture(cfg, true, false, None).await;
    core.game_troll.arm(true, || false).unwrap();
    let probes = AtomicUsize::new(0);
    core.startup_obs_port.send_replace(Some(14455));
    let result = run(
        &core,
        &actor(),
        Choice::Roulette,
        core.game_troll.received(),
        seed(true),
        |port| {
            assert_eq!(port, 14455);
            std::future::ready(Some(probes.fetch_add(1, AtomicOrdering::Relaxed) == 0))
        },
        &mut "unknown",
    )
    .await;
    assert!(matches!(result, Err(Error::Key("trollLiveRequired"))));
    assert_eq!(probes.load(AtomicOrdering::Relaxed), 2);
    assert_eq!(calls.try_recv().unwrap(), Action::CloseCountdown);
    assert!(calls.try_recv().is_err());
    assert!(
        attempt(&core, &actor(), Choice::Roulette, seed(false), Some(true))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn live_only_queries_the_configured_obs_setup_port_and_uses_the_moderation_port_as_fallback()
{
    let mut cfg = settings(&[Kind::Ink]);
    cfg.live_only = true;
    let (_dir, core, _, mut calls) = fixture(cfg, false, false, None).await;
    core.config.write().await.moderation.live_obs_port = 14460;
    core.game_troll.arm(true, || false).unwrap();
    for (saved, expected) in [(None, 14460), (Some(0), 14460), (Some(14455), 14455)] {
        core.startup_obs_port.send_replace(saved);
        let refused = run(
            &core,
            &actor(),
            Choice::Named(Kind::Ink),
            core.game_troll.received(),
            0,
            |port| {
                assert_eq!(port, expected);
                std::future::ready(None)
            },
            &mut "unknown",
        )
        .await;
        assert!(matches!(refused, Err(Error::Key("trollLiveRequired"))));
    }
    assert!(calls.try_recv().is_err());
}

#[tokio::test]
async fn discord_ack_from_a_previous_arm_or_pause_generation_cannot_run_after_resume() {
    use axum::{
        Json, Router,
        http::{Method, StatusCode, Uri},
        response::IntoResponse,
    };
    use serde_json::{Value, json};
    use serenity::all::{ApplicationId, CommandInteraction, Member, Message, RoleId, UserId};

    let (_dir, core, _, mut calls) = fixture(settings(&[Kind::Ink]), false, false, None).await;
    core.game_troll.arm(true, || false).unwrap();
    let ack_gate = Arc::new(tokio::sync::Semaphore::new(0));
    let (observed, mut requests) = mpsc::unbounded_channel();
    let gate = ack_gate.clone();
    let app = Router::new().fallback(move |method: Method, uri: Uri, Json(body): Json<Value>| {
        let gate = gate.clone();
        let observed = observed.clone();
        async move {
            let ack = uri.path().ends_with("/callback");
            observed.send((method, ack, body)).unwrap();
            if ack {
                gate.acquire().await.unwrap().forget();
                StatusCode::NO_CONTENT.into_response()
            } else {
                Json(Message::default()).into_response()
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = Arc::new(
        serenity::http::HttpBuilder::new("offline-troll-ack")
            .application_id(ApplicationId::new(72))
            .proxy(format!("http://{address}"))
            .ratelimiter_disabled(true)
            .build(),
    );
    let mut member = Member::default();
    member.user.id = UserId::new(MEMBER);
    member.user.name = "Test viewer".into();
    member.roles.push(RoleId::new(ROLE.parse().unwrap()));
    let command = || {
        serde_json::from_value::<CommandInteraction>(json!({"id":"71","application_id":"72","guild_id":"59","member":member,
        "channel_id":CHANNEL,"token":"fixture","version":1,"locale":"en-US","entitlements":[],"attachment_size_limit":1024,
        "data":{"id":"73","name":"relay","type":1,"options":[{"name":"troll","type":1,"options":[{"name":"choice","type":3,"value":"ink"}]}]}})).unwrap()
    };

    for barrier in [
        "panic",
        "disarm",
        "pause",
        "initially-disarmed",
        "initially-paused",
        "fresh",
    ] {
        if barrier == "initially-disarmed" {
            core.game_troll.disarm();
        }
        if barrier == "initially-paused" {
            crate::reactions::change_soft_pause(&core, Some(true))
                .await
                .unwrap();
        }
        let handler = tokio::spawn({
            let core = core.clone();
            let http = http.clone();
            let cmd = command();
            async move {
                crate::bot::game_troll::handle_command(&core, &http, &cmd).await;
            }
        });
        let (method, is_callback, body) =
            tokio::time::timeout(Duration::from_secs(2), requests.recv())
                .await
                .unwrap()
                .unwrap();
        assert_eq!(method, Method::POST);
        assert!(is_callback);
        assert_eq!(body["type"], 5);
        assert!(calls.try_recv().is_err());
        match barrier {
            "panic" => {
                core.set_outputs_paused(true).await;
                core.set_outputs_paused(false).await;
                core.game_troll.arm(true, || false).unwrap();
            }
            "disarm" => {
                core.game_troll.disarm();
                core.game_troll.arm(true, || false).unwrap();
            }
            "pause" => {
                crate::reactions::change_soft_pause(&core, Some(true))
                    .await
                    .unwrap();
                crate::reactions::change_soft_pause(&core, Some(false))
                    .await
                    .unwrap();
            }
            "initially-disarmed" => {
                core.game_troll.arm(true, || false).unwrap();
            }
            "initially-paused" => {
                crate::reactions::change_soft_pause(&core, Some(false))
                    .await
                    .unwrap();
            }
            _ => {}
        }
        ack_gate.add_permits(1);
        let (method, is_callback, body) =
            tokio::time::timeout(Duration::from_secs(2), requests.recv())
                .await
                .unwrap()
                .unwrap();
        assert_eq!(method, Method::PATCH);
        assert!(!is_callback);
        assert_eq!(body["allowed_mentions"]["parse"], json!([]));
        handler.await.unwrap();
        if barrier == "fresh" {
            assert_eq!(calls.try_recv().unwrap(), Action::Ink { seconds: 2 });
            assert!(body["content"].as_str().unwrap().contains("<t:"));
        } else {
            assert_eq!(
                body["content"],
                crate::poll::label("en", "trollCancelled"),
                "{barrier}"
            );
            assert!(calls.try_recv().is_err(), "{barrier}");
        }
    }
    server.abort();
}

#[cfg(windows)]
#[test]
fn process_exit_probe_child() {
    let Some(marker) = std::env::var_os("RELAY_UNIT_TROLL_EXIT_MARKER") else {
        return;
    };
    struct ExitProbe(std::path::PathBuf);
    impl Platform for ExitProbe {
        fn foreground(&self) -> Option<Target> {
            panic!("exit release should never request a window")
        }
        fn input_available(&self) -> bool {
            panic!("exit release must not query an input desktop")
        }
        fn run<'a>(
            &'a self,
            _: &'a Target,
            _: &'a Action,
            _: watch::Receiver<bool>,
            _: &'a str,
        ) -> BoxFuture<'a, Result<(), &'static str>> {
            panic!("exit release should never start an action")
        }
        fn stop(&self) {
            panic!("the CRT callback must not touch the visual/event-loop shutdown path");
        }
        fn release_input(&self) {
            std::fs::write(&self.0, b"released").unwrap();
        }
    }
    assert!(register_exit_release(Arc::new(ExitProbe(marker.into()))));
    if std::env::var_os("RELAY_UNIT_TROLL_EXPLICIT_EXIT").is_some() {
        // This is the same exit entry point used by the tray and the updater.
        crate::exit_application(|| std::process::exit(0));
    }
    // Return through the test harness and the CRT. Bare ExitProcess/forced
    // termination bypasses CRT handlers on Windows.
}

#[cfg(windows)]
#[test]
fn ordinary_process_exit_runs_key_only_cleanup_without_tauri_or_tokio() {
    let dir = tempfile::tempdir().unwrap();
    for explicit in [false, true] {
        let marker = dir
            .path()
            .join(if explicit { "explicit" } else { "returned" });
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "game_troll::tests::process_exit_probe_child",
                "--nocapture",
            ])
            .env("RELAY_UNIT_TROLL_EXIT_MARKER", &marker)
            .current_dir(dir.path());
        if explicit {
            child.env("RELAY_UNIT_TROLL_EXPLICIT_EXIT", "yes");
        } else {
            child.env_remove("RELAY_UNIT_TROLL_EXPLICIT_EXIT");
        }
        let result = child.output().unwrap();
        assert!(result.status.success(), "{:?}", result.status);
        assert_eq!(std::fs::read(marker).unwrap(), b"released");
    }
}

#[test]
fn running_cooldowns_survive_a_restart_on_the_wall_clock() {
    let mut settings = settings(&[Kind::Ink]);
    settings.global_cooldown_seconds = 0;
    settings.member_cooldown_seconds = 7 * 86_400;
    settings.effects[0].cooldown_seconds = 60;
    settings.validate().unwrap();
    let catalogue = Catalogue {
        settings: &settings,
        game: &settings.games[0],
        input: true,
    };
    let ink = Choice::Named(Kind::Ink);
    let mut before = Ledger::default();
    before.charge(catalogue, ink, Some(Kind::Ink), MEMBER, 5_000);
    // Saved 1 s after the charge, restored on a fresh clock 2 s later on the wall clock.
    let saved = before.saved(6_000, 1_000_000_000);
    let saved: policy::SavedCooldowns =
        serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
    let mut after = Ledger::default();
    after.restore(saved, 0, 1_000_002_000);
    let select = |book: &mut Ledger, member, now| {
        book.select(catalogue, ink, member, now, &mut StdRng::seed_from_u64(0))
            .map(|_| ())
    };
    let week = 7 * 86_400_000;
    assert_eq!(
        select(&mut after, MEMBER, 0).unwrap_err(),
        Error::Cooldown(5_000 + week - 6_000 - 2_000)
    );
    // Another member waits only for the rest of the effect's own minute.
    assert_eq!(
        select(&mut after, MEMBER + 1, 0).unwrap_err(),
        Error::Cooldown(5_000 + 60_000 - 8_000)
    );
    assert!(select(&mut after, MEMBER + 1, 60_000).is_ok());
    // Deadlines already over are not saved.
    assert_eq!(
        before.saved(5_000 + week, 0),
        policy::SavedCooldowns::default()
    );
}

#[tokio::test]
async fn unlisted_target_losing_full_screen_during_live_check_is_refused() {
    let mut cfg = settings(&[Kind::Jump]);
    cfg.any_full_screen_game = true;
    cfg.live_only = true;
    let (_dir, core, fake, mut calls) = fixture(cfg, true, false, None).await;
    fake.target.lock().unwrap().as_mut().unwrap().exe = "C:\\Games\\other.exe".into();
    fake.full_screen.store(true, AtomicOrdering::SeqCst);
    core.game_troll.arm(true, || false).unwrap();
    let result = run(
        &core,
        &actor(),
        Choice::Named(Kind::Jump),
        core.game_troll.received(),
        0,
        |_| async {
            fake.full_screen.store(false, AtomicOrdering::SeqCst);
            Some(true)
        },
        &mut "unknown",
    )
    .await;
    assert!(matches!(result, Err(Error::Key("trollForeground"))));
    assert!(calls.try_recv().is_err());
}

#[tokio::test]
async fn startup_retry_limit_does_not_disable_manual_arming_or_ready_saves() {
    let mut cfg = settings(&[Kind::Jump]);
    cfg.stay_armed = true;
    let (_dir, core, fake, _rx) = fixture(cfg, false, false, None).await;
    let runtime = &core.game_troll;
    let mut attempts = 0;
    let outcome = crate::retry_auto_arm(Duration::ZERO, || {
        attempts += 1;
        if attempts > 60 {
            return None;
        }
        runtime.auto_arm(|| false)
    })
    .await;
    assert_eq!(attempts, 60);
    assert_eq!(outcome, "input unavailable after 60 retries");
    assert!(!runtime.status().armed);
    fake.input.store(true, AtomicOrdering::SeqCst);
    assert!(runtime.arm(true, || false).unwrap().armed);
    core.update_config(|cfg| cfg.game_troll.member_cooldown_seconds += 1)
        .await
        .unwrap();
    assert!(runtime.status().armed);
    let mut calls = 0;
    let result = crate::retry_auto_arm(Duration::ZERO, || {
        calls += 1;
        if calls < 60 {
            Some(Err(Error::Key("trollInputUnavailable")))
        } else {
            runtime.auto_arm(|| false)
        }
    })
    .await;
    assert_eq!((calls, result), (60, "armed"));
}
