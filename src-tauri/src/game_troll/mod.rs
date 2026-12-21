//! Game Troll is armed only in memory. All game interaction passes through the
//! platform boundary; the scheduler never queues a refused request.
use crate::{
    config::AppConfig,
    model::{AuthorIdentity, VisualSegment},
    moderation::MessageVerdict,
    state::AppCore,
};
use rand::{SeedableRng, rngs::StdRng};
use serde::Serialize;
use std::{
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;

pub(crate) mod game_info;
pub(crate) mod platform;
mod policy;
pub(crate) mod settings;
use platform::{Platform, Target};
pub(crate) use policy::Choice;
use policy::{Catalogue, Ledger};
use settings::Settings;

/// Longest wait for an effect's reply: its own limit (30 seconds at most) plus cleanup.
const REPLY_DEADLINE: Duration = Duration::from_secs(35);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Hold { key: String, seconds: u8 },
    Tap { key: String },
    Dance { key: String, seconds: u8 },
    Shake { seconds: u8, strength: i32 },
    Look { dy: i32 },
    UTurn { dx: i32 },
    Spin { dx: i32, seconds: u8 },
    Wheel { seconds: u8 },
    Ink { seconds: u8 },
    EmojiRain { seconds: u8 },
    FakeAlert { seconds: u8 },
    BlackScreen { seconds: u8 },
    CloseCountdown,
    CloseGame,
}

impl Action {
    pub fn is_input(&self) -> bool {
        !matches!(
            self,
            Self::Ink { .. }
                | Self::EmojiRain { .. }
                | Self::FakeAlert { .. }
                | Self::BlackScreen { .. }
                | Self::CloseCountdown
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    Key(&'static str),
    Cooldown(u64),
}
impl From<&'static str> for Error {
    fn from(key: &'static str) -> Self {
        Self::Key(key)
    }
}
impl Error {
    pub fn key(self) -> &'static str {
        match self {
            Self::Key(key) => key,
            Self::Cooldown(_) => "trollCooldown",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub armed: bool,
    pub busy: bool,
    pub input_available: bool,
}

pub(crate) struct Actor {
    pub id: u64,
    pub channel: String,
    pub roles: Vec<String>,
    pub staff: Option<bool>,
    pub identity: AuthorIdentity,
}
pub(crate) struct Receipt {
    pub next: u64,
}

struct Active {
    id: u64,
    cancel: watch::Sender<bool>,
    begun: bool,
}
struct Session {
    settings: Settings,
    armed: bool,
    auto_arm_blocked: bool,
    closed: bool,
    soft_paused: bool,
    ordinal: u64,
    active: Option<Active>,
    stopping: usize,
    ledger: Ledger,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct Admission(u64);

pub(crate) struct Runtime {
    admission: AtomicU64,
    native_name: AtomicBool,
    session: Mutex<Session>,
    platform: OnceLock<Arc<dyn Platform>>,
    clock: Instant,
    /// Where the running cooldowns are kept between Relay sessions.
    cooldowns: OnceLock<std::path::PathBuf>,
}

fn any_full_screen(cfg: &AppConfig) -> bool {
    cfg.game_troll.enabled && cfg.game_troll.any_full_screen_game
}

/// The listed game in front or, when the owner allows it, a full-screen window as a general game.
fn game_in_front<'a>(
    settings: &'a Settings,
    target: &Target,
    full_screen: bool,
) -> Option<&'a settings::Game> {
    settings
        .games
        .iter()
        .find(|g| platform::matches_game(target, &g.executable))
        .or_else(|| (settings.any_full_screen_game && full_screen).then(settings::general_game))
}

pub(crate) fn command_effects(
    settings: &Settings,
    input_available: bool,
) -> Vec<&settings::Effect> {
    if !settings.enabled
        || settings.allowed_channel_ids.is_empty()
        || settings.allowed_role_ids.is_empty()
    {
        return Vec::new();
    }
    settings
        .effects
        .iter()
        .filter(|e| {
            e.enabled
                && settings
                    .games
                    .iter()
                    .chain(settings.any_full_screen_game.then(settings::general_game))
                    .any(|g| policy::usable(e, g, input_available).is_ok())
        })
        .collect()
}

fn owns_name(cfg: &AppConfig) -> bool {
    cfg.game_troll.enabled
        || !cfg
            .custom_commands
            .iter()
            .any(|c| c.enabled && c.name == "troll")
}

// Keep the ledger alive beyond Tauri's managed state. Both normal CRT return
// and Relay's explicit GUI exits can release keys without an event loop.
#[cfg(windows)]
static EXIT_PLATFORM: OnceLock<Arc<dyn Platform>> = OnceLock::new();

pub(crate) fn release_process_input() {
    #[cfg(windows)]
    if let Some(platform) = EXIT_PLATFORM.get() {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| platform.release_input()));
    }
}

