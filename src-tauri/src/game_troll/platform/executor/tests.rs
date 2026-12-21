use super::*;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI32},
};

fn game() -> Target {
    Target {
        full_screen_only: false,
        hwnd: 10,
        pid: 20,
        started: 30,
        exe: PathBuf::from("fixture-game.exe"),
    }
}
struct Fake {
    target: Mutex<Option<Target>>,
    after_send: Mutex<Option<Option<Target>>>,
    cancel_after_send: Mutex<Option<watch::Sender<bool>>>,
    panic_on_check: AtomicBool,
    panic_before_send: AtomicBool,
    preflight: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    postflight: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    physically_down: Mutex<HashSet<Key>>,
    synthetic: Mutex<HashSet<Key>>,
    events: Mutex<Vec<Input>>,
    acceptance: Mutex<VecDeque<usize>>,
    available: AtomicBool,
    readable: AtomicBool,
    full_screen: AtomicBool,
    pointer_on_game: AtomicBool,
    cursor_x: AtomicI32,
    cursor_y: AtomicI32,
    visual_open: AtomicBool,
    may_paint: AtomicBool,
    countdown_attested: AtomicBool,
    paint_delay_ms: AtomicU64,
    dismissals: Mutex<Vec<u64>>,
    ended: Mutex<Vec<Target>>,
    may_end: AtomicBool,
    slow_check: AtomicBool,
    /// Native hard hide landing this long before the executor's deadline.
    hide_early: Mutex<Option<(Duration, Instant)>>,
}
impl Fake {
    fn new() -> Self {
        Self {
            target: Mutex::new(Some(game())),
            after_send: Mutex::new(None),
            cancel_after_send: Mutex::new(None),
            panic_on_check: AtomicBool::new(false),
            panic_before_send: AtomicBool::new(false),
            preflight: Mutex::new(None),
            postflight: Mutex::new(None),
            physically_down: Mutex::new(HashSet::new()),
            synthetic: Mutex::new(HashSet::new()),
            events: Mutex::new(vec![]),
            acceptance: Mutex::new(VecDeque::new()),
            available: AtomicBool::new(true),
            readable: AtomicBool::new(true),
            full_screen: AtomicBool::new(true),
            pointer_on_game: AtomicBool::new(true),
            cursor_x: AtomicI32::new(3000),
            cursor_y: AtomicI32::new(3000),
            visual_open: AtomicBool::new(false),
            may_paint: AtomicBool::new(true),
            countdown_attested: AtomicBool::new(true),
            paint_delay_ms: AtomicU64::new(0),
            dismissals: Mutex::new(vec![]),
            ended: Mutex::new(vec![]),
            may_end: AtomicBool::new(true),
            slow_check: AtomicBool::new(false),
            hide_early: Mutex::new(None),
        }
    }
}
impl Fake {
    fn accept(&self, events: &[Input]) -> usize {
        let accepted = self
            .acceptance
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(events.len())
            .min(events.len());
        for event in &events[..accepted] {
            self.events.lock().unwrap().push(*event);
            match *event {
                Input::Down(k) => {
                    self.synthetic.lock().unwrap().insert(k);
                }
                Input::Up(k) => {
                    self.synthetic.lock().unwrap().remove(&k);
                }
                Input::Move(x, y) => {
                    self.cursor_x.fetch_add(x, Ordering::SeqCst);
                    self.cursor_y.fetch_add(y, Ordering::SeqCst);
                }
                Input::Wheel(_) => {}
            }
        }
        accepted
    }
}
impl Device for Fake {
    fn window_in_front(&self, target: &Target) -> bool {
        self.foreground()
            .is_some_and(|window| window.hwnd == target.hwnd && window.pid == target.pid)
    }
    fn full_screen(&self, _: &Target) -> bool {
        self.full_screen.load(Ordering::SeqCst)
    }
    fn foreground(&self) -> Option<Target> {
        self.target.lock().unwrap().clone()
    }
    fn input_available(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }
    fn down(&self, key: Key) -> Option<bool> {
        assert!(
            !self.panic_on_check.swap(false, Ordering::SeqCst),
            "simulated key-state panic"
        );
        self.readable.load(Ordering::SeqCst).then(|| {
            self.physically_down.lock().unwrap().contains(&key)
                || self.synthetic.lock().unwrap().contains(&key)
        })
    }
    fn other_key_down(&self, owned: &[Key]) -> Option<bool> {
        self.readable.load(Ordering::SeqCst).then(|| {
            self.physically_down
                .lock()
                .unwrap()
                .iter()
                .chain(self.synthetic.lock().unwrap().iter())
                .any(|key| !owned.contains(key))
        })
    }
    fn send(
        &self,
        target: &Target,
        events: &[Input],
        _owned: &[Key],
        active: &dyn Fn() -> bool,
        commit: &Submit<'_>,
    ) -> Dispatch {
        if !self.on_target(target) {
            return Dispatch {
                accepted: 0,
                target_unchanged: false,
            };
        }
        let preflight = self.preflight.lock().unwrap().take();
        if let Some(preflight) = preflight {
            preflight();
        }
        if !active() {
            return Dispatch {
                accepted: 0,
                target_unchanged: true,
            };
        }
        let accepted = commit(&|| {
            assert!(
                !self.panic_before_send.swap(false, Ordering::SeqCst),
                "simulated panic at the final send"
            );
            self.accept(events)
        });
        if let Some(postflight) = self.postflight.lock().unwrap().take() {
            postflight();
        }
        if let Some(cancel) = self.cancel_after_send.lock().unwrap().take() {
            cancel.send_replace(true);
        }
        if let Some(next) = self.after_send.lock().unwrap().take() {
            *self.target.lock().unwrap() = next;
        }
        Dispatch {
            accepted,
            target_unchanged: self.on_target(target),
        }
    }
    fn release(&self, keys: &[Key]) -> usize {
        self.accept(&keys.iter().copied().map(Input::Up).collect::<Vec<_>>())
    }
    fn pointer_allows(&self, target: &Target, x: i32, y: i32) -> bool {
        self.foreground().as_ref() == Some(target)
            && self.pointer_on_game.load(Ordering::SeqCst)
            && (0..6000).contains(&(self.cursor_x.load(Ordering::SeqCst) + x))
            && (0..6000).contains(&(self.cursor_y.load(Ordering::SeqCst) + y))
    }
    fn end_process(&self, target: &Target, active: &dyn Fn() -> bool) -> bool {
        let preflight = self.preflight.lock().unwrap().take();
        if let Some(preflight) = preflight {
            preflight();
        }
        // Like the native side: identity and the gate are checked after the slow preflight.
        if self.foreground().as_ref() != Some(target)
            || !active()
            || !self.may_end.load(Ordering::SeqCst)
        {
            return false;
        }
        self.ended.lock().unwrap().push(target.clone());
        true
    }
    fn present<'a>(
        &'a self,
        _: u64,
        _: &'a Target,
        _: visual::Kind,
        seconds: u8,
        _: &'a str,
        reveal: Reveal,
    ) -> BoxFuture<'a, Result<Instant, &'static str>> {
        Box::pin(async move {
            if !self.may_paint.load(Ordering::SeqCst) {
                return Err("trollUnavailable");
            }
            let start = reveal.begin()?;
            if let Some((early, end)) = self.hide_early.lock().unwrap().as_mut() {
                *end = start + Duration::from_secs(seconds.into()) - *early;
            }
            self.visual_open.store(true, Ordering::SeqCst);
            let delay = self.paint_delay_ms.load(Ordering::SeqCst);
            if delay == 0 {
                Ok(start)
            } else {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                Ok(Instant::now())
            }
        })
    }
    fn countdown_complete(
        &self,
        _id: u64,
        _target: &Target,
        _start: Instant,
        _duration: Duration,
    ) -> bool {
        self.countdown_attested.load(Ordering::Acquire)
    }
    fn still_showing(&self, _: u64, _: &Target) -> bool {
        if self.slow_check.load(Ordering::SeqCst) {
            // A Windows check still running when the hard timer hides the effect.
            let until = std::time::Instant::now() + Duration::from_secs(3);
            while self.visual_open.load(Ordering::SeqCst) && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let hidden_early = self
            .hide_early
            .lock()
            .unwrap()
            .is_some_and(|(_, end)| Instant::now() >= end);
        self.visual_open.load(Ordering::SeqCst) && !hidden_early
    }
    fn dismiss(&self, id: u64) {
        self.visual_open.store(false, Ordering::SeqCst);
        self.dismissals.lock().unwrap().push(id);
    }
}
fn runner() -> Arc<Runner<Fake>> {
    Arc::new(Runner::new(Fake::new()))
}
fn hold() -> Action {
    Action::Hold {
        key: "W".into(),
        seconds: 2,
    }
}
fn start(
    r: &Arc<Runner<Fake>>,
    action: Action,
) -> (
    watch::Sender<bool>,
    tokio::task::JoinHandle<Result<(), &'static str>>,
) {
    let (tx, rx) = watch::channel(false);
    let r = r.clone();
    (
        tx,
        tokio::spawn(async move { r.run(&game(), &action, rx, "en").await }),
    )
}
async fn until(test: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(2), async {
        while !test() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}
fn open_gate(cancel: &watch::Receiver<bool>) -> DispatchGate<'_> {
    DispatchGate {
        cancel,
        deadline: Instant::now() + Duration::from_secs(1),
        close: None,
    }
}
fn logged(r: &Runner<Fake>) -> Vec<Input> {
    r.device.events.lock().unwrap().clone()
}
fn ended(r: &Runner<Fake>) -> Vec<Target> {
    r.device.ended.lock().unwrap().clone()
}

