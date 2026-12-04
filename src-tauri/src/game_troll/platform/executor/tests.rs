use super::*;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI32},
};

fn game() -> Target {
    Target {
        hwnd: 10,
        pid: 20,
        started: 30,
        exe: PathBuf::from("fixture-game.exe"),
    }
}
struct Fake {
    target: Mutex<Option<Target>>,
    physically_down: Mutex<HashSet<Key>>,
    synthetic: Mutex<HashSet<Key>>,
    events: Mutex<Vec<Input>>,
    acceptance: Mutex<VecDeque<usize>>,
    available: AtomicBool,
    readable: AtomicBool,
    pointer_on_game: AtomicBool,
    cursor_x: AtomicI32,
    cursor_y: AtomicI32,
    visual_open: AtomicBool,
    may_paint: AtomicBool,
    paint_delay_ms: AtomicU64,
    dismissals: Mutex<Vec<u64>>,
}
impl Fake {
    fn new() -> Self {
        Self {
            target: Mutex::new(Some(game())),
            physically_down: Mutex::new(HashSet::new()),
            synthetic: Mutex::new(HashSet::new()),
            events: Mutex::new(vec![]),
            acceptance: Mutex::new(VecDeque::new()),
            available: AtomicBool::new(true),
            readable: AtomicBool::new(true),
            pointer_on_game: AtomicBool::new(true),
            cursor_x: AtomicI32::new(3000),
            cursor_y: AtomicI32::new(3000),
            visual_open: AtomicBool::new(false),
            may_paint: AtomicBool::new(true),
            paint_delay_ms: AtomicU64::new(0),
            dismissals: Mutex::new(vec![]),
        }
    }
}
impl Device for Fake {
    fn foreground(&self) -> Option<Target> {
        self.target.lock().unwrap().clone()
    }
    fn input_available(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }
    fn down(&self, key: Key) -> Option<bool> {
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
    fn send(&self, events: &[Input]) -> usize {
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
    fn pointer_allows(&self, target: &Target, x: i32, y: i32) -> bool {
        self.foreground().as_ref() == Some(target)
            && self.pointer_on_game.load(Ordering::SeqCst)
            && (0..6000).contains(&(self.cursor_x.load(Ordering::SeqCst) + x))
            && (0..6000).contains(&(self.cursor_y.load(Ordering::SeqCst) + y))
    }
    fn present<'a>(
        &'a self,
        _: u64,
        _: &'a Target,
        _: visual::Kind,
        _: u8,
        _: &'a str,
        reveal: Reveal,
    ) -> BoxFuture<'a, Result<Instant, &'static str>> {
        Box::pin(async move {
            if !self.may_paint.load(Ordering::SeqCst) {
                return Err("trollUnavailable");
            }
            let start = reveal.begin()?;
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
    fn still_showing(&self, _: u64, _: &Target) -> bool {
        self.visual_open.load(Ordering::SeqCst)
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
fn logged(r: &Runner<Fake>) -> Vec<Input> {
    r.device.events.lock().unwrap().clone()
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
            0,
        ),
        (
            Dance {
                key: "Control".into(),
                seconds: 2,
            },
            2000,
        ),
        (Shake { seconds: 2 }, 2000),
        (Look { dy: -200 }, 0),
        (UTurn { dx: 850 }, 0),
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
            Spin { dx, .. } => assert_eq!(
                p.cues
                    .iter()
                    .flat_map(|c| &c.events)
                    .map(|e| if let Input::Move(x, 0) = *e {
                        x
                    } else {
                        panic!("not a horizontal move")
                    })
                    .sum::<i32>(),
                dx
            ),
            Shake { .. } => assert!(
                p.cues
                    .iter()
                    .flat_map(|c| &c.events)
                    .all(|e| matches!(e, Input::Move(-4..=4, -4..=4)))
            ),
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
            CloseGame => assert_eq!(
                p.cues[0].events,
                [
                    Input::Down(Key::Alt),
                    Input::Down(Key::F4),
                    Input::Up(Key::F4),
                    Input::Up(Key::Alt)
                ]
            ),
            _ => {}
        }
    }
    for bad in [
        "F4", "Alt", "Alt+Tab", "Win", "KeyS", "VolumeUp", "Enter", "abc",
    ] {
        assert!(Plan::for_action(&Tap { key: bad.into() }).is_err());
    }
    for sec in [0, 6, 255] {
        assert!(
            Plan::for_action(&Hold {
                key: "A".into(),
                seconds: sec
            })
            .is_err()
        );
    }
    for distance in [0, 2001, -2001] {
        assert!(Plan::for_action(&Look { dy: distance }).is_err());
    }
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
    r.device.acceptance.lock().unwrap().extend([1, 0, 1]);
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
async fn partial_close_chords_release_the_successful_prefix_in_reverse() {
    let (_tx, rx) = watch::channel(false);
    for count in 0..4 {
        let r = runner();
        r.state().close_permit = Some(r.close_proof(&game(), &rx));
        r.device.acceptance.lock().unwrap().push_back(count);
        assert!(
            r.run(&game(), &Action::CloseGame, rx.clone(), "en")
                .await
                .is_err()
        );
        assert!(r.device.synthetic.lock().unwrap().is_empty());
        assert!(r.state().close_permit.is_none());
        if count == 2 {
            assert_eq!(
                logged(&r),
                [
                    Input::Down(Key::Alt),
                    Input::Down(Key::F4),
                    Input::Up(Key::F4),
                    Input::Up(Key::Alt)
                ]
            );
        }
    }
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
    let start = Instant::now();
    r.run(&game(), &Action::CloseCountdown, rx.clone(), "en")
        .await
        .unwrap();
    assert!(start.elapsed() >= Duration::from_secs(5));
    assert!(logged(&r).is_empty());
    r.run(&game(), &Action::CloseGame, rx.clone(), "en")
        .await
        .unwrap();
    assert!(r.run(&game(), &Action::CloseGame, rx, "en").await.is_err());
    assert_eq!(
        logged(&r),
        [
            Input::Down(Key::Alt),
            Input::Down(Key::F4),
            Input::Up(Key::F4),
            Input::Up(Key::Alt)
        ]
    );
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
    assert!(
        r.run(&game(), &Action::CloseCountdown, rx, "en")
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