#[cfg(windows)]
fn register_exit_release(platform: Arc<dyn Platform>) -> bool {
    extern "C" fn release() {
        release_process_input();
    }
    unsafe extern "C" {
        fn atexit(callback: extern "C" fn()) -> std::ffi::c_int;
    }
    if EXIT_PLATFORM.set(platform).is_err() {
        return false;
    }
    // SAFETY: release has the CRT ABI, lives for the process lifetime, contains
    // unwinds, and serializes cleanup against dispatch on the same ledger.
    unsafe { atexit(release) == 0 }
}

impl Runtime {
    pub fn new(cfg: &AppConfig) -> Self {
        platform::set_any_full_screen(any_full_screen(cfg));
        Self {
            admission: AtomicU64::new(0),
            native_name: AtomicBool::new(owns_name(cfg)),
            session: Mutex::new(Session {
                settings: cfg.game_troll.clone(),
                armed: false,
                auto_arm_blocked: false,
                closed: false,
                soft_paused: false,
                ordinal: 0,
                active: None,
                stopping: 0,
                ledger: Ledger::default(),
            }),
            platform: OnceLock::new(),
            clock: Instant::now(),
            cooldowns: OnceLock::new(),
        }
    }
    /// Keeps the cooldowns in `path` across restarts and takes back the ones still running.
    pub fn keep_cooldowns(self, path: std::path::PathBuf) -> Self {
        // No file yet is the normal first run.
        if let Ok(bytes) = std::fs::read(&path) {
            match serde_json::from_slice(&bytes) {
                Ok(saved) => {
                    let now = self.now();
                    self.lock()
                        .ledger
                        .restore(saved, now, crate::clock::now_ms());
                }
                // The position only: the message can quote the file's values.
                Err(error) => crate::app_log::warn(format_args!(
                    "Game Troll cooldowns could not be read (line {}, column {}): they start empty.",
                    error.line(),
                    error.column()
                )),
            }
        }
        let _ = self.cooldowns.set(path);
        self
    }
    fn save_cooldowns(&self) {
        let Some(path) = self.cooldowns.get() else {
            return;
        };
        let now = self.now();
        let saved = self.lock().ledger.saved(now, crate::clock::now_ms());
        let temporary = path.with_extension("json.tmp");
        let written = serde_json::to_vec(&saved)
            .map_err(std::io::Error::from)
            .and_then(|bytes| {
                use std::io::Write;
                let mut file = std::fs::File::create(&temporary)?;
                file.write_all(&bytes)?;
                // On disk before the rename: a crash must not leave an empty file.
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&temporary, path));
        if let Err(error) = written {
            crate::app_log::warn(format_args!(
                "Game Troll cooldowns could not be saved: {error}"
            ));
        }
    }
    pub fn install_native(&self, platform: Arc<dyn Platform>) -> bool {
        #[cfg(windows)]
        if !register_exit_release(platform.clone()) {
            return false;
        }
        self.install(platform);
        true
    }
    pub fn install(&self, platform: Arc<dyn Platform>) {
        let _ = self.platform.set(platform);
    }
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn now(&self) -> u64 {
        self.clock.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
    }
    pub fn wall_seconds(&self, until: u64) -> u64 {
        crate::clock::now_ms()
            .saturating_add(until.saturating_sub(self.now()))
            .saturating_add(999)
            / 1000
    }
    /// Sampled at receipt, before acknowledgement can yield to another arming or pause session.
    pub fn received(&self) -> Admission {
        Admission(self.admission.load(Ordering::Acquire))
    }
    fn invalidate_admission(&self) {
        self.admission.fetch_add(1, Ordering::AcqRel);
    }
    pub fn handles_name(&self) -> bool {
        self.native_name.load(Ordering::Acquire)
    }