#[test]
fn catalogue_has_only_bounded_approved_keys_relative_moves_and_wheel() {
    use Action::*;
    let cases = [
        (hold(), 2000),
        (
            Tap {
                key: "Space".into(),
            },
            100,
        ),
        (
            Dance {
                key: "Control".into(),
                seconds: 2,
            },
            2000,
        ),
        (
            Shake {
                seconds: 2,
                strength: 90,
            },
            2000,
        ),
        (Look { dy: -200 }, 400),
        (UTurn { dx: 850 }, 400),
        (
            Spin {
                dx: -800,
                seconds: 2,
            },
            2000,
        ),
        (Wheel { seconds: 2 }, 2000),
        (Ink { seconds: 5 }, 5000),
        (EmojiRain { seconds: 5 }, 5000),
        (FakeAlert { seconds: 3 }, 3000),
        (CloseCountdown, 5000),
        (CloseGame, 0),
    ];
    for (action, ms) in cases {
        let p = Plan::for_action(&action).unwrap();
        assert_eq!(p.duration.as_millis(), ms);
        assert!(p.duration <= MAX_ACTION);
        assert!(p.cues.iter().all(|c| u128::from(c.ms) <= ms));
        match action {
            Spin { dx, .. } | UTurn { dx } | Look { dy: dx } => {
                let steps: Vec<_> = p
                    .cues
                    .iter()
                    .flat_map(|c| &c.events)
                    .map(|e| match (*e, &action) {
                        (Input::Move(0, y), Look { .. }) => y,
                        (Input::Move(x, 0), Spin { .. } | UTurn { .. }) => x,
                        _ => panic!("a move on the wrong axis"),
                    })
                    .collect();
                // Look and U-turn reach the distance once, a spin every 500 ms, frame by frame.
                let turns = if matches!(action, Spin { .. }) { 4 } else { 1 };
                assert_eq!(steps.iter().sum::<i32>(), dx * turns);
                assert!(steps.len() > 20, "spread over frames");
                assert!(steps.iter().all(|x| x.signum() == dx.signum()));
                assert!(
                    steps
                        .iter()
                        .all(|x| x.unsigned_abs() <= (dx.unsigned_abs() * 16).div_ceil(400))
                );
            }
            Shake { .. } => {
                let moves: Vec<_> = p.cues.iter().flat_map(|c| &c.events).collect();
                assert!(moves.len() > 20, "a real shake");
                // One axis per jolt, between half and full strength.
                assert!(moves.iter().all(|e| matches!(
                    e,
                    Input::Move(-90..=-45 | 45..=90, 0) | Input::Move(0, -90..=-45 | 45..=90)
                )));
                let net = moves.iter().fold((0, 0), |(x, y), e| match e {
                    Input::Move(dx, dy) => (x + dx, y + dy),
                    _ => (x, y),
                });
                assert_eq!(net, (0, 0), "every jolt is undone");
            }
            Wheel { .. } => assert!(
                p.cues
                    .iter()
                    .flat_map(|c| &c.events)
                    .all(|e| matches!(e, Input::Wheel(-120 | 120)))
            ),
            Dance { .. } => assert!(p.cues.iter().enumerate().all(|(i, c)| c.events
                == [if i % 2 == 0 {
                    Input::Down(Key::Control)
                } else {
                    Input::Up(Key::Control)
                }])),
            CloseGame => assert!(p.cues.is_empty(), "ended as a process, never by keys"),
            _ => {}
        }
    }
    for bad in [
        "F4", "Alt", "Alt+Tab", "Win", "KeyS", "VolumeUp", "Enter", "abc",
    ] {
        assert!(Plan::for_action(&Tap { key: bad.into() }).is_err());
    }
    for sec in [0, 31, 255] {
        assert!(
            Plan::for_action(&Hold {
                key: "A".into(),
                seconds: sec
            })
            .is_err()
        );
    }
    for distance in [0, 12_501, -12_501] {
        assert!(Plan::for_action(&Look { dy: distance }).is_err());
        assert!(Plan::for_action(&UTurn { dx: distance }).is_err());
    }
    // A full half turn in GTA V is about 7200 counts: it must fit, in steps the encoder takes.
    let big = Plan::for_action(&UTurn { dx: 12_500 }).unwrap();
    assert!(
        big.cues
            .iter()
            .flat_map(|c| &c.events)
            .all(|e| matches!(e, Input::Move(1..=500, 0)))
    );
    // Effects last up to 30 seconds; the black screen at least five.
    let black = Plan::for_action(&BlackScreen { seconds: 30 }).unwrap();
    assert_eq!(black.duration, Duration::from_secs(30));
    assert_eq!(black.visual, Some(visual::Kind::Black));
    assert!(black.cues.is_empty());
    assert_eq!(
        Plan::for_action(&FakeAlert { seconds: 30 })
            .unwrap()
            .duration,
        Duration::from_secs(30)
    );
    assert!(Plan::for_action(&FakeAlert { seconds: 31 }).is_err());
    for sec in [4, 31] {
        assert!(Plan::for_action(&BlackScreen { seconds: sec }).is_err());
    }
}

