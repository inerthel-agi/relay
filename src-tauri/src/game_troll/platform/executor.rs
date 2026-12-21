use super::{Action, Target, visual};
use futures_util::future::BoxFuture;
use rand::Rng;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{sync::watch, time::Instant};

pub(super) const CHECK_EVERY: Duration = Duration::from_millis(20);
/// Win32 timers count from the coarse system tick, so the native hard hide can land up to one
/// tick before the executor's deadline. A hide that close to the end is the effect completing.
const NATIVE_HIDE_EARLY: Duration = Duration::from_millis(50);
const MAX_ACTION: Duration = Duration::from_secs(30);
const TAP_MS: u64 = 100;
/// Camera moves are spread over frames: a game turns by what it reads each frame, and every
/// step must stay inside the game window from the cursor, which the game recentres.
const STEP_MS: u64 = 16;

/// Refuses a troll and logs why: several checks share one refusal code.
fn refused(code: &'static str, why: &str) -> &'static str {
    crate::app_log::info(format_args!("Game Troll check refused: {why}"));
    code
}

/// Look and U-turn take this long; a spin turns the turn distance every `SPIN_MS`.
const SWEEP_MS: u64 = 400;
const SPIN_MS: u64 = 500;

/// One relative step per frame, reaching `distance * t / per` at each step's end, `n` ms in all.
fn sweep(distance: i32, per: u64, n: u64) -> Vec<(u64, i32)> {
    let (d, per) = (i64::from(distance), per as i64);
    let mut previous = 0;
    (0..n)
        .step_by(STEP_MS as usize)
        .filter_map(|t| {
            let next = d * (t + STEP_MS).min(n) as i64 / per;
            let step = (next - previous) as i32;
            previous = next;
            (step != 0).then_some((t, step))
        })
        .collect()
}

/// The largest single step of a sweep, for the pointer check before anything is sent.
fn largest_step(distance: i32, per: u64) -> i32 {
    distance.signum() * (u64::from(distance.unsigned_abs()) * STEP_MS).div_ceil(per) as i32
}

fn safe_camera(distance: i32) -> bool {
    use crate::game_troll::settings::MAX_CAMERA;
    distance != 0 && (-MAX_CAMERA..=MAX_CAMERA).contains(&distance)
}
fn configured_duration(action: &Action) -> Result<Duration, &'static str> {
    use Action::*;
    let (seconds, allowed) = match action {
        Hold { seconds, .. }
        | Dance { seconds, .. }
        | Shake { seconds, .. }
        | Spin { seconds, .. }
        | Wheel { seconds }
        | Ink { seconds }
        | EmojiRain { seconds }
        | FakeAlert { seconds } => (*seconds, 1..=30),
        // The only longer effect is a screen covering the game; it never sends input.
        BlackScreen { seconds } => (*seconds, 5..=30),
        CloseCountdown => (5, 1..=5),
        Tap { .. } | Look { .. } | UTurn { .. } | CloseGame => return Ok(Duration::ZERO),
    };
    allowed
        .contains(&seconds)
        .then(|| Duration::from_secs(u64::from(seconds)))
        .ok_or_else(|| {
            refused(
                "trollInputUnavailable",
                "this duration is not allowed for the effect",
            )
        })
}

pub(super) fn safe_distance(value: i32) -> bool {
    value != 0 && (-2000..=2000).contains(&value)
}

fn safe_shake(strength: i32) -> bool {
    (1..=400).contains(&strength)
}

static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) enum Key {
    Character(u8),
    Up,
    Down,
    Left,
    Right,
    Space,
    Shift,
    Control,
    Tab,
    Escape,
    Alt,
    LeftWin,
    RightWin,
}