    fn status_locked(s: &Session, input_available: bool) -> Status {
        Status {
            armed: s.armed,
            busy: s.active.is_some() || s.stopping != 0,
            input_available,
        }
    }
    pub fn status(&self) -> Status {
        let input = self.platform.get().is_some_and(|p| p.input_available());
        Self::status_locked(&self.lock(), input)
    }
    /// `/relay troll` suggestions as (name, choice id): the effects that work in the allowed game
    /// in front, or in any allowed game when none is, then roulette, whose empty name means the
    /// default label. Only a hint: a request is checked again when it runs.
    pub fn suggestions(&self) -> Vec<(String, &'static str)> {
        let native = self.platform.get();
        let input = native.is_some_and(|p| p.input_available());
        // Ask Windows before taking the session lock.
        let front = native.and_then(|p| p.foreground());
        let full_screen = native
            .zip(front.as_ref())
            .is_some_and(|(p, t)| p.full_screen(t));
        let s = self.lock();
        let game = front.and_then(|t| game_in_front(&s.settings, &t, full_screen));
        let mut offered: Vec<_> = command_effects(&s.settings, input)
            .into_iter()
            .filter(|e| game.is_none_or(|g| policy::usable(e, g, input).is_ok()))
            .map(|e| (e.name.clone(), e.kind.id()))
            .collect();
        if s.settings.roulette_enabled && !offered.is_empty() {
            offered.push((s.settings.roulette_name.clone(), "roulette"));
        }
        offered
    }

    fn cancel_locked(s: &mut Session) {
        s.armed = false;
        if let Some(active) = &s.active {
            active.cancel.send_replace(true);
        }
        // A previous refused key-up can still be on the platform ledger after its lease ends.
        s.stopping += 1;
    }
    fn stop_platform(&self) {
        // Window/key cleanup may run on another thread. Keep admission closed
        // until it returns, without holding the request-state mutex.
        if let Some(platform) = self.platform.get() {
            platform.stop();
        }
        self.lock().stopping -= 1;
    }
    pub fn disarm(&self) {
        {
            let mut s = self.lock();
            self.invalidate_admission();
            s.auto_arm_blocked = true;
            Self::cancel_locked(&mut s);
        }
        self.stop_platform();
    }
    pub fn set_soft_paused(&self, paused: bool) {
        let stop = {
            let mut s = self.lock();
            if s.soft_paused != paused {
                self.invalidate_admission();
            }
            s.soft_paused = paused;
            if paused
                && let Some(a) = &s.active
                && (!a.begun || !self.platform.get().is_some_and(|p| p.started()))
                && !a.cancel.send_replace(true)
            {
                s.stopping += 1;
                true
            } else {
                false
            }
        };
        if stop {
            self.stop_platform();
        }
    }
    pub fn shutdown(&self) {
        {
            let mut s = self.lock();
            self.invalidate_admission();
            s.closed = true;
            s.armed = false;
            if let Some(a) = &s.active {
                a.cancel.send_replace(true);
            }
        }
        // Repeat idempotent release even if another cancellation is still unwinding.
        if let Some(platform) = self.platform.get() {
            platform.release_input();
            platform.stop();
        }
    }
    /// A ready save can arm a fresh session. Stop and Panic veto automatic arming
    /// until a successful manual arm or a new session.
    pub fn settings_changed(&self, cfg: &AppConfig, panic: impl FnOnce() -> bool) {
        self.native_name.store(owns_name(cfg), Ordering::Release);
        platform::set_any_full_screen(any_full_screen(cfg));
        {
            let mut s = self.lock();
            if s.settings == cfg.game_troll {
                return;
            }
            self.invalidate_admission();
            s.settings.clone_from(&cfg.game_troll);
            Self::cancel_locked(&mut s);
        }
        self.stop_platform();
        let _ = self.auto_arm(panic);
    }
    pub fn auto_arm(&self, panic: impl FnOnce() -> bool) -> Option<Result<Status, Error>> {
        let stay = self.lock().settings.stay_armed;
        stay.then(|| self.try_arm(true, panic))
    }
    fn arm(&self, armed: bool, panic: impl FnOnce() -> bool) -> Result<Status, Error> {
        if !armed {
            self.disarm();
            return Ok(self.status());
        }
        self.try_arm(false, panic)
    }
    fn try_arm(&self, automatic: bool, panic: impl FnOnce() -> bool) -> Result<Status, Error> {
        let capability = self
            .platform
            .get()
            .map(|platform| platform.input_available());
        let mut s = self.lock();
        if s.closed || panic() || (automatic && (!s.settings.stay_armed || s.auto_arm_blocked)) {
            return Err("trollDisarmed".into());
        }
        let settings = &s.settings;
        let input = capability.ok_or("trollUnavailable")?;
        if command_effects(settings, input).is_empty() {
            if !input && !command_effects(settings, true).is_empty() {
                return Err("trollInputUnavailable".into());
            }
            return Err("trollUnavailable".into());
        }
        if !s.armed {
            self.invalidate_admission();
        }
        s.auto_arm_blocked = false;
        s.armed = true;
        Ok(Self::status_locked(&s, input))
    }
    fn reserve(
        &self,
        actor: &Actor,
        choice: Choice,
        panic: bool,
        received: Admission,
    ) -> Result<Lease<'_>, Error> {
        let mut s = self.lock();
        if self.received() != received {
            return Err("trollCancelled".into());
        }
        if !s.settings.enabled || !s.armed || s.closed || panic {
            return Err("trollDisarmed".into());
        }
        if s.soft_paused {
            return Err("livePaused".into());
        }
        if !s.settings.authorize(&actor.channel, &actor.roles) {
            return Err("trollAccess".into());
        }
        if !matches!(choice,Choice::Roulette if s.settings.roulette_enabled)
            && !matches!(choice,Choice::Named(kind) if s.settings.effects.iter().any(|e|e.enabled && e.kind==kind))
        {
            return Err("trollUnavailable".into());
        }
        if s.active.is_some() || s.stopping != 0 {
            return Err("trollBusy".into());
        }
        let (cancel, rx) = watch::channel(false);
        s.ordinal = s.ordinal.wrapping_add(1);
        let id = s.ordinal;
        s.active = Some(Active {
            id,
            cancel,
            begun: false,
        });
        Ok(Lease {
            runtime: self,
            id,
            rx,
            settings: s.settings.clone(),
        })
    }
}