#[tokio::test]
async fn camera_moves_run_while_the_owner_holds_a_modifier_but_a_wheel_waits() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    r.device
        .physically_down
        .lock()
        .unwrap()
        .extend([Key::Shift, Key::Control, Key::Alt]);
    for action in [
        Action::Look { dy: -200 },
        Action::UTurn { dx: 850 },
        // An odd length once put the last undo on the end, past the dispatch budget.
        Action::Shake {
            seconds: 1,
            strength: 90,
        },
        Action::Shake {
            seconds: 3,
            strength: 90,
        },
    ] {
        assert_eq!(
            r.run(&game(), &action, rx.clone(), "en").await,
            Ok(()),
            "{action:?}"
        );
    }
    assert!(logged(&r).iter().all(|e| matches!(e, Input::Move(..))));
    assert!(
        r.run(&game(), &Action::Wheel { seconds: 1 }, rx, "en")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn physical_modifiers_preheld_or_unreadable_keys_never_get_pressed_or_released() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    for modifier in MODIFIERS {
        r.device.physically_down.lock().unwrap().insert(modifier);
        assert!(
            r.run(
                &game(),
                &Action::Tap { key: "Tab".into() },
                rx.clone(),
                "en"
            )
            .await
            .is_err()
        );
        r.device.physically_down.lock().unwrap().clear();
    }
    r.device
        .physically_down
        .lock()
        .unwrap()
        .insert(Key::Character(b'W'));
    assert!(r.run(&game(), &hold(), rx.clone(), "en").await.is_err());
    r.device.physically_down.lock().unwrap().clear();
    r.device.readable.store(false, Ordering::SeqCst);
    assert!(r.run(&game(), &hold(), rx, "en").await.is_err());
    assert!(logged(&r).is_empty());
}

#[tokio::test]
async fn accepted_taps_and_partial_send_errors_balance_only_relay_owned_keys() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    let k = Key::Character(b'7');
    r.run(&game(), &Action::Tap { key: "7".into() }, rx.clone(), "en")
        .await
        .unwrap();
    // A tap is released like a hold: one refused key-up is retried before the tap ends.
    r.device.acceptance.lock().unwrap().extend([1, 0, 1]);
    r.run(&game(), &Action::Tap { key: "7".into() }, rx.clone(), "en")
        .await
        .unwrap();
    r.device.acceptance.lock().unwrap().push_back(0);
    assert!(
        r.run(&game(), &Action::Tap { key: "7".into() }, rx, "en")
            .await
            .is_err()
    );
    r.stop();
    assert_eq!(
        logged(&r),
        [Input::Down(k), Input::Up(k), Input::Down(k), Input::Up(k)]
    );
    assert!(r.device.synthetic.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_refused_end_task_reports_unavailable_and_burns_the_one_use_permit() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    r.state().close_permit = Some(r.close_proof(&game(), &rx));
    r.device.may_end.store(false, Ordering::SeqCst);
    assert_eq!(
        r.run(&game(), &Action::CloseGame, rx.clone(), "en").await,
        Err("trollUnavailable")
    );
    assert!(r.state().close_permit.is_none());
    r.device.may_end.store(true, Ordering::SeqCst);
    assert_eq!(
        r.run(&game(), &Action::CloseGame, rx, "en").await,
        Err("trollCancelled")
    );
    assert!(ended(&r).is_empty());
    assert!(logged(&r).is_empty());
}