impl Key {
    fn owner_binding(value: &str) -> Option<Self> {
        if !crate::game_troll::settings::allowed_key(value) {
            return None;
        }
        Some(match value {
            "ArrowUp" => Self::Up,
            "ArrowDown" => Self::Down,
            "ArrowLeft" => Self::Left,
            "ArrowRight" => Self::Right,
            "Space" => Self::Space,
            "Shift" => Self::Shift,
            "Control" => Self::Control,
            "Tab" => Self::Tab,
            "Escape" => Self::Escape,
            _ => Self::Character(value.as_bytes()[0]),
        })
    }
}
const MODIFIERS: [Key; 5] = [
    Key::Shift,
    Key::Control,
    Key::Alt,
    Key::LeftWin,
    Key::RightWin,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Input {
    Down(Key),
    Up(Key),
    Move(i32, i32),
    Wheel(i32),
}

pub(super) struct Reveal {
    at: Arc<std::sync::OnceLock<Instant>>,
    signal: tokio::sync::oneshot::Sender<Instant>,
}
impl Reveal {
    /// Called immediately before content can become visible, independently of paint ACK.
    pub(super) fn begin(self) -> Result<Instant, &'static str> {
        let now = Instant::now();
        self.at.set(now).map_err(|_| "trollCancelled")?;
        self.signal.send(now).map_err(|_| "trollCancelled")?;
        Ok(now)
    }
}
struct HardTimer(tokio::task::JoinHandle<()>);
impl Drop for HardTimer {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Dispatch {
    pub accepted: usize,
    /// False when either check of the complete foreground identity failed.
    pub target_unchanged: bool,
}

pub(super) type Submit<'a> = dyn Fn(&dyn Fn() -> usize) -> usize + 'a;

pub(super) trait Device: Send + Sync {
    fn full_screen(&self, target: &Target) -> bool;
    fn window_in_front(&self, target: &Target) -> bool;
    fn on_target(&self, target: &Target) -> bool {
        target.matches(self.foreground(), || self.full_screen(target))
    }
    fn foreground(&self) -> Option<Target>;
    fn input_available(&self) -> bool;
    fn down(&self, key: Key) -> Option<bool>;
    fn other_key_down(&self, owned: &[Key]) -> Option<bool>;
    /// Once the syscall returns, its accepted prefix must survive even a failed post-check.
    fn send(
        &self,
        target: &Target,
        events: &[Input],
        owned: &[Key],
        active: &dyn Fn() -> bool,
        commit: &Submit<'_>,
    ) -> Dispatch;
    /// Cleanup accepts only key-ups for entries that the runner owns.
    fn release(&self, keys: &[Key]) -> usize;
    fn pointer_allows(&self, target: &Target, dx: i32, dy: i32) -> bool;
    /// Ends the target process like Task Manager; `active` is checked right before the call.
    fn end_process(&self, target: &Target, active: &dyn Fn() -> bool) -> bool;
    fn present<'a>(
        &'a self,
        id: u64,
        target: &'a Target,
        kind: visual::Kind,
        seconds: u8,
        language: &'a str,
        reveal: Reveal,
    ) -> BoxFuture<'a, Result<Instant, &'static str>>;
    fn still_showing(&self, id: u64, target: &Target) -> bool;
    /// Native countdowns must attest the exact window and full presentation interval.
    fn countdown_complete(
        &self,
        _id: u64,
        _target: &Target,
        _start: Instant,
        _duration: Duration,
    ) -> bool {
        cfg!(test)
    }
    fn dismiss(&self, id: u64);
}

/// Relative mouse moves press no key and click nothing, so a Shift, Ctrl or Alt the owner holds
/// while playing (sprint, crouch) cannot turn them into a shortcut.
fn moves_only(action: &Action) -> bool {
    matches!(
        action,
        Action::Look { .. } | Action::UTurn { .. } | Action::Spin { .. } | Action::Shake { .. }
    )
}

struct Cue {
    ms: u64,
    events: Vec<Input>,
}
struct Plan {
    duration: Duration,
    cues: Vec<Cue>,
    visual: Option<visual::Kind>,
}