struct Lease<'a> {
    runtime: &'a Runtime,
    id: u64,
    rx: watch::Receiver<bool>,
    settings: Settings,
}
impl Lease<'_> {
    fn current(&self) -> Result<(), Error> {
        let s = self.runtime.lock();
        if s.closed
            || !s.armed
            || *self.rx.borrow()
            || s.active.as_ref().is_none_or(|a| a.id != self.id)
        {
            return Err("trollCancelled".into());
        }
        Ok(())
    }
    fn target(&self, platform: &dyn Platform, target: &Target) -> Result<(), Error> {
        self.current()?;
        if !target.matches(platform.foreground(), || platform.full_screen(target)) {
            return Err("trollForeground".into());
        }
        Ok(())
    }
    async fn while_current<T>(&self, work: impl Future<Output = T>) -> Result<T, Error> {
        self.current()?;
        let mut cancelled = self.rx.clone();
        tokio::select! { biased; _=cancelled.wait_for(|&stop|stop)=>Err("trollCancelled".into()), result=work=>Ok(result) }
    }
    async fn run(
        &self,
        platform: &dyn Platform,
        target: &Target,
        effect: &Action,
        lang: &str,
    ) -> Result<(), Error> {
        self.target(platform, target)?;
        platform.eligible(target, effect)?;
        if effect != &Action::CloseCountdown {
            let mut s = self.runtime.lock();
            if s.soft_paused {
                return Err("livePaused".into());
            }
            let Some(active) = s
                .active
                .as_mut()
                .filter(|a| a.id == self.id && !*a.cancel.borrow())
            else {
                return Err("trollCancelled".into());
            };
            active.begun = true;
        }
        let mut cancelled = self.rx.clone();
        let run = async { platform.run(target, effect, self.rx.clone(), lang).await };
        tokio::select! {
            biased;
            _=cancelled.wait_for(|&stop|stop)=>Err("trollCancelled".into()),
            result=run=>result.map_err(Error::from),
            // The platform enforces each effect's limit; this bounds its cleanup reply.
            _=tokio::time::sleep(REPLY_DEADLINE)=>Err("trollCancelled".into()),
        }
    }
}
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        {
            let mut s = self.runtime.lock();
            if s.active.as_ref().is_none_or(|a| a.id != self.id) {
                return;
            }
            s.active = None;
            s.stopping += 1;
        }
        self.runtime.stop_platform();
    }
}

#[tauri::command]
pub fn get_game_troll_status(core: tauri::State<'_, Arc<AppCore>>) -> Status {
    core.game_troll.status()
}

#[tauri::command]
pub fn set_game_troll_armed(
    core: tauri::State<'_, Arc<AppCore>>,
    armed: bool,
) -> Result<Status, String> {
    core.game_troll
        .arm(armed, || core.outputs_paused())
        .map_err(|e| e.key().to_owned())
}

struct Announcement {
    text: String,
    author: AuthorIdentity,
}

