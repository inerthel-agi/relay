use std::collections::{BTreeMap, HashMap, VecDeque};

use super::{
    Action, Error,
    settings::{Effect, Game, Kind, MAX_CAMERA, Settings, allowed_key},
};
use rand::{Rng, seq::IndexedRandom};
use serde::{Deserialize, Serialize};

pub(super) const WINDOW_MS: u64 = 600_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Choice {
    Named(Kind),
    Roulette,
}

impl Choice {
    pub fn parse(token: &str) -> Option<Self> {
        if token == "roulette" {
            Some(Self::Roulette)
        } else {
            Kind::ALL
                .into_iter()
                .find(|k| k.id() == token)
                .map(Self::Named)
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Named(k) => k.id(),
            Self::Roulette => "roulette",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub kind: Option<Kind>,
    pub action: Action,
    pub name: String,
}

pub(super) fn close_chance(base_percent: f64, recent: usize) -> f64 {
    base_percent / 100.0 * 2.0_f64.powi(-(recent.min(1075) as i32))
}

fn after(at: u64, seconds: u32) -> u64 {
    at.saturating_add(u64::from(seconds) * 1000)
}

#[derive(Clone, Copy)]
pub(super) struct Catalogue<'a> {
    pub settings: &'a Settings,
    pub game: &'a Game,
    pub input: bool,
}

#[derive(Default)]
pub(super) struct Ledger {
    ready: u64,
    members: HashMap<u64, u64>,
    effects: BTreeMap<Kind, u64>,
    roulette_ready: u64,
    roulette_members: HashMap<u64, u64>,
    spins: VecDeque<(u64, u64)>,
}

/// The cooldowns still running, on the wall clock, so a Relay restart does not reset them.
/// The roulette's recent spins are not kept: they only matter for ten minutes.
#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct SavedCooldowns {
    ready: u64,
    members: HashMap<u64, u64>,
    effects: BTreeMap<Kind, u64>,
    roulette_ready: u64,
    roulette_members: HashMap<u64, u64>,
}

/// Moves the deadlines still ahead of `from` onto a clock that reads `to` at the same moment.
fn shifted<K: Copy + Ord + std::hash::Hash, M: FromIterator<(K, u64)>>(
    deadlines: impl IntoIterator<Item = (K, u64)>,
    from: u64,
    to: u64,
) -> M {
    deadlines
        .into_iter()
        .filter(|(_, until)| *until > from)
        .map(|(key, until)| (key, to.saturating_add(until - from)))
        .collect()
}

fn shifted_one(until: u64, from: u64, to: u64) -> u64 {
    if until > from {
        to.saturating_add(until - from)
    } else {
        0
    }
}

impl Ledger {
    /// The running cooldowns, from Relay's own clock (`now`) to the wall clock (`wall`).
    pub fn saved(&self, now: u64, wall: u64) -> SavedCooldowns {
        SavedCooldowns {
            ready: shifted_one(self.ready, now, wall),
            members: shifted(self.members.iter().map(|(k, u)| (*k, *u)), now, wall),
            effects: shifted(self.effects.iter().map(|(k, u)| (*k, *u)), now, wall),
            roulette_ready: shifted_one(self.roulette_ready, now, wall),
            roulette_members: shifted(
                self.roulette_members.iter().map(|(k, u)| (*k, *u)),
                now,
                wall,
            ),
        }
    }

    /// Takes back the saved cooldowns still running on the wall clock.
    pub fn restore(&mut self, saved: SavedCooldowns, now: u64, wall: u64) {
        self.ready = shifted_one(saved.ready, wall, now);
        self.members = shifted(saved.members, wall, now);
        self.effects = shifted(saved.effects, wall, now);
        self.roulette_ready = shifted_one(saved.roulette_ready, wall, now);
        self.roulette_members = shifted(saved.roulette_members, wall, now);
    }

