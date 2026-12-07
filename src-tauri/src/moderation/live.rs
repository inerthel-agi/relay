//! Background moderation work: the one-second queue tick (safety delay,
//! expiry) and the automatic live preset that follows OBS's stream state.

use std::sync::Arc;
use std::time::Duration;

use super::log::LogAction;
use super::presets;
use crate::state::AppCore;

const LIVE_CHECK_PERIOD: Duration = Duration::from_secs(15);
const LIVE_CHECK_TIMEOUT: Duration = Duration::from_secs(5);
static PASSWORD_READ: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

pub async fn run(core: Arc<AppCore>) {
    let queue = async {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            core.moderation_tick().await;
            crate::ai::advice::advise_held_texts(&core).await;
        }
    };
    tokio::join!(
        queue,
        poll_live(LIVE_CHECK_PERIOD, || check_live(&core)),
        core.expire_image_check_trace()
    );
}

async fn poll_live<F: Future<Output = ()>>(period: Duration, mut check: impl FnMut() -> F) {
    let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        check().await;
    }
}

async fn bounded_probe<F: Future<Output = anyhow::Result<bool>>>(
    limit: Duration,
    probe: F,
) -> Option<bool> {
    tokio::time::timeout(limit, probe).await.ok()?.ok()
}

/// A fresh, bounded OBS check also used immediately before an armed game effect.
pub(crate) async fn streaming_now(port: u16) -> Option<bool> {
    let probe = async {
        let permit = PASSWORD_READ.try_acquire()?;
        let password = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            crate::credentials::load_obs_password().ok().flatten()
        })
        .await?;
        crate::obs::stream_active(port, password.as_deref()).await
    };
    bounded_probe(LIVE_CHECK_TIMEOUT, probe).await
}

/// Applies the live preset when OBS starts streaming and restores the
/// previous settings when it stops. An unreachable OBS changes nothing.
async fn check_live(core: &AppCore) {
    let settings = core.config.read().await.moderation.clone();
    let Some(preset) = settings.live_preset else {
        // No live preset: nothing watches OBS, so the Moderation page must not say "live".
        if let Ok(mut runtime) = core.moderation.lock() {
            runtime.live_streaming = false;
        }
        if let Some(restore) = settings.live_restore {
            let _ = core
                .update_config(|config| {
                    if config.moderation.live_preset.is_none()
                        && config.moderation.live_restore.as_ref() == Some(&restore)
                    {
                        presets::apply(config, &restore);
                        config.moderation.live_restore = None;
                    }
                })
                .await;
        }
        return;
    };
    let Some(streaming) = streaming_now(settings.live_obs_port).await else {
        return;
    };
    let current = core.config.read().await.moderation.clone();
    if current.live_preset != Some(preset) || current.live_obs_port != settings.live_obs_port {
        return;
    }
    if let Ok(mut runtime) = core.moderation.lock() {
        runtime.live_streaming = streaming;
    }
    match (streaming, settings.live_restore.is_some()) {
        (true, false) => {
            // Logged only when this check changed the settings, not when an edit raced it.
            let mut changed = false;
            let applied = core
                .update_config(|config| {
                    if config.moderation.live_preset != Some(preset)
                        || config.moderation.live_obs_port != settings.live_obs_port
                        || config.moderation.live_restore.is_some()
                    {
                        return;
                    }
                    config.moderation.live_restore = Some(presets::capture(config));
                    presets::apply(config, &presets::fields(preset));
                    changed = true;
                })
                .await;
            if changed && applied.is_ok() {
                core.record_moderation(None, LogAction::Held, "live_preset_on", None);
            }
        }
        (false, true) => {
            let mut changed = false;
            let restored = core
                .update_config(|config| {
                    if config.moderation.live_preset == Some(preset)
                        && config.moderation.live_obs_port == settings.live_obs_port
                        && let Some(restore) = config.moderation.live_restore.take()
                    {
                        presets::apply(config, &restore);
                        changed = true;
                    }
                })
                .await;
            if changed && restored.is_ok() {
                core.record_moderation(None, LogAction::Released, "live_preset_off", None);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn slow_live_checks_never_overlap_and_the_whole_probe_has_one_deadline() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let running = Arc::new(AtomicUsize::new(0));
        let (complete, mut results) = tokio::sync::mpsc::unbounded_channel();
        let worker = tokio::spawn({
            let running = running.clone();
            async move {
                poll_live(Duration::from_millis(2), || {
                    let running = running.clone();
                    let complete = complete.clone();
                    async move {
                        assert_eq!(running.fetch_add(1, Ordering::SeqCst), 0);
                        let result =
                            bounded_probe(Duration::from_millis(20), std::future::pending()).await;
                        running.fetch_sub(1, Ordering::SeqCst);
                        let _ = complete.send(result);
                    }
                })
                .await;
            }
        });
        for _ in 0..2 {
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(2), results.recv())
                    .await
                    .unwrap(),
                Some(None)
            );
        }
        worker.abort();
        assert_eq!(
            bounded_probe(Duration::from_secs(1), async { Ok(true) }).await,
            Some(true)
        );
    }

    #[tokio::test]
    async fn clearing_the_live_preset_turns_the_live_indicator_off() {
        let directory = tempfile::tempdir().unwrap();
        let core = crate::state::AppCore::load(directory.path().join("config.json")).unwrap();
        core.moderation.lock().unwrap().live_streaming = true;
        check_live(&core).await;
        assert!(!core.moderation.lock().unwrap().live_streaming);
    }
}