#[tokio::test]
async fn refusal_to_release_is_retained_and_stop_retries_only_the_still_owned_key() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    r.device.acceptance.lock().unwrap().extend([1, 0, 0, 0]);
    assert!(
        r.run(&game(), &Action::Tap { key: "A".into() }, rx, "en")
            .await
            .is_err()
    );
    assert_eq!(r.state().keys, [Key::Character(b'A')]);
    r.stop();
    r.stop();
    assert_eq!(
        logged(&r),
        [
            Input::Down(Key::Character(b'A')),
            Input::Up(Key::Character(b'A'))
        ]
    );
}

#[tokio::test]
async fn focus_loss_pid_reuse_panic_exit_and_dropped_task_release_held_keys() {
    let w = Key::Character(b'W');
    for scenario in 0..6 {
        let r = runner();
        let (cancel, task) = start(&r, hold());
        until(|| !logged(&r).is_empty()).await;
        assert_eq!(logged(&r), [Input::Down(w)]);
        match scenario {
            0 => r.device.target.lock().unwrap().as_mut().unwrap().hwnd += 1,
            1 => r.device.target.lock().unwrap().as_mut().unwrap().pid += 1,
            2 => r.device.target.lock().unwrap().as_mut().unwrap().started += 1,
            3 => {
                cancel.send(true).unwrap();
            }
            4 => r.stop(),
            _ => task.abort(),
        }
        if scenario == 5 {
            assert!(task.await.unwrap_err().is_cancelled());
        } else {
            assert!(task.await.unwrap().is_err());
        }
        assert_eq!(logged(&r), [Input::Down(w), Input::Up(w)]);
        r.stop();
        assert_eq!(logged(&r).len(), 2);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_native_hide_one_tick_before_the_deadline_still_completes_the_effect() {
    let r = runner();
    // Longer than one check interval, so a check always lands between the hide and the deadline.
    *r.device.hide_early.lock().unwrap() = Some((Duration::from_millis(40), Instant::now()));
    let (_tx, rx) = watch::channel(false);
    assert_eq!(
        r.run(&game(), &Action::FakeAlert { seconds: 1 }, rx, "en")
            .await,
        Ok(())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_check_running_when_the_effect_ends_still_completes_it() {
    let r = runner();
    r.device.slow_check.store(true, Ordering::SeqCst);
    let (_tx, rx) = watch::channel(false);
    assert_eq!(
        r.run(&game(), &Action::FakeAlert { seconds: 1 }, rx, "en")
            .await,
        Ok(())
    );
}

#[tokio::test]
async fn a_hovered_other_window_or_out_of_game_motion_refuses_without_moving_wheeling_or_clipping()
{
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    r.device.pointer_on_game.store(false, Ordering::SeqCst);
    assert!(
        r.run(&game(), &Action::Wheel { seconds: 2 }, rx.clone(), "en")
            .await
            .is_err()
    );
    assert!(
        r.run(&game(), &Action::UTurn { dx: 1 }, rx.clone(), "en")
            .await
            .is_err()
    );
    r.device.pointer_on_game.store(true, Ordering::SeqCst);
    r.device.cursor_x.store(5999, Ordering::SeqCst);
    assert!(
        r.run(&game(), &Action::UTurn { dx: 5 }, rx.clone(), "en")
            .await
            .is_err()
    );
    assert!(logged(&r).is_empty());
    r.device.cursor_x.store(3000, Ordering::SeqCst);
    let (_ctrl, spin) = start(
        &r,
        Action::Spin {
            dx: 400,
            seconds: 2,
        },
    );
    until(|| !logged(&r).is_empty()).await;
    r.device.pointer_on_game.store(false, Ordering::SeqCst);
    assert_eq!(spin.await.unwrap(), Err("trollForeground"));
    assert_eq!(logged(&r).len(), 1);
}

#[tokio::test]
async fn no_close_without_five_seconds_of_confirmed_visual_on_the_same_game_and_a_one_time_permit()
{
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    assert!(
        r.run(&game(), &Action::CloseGame, rx.clone(), "en")
            .await
            .is_err()
    );
    r.device.may_paint.store(false, Ordering::SeqCst);
    assert!(
        r.run(&game(), &Action::CloseCountdown, rx.clone(), "en")
            .await
            .is_err()
    );
    assert!(
        r.run(&game(), &Action::CloseGame, rx.clone(), "en")
            .await
            .is_err()
    );
    r.device.may_paint.store(true, Ordering::SeqCst);
    let (cancel, first) = start(&r, Action::CloseCountdown);
    until(|| r.device.visual_open.load(Ordering::SeqCst)).await;
    cancel.send(true).unwrap();
    assert!(first.await.unwrap().is_err());
    assert!(!r.device.visual_open.load(Ordering::SeqCst));
    assert!(
        r.run(&game(), &Action::CloseGame, rx.clone(), "en")
            .await
            .is_err()
    );
    assert!(ended(&r).is_empty());
    // Keys the owner holds while playing no longer matter: the close presses none.
    r.device
        .physically_down
        .lock()
        .unwrap()
        .extend([Key::Alt, Key::Character(b'W')]);
    let start = Instant::now();
    r.run(&game(), &Action::CloseCountdown, rx.clone(), "en")
        .await
        .unwrap();
    assert!(start.elapsed() >= Duration::from_secs(5));
    assert!(ended(&r).is_empty());
    r.run(&game(), &Action::CloseGame, rx.clone(), "en")
        .await
        .unwrap();
    assert!(r.run(&game(), &Action::CloseGame, rx, "en").await.is_err());
    assert_eq!(ended(&r), [game()]);
    assert!(logged(&r).is_empty());
}

#[tokio::test]
async fn loss_of_the_visual_fails_the_countdown_and_panic_releases_visual_only_actions() {
    let r = runner();
    let (_sender, job) = start(&r, Action::CloseCountdown);
    until(|| r.device.visual_open.load(Ordering::SeqCst)).await;
    r.device.visual_open.store(false, Ordering::SeqCst);
    assert!(job.await.unwrap().is_err());
    assert!(r.state().close_permit.is_none());
    for action in [
        Action::Ink { seconds: 5 },
        Action::EmojiRain { seconds: 5 },
        Action::FakeAlert { seconds: 3 },
    ] {
        let (_sender, job) = start(&r, action);
        until(|| r.device.visual_open.load(Ordering::SeqCst)).await;
        r.stop();
        assert!(!r.device.visual_open.load(Ordering::SeqCst));
        assert!(job.await.unwrap().is_err());
    }
}

#[tokio::test]
async fn alt_tab_keeps_a_screen_effect_running_but_never_the_close_countdown() {
    let r = runner();
    let (_tx, job) = start(&r, Action::Ink { seconds: 1 });
    until(|| r.device.visual_open.load(Ordering::SeqCst)).await;
    *r.device.target.lock().unwrap() = None;
    assert_eq!(job.await.unwrap(), Ok(()), "ends on time while away");
    assert!(!r.device.visual_open.load(Ordering::SeqCst));
    *r.device.target.lock().unwrap() = Some(game());
    let (_tx, job) = start(&r, Action::CloseCountdown);
    until(|| r.device.visual_open.load(Ordering::SeqCst)).await;
    *r.device.target.lock().unwrap() = None;
    assert_eq!(job.await.unwrap(), Err("trollForeground"));
    assert!(r.state().close_permit.is_none());
    assert!(logged(&r).is_empty());
}

#[tokio::test]
async fn capability_is_checked_for_both_normal_inputs_and_the_close_countdown() {
    let r = runner();
    r.device.available.store(false, Ordering::SeqCst);
    let (_tx, rx) = watch::channel(false);
    for action in [
        hold(),
        Action::CloseCountdown,
        Action::CloseGame,
        Action::Look { dy: 100 },
    ] {
        assert_eq!(
            r.run(&game(), &action, rx.clone(), "en").await,
            Err("trollInputUnavailable")
        );
    }
    assert!(logged(&r).is_empty());
    assert!(!r.device.visual_open.load(Ordering::SeqCst));
}

#[tokio::test]
async fn adding_a_physical_modifier_while_movement_is_held_stops_and_releases_only_movement() {
    let r = runner();
    let (_tx, job) = start(&r, hold());
    until(|| !logged(&r).is_empty()).await;
    r.device.physically_down.lock().unwrap().insert(Key::Alt);
    assert_eq!(job.await.unwrap(), Err("trollInputUnavailable"));
    assert_eq!(
        logged(&r),
        [
            Input::Down(Key::Character(b'W')),
            Input::Up(Key::Character(b'W'))
        ]
    );
    assert!(r.device.physically_down.lock().unwrap().contains(&Key::Alt));
}

#[tokio::test]
async fn modifier_binding_never_combines_with_an_owners_already_held_ordinary_key() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    r.device.physically_down.lock().unwrap().insert(Key::Tab);
    assert!(
        r.run(
            &game(),
            &Action::Tap {
                key: "Control".into()
            },
            rx.clone(),
            "en"
        )
        .await
        .is_err()
    );
    assert!(logged(&r).is_empty());
}

#[tokio::test]
async fn begun_receipt_records_actual_delivery_and_resets_on_stop() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    assert!(!r.started());
    r.run(&game(), &Action::Tap { key: "W".into() }, rx, "en")
        .await
        .unwrap();
    assert!(r.started());
    r.stop();
    assert!(!r.started());
}

#[tokio::test]
async fn a_close_proof_cannot_cross_cancellation_generations_or_an_intervening_foreground_change() {
    let r = runner();
    let (_first, first) = watch::channel(false);
    let (_other, other) = watch::channel(false);
    r.state().close_permit = Some(r.close_proof(&game(), &first));
    assert!(
        r.run(&game(), &Action::CloseGame, other, "en")
            .await
            .is_err()
    );
    r.state().close_permit = Some(r.close_proof(&game(), &first));
    *r.device.target.lock().unwrap() = None;
    until(|| {
        !r.state()
            .close_permit
            .as_ref()
            .unwrap()
            .valid
            .load(Ordering::SeqCst)
    })
    .await;
    *r.device.target.lock().unwrap() = Some(game());
    assert!(
        r.run(&game(), &Action::CloseGame, first, "en")
            .await
            .is_err()
    );
    assert!(logged(&r).is_empty());
}

#[tokio::test]
async fn stale_or_withdrawn_close_authorization_and_an_intervening_request_refuse_before_input() {
    let r = runner();
    let (sender, rx) = watch::channel(false);
    let mut stale = r.close_proof(&game(), &rx);
    stale.until = Instant::now();
    r.state().close_permit = Some(stale);
    assert_eq!(
        r.run(&game(), &Action::CloseGame, rx.clone(), "en").await,
        Err("trollCancelled")
    );
    r.state().close_permit = Some(r.close_proof(&game(), &rx));
    assert!(
        r.run(
            &game(),
            &Action::Hold {
                key: "F4".into(),
                seconds: 2
            },
            rx.clone(),
            "en"
        )
        .await
        .is_err()
    );
    assert_eq!(
        r.run(&game(), &Action::CloseGame, rx.clone(), "en").await,
        Err("trollCancelled")
    );
    r.state().close_permit = Some(r.close_proof(&game(), &rx));
    sender.send(true).unwrap();
    assert_eq!(
        r.run(&game(), &Action::CloseGame, rx, "en").await,
        Err("trollCancelled")
    );
    assert!(logged(&r).is_empty());
}

#[tokio::test]
async fn the_reveal_deadline_hides_even_if_the_paint_ack_never_arrives_in_time() {
    let r = runner();
    r.device.paint_delay_ms.store(5000, Ordering::SeqCst);
    let (_tx, job) = start(&r, Action::Ink { seconds: 1 });
    until(|| r.device.visual_open.load(Ordering::SeqCst)).await;
    assert!(!r.started());
    tokio::time::timeout(Duration::from_millis(1400), async {
        while r.device.visual_open.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(job.await.unwrap(), Err("trollUnavailable"));
    assert!(!r.started());
}

#[tokio::test]
async fn a_delayed_countdown_paint_cannot_extend_the_cap_or_authorize_a_close() {
    let r = runner();
    r.device.paint_delay_ms.store(700, Ordering::SeqCst);
    let (_tx, rx) = watch::channel(false);
    let target = game();
    let job = r.run(&target, &Action::CloseCountdown, rx.clone(), "en");
    assert_eq!(
        tokio::time::timeout(Duration::from_millis(5500), job)
            .await
            .unwrap(),
        Err("trollUnavailable")
    );
    assert!(!r.device.visual_open.load(Ordering::SeqCst));
    assert!(r.run(&game(), &Action::CloseGame, rx, "en").await.is_err());
    assert!(logged(&r).is_empty());
}

#[tokio::test]
async fn a_new_process_behind_the_same_window_at_the_last_moment_is_never_ended() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    r.state().close_permit = Some(r.close_proof(&game(), &rx));
    let device = Arc::clone(&r.device);
    *r.device.preflight.lock().unwrap() = Some(Box::new(move || {
        let mut other = game();
        other.started += 1;
        *device.target.lock().unwrap() = Some(other);
    }));
    assert_eq!(
        r.run(&game(), &Action::CloseGame, rx, "en").await,
        Err("trollForeground")
    );
    assert!(ended(&r).is_empty());
    assert!(r.state().close_permit.is_none());
}

#[tokio::test]
async fn lost_post_send_identity_releases_earlier_owned_keys_and_never_continues_at_new_focus() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    let held = Key::Character(b'W');
    let partial = Key::Character(b'A');
    r.state().current = Some(41);
    r.dispatch(41, &game(), &[Input::Down(held)], open_gate(&rx))
        .unwrap();
    r.device.acceptance.lock().unwrap().push_back(1);
    *r.device.after_send.lock().unwrap() = Some(None);
    assert_eq!(
        r.dispatch(
            41,
            &game(),
            &[Input::Down(partial), Input::Up(partial)],
            open_gate(&rx)
        ),
        Err("trollForeground")
    );
    assert_eq!(
        logged(&r),
        [
            Input::Down(held),
            Input::Down(partial),
            Input::Up(partial),
            Input::Up(held)
        ]
    );
    assert!(r.device.synthetic.lock().unwrap().is_empty());
    assert_eq!(
        r.dispatch(41, &game(), &[Input::Move(2, 0)], open_gate(&rx)),
        Err("trollCancelled")
    );
    assert_eq!(logged(&r).len(), 4);
}

#[test]
fn exit_release_is_synchronous_and_retries_only_the_still_owned_keys_even_without_focus() {
    let r = runner();
    r.state().keys.extend([Key::Alt, Key::Tab]);
    r.device
        .synthetic
        .lock()
        .unwrap()
        .extend([Key::Alt, Key::Tab]);
    r.device.physically_down.lock().unwrap().insert(Key::Shift);
    r.device.acceptance.lock().unwrap().extend([0, 1, 1]);
    r.device.available.store(false, Ordering::SeqCst);
    r.device.readable.store(false, Ordering::SeqCst);
    *r.device.target.lock().unwrap() = None;
    r.release_input();
    r.release_input();
    r.stop();
    assert_eq!(logged(&r), [Input::Up(Key::Alt), Input::Up(Key::Tab)]);
    assert!(r.state().keys.is_empty());
    assert!(r.device.synthetic.lock().unwrap().is_empty());
    assert!(
        r.device
            .physically_down
            .lock()
            .unwrap()
            .contains(&Key::Shift)
    );
    assert!(r.device.dismissals.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_rust_panic_with_an_outstanding_key_unwinds_through_cleanup() {
    let key = Key::Character(b'W');
    for under_ledger_lock in [false, true] {
        let r = runner();
        let (_tx, job) = start(
            &r,
            Action::Dance {
                key: "W".into(),
                seconds: 1,
            },
        );
        until(|| !logged(&r).is_empty()).await;
        if under_ledger_lock {
            r.device.panic_before_send.store(true, Ordering::SeqCst);
        } else {
            r.device.panic_on_check.store(true, Ordering::SeqCst);
        }
        assert!(job.await.unwrap_err().is_panic());
        assert_eq!(r.state.is_poisoned(), under_ledger_lock);
        assert_eq!(logged(&r), [Input::Down(key), Input::Up(key)]);
        assert!(r.state().keys.is_empty());
        r.stop();
        assert_eq!(logged(&r).len(), 2);
    }
}

#[tokio::test]
async fn a_delivered_tap_with_post_send_focus_loss_charges_but_does_not_announce() {
    use crate::{
        game_troll::{
            Actor, Choice, Error,
            platform::Platform,
            settings::{Effect, Game, Kind, Settings},
        },
        model::AuthorIdentity,
        state::AppCore,
    };
    struct Adapter(Arc<Runner<Fake>>);
    impl Platform for Adapter {
        fn foreground(&self) -> Option<Target> {
            self.0.foreground()
        }
        fn input_available(&self) -> bool {
            true
        }
        fn started(&self) -> bool {
            self.0.started()
        }
        fn run<'a>(
            &'a self,
            t: &'a Target,
            a: &'a Action,
            c: watch::Receiver<bool>,
            lang: &'a str,
        ) -> BoxFuture<'a, Result<(), &'static str>> {
            self.0.run(t, a, c, lang)
        }
        fn stop(&self) {
            self.0.stop();
        }
        fn release_input(&self) {
            self.0.release_input();
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("fictional-game.exe");
    std::fs::write(&exe, b"fixture").unwrap();
    let core = AppCore::load(dir.path().join("config.json")).unwrap();
    let channel = "100000000000001144";
    let role = "100000000000001133";
    let profile = Game {
        executable: exe.to_string_lossy().to_string(),
        bindings: std::collections::BTreeMap::from([(Kind::Jump, "A".into())]),
        ..Default::default()
    };
    core.update_config(|cfg| {
        cfg.game_troll = Settings {
            enabled: true,
            allowed_channel_ids: vec![channel.into()],
            allowed_role_ids: vec![role.into()],
            games: vec![profile],
            effects: vec![Effect {
                kind: Kind::Jump,
                enabled: true,
                name: "Jump".into(),
                duration_seconds: 1,
                cooldown_seconds: 120,
            }],
            ..Default::default()
        }
    })
    .await
    .unwrap();
    let r = runner();
    let actual = Target {
        exe: std::fs::canonicalize(&exe).unwrap(),
        ..game()
    };
    *r.device.target.lock().unwrap() = Some(actual.clone());
    core.game_troll.install(Arc::new(Adapter(r.clone())));
    core.game_troll.arm(true, || false).unwrap();
    let actor = || Actor {
        id: 45,
        channel: channel.into(),
        roles: vec![role.into()],
        staff: Some(false),
        identity: AuthorIdentity {
            username: "Viewer".into(),
            display_avatar_url: String::new(),
        },
    };
    let mut output = core.relay_tx.subscribe();
    *r.device.after_send.lock().unwrap() = Some(None);
    r.device.acceptance.lock().unwrap().push_back(1);
    assert!(matches!(
        crate::game_troll::trigger(
            &core,
            actor(),
            Some(Choice::Named(Kind::Jump)),
            core.game_troll.received()
        )
        .await,
        Err(Error::Key("trollForeground"))
    ));
    assert_eq!(
        logged(&r),
        [
            Input::Down(Key::Character(b'A')),
            Input::Up(Key::Character(b'A'))
        ]
    );
    assert!(output.try_recv().is_err());
    *r.device.target.lock().unwrap() = Some(actual);
    // The tap reached the game: the member cannot send it again at once.
    assert!(matches!(
        crate::game_troll::trigger(
            &core,
            actor(),
            Some(Choice::Named(Kind::Jump)),
            core.game_troll.received()
        )
        .await,
        Err(Error::Cooldown(_))
    ));
    core.game_troll.lock().ledger = Default::default();
    crate::game_troll::trigger(
        &core,
        actor(),
        Some(Choice::Named(Kind::Jump)),
        core.game_troll.received(),
    )
    .await
    .unwrap();
    assert!(matches!(
        output.try_recv(),
        Ok(crate::model::RelayEvent::Notification(_))
    ));
    assert!(matches!(
        crate::game_troll::trigger(
            &core,
            actor(),
            Some(Choice::Named(Kind::Jump)),
            core.game_troll.received()
        )
        .await,
        Err(Error::Cooldown(_))
    ));
    let (_cancel, rx) = watch::channel(false);
    r.device.acceptance.lock().unwrap().extend([1, 0, 0, 0]);
    assert!(
        r.run(
            &r.foreground().unwrap(),
            &Action::Tap { key: "W".into() },
            rx,
            "en"
        )
        .await
        .is_err()
    );
    assert_eq!(r.state().keys, [Key::Character(b'W')]);
    assert!(!core.game_troll.status().busy);
    *r.device.target.lock().unwrap() = None;
    core.set_outputs_paused(true).await;
    assert!(
        r.state().keys.is_empty(),
        "Panic retries a refused release without an active lease"
    );
    assert_eq!(logged(&r).last(), Some(&Input::Up(Key::Character(b'W'))));
    let before = logged(&r).len();
    core.game_troll.disarm();
    assert_eq!(logged(&r).len(), before);
}

#[tokio::test]
async fn cancellation_inside_dispatch_accounts_for_the_partial_prefix_before_cleanup() {
    let r = runner();
    let (cancel, rx) = watch::channel(false);
    *r.device.cancel_after_send.lock().unwrap() = Some(cancel);
    r.device.acceptance.lock().unwrap().push_back(1);
    assert_eq!(
        r.run(&game(), &Action::Tap { key: "A".into() }, rx, "en")
            .await,
        Err("trollCancelled")
    );
    assert_eq!(
        logged(&r),
        [
            Input::Down(Key::Character(b'A')),
            Input::Up(Key::Character(b'A'))
        ]
    );
    assert!(r.state().keys.is_empty());
}

#[tokio::test]
async fn a_native_preflight_past_its_absolute_cue_budget_sends_nothing() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    r.state().current = Some(27);
    *r.device.preflight.lock().unwrap() =
        Some(Box::new(|| std::thread::sleep(Duration::from_millis(70))));
    let gate = DispatchGate {
        cancel: &rx,
        deadline: Instant::now() + Duration::from_millis(40),
        close: None,
    };
    assert_eq!(
        r.dispatch(27, &game(), &[Input::Move(1, 0)], gate),
        Err("trollCancelled")
    );
    assert!(logged(&r).is_empty());
    assert!(r.state().keys.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn away_and_back_during_the_final_close_preflight_burns_the_live_one_use_proof() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    let proof = r.close_proof(&game(), &rx);
    let watched = Arc::downgrade(&proof.valid);
    r.state().close_permit = Some(proof);
    let (entered, preparing) = tokio::sync::oneshot::channel();
    let (resume, go) = std::sync::mpsc::channel();
    *r.device.preflight.lock().unwrap() = Some(Box::new(move || {
        entered.send(()).unwrap();
        go.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    }));
    let request = tokio::spawn({
        let r = r.clone();
        async move { r.run(&game(), &Action::CloseGame, rx, "en").await }
    });
    tokio::time::timeout(Duration::from_secs(1), preparing)
        .await
        .unwrap()
        .unwrap();
    *r.device.target.lock().unwrap() = None;
    until(|| {
        watched
            .upgrade()
            .is_some_and(|valid| !valid.load(Ordering::SeqCst))
    })
    .await;
    *r.device.target.lock().unwrap() = Some(game());
    resume.send(()).unwrap();
    assert_eq!(request.await.unwrap(), Err("trollCancelled"));
    assert!(logged(&r).is_empty());
    assert!(r.state().close_permit.is_none());
}

#[tokio::test]
async fn close_proof_expiring_in_native_preflight_is_refused_even_when_foreground_matches() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    let mut proof = r.close_proof(&game(), &rx);
    proof.until = Instant::now() + Duration::from_millis(40);
    r.state().close_permit = Some(proof);
    *r.device.preflight.lock().unwrap() =
        Some(Box::new(|| std::thread::sleep(Duration::from_millis(70))));
    assert_eq!(
        r.run(&game(), &Action::CloseGame, rx, "en").await,
        Err("trollCancelled")
    );
    assert!(logged(&r).is_empty());
    assert!(r.state().close_permit.is_none());
}

#[tokio::test]
async fn a_full_timer_without_native_countdown_attestation_cannot_issue_the_close_proof() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    r.device.countdown_attested.store(false, Ordering::Release);
    assert_eq!(
        r.run(&game(), &Action::CloseCountdown, rx.clone(), "en")
            .await,
        Err("trollUnavailable")
    );
    assert!(r.state().close_permit.is_none());
    assert_eq!(
        r.run(&game(), &Action::CloseGame, rx, "en").await,
        Err("trollCancelled")
    );
    assert!(logged(&r).is_empty());
}

#[test]
fn stop_can_interrupt_native_preflight_without_waiting_for_send_or_close() {
    for close in [false, true] {
        let r = runner();
        r.state().current = Some(27);
        let (_tx, rx) = watch::channel(false);
        let observer = r.clone();
        *r.device.preflight.lock().unwrap() = Some(Box::new(move || {
            assert!(
                observer.state.try_lock().is_ok(),
                "native preflight holds the Panic lock"
            );
            observer.stop();
        }));
        let result = if close {
            r.end_game(27, &game(), open_gate(&rx))
        } else {
            r.dispatch(27, &game(), &[Input::Down(Key::Space)], open_gate(&rx))
        };
        assert_eq!(result, Err("trollCancelled"));
        assert!(logged(&r).is_empty() && ended(&r).is_empty());
        assert!(r.state().keys.is_empty());
    }
}

#[tokio::test]
async fn windowed_transition_releases_the_key_of_an_unlisted_game() {
    let r = runner();
    let task = r.clone();
    let (_tx, rx) = watch::channel(false);
    let work = tokio::spawn(async move {
        let target = Target {
            full_screen_only: true,
            ..game()
        };
        task.run(&target, &hold(), rx, "en").await
    });
    until(|| !logged(&r).is_empty()).await;
    r.device.full_screen.store(false, Ordering::SeqCst);
    assert_eq!(work.await.unwrap(), Err("trollForeground"));
    assert!(r.state().keys.is_empty());
    assert!(matches!(logged(&r).as_slice(), [Input::Down(a), Input::Up(b)] if a == b));
}

#[test]
fn panic_after_partial_submission_releases_before_device_postcheck() {
    let r = runner();
    let (_tx, rx) = watch::channel(false);
    r.state().current = Some(27);
    r.device.acceptance.lock().unwrap().push_back(1);
    let observer = r.clone();
    *r.device.postflight.lock().unwrap() = Some(Box::new(move || {
        assert_eq!(observer.state.try_lock().unwrap().keys, [Key::Space]);
        observer.stop();
        assert!(observer.device.synthetic.lock().unwrap().is_empty());
    }));
    assert_eq!(
        r.dispatch(
            27,
            &game(),
            &[Input::Down(Key::Space), Input::Up(Key::Space)],
            open_gate(&rx)
        ),
        Err("trollCancelled")
    );
    assert_eq!(logged(&r), [Input::Down(Key::Space), Input::Up(Key::Space)]);
    assert!(!r.started());
}

#[tokio::test]
async fn an_unlisted_game_leaving_full_screen_is_not_an_alt_tab() {
    let r = runner();
    let task = r.clone();
    let (_tx, rx) = watch::channel(false);
    let work = tokio::spawn(async move {
        let target = Target {
            full_screen_only: true,
            ..game()
        };
        task.run(&target, &Action::Ink { seconds: 1 }, rx, "en")
            .await
    });
    until(|| r.started()).await;
    r.device.full_screen.store(false, Ordering::SeqCst);
    assert_eq!(work.await.unwrap(), Err("trollForeground"));
    assert!(!r.device.visual_open.load(Ordering::SeqCst));
}
