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
const MAX_ACTION: Duration = Duration::from_secs(5);
fn configured_duration(action: &Action) -> Result<Duration, &'static str> {
    use Action::*;
    let seconds = match action {
        Hold { seconds, .. }
        | Dance { seconds, .. }
        | Shake { seconds, .. }
        | Spin { seconds, .. }
        | Wheel { seconds }
        | Ink { seconds }
        | EmojiRain { seconds }
        | FakeAlert { seconds } => *seconds,
        CloseCountdown => 5,
        Tap { .. } | Look { .. } | UTurn { .. } | CloseGame => return Ok(Duration::ZERO),
    };
    (1..=5)
        .contains(&seconds)
        .then(|| Duration::from_secs(u64::from(seconds)))
        .ok_or("trollInputUnavailable")
}

pub(super) fn safe_distance(value: i32) -> bool {
    value != 0 && (-2000..=2000).contains(&value)
}

fn safe_shake(strength: i32) -> bool {
    (1..=250).contains(&strength)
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
    F4,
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

pub(super) trait Device: Send + Sync {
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
    ) -> Dispatch;
    /// Cleanup accepts only key-ups for entries that the runner owns.
    fn release(&self, keys: &[Key]) -> usize;
    fn pointer_allows(&self, target: &Target, dx: i32, dy: i32) -> bool;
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
        let key = |s: &str| Key::owner_binding(s).ok_or("trollInputUnavailable");
        let duration_ms = configured_duration(action)?.as_millis() as u64;
        let distance = |v: i32| {
            if safe_distance(v) {
                Ok(v)
            } else {
                Err("trollInputUnavailable")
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
                add(0, vec![Input::Down(k), Input::Up(k)]);
                0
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
                    return Err("trollInputUnavailable");
                }
                let n = duration_ms;
                let mut rng = rand::rng();
                // Each jolt is undone 40 ms later: the view whips back and the pointer never drifts.
                for t in (0..n).step_by(80) {
                    let x = rng.random_range(-s..=s);
                    let y = rng.random_range(-s..=s);
                    if x != 0 || y != 0 {
                        add(t, vec![Input::Move(x, y)]);
                        add(t + 40, vec![Input::Move(-x, -y)]);
                    }
                }
                n
            }
            Look { dy } => {
                add(0, vec![Input::Move(0, distance(*dy)?)]);
                0
            }
            UTurn { dx } => {
                add(0, vec![Input::Move(distance(*dx)?, 0)]);
                0
            }
            Spin { dx, .. } => {
                let n = duration_ms;
                let dx = i64::from(distance(*dx)?);
                let steps = n.div_ceil(40);
                let mut previous = 0;
                for i in 1..=steps {
                    let next = dx * i as i64 / steps as i64;
                    let delta = (next - previous) as i32;
                    if delta != 0 {
                        add((i - 1) * 40, vec![Input::Move(delta, 0)]);
                    }
                    previous = next;
                }
                n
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
            CloseCountdown => {
                visual = Some(visual::Kind::Countdown);
                5000
            }
            CloseGame => {
                add(
                    0,
                    vec![
                        Input::Down(Key::Alt),
                        Input::Down(Key::F4),
                        Input::Up(Key::F4),
                        Input::Up(Key::Alt),
                    ],
                );
                0
            }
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
            Action::Look { dy } if !safe_distance(*dy) => return Err("trollInputUnavailable"),
            Action::UTurn { dx } | Action::Spin { dx, .. } if !safe_distance(*dx) => {
                return Err("trollInputUnavailable");
            }
            _ => {}
        }
        if self.foreground().as_ref() != Some(target) {
            return Err("trollForeground");
        }
        if action.is_input() || matches!(action, Action::CloseCountdown) {
            if !self.device.input_available() || !self.modifiers_clear(&[]) {
                return Err("trollInputUnavailable");
            }
            match action {
                Action::Hold { key, .. } | Action::Tap { key } | Action::Dance { key, .. } => {
                    let key = Key::owner_binding(key).ok_or("trollInputUnavailable")?;
                    if self.device.down(key) != Some(false)
                        || (MODIFIERS.contains(&key)
                            && self.device.other_key_down(&[]) != Some(false))
                    {
                        return Err("trollInputUnavailable");
                    }
                }
                Action::CloseCountdown | Action::CloseGame
                    if self.device.down(Key::F4) != Some(false)
                        || self.device.other_key_down(&[]) != Some(false) =>
                {
                    return Err("trollInputUnavailable");
                }
                Action::Look { dy } if !self.device.pointer_allows(target, 0, *dy) => {
                    return Err("trollForeground");
                }
                Action::UTurn { dx } | Action::Spin { dx, .. }
                    if !self.device.pointer_allows(target, *dx, 0) =>
                {
                    return Err("trollForeground");
                }
                Action::Wheel { .. } if !self.device.pointer_allows(target, 0, 0) => {
                    return Err("trollForeground");
                }
                Action::Shake { strength, .. } if !safe_shake(*strength) => {
                    return Err("trollInputUnavailable");
                }
                Action::Shake { strength: s, .. }
                    if ![(-s, -s), (-s, *s), (*s, -s), (*s, *s)]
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
                    || device.foreground().as_ref() != Some(&expected)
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
            Err("trollInputUnavailable")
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
            return Err("trollInputUnavailable");
        }
        if self.foreground().as_ref() != Some(target) {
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
        let active = || gate.open(target);
        let (owned, can_prepare) = {
            let state = self.state();
            if state.current != Some(id) {
                return Err("trollCancelled");
            }
            (state.keys.clone(), !state.exiting && active())
        };
        let checked = if can_prepare {
            self.check_batch(target, events, &owned)
        } else {
            Err("trollCancelled")
        };
        // Only the guarded syscall and its receipt must be serialized with Panic/exit.
        let mut state = self.state();
        if state.current != Some(id) {
            return Err("trollCancelled");
        }
        let result = checked.and_then(|()| {
            if state.exiting || state.keys != owned || !active() {
                return Err("trollCancelled");
            }
            // No allocation or fallible work may separate delivery from recording its receipt.
            state
                .keys
                .try_reserve(
                    events
                        .iter()
                        .filter(|e| matches!(e, Input::Down(_)))
                        .count(),
                )
                .map_err(|_| "trollInputUnavailable")?;
            let sent = self.device.send(target, events, &owned, &active);
            for event in events.iter().take(sent.accepted) {
                match *event {
                    Input::Down(key) => state.keys.push(key),
                    Input::Up(key) => state.keys.retain(|&owned| owned != key),
                    _ => {}
                }
            }
            if sent.accepted != 0 {
                self.started.store(true, Ordering::Release);
            }
            if !sent.target_unchanged {
                return Err("trollForeground");
            }
            if !active() {
                return Err("trollCancelled");
            }
            if sent.accepted != events.len() {
                return Err("trollInputUnavailable");
            }
            Ok(())
        });
        if result.is_err() {
            state.current = None;
            state.close_permit = None;
            self.release(&mut state);
        }
        result
    }

    fn check_batch(
        &self,
        target: &Target,
        events: &[Input],
        owned: &[Key],
    ) -> Result<(), &'static str> {
        if !self.device.input_available() || !self.modifiers_clear(owned) {
            return Err("trollInputUnavailable");
        }
        if events
            .iter()
            .any(|event| matches!(event,Input::Down(key) if MODIFIERS.contains(key)))
            && self.device.other_key_down(owned) != Some(false)
        {
            return Err("trollInputUnavailable");
        }
        let mut expected = owned.to_vec();
        for event in events {
            match *event {
                Input::Down(k) => {
                    if expected.contains(&k) || self.device.down(k) != Some(false) {
                        return Err("trollInputUnavailable");
                    }
                    expected.push(k);
                }
                Input::Up(k) => {
                    let Some(index) = expected.iter().position(|&held| held == k) else {
                        return Err("trollInputUnavailable");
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
        if self.foreground().as_ref() != Some(target) {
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
                    return Err("trollInputUnavailable");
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
            state.guarding_input = action.is_input() || matches!(action, Action::CloseCountdown);
        }
        let _cleanup = Cleanup { runner: self, id };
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
        loop {
            self.alive(id, target, cancel, false)?;
            if Instant::now() < start + duration && !self.device.still_showing(id, target) {
                return Err("trollUnavailable");
            }
            tokio::select! {
                biased;
                changed=cancel.changed()=>{if changed.is_err() || *cancel.borrow(){return Err("trollCancelled");}}
                result=&mut cutoff=>{result.map_err(|_|"trollUnavailable")?;break;}
                _=tokio::time::sleep(CHECK_EVERY)=>{}
            }
        }
        self.alive(id, target, cancel, false)?;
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
