use super::*;

#[test]
fn defaults_send_nothing_and_stay_within_limits() {
    let settings = AiSettings::default();
    assert_eq!(settings.provider, None);
    assert_eq!(settings.model_tier, AiModelTier::Fast);
    settings.validate().unwrap();
}

#[test]
fn providers_use_stable_names_in_the_config() {
    assert_eq!(
        serde_json::to_value(AiProvider::OpenAi).unwrap(),
        serde_json::json!("openai")
    );
    assert_eq!(
        serde_json::to_value(AiProvider::Anthropic).unwrap(),
        serde_json::json!("anthropic")
    );
    assert!(serde_json::from_value::<AiProvider>(serde_json::json!("gemini")).is_err());
    let settings: AiSettings =
        serde_json::from_value(serde_json::json!({ "provider": "anthropic" })).unwrap();
    assert_eq!(settings.provider, Some(AiProvider::Anthropic));
    assert_eq!(settings.max_calls_per_day, 1_000);
}

#[test]
fn request_limits_are_bounded() {
    let valid = AiSettings {
        max_calls_per_hour: MAX_CALLS_PER_HOUR,
        max_calls_per_day: MAX_CALLS_PER_DAY,
        ..AiSettings::default()
    };
    valid.validate().unwrap();
    for (hour, day) in [
        (0, 10),
        (10, 0),
        (MAX_CALLS_PER_HOUR + 1, MAX_CALLS_PER_DAY),
        (10, MAX_CALLS_PER_DAY + 1),
        (50, 20),
    ] {
        let settings = AiSettings {
            max_calls_per_hour: hour,
            max_calls_per_day: day,
            ..AiSettings::default()
        };
        assert!(settings.validate().is_err(), "{hour}/{day}");
    }
}

#[test]
fn every_provider_and_tier_names_a_model() {
    let mut models = Vec::new();
    for provider in [AiProvider::OpenAi, AiProvider::Anthropic] {
        for tier in [AiModelTier::Fast, AiModelTier::Precise] {
            models.push(model_id(provider, tier));
        }
    }
    models.sort_unstable();
    models.dedup();
    assert_eq!(models.len(), 4);
    // The panel shows the same table.
    let panel = include_str!("../../../gui/moderation-ui.mjs");
    for model in models {
        assert!(panel.contains(&format!("\"{model}\"")), "{model}");
    }
}

fn settings(hour: u16, day: u16) -> AiSettings {
    AiSettings {
        provider: Some(AiProvider::OpenAi),
        max_calls_per_hour: hour,
        max_calls_per_day: day,
        ..AiSettings::default()
    }
}

#[test]
fn caps_count_requests_over_a_rolling_hour_and_day() {
    let mut gate = AiGate::default();
    let limits = settings(2, 3);
    let provider = AiProvider::OpenAi;
    gate.acquire(provider, &limits, 0, false).unwrap();
    gate.acquire(provider, &limits, 1, false).unwrap();
    assert_eq!(
        gate.acquire(provider, &limits, 2, false),
        Err(AiError::HourlyLimit)
    );
    // A manual test respects the caps too.
    assert_eq!(
        gate.acquire(provider, &limits, 2, true),
        Err(AiError::HourlyLimit)
    );
    // The first request left the last hour, not the last day.
    gate.acquire(provider, &limits, HOUR_MS, false).unwrap();
    assert_eq!(
        gate.acquire(provider, &limits, HOUR_MS + 1, false),
        Err(AiError::DailyLimit)
    );
    gate.acquire(provider, &limits, DAY_MS + 1, false).unwrap();
}

/// Audit finding 6: one member's messages cannot use up the hourly cap and
/// leave the others' texts unchecked.
#[test]
fn one_member_uses_at_most_a_third_of_the_hourly_cap() {
    let mut gate = AiGate::default();
    let limits = settings(6, 100);
    let provider = AiProvider::OpenAi;
    let (a, b) = (Some("1000000000000000001"), Some("1000000000000000002"));
    gate.acquire_for(provider, &limits, 0, false, a).unwrap();
    gate.acquire_for(provider, &limits, 1, false, a).unwrap();
    assert_eq!(
        gate.acquire_for(provider, &limits, 2, false, a),
        Err(AiError::HourlyLimit)
    );
    // Other members and requests asked from the panel still pass.
    gate.acquire_for(provider, &limits, 3, false, b).unwrap();
    for at in 4..7 {
        gate.acquire(provider, &limits, at, false).unwrap();
    }
    // The cap of every request still applies.
    assert_eq!(
        gate.acquire_for(provider, &limits, 7, false, b),
        Err(AiError::HourlyLimit)
    );
    // A refusal is not an outage, and old requests leave the member list.
    assert_eq!(gate.failures, 0);
    gate.acquire_for(provider, &limits, HOUR_MS + 3, false, a)
        .unwrap();
    assert_eq!(gate.member_calls.len(), 1);
    // A tiny cap still lets each member send one request.
    let mut gate = AiGate::default();
    gate.acquire_for(provider, &settings(1, 100), 0, false, a)
        .unwrap();
}