impl Plan {
    fn for_action(action: &Action) -> Result<Self, &'static str> {
        use Action::*;
        let mut cues = Vec::new();
        let mut visual = None;
        let mut add = |ms, events| cues.push(Cue { ms, events });
        let key = |s: &str| {
            Key::owner_binding(s).ok_or_else(|| {
                refused(
                    "trollInputUnavailable",
                    "a key of the effect has no allowed binding",
                )
            })
        };
        let duration_ms = configured_duration(action)?.as_millis() as u64;
        let distance = |v: i32| {
            if safe_camera(v) {
                Ok(v)
            } else {
                Err(refused(
                    "trollInputUnavailable",
                    "the mouse distance is outside the safe range",
                ))
            }
        };
        let ms = match action {
            Hold { key: k, .. } => {
                let k = key(k)?;
                let n = duration_ms;
                add(0, vec![Input::Down(k)]);
                n
            }
            Tap { key: k } => {
                let k = key(k)?;
                // Held for a few frames and released at the end like a hold: a game that reads
                // key state once per frame (GTA V's pause) misses an instant press.
                add(0, vec![Input::Down(k)]);
                TAP_MS
            }
            Dance { key: k, .. } => {
                let k = key(k)?;
                let n = duration_ms;
                for beat in 0..n.div_ceil(250) {
                    add(
                        beat * 250,
                        vec![if beat % 2 == 0 {
                            Input::Down(k)
                        } else {
                            Input::Up(k)
                        }],
                    );
                }
                n
            }
            Shake { strength, .. } => {
                let s = *strength;
                if !safe_shake(s) {
                    return Err(refused(
                        "trollInputUnavailable",
                        "the shake strength is outside the safe range",
                    ));
                }
                let n = duration_ms;
                let mut rng = rand::rng();
                // Each jolt is undone 40 ms later: the view whips back and the pointer never drifts.
                // Jolts stay on one axis, because the pointer check refuses a wide diagonal area.
                // The undo must land before the end, where the dispatch budget closes.
                for t in (0..n.saturating_sub(40)).step_by(80) {
                    let d = rng.random_range((s + 1) / 2..=s)
                        * if rng.random_bool(0.5) { 1 } else { -1 };
                    let (x, y) = if rng.random_bool(0.5) { (d, 0) } else { (0, d) };
                    add(t, vec![Input::Move(x, y)]);
                    add(t + 40, vec![Input::Move(-x, -y)]);
                }
                n
            }
            Look { dy } => {
                for (t, step) in sweep(distance(*dy)?, SWEEP_MS, SWEEP_MS) {
                    add(t, vec![Input::Move(0, step)]);
                }
                SWEEP_MS
            }
            UTurn { dx } => {
                for (t, step) in sweep(distance(*dx)?, SWEEP_MS, SWEEP_MS) {
                    add(t, vec![Input::Move(step, 0)]);
                }
                SWEEP_MS
            }
            Spin { dx, .. } => {
                // A longer spin turns further, never slower. Each step is checked against the
                // pointer, so a game that does not recentre it stops the spin at its window edge.
                for (t, step) in sweep(distance(*dx)?, SPIN_MS, duration_ms) {
                    add(t, vec![Input::Move(step, 0)]);
                }
                duration_ms
            }
            Wheel { .. } => {
                let n = duration_ms;
                let mut rng = rand::rng();
                for t in (0..n).step_by(100) {
                    add(
                        t,
                        vec![Input::Wheel(if rng.random_bool(0.5) { 120 } else { -120 })],
                    );
                }
                n
            }
            Ink { .. } => {
                visual = Some(visual::Kind::Ink);
                duration_ms
            }
            EmojiRain { .. } => {
                visual = Some(visual::Kind::Rain);
                duration_ms
            }
            FakeAlert { .. } => {
                visual = Some(visual::Kind::Lost);
                duration_ms
            }
            BlackScreen { .. } => {
                visual = Some(visual::Kind::Black);
                duration_ms
            }
            CloseCountdown => {
                visual = Some(visual::Kind::Countdown);
                5000
            }
            // Ended by Runner::end_game, never by keys: games can refuse Alt+F4.
            CloseGame => 0,
        };
        Ok(Self {
            duration: Duration::from_millis(ms),
            cues,
            visual,
        })
    }
}

struct CloseProof {
    target: Target,
    until: Instant,
    cancel: watch::Receiver<bool>,
    valid: Arc<AtomicBool>,
}

impl CloseProof {
    fn permits(&self, target: &Target, cancel: &watch::Receiver<bool>) -> bool {
        &self.target == target
            && Instant::now() < self.until
            && self.valid.load(Ordering::SeqCst)
            && self.cancel.same_channel(cancel)
            && !*self.cancel.borrow()
            && matches!(self.cancel.has_changed(), Ok(false))
    }
}