async fn announcement(
    core: &AppCore,
    cfg: &AppConfig,
    actor: &Actor,
    effect: &str,
    action: &Action,
    lang: &str,
) -> Result<Announcement, Error> {
    if cfg
        .moderation
        .blocked_user_ids
        .contains(&actor.id.to_string())
    {
        return Err("trollAccess".into());
    }
    let mut author = crate::moderation::anonymous_author(actor.identity.clone(), cfg);
    if !cfg.show_author {
        author.username = "Anonymous".into();
        author.display_avatar_url = String::new();
    }
    let text = crate::poll::label(lang, "trollAnnouncement").replace("{effect}", effect);
    let scoped =
        crate::moderation::scope_config(cfg.clone(), crate::moderation::Lane::Notifications);
    let mut fields = vec![effect.to_owned(), text.clone(), author.username.clone()];
    match action {
        Action::FakeAlert { .. } => {
            fields.push(crate::poll::label(lang, "trollConnectionLost").to_owned())
        }
        Action::CloseGame => fields.extend((1..=5).map(|s| {
            crate::poll::label(lang, "trollCountdown").replace("{seconds}", &s.to_string())
        })),
        _ => {}
    }
    let combined = fields.join("\n");
    for value in fields
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(combined.as_str()))
    {
        let report = crate::state::classify_notification_privacy(value, &[], &scoped);
        if !matches!(
            crate::privacy::action_for(&report, &scoped),
            crate::privacy::PrivacyAction::Allow
        ) {
            return Err("trollFiltered".into());
        }
    }
    let trusted = cfg
        .moderation
        .trusted_user_ids
        .contains(&actor.id.to_string())
        || actor
            .roles
            .iter()
            .any(|r| cfg.moderation.trusted_role_ids.contains(r));
    let verdict = actor.staff.map(|staff| MessageVerdict {
        author_id: actor.id.to_string(),
        channel_id: actor.channel.clone(),
        trusted: staff || trusted,
        ..Default::default()
    });
    if core
        .notification_watch(cfg, &combined, verdict.as_ref())
        .await
        .is_some()
    {
        return Err("trollFiltered".into());
    }
    Ok(Announcement { text, author })
}
fn same_notice_policy(a: &AppConfig, b: &AppConfig) -> bool {
    a.show_author == b.show_author
        && a.moderation == b.moderation
        && a.ai == b.ai
        && crate::privacy::config_signature(a) == crate::privacy::config_signature(b)
}

pub(crate) async fn trigger(
    core: &Arc<AppCore>,
    actor: Actor,
    choice: Option<Choice>,
    received: Admission,
) -> Result<Receipt, Error> {
    let mut effect = "unknown";
    let result = match choice {
        Some(choice) => {
            run(
                core,
                &actor,
                choice,
                received,
                rand::random(),
                crate::moderation::live::streaming_now,
                &mut effect,
            )
            .await
        }
        None => Err("trollUnavailable".into()),
    };
    crate::app_log::info(format_args!(
        "Game Troll actor={} request={} effect={} outcome={}",
        actor.id,
        choice.map(Choice::id).unwrap_or("unknown"),
        effect,
        result.as_ref().map_or_else(|e| e.key(), |_| "completed")
    ));
    result
}

/// Emoji images for the rain: none in Normal style, else the owner's picks or every server emoji.
async fn rain_urls(core: &Arc<AppCore>, settings: &Settings) -> Vec<String> {
    if settings.rain_style == settings::RainStyle::Normal {
        return Vec::new();
    }
    let codes = if settings.rain_emojis.is_empty() {
        crate::bot::server_emojis(core).await.unwrap_or_default()
    } else {
        settings.rain_emojis.clone()
    };
    // shortcut: a server with more than 50 emojis rains its first 50 by name; pick at random if owners mind.
    codes
        .iter()
        .filter_map(|code| settings::emoji_url(code))
        .take(50)
        .collect()
}