#[test]
fn repeated_outages_pause_the_ai_for_five_minutes() {
    let mut gate = AiGate::default();
    let limits = settings(100, 100);
    let provider = AiProvider::Anthropic;
    for error in [AiError::Unavailable, AiError::Timeout] {
        gate.record::<()>(provider, &Err(error), 0);
    }
    gate.acquire(provider, &limits, 1, false).unwrap();
    gate.record::<()>(provider, &Err(AiError::RateLimited), 10);
    assert_eq!(
        gate.acquire(provider, &limits, 11, false),
        Err(AiError::Paused)
    );
    assert_eq!(
        gate.acquire(provider, &limits, 10 + BREAKER_PAUSE_MS - 1, false),
        Err(AiError::Paused)
    );
    gate.acquire(provider, &limits, 10 + BREAKER_PAUSE_MS, false)
        .unwrap();
    // A refusal or a bad answer is not an outage.
    for _ in 0..5 {
        gate.record::<()>(provider, &Err(AiError::InvalidOutput), 20);
    }
    gate.acquire(provider, &limits, 10 + BREAKER_PAUSE_MS + 1, false)
        .unwrap();
}

#[test]
fn a_refused_key_or_spend_limit_stops_only_that_provider() {
    let mut gate = AiGate::default();
    let limits = settings(100, 100);
    gate.record::<()>(AiProvider::OpenAi, &Err(AiError::SpendLimit), 0);
    assert_eq!(
        gate.acquire(AiProvider::OpenAi, &limits, 1, false),
        Err(AiError::SpendLimit)
    );
    gate.acquire(AiProvider::Anthropic, &limits, 1, false)
        .unwrap();
    // The user checks the fix with a manual test; success clears the stop.
    gate.acquire(AiProvider::OpenAi, &limits, 2, true).unwrap();
    gate.record(AiProvider::OpenAi, &Ok(()), 3);
    gate.acquire(AiProvider::OpenAi, &limits, 4, false).unwrap();

    gate.record::<()>(AiProvider::OpenAi, &Err(AiError::KeyRefused), 5);
    assert_eq!(
        gate.acquire(AiProvider::OpenAi, &limits, 6, false),
        Err(AiError::KeyRefused)
    );
    gate.reset();
    gate.acquire(AiProvider::OpenAi, &limits, 7, false).unwrap();
}

#[test]
fn the_free_image_filter_obeys_the_breaker_but_not_the_caps() {
    let mut gate = AiGate::default();
    let settings = AiSettings {
        max_calls_per_hour: 1,
        max_calls_per_day: 1,
        ..AiSettings::default()
    };
    // Paid caps reached: the free filter is still available.
    gate.acquire(AiProvider::OpenAi, &settings, 0, false)
        .unwrap();
    assert!(
        gate.acquire(AiProvider::OpenAi, &settings, 1, false)
            .is_err()
    );
    assert!(gate.available(AiProvider::OpenAi, 1).is_ok());
    // Transient failures open the breaker: the free filter waits too.
    for _ in 0..BREAKER_FAILURES {
        gate.record(AiProvider::OpenAi, &Err::<(), _>(AiError::Timeout), 2);
    }
    assert_eq!(gate.available(AiProvider::OpenAi, 3), Err(AiError::Paused));
    // A refused key stops that provider only.
    gate.reset();
    gate.record(AiProvider::OpenAi, &Err::<(), _>(AiError::KeyRefused), 4);
    assert_eq!(
        gate.available(AiProvider::OpenAi, 5),
        Err(AiError::KeyRefused)
    );
    assert!(gate.available(AiProvider::Anthropic, 5).is_ok());
    // The other provider's success or stop leaves that stop alone.
    gate.record(AiProvider::Anthropic, &Ok(()), 6);
    assert_eq!(
        gate.available(AiProvider::OpenAi, 7),
        Err(AiError::KeyRefused)
    );
    gate.record(AiProvider::Anthropic, &Err::<(), _>(AiError::SpendLimit), 8);
    assert_eq!(
        gate.available(AiProvider::OpenAi, 9),
        Err(AiError::KeyRefused)
    );
    assert_eq!(
        gate.acquire(AiProvider::Anthropic, &settings, 9, false),
        Err(AiError::SpendLimit)
    );
}