struct DispatchGate<'a> {
    cancel: &'a watch::Receiver<bool>,
    deadline: Instant,
    close: Option<&'a CloseProof>,
}
impl DispatchGate<'_> {
    fn open(&self, target: &Target) -> bool {
        Instant::now() < self.deadline
            && !*self.cancel.borrow()
            && matches!(self.cancel.has_changed(), Ok(false))
            && self
                .close
                .is_none_or(|proof| proof.permits(target, self.cancel))
    }
}

#[derive(Default)]
struct Activity {
    exiting: bool,
    current: Option<u64>,
    guarding_input: bool,
    keys: Vec<Key>,
    close_permit: Option<CloseProof>,
}
pub(super) struct Runner<D: Device> {
    device: Arc<D>,
    state: Mutex<Activity>,
    started: AtomicBool,
}
struct Cleanup<'a, D: Device + 'static> {
    runner: &'a Runner<D>,
    id: u64,
}
impl<D: Device + 'static> Drop for Cleanup<'_, D> {
    fn drop(&mut self) {
        let _ = self.runner.finish(self.id, None);
    }
}

impl<D: Device + 'static> Runner<D> {
    pub fn new(device: D) -> Self {
        Self {
            device: Arc::new(device),
            state: Mutex::new(Activity::default()),
            started: AtomicBool::new(false),
        }
    }
    pub fn foreground(&self) -> Option<Target> {
        self.device.foreground()
    }
    fn state(&self) -> std::sync::MutexGuard<'_, Activity> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn started(&self) -> bool {
        self.started.load(Ordering::Acquire)
    }

    fn submitting(&self) -> Option<CloseProof> {
        let mut state = self.state();
        if state.current.is_some() {
            return None;
        }
        self.started.store(false, Ordering::Release);
        state.close_permit.take()
    }

    fn modifiers_clear(&self, owned: &[Key]) -> bool {
        MODIFIERS
            .iter()
            .all(|&key| owned.contains(&key) || self.device.down(key) == Some(false))
    }
    pub fn eligible(&self, target: &Target, action: &Action) -> Result<(), &'static str> {
        if self.state().exiting {
            return Err("trollCancelled");
        }
        configured_duration(action)?;
        match action {
            Action::Look { dy } if !safe_camera(*dy) => {
                return Err(refused(
                    "trollInputUnavailable",
                    "the look distance is outside the safe range",
                ));
            }
            Action::UTurn { dx } | Action::Spin { dx, .. } if !safe_camera(*dx) => {
                return Err(refused(
                    "trollInputUnavailable",
                    "the turn distance is outside the safe range",
                ));
            }
            _ => {}
        }
        if !self.device.on_target(target) {
            return Err(refused(
                "trollForeground",
                "the game is not in front at the start",
            ));
        }
        // The close sends no key, so only real input needs the keyboard and mouse free.
        let close = matches!(action, Action::CloseCountdown | Action::CloseGame);
        if close && !self.device.input_available() {
            return Err(refused(
                "trollInputUnavailable",
                "Windows refuses input (a secure screen or an admin window may be in front)",
            ));
        }
        if action.is_input() && !close {
            if !self.device.input_available() || (!moves_only(action) && !self.modifiers_clear(&[]))
            {
                return Err(refused(
                    "trollInputUnavailable",
                    "Windows refuses input or the streamer holds Shift, Ctrl or Alt",
                ));
            }
            match action {
                Action::Hold { key, .. } | Action::Tap { key } | Action::Dance { key, .. } => {
                    let key = Key::owner_binding(key).ok_or_else(|| {
                        refused(
                            "trollInputUnavailable",
                            "a key of the effect has no allowed binding",
                        )
                    })?;
                    if self.device.down(key) != Some(false)
                        || (MODIFIERS.contains(&key)
                            && self.device.other_key_down(&[]) != Some(false))
                    {
                        return Err(refused(
                            "trollInputUnavailable",
                            "the streamer already holds a key of the effect",
                        ));
                    }
                }
                Action::Look { dy }
                    if !self
                        .device
                        .pointer_allows(target, 0, largest_step(*dy, SWEEP_MS)) =>
                {
                    return Err("trollForeground");
                }
                Action::UTurn { dx }
                    if !self
                        .device
                        .pointer_allows(target, largest_step(*dx, SWEEP_MS), 0) =>
                {
                    return Err("trollForeground");
                }
                Action::Spin { dx, .. }
                    if !self
                        .device
                        .pointer_allows(target, largest_step(*dx, SPIN_MS), 0) =>
                {
                    return Err("trollForeground");
                }
                Action::Wheel { .. } if !self.device.pointer_allows(target, 0, 0) => {
                    return Err("trollForeground");
                }
                Action::Shake { strength, .. } if !safe_shake(*strength) => {
                    return Err(refused(
                        "trollInputUnavailable",
                        "the shake strength is outside the safe range",
                    ));
                }
                Action::Shake { strength: s, .. }
                    if ![(-s, 0), (*s, 0), (0, -s), (0, *s)]
                        .iter()
                        .all(|&(x, y)| self.device.pointer_allows(target, x, y)) =>
                {
                    return Err("trollForeground");
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn release(&self, state: &mut Activity) {
        // Try every owned key, even if a different release fails. Keep any
        // unconfirmed key for the next stop/exit retry. This path does not allocate.
        for _ in 0..3 {
            if state.keys.is_empty() {
                break;
            }
            for index in (0..state.keys.len()).rev() {
                let key = state.keys[index];
                if self.device.release(std::slice::from_ref(&key)) == 1 {
                    state.keys.remove(index);
                }
            }
        }
    }

    /// Synchronous final cleanup. Does not touch windows, spawn tasks or require a runtime.
    pub fn release_input(&self) {
        let mut state = self.state();
        state.exiting = true;
        self.started.store(false, Ordering::Release);
        state.close_permit = None;
        self.release(&mut state);
    }

    pub fn stop(&self) {
        let id = {
            let mut state = self.state();
            state.close_permit = None;
            self.started.store(false, Ordering::Release);
            self.release(&mut state);
            state.current.take()
        };
        if let Some(id) = id {
            self.device.dismiss(id);
        }
    }

    fn close_proof(&self, target: &Target, cancel: &watch::Receiver<bool>) -> CloseProof {
        let until = Instant::now() + Duration::from_secs(1);
        let valid = Arc::new(AtomicBool::new(true));
        let watcher = Arc::clone(&valid);
        let device = Arc::clone(&self.device);
        let expected = target.clone();
        let mut stop = cancel.clone();
        // Keep checking focus during the hand-off to the final live/permission check.
        tokio::spawn(async move {
            while Arc::strong_count(&watcher) > 1 {
                if Instant::now() >= until
                    || *stop.borrow()
                    || stop.has_changed().is_err()
                    || !device.on_target(&expected)
                {
                    watcher.store(false, Ordering::SeqCst);
                    return;
                }
                tokio::select! {
                    changed=stop.changed()=>{if changed.is_err() || *stop.borrow() {watcher.store(false,Ordering::SeqCst);return;}}
                    _=tokio::time::sleep_until(until.min(Instant::now()+CHECK_EVERY))=>{}
                }
            }
        });
        CloseProof {
            target: target.clone(),
            until,
            cancel: cancel.clone(),
            valid,
        }
    }

    fn finish(
        &self,
        id: u64,
        close: Option<(&Target, &watch::Receiver<bool>)>,
    ) -> Result<(), &'static str> {
        let clean = {
            let mut state = self.state();
            if state.current != Some(id) {
                return Err("trollCancelled");
            }
            self.release(&mut state);
            state.current = None;
            let clean = state.keys.is_empty();
            if clean && !state.exiting {
                state.close_permit = close
                    .filter(|(_, cancel)| !*cancel.borrow() && cancel.has_changed().is_ok())
                    .map(|(target, cancel)| self.close_proof(target, cancel));
            }
            clean
        };
        self.device.dismiss(id);
        if clean {
            Ok(())
        } else {
            Err(refused(
                "trollInputUnavailable",
                "a key could not be released at the end",
            ))
        }
    }

    fn alive(
        &self,
        id: u64,
        target: &Target,
        cancel: &watch::Receiver<bool>,
        visual: bool,
    ) -> Result<(), &'static str> {
        let owned = {
            let state = self.state();
            if state.exiting
                || *cancel.borrow()
                || cancel.has_changed().is_err()
                || state.current != Some(id)
            {
                return Err("trollCancelled");
            }
            state.guarding_input.then(|| state.keys.clone())
        };
        if let Some(keys) = owned
            && (!self.modifiers_clear(&keys)
                || (keys.iter().any(|key| MODIFIERS.contains(key))
                    && self.device.other_key_down(&keys) != Some(false)))
        {
            return Err(refused(
                "trollInputUnavailable",
                "the streamer pressed Shift, Ctrl or Alt during the effect",
            ));
        }
        if !self.device.on_target(target) {
            return Err("trollForeground");
        }
        if visual && !self.device.still_showing(id, target) {
            return Err("trollUnavailable");
        }
        Ok(())
    }

    async fn wait(
        &self,
        id: u64,
        target: &Target,
        cancel: &mut watch::Receiver<bool>,
        until: Instant,
        visual: bool,
    ) -> Result<(), &'static str> {
        loop {
            self.alive(id, target, cancel, visual)?;
            let now = Instant::now();
            if now >= until {
                return Ok(());
            }
            tokio::select! {
                biased;
                changed=cancel.changed()=>{if changed.is_err() || *cancel.borrow() {return Err("trollCancelled");}}
                _=tokio::time::sleep_until(until.min(now+CHECK_EVERY))=>{}
            }
        }
    }

    fn dispatch(
        &self,
        id: u64,
        target: &Target,
        events: &[Input],
        gate: DispatchGate<'_>,
    ) -> Result<(), &'static str> {
        let owned = {
            let mut state = self.state();
            if state.current != Some(id) || state.exiting || !gate.open(target) {
                return Err("trollCancelled");
            }
            state
                .keys
                .try_reserve(
                    events
                        .iter()
                        .filter(|e| matches!(e, Input::Down(_)))
                        .count(),
                )
                .map_err(|_| refused("trollInputUnavailable", "no memory to track the keys"))?;
            state.keys.clone()
        };
        let permitted = |state: &Activity| {
            state.current == Some(id) && !state.exiting && state.keys == owned && gate.open(target)
        };
        let active = || permitted(&self.state());
        // Only serialize the final OS submission and its receipt with key release.
        let commit = |submit: &dyn Fn() -> usize| {
            let mut state = self.state();
            if !permitted(&state) {
                return 0;
            }
            let accepted = submit();
            for event in events.iter().take(accepted) {
                match *event {
                    Input::Down(key) => state.keys.push(key),
                    Input::Up(key) => state.keys.retain(|&owned| owned != key),
                    _ => {}
                }
            }
            if accepted != 0 {
                self.started.store(true, Ordering::Release);
            }
            accepted
        };
        let result = self.check_batch(target, events, &owned).and_then(|()| {
            if !active() {
                return Err("trollCancelled");
            }
            let sent = self.device.send(target, events, &owned, &active, &commit);
            if !sent.target_unchanged {
                return Err(refused(
                    "trollForeground",
                    "the game left the foreground during the input",
                ));
            }
            if self.state().current != Some(id) || !gate.open(target) {
                return Err("trollCancelled");
            }
            if sent.accepted != events.len() {
                return Err(refused(
                    "trollInputUnavailable",
                    "Windows accepted only part of the input",
                ));
            }
            Ok(())
        });
        if result.is_err() {
            let mut state = self.state();
            if state.current == Some(id) {
                state.current = None;
                state.close_permit = None;
                self.release(&mut state);
            }
        }
        result
    }

    /// Ends the game process like Task Manager, so its own quit confirmation cannot hold it.
    fn end_game(
        &self,
        id: u64,
        target: &Target,
        gate: DispatchGate<'_>,
    ) -> Result<(), &'static str> {
        let active = || {
            let state = self.state();
            state.current == Some(id) && !state.exiting && gate.open(target)
        };
        if !self.device.on_target(target) {
            return Err(refused(
                "trollForeground",
                "the game is not in front before closing it",
            ));
        }
        if !active() {
            return Err("trollCancelled");
        }
        if self.device.end_process(target, &active) {
            let state = self.state();
            if state.current != Some(id) || state.exiting || !gate.open(target) {
                return Err("trollCancelled");
            }
            self.started.store(true, Ordering::Release);
            Ok(())
        } else if !active() {
            Err("trollCancelled")
        } else if !self.device.on_target(target) {
            Err(refused(
                "trollForeground",
                "the game left the foreground while closing it",
            ))
        } else {
            Err("trollUnavailable")
        }
    }

    fn check_batch(
        &self,
        target: &Target,
        events: &[Input],
        owned: &[Key],
    ) -> Result<(), &'static str> {
        let moves = events.iter().all(|e| matches!(e, Input::Move(..)));
        if !self.device.input_available() || (!moves && !self.modifiers_clear(owned)) {
            return Err(refused(
                "trollInputUnavailable",
                "Windows refuses input or the streamer holds Shift, Ctrl or Alt",
            ));
        }
        if events
            .iter()
            .any(|event| matches!(event,Input::Down(key) if MODIFIERS.contains(key)))
            && self.device.other_key_down(owned) != Some(false)
        {
            return Err(refused(
                "trollInputUnavailable",
                "the streamer holds another key with a modifier",
            ));
        }
        let mut expected = owned.to_vec();
        for event in events {
            match *event {
                Input::Down(k) => {
                    if expected.contains(&k) || self.device.down(k) != Some(false) {
                        return Err(refused(
                            "trollInputUnavailable",
                            "the streamer already holds a key the effect presses",
                        ));
                    }
                    expected.push(k);
                }
                Input::Up(k) => {
                    let Some(index) = expected.iter().position(|&held| held == k) else {
                        return Err(refused(
                            "trollInputUnavailable",
                            "the effect releases a key it does not hold",
                        ));
                    };
                    expected.remove(index);
                }
                Input::Move(x, y) if !self.device.pointer_allows(target, x, y) => {
                    return Err("trollForeground");
                }
                Input::Wheel(_) if !self.device.pointer_allows(target, 0, 0) => {
                    return Err("trollForeground");
                }
                _ => {}
            }
        }
        if !self.device.on_target(target) {
            crate::app_log::info("Game Troll check refused: the game left the foreground");
            return Err("trollForeground");
        }
        Ok(())
    }

    pub fn run<'a>(
        &'a self,
        target: &'a Target,
        action: &'a Action,
        cancel: watch::Receiver<bool>,
        language: &'a str,
    ) -> BoxFuture<'a, Result<(), &'static str>> {
        let permit = self.submitting();
        Box::pin(self.execute(target, action, cancel, language, permit))
    }

    async fn execute(
        &self,
        target: &Target,
        action: &Action,
        mut cancel: watch::Receiver<bool>,
        language: &str,
        permit: Option<CloseProof>,
    ) -> Result<(), &'static str> {
        let start = Instant::now();
        let close = permit.filter(|_| matches!(action, Action::CloseGame));
        self.eligible(target, action)?;
        let plan = Plan::for_action(action)?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        {
            let mut state = self.state();
            if state.exiting || *cancel.borrow() || cancel.has_changed().is_err() {
                return Err("trollCancelled");
            }
            if state.current.is_some() {
                return Err("trollBusy");
            }
            if !state.keys.is_empty() {
                self.release(&mut state);
                if !state.keys.is_empty() {
                    return Err(refused(
                        "trollInputUnavailable",
                        "keys from an earlier effect could not be released",
                    ));
                }
            }
            if matches!(action, Action::CloseGame)
                && !close
                    .as_ref()
                    .is_some_and(|proof| proof.permits(target, &cancel))
            {
                return Err("trollCancelled");
            }
            state.current = Some(id);
            self.started.store(false, Ordering::Release);
            state.guarding_input = action.is_input() && close.is_none() && !moves_only(action);
        }
        let _cleanup = Cleanup { runner: self, id };
        if let Some(proof) = &close {
            self.end_game(
                id,
                target,
                DispatchGate {
                    cancel: &cancel,
                    deadline: start + MAX_ACTION,
                    close: Some(proof),
                },
            )?;
            return self.finish(id, None);
        }
        if let Some(kind) = plan.visual {
            self.run_visual(id, target, kind, plan.duration, language, &mut cancel)
                .await?;
            return self.finish(
                id,
                matches!(action, Action::CloseCountdown).then_some((target, &cancel)),
            );
        }
        for cue in plan.cues {
            self.wait(
                id,
                target,
                &mut cancel,
                start + Duration::from_millis(cue.ms),
                false,
            )
            .await?;
            // Check the budget again at the actual syscall: desktop preflight can stall.
            let deadline = if plan.duration.is_zero() {
                start + MAX_ACTION
            } else {
                (start + plan.duration).min(start + Duration::from_millis(cue.ms + 150))
            };
            self.dispatch(
                id,
                target,
                &cue.events,
                DispatchGate {
                    cancel: &cancel,
                    deadline,
                    close: close.as_ref(),
                },
            )?;
        }
        if !plan.duration.is_zero() {
            self.wait(
                id,
                target,
                &mut cancel,
                start + plan.duration.min(MAX_ACTION),
                plan.visual.is_some(),
            )
            .await?;
        }
        self.finish(id, None)
    }

    async fn run_visual(
        &self,
        id: u64,
        target: &Target,
        kind: visual::Kind,
        duration: Duration,
        language: &str,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<(), &'static str> {
        let (signal, revealed) = tokio::sync::oneshot::channel::<Instant>();
        let (hidden, mut cutoff) = tokio::sync::oneshot::channel();
        let at = Arc::new(std::sync::OnceLock::new());
        let device = Arc::clone(&self.device);
        let _hard = HardTimer(tokio::spawn(async move {
            if let Ok(start) = revealed.await {
                tokio::time::sleep_until(start + duration).await;
                device.dismiss(id);
                let _ = hidden.send(());
            }
        }));
        let reveal = Reveal {
            at: Arc::clone(&at),
            signal,
        };
        let paint =
            self.device
                .present(id, target, kind, duration.as_secs() as u8, language, reveal);
        tokio::pin!(paint);
        let preparation_deadline = Instant::now() + Duration::from_secs(4);
        let confirmed = loop {
            self.alive(id, target, cancel, false)?;
            tokio::select! {
                biased;
                changed=cancel.changed()=>{if changed.is_err() || *cancel.borrow(){return Err("trollCancelled");}}
                _=&mut cutoff=>return Err("trollUnavailable"),
                result=&mut paint=>break result?,
                _=tokio::time::sleep_until(preparation_deadline), if at.get().is_none()=>return Err("trollUnavailable"),
                _=tokio::time::sleep(CHECK_EVERY)=>{}
            }
        };
        let start = *at.get().ok_or("trollUnavailable")?;
        if confirmed >= start + duration {
            return Err("trollUnavailable");
        }
        {
            let state = self.state();
            if state.exiting || state.current != Some(id) || *cancel.borrow() {
                return Err("trollCancelled");
            }
            self.started.store(true, Ordering::Release);
        }
        // Alt-tab keeps a screen effect's clock running: it sends no input, its popup stays
        // with the game behind the other window, and OBS keeps showing its copy. The countdown
        // that closes the game must stay in front for all five seconds.
        let away_allowed = kind != visual::Kind::Countdown;
        // Leaving full screen in the same foreground window is not an Alt-Tab.
        let away = || away_allowed && !self.device.window_in_front(target);
        let alive = |cancel: &watch::Receiver<bool>| match self.alive(id, target, cancel, false) {
            Err("trollForeground") if away() => Ok(()),
            result => result,
        };
        loop {
            alive(cancel)?;
            // Time is read after the check: the hard timer can hide the effect at its end while
            // a slow check runs, and that is the effect completing, not failing.
            if !self.device.still_showing(id, target)
                && !away()
                && Instant::now() + NATIVE_HIDE_EARLY < start + duration
            {
                return Err("trollUnavailable");
            }
            tokio::select! {
                biased;
                changed=cancel.changed()=>{if changed.is_err() || *cancel.borrow(){return Err("trollCancelled");}}
                result=&mut cutoff=>{result.map_err(|_|"trollUnavailable")?;break;}
                _=tokio::time::sleep(CHECK_EVERY)=>{}
            }
        }
        alive(cancel)?;
        // An ACK that arrives after reveal cannot prove five full visible seconds before the hard hide.
        if kind == visual::Kind::Countdown
            && (confirmed > start || !self.device.countdown_complete(id, target, start, duration))
        {
            return Err("trollUnavailable");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