async fn run<F: Future<Output = Option<bool>>>(
    core: &Arc<AppCore>,
    actor: &Actor,
    choice: Choice,
    received: Admission,
    seed: u64,
    live: impl Fn(u16) -> F,
    effect_id: &mut &'static str,
) -> Result<Receipt, Error> {
    let runtime = &core.game_troll;
    let lease = runtime.reserve(actor, choice, core.outputs_paused(), received)?;
    let platform = runtime.platform.get().ok_or("trollUnavailable")?;
    let mut target = platform.foreground().ok_or("trollForeground")?;
    let game = game_in_front(&lease.settings, &target, platform.full_screen(&target))
        .ok_or("trollForeground")?;
    target.full_screen_only = game.executable.is_empty();
    let input = platform.input_available();
    let catalogue = Catalogue {
        settings: &lease.settings,
        game,
        input,
    };
    let plan = runtime.lock().ledger.select(
        catalogue,
        choice,
        actor.id,
        runtime.now(),
        &mut StdRng::seed_from_u64(seed),
    )?;
    *effect_id = plan.kind.map_or("closeGame", |k| k.id());
    platform.eligible(&target, &plan.action)?;
    let lang = core.interface_preferences.read().await.language.clone();
    let name = if plan.kind.is_some() {
        plan.name.as_str()
    } else {
        crate::poll::label(&lang, "trollCloseGame")
    };
    let cfg = core.config.read().await.clone();
    let obs_port = (*core.startup_obs_port.borrow())
        .filter(|port| *port != 0)
        .unwrap_or(cfg.moderation.live_obs_port);
    let notice = lease
        .while_current(announcement(core, &cfg, actor, name, &plan.action, &lang))
        .await??;
    if lease.settings.live_only && lease.while_current(live(obs_port)).await? != Some(true) {
        return Err("trollLiveRequired".into());
    }
    // Keep an audit of the selected effect even if the process exits during execution.
    crate::app_log::info(format_args!(
        "Game Troll actor={} request={} effect={} outcome=admitted",
        actor.id,
        choice.id(),
        *effect_id
    ));
    if plan.action == Action::CloseGame {
        let start = tokio::time::Instant::now();
        lease
            .run(platform.as_ref(), &target, &Action::CloseCountdown, &lang)
            .await?;
        if start.elapsed() < Duration::from_secs(5) {
            return Err("trollCancelled".into());
        }
        if lease.settings.live_only && lease.while_current(live(obs_port)).await? != Some(true) {
            return Err("trollLiveRequired".into());
        }
    }
    if !same_notice_policy(&cfg, &*core.config.read().await) {
        return Err("trollFiltered".into());
    }
    if matches!(plan.action, Action::EmojiRain { .. }) {
        platform::visual::set_rain_emojis(rain_urls(core, &lease.settings).await);
    }
    let charged_at = runtime.now();
    let ran = lease
        .run(platform.as_ref(), &target, &plan.action, &lang)
        .await;
    let next = {
        let mut s = runtime.lock();
        if let Err(error) = ran {
            // An effect that reached the game counts even when it fails later (the game
            // left the foreground), or the member could send it again at once. Panic and
            // disarm stop the platform, which clears `started`: those are not charged.
            let begun = s
                .active
                .as_ref()
                .is_some_and(|a| a.id == lease.id && a.begun);
            if begun && platform.started() {
                s.ledger
                    .charge(catalogue, choice, plan.kind, actor.id, charged_at);
                drop(s);
                runtime.save_cooldowns();
            }
            return Err(error);
        }
        if !s.armed || *lease.rx.borrow() || s.active.as_ref().is_none_or(|a| a.id != lease.id) {
            return Err("trollCancelled".into());
        }
        s.ledger
            .charge(catalogue, choice, plan.kind, actor.id, charged_at)
    };
    runtime.save_cooldowns();
    let latest = core.config.read().await.clone();
    let approved = if same_notice_policy(&cfg, &latest) {
        Some(notice)
    } else {
        announcement(core, &latest, actor, name, &plan.action, &lang)
            .await
            .ok()
    };
    if let Some(notice) = approved {
        let timestamp = crate::clock::now_ms();
        let id = format!("game-troll-{}", lease.id);
        let ticket = core
            .register_stage_output(
                timestamp,
                &id,
                0,
                crate::stage_scheduler::StageLane::Notification,
            )
            .await;
        if lease.current().is_ok() && same_notice_policy(&latest, &*core.config.read().await) {
            let segments = vec![VisualSegment {
                kind: "text".into(),
                value: notice.text.clone(),
                url: None,
                animated: false,
            }];
            core.complete_notification(
                ticket,
                crate::model::NotificationEvent {
                    game_troll_receipt: true,
                    reply: None,
                    id,
                    text: notice.text,
                    author: notice.author,
                    guild_tag: None,
                    timestamp,
                    segments,
                },
            )
            .await;
        } else {
            core.cancel_stage_output(ticket).await;
        }
    }
    Ok(Receipt { next })
}

#[cfg(test)]
mod tests;