    fn prune(&mut self, now: u64) {
        while self
            .spins
            .front()
            .is_some_and(|(at, _)| now.saturating_sub(*at) >= WINDOW_MS)
        {
            self.spins.pop_front();
        }
        self.members.retain(|_, until| *until > now);
        self.roulette_members.retain(|_, until| *until > now);
    }

    fn gate(&self, choice: Choice, member: u64) -> u64 {
        let common = self
            .ready
            .max(self.members.get(&member).copied().unwrap_or(0));
        match choice {
            Choice::Named(kind) => common.max(self.effects.get(&kind).copied().unwrap_or(0)),
            Choice::Roulette => common
                .max(self.roulette_ready)
                .max(self.roulette_members.get(&member).copied().unwrap_or(0)),
        }
    }

    pub fn select(
        &mut self,
        catalogue: Catalogue<'_>,
        choice: Choice,
        member: u64,
        now: u64,
        rng: &mut impl Rng,
    ) -> Result<Plan, Error> {
        let Catalogue {
            settings,
            game,
            input,
        } = catalogue;
        self.prune(now);
        let selected = match choice {
            Choice::Named(kind) => settings
                .effects
                .iter()
                .find(|e| e.enabled && e.kind == kind)
                .ok_or("trollUnavailable")?,
            Choice::Roulette => {
                if !settings.roulette_enabled {
                    return Err("trollUnavailable".into());
                }
                let available: Vec<_> = settings
                    .effects
                    .iter()
                    .filter(|e| e.enabled && usable(e, game, input).is_ok())
                    .collect();
                if available.is_empty() {
                    return Err(if !input
                        && settings
                            .effects
                            .iter()
                            .any(|e| e.enabled && !e.kind.is_visual())
                    {
                        "trollInputUnavailable"
                    } else {
                        "trollUnavailable"
                    }
                    .into());
                }
                let earliest = available
                    .iter()
                    .map(|e| self.effects.get(&e.kind).copied().unwrap_or(0))
                    .min()
                    .unwrap_or(0);
                let choices: Vec<_> = available
                    .into_iter()
                    .filter(|e| self.effects.get(&e.kind).copied().unwrap_or(0) <= now)
                    .collect();
                let until =
                    self.gate(choice, member)
                        .max(if choices.is_empty() { earliest } else { 0 });
                if until > now {
                    return Err(Error::Cooldown(until));
                }
                // Only a game the owner listed may be closed, never a full-screen window in general.
                if input
                    && !game.executable.is_empty()
                    && rng.random::<f64>()
                        < close_chance(settings.roulette_close_percent, self.spins.len())
                {
                    return Ok(Plan {
                        kind: None,
                        action: Action::CloseGame,
                        name: String::new(),
                    });
                }
                choices.choose(rng).copied().ok_or("trollUnavailable")?
            }
        };
        usable(selected, game, input)?;
        let until = self
            .gate(choice, member)
            .max(self.effects.get(&selected.kind).copied().unwrap_or(0));
        if until > now {
            return Err(Error::Cooldown(until));
        }
        Ok(Plan {
            kind: Some(selected.kind),
            action: action_for(selected, game, rng)?,
            name: selected.name.clone(),
        })
    }

    pub fn charge(
        &mut self,
        catalogue: Catalogue<'_>,
        choice: Choice,
        selected: Option<Kind>,
        member: u64,
        now: u64,
    ) -> u64 {
        let Catalogue {
            settings,
            game,
            input,
        } = catalogue;
        self.prune(now);
        self.ready = after(now, settings.global_cooldown_seconds);
        self.members
            .insert(member, after(now, settings.member_cooldown_seconds));
        if let Some(effect) = selected.and_then(|k| settings.effects.iter().find(|e| e.kind == k)) {
            self.effects
                .insert(effect.kind, after(now, effect.cooldown_seconds));
        }
        let mut next_effect = 0;
        if choice == Choice::Roulette {
            self.roulette_ready = after(now, settings.roulette_global_cooldown_seconds);
            let recent = self
                .spins
                .iter()
                .filter(|(_, actor)| *actor == member)
                .count();
            let factor = 1_u64.checked_shl(recent.min(64) as u32).unwrap_or(u64::MAX);
            let delay = (u64::from(settings.roulette_member_cooldown_seconds) * 1000)
                .saturating_mul(factor);
            self.roulette_members
                .insert(member, now.saturating_add(delay));
            self.spins.push_back((now, member));
            next_effect = settings
                .effects
                .iter()
                .filter(|e| e.enabled && usable(e, game, input).is_ok())
                .map(|e| self.effects.get(&e.kind).copied().unwrap_or(0))
                .min()
                .unwrap_or(0);
        }
        self.gate(choice, member).max(next_effect)
    }
}

pub(super) fn usable(effect: &Effect, game: &Game, input: bool) -> Result<(), Error> {
    if !effect.kind.is_visual() && !input {
        return Err("trollInputUnavailable".into());
    }
    if !effect.kind.seconds().contains(&effect.duration_seconds) {
        return Err("trollUnavailable".into());
    }
    let configured = match effect.kind {
        kind if kind.uses_key() => game.bindings.get(&kind).is_some_and(|key| allowed_key(key)),
        Kind::WeaponSwap => {
            !game.weapon_digits.is_empty() && game.weapon_digits.iter().all(|n| *n <= 9)
        }
        Kind::Look => game.look_distance != 0 && game.look_distance.abs() <= MAX_CAMERA,
        Kind::UTurn | Kind::Spin => {
            game.turn_distance != 0 && game.turn_distance.abs() <= MAX_CAMERA
        }
        _ => true,
    };
    if configured {
        Ok(())
    } else {
        Err("trollUnavailable".into())
    }
}

fn action_for(effect: &Effect, game: &Game, rng: &mut impl Rng) -> Result<Action, Error> {
    let seconds = effect.duration_seconds;
    let key = || {
        game.bindings
            .get(&effect.kind)
            .filter(|k| allowed_key(k))
            .cloned()
            .ok_or(Error::Key("trollUnavailable"))
    };
    Ok(match effect.kind {
        Kind::Forward | Kind::Back | Kind::StrafeLeft | Kind::StrafeRight => Action::Hold {
            key: key()?,
            seconds,
        },
        Kind::SurprisePause | Kind::DropItem | Kind::ExitVehicle => Action::Tap { key: key()? },
        // Jumping keeps going for the effect's duration: the key is pressed twice a second.
        Kind::Jump | Kind::Dance => Action::Dance {
            key: key()?,
            seconds,
        },
        Kind::WeaponSwap => {
            let digit = game
                .weapon_digits
                .choose(rng)
                .filter(|n| **n <= 9)
                .ok_or("trollUnavailable")?;
            Action::Tap {
                key: digit.to_string(),
            }
        }
        Kind::Shake => Action::Shake {
            seconds,
            strength: shake_strength(game.turn_distance),
        },
        Kind::Look => Action::Look {
            dy: game.look_distance,
        },
        Kind::UTurn => Action::UTurn {
            dx: game.turn_distance,
        },
        Kind::Spin => Action::Spin {
            dx: game.turn_distance,
            seconds,
        },
        Kind::Wheel => Action::Wheel { seconds },
        Kind::Ink => Action::Ink { seconds },
        Kind::EmojiRain => Action::EmojiRain { seconds },
        Kind::FakeAlert => Action::FakeAlert { seconds },
        Kind::BlackScreen => Action::BlackScreen { seconds },
    })
}

/// Shake jolts follow the owner's turn distance, which is tuned to their in-game sensitivity:
/// a quarter of it, within 20..=400 mouse counts, or 100 when the game has no turn distance.
pub(crate) fn shake_strength(turn_distance: i32) -> i32 {
    if turn_distance == 0 {
        return 100;
    }
    (turn_distance.unsigned_abs() / 4).clamp(20, 400) as i32
}
