#[cfg(windows)]
mod countdown;
use super::Target;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};
use tokio::sync::oneshot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Ink,
    Rain,
    Lost,
    Countdown,
    Black,
}
impl Kind {
    #[cfg(windows)]
    fn code(self) -> &'static str {
        match self {
            Self::Ink => "ink",
            Self::Rain => "rain",
            Self::Lost => "lost",
            Self::Countdown => "countdown",
            Self::Black => "black",
        }
    }
}

/// Emoji images for the next emoji rain; empty draws the standard emojis.
static RAIN_EMOJIS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(crate) fn set_rain_emojis(urls: Vec<String>) {
    *RAIN_EMOJIS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = urls;
}

#[cfg(windows)]
fn rain_emojis(kind: Kind) -> Vec<String> {
    if kind == Kind::Rain {
        RAIN_EMOJIS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    } else {
        Vec::new()
    }
}

#[derive(Default)]
struct Display(Mutex<Option<Presentation>>);
struct Presentation {
    id: u64,
    ready: Option<oneshot::Sender<()>>,
    painted: Option<oneshot::Sender<()>>,
    shown: bool,
    warning: Option<[f64; 4]>,
    mirrored: bool,
}
impl Display {
    /// Sends the OBS copy under the lock, so a concurrent dismiss can only end it afterwards.
    fn mirror(&self, id: u64, send: impl FnOnce()) {
        let mut slot = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(p) = slot.as_mut().filter(|p| p.id == id && p.shown) {
            p.mirrored = true;
            send();
        }
    }

    fn acknowledge(
        &self,
        window_label: &str,
        phase: &str,
        bounds: Option<[f64; 4]>,
    ) -> Result<oneshot::Sender<()>, &'static str> {
        let mut slot = self.0.lock().map_err(|_| "trollUnavailable")?;
        let state = slot
            .as_mut()
            .filter(|state| window_label == label(state.id))
            .ok_or("trollCancelled")?;
        match phase {
            "ready" if !state.shown => state.ready.take(),
            "painted" if state.shown && state.painted.is_some() => {
                state.warning = bounds;
                state.painted.take()
            }
            _ => None,
        }
        .ok_or("trollCancelled")
    }

    /// Returns whether OBS shows a copy that must end too.
    fn withdraw(&self, id: u64) -> bool {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take_if(|p| p.id == id)
            .is_some_and(|p| p.mirrored)
    }

    fn reveal(
        &self,
        id: u64,
        show: impl FnOnce() -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        if self
            .0
            .lock()
            .map_err(|_| "trollUnavailable")?
            .as_ref()
            .is_none_or(|p| p.id != id)
        {
            return Err("trollCancelled");
        }
        // Window operations may need the main loop, which also handles Panic and exit.
        show()?;
        let mut slot = self.0.lock().map_err(|_| "trollUnavailable")?;
        slot.as_mut()
            .filter(|p| p.id == id)
            .ok_or("trollCancelled")?
            .shown = true;
        Ok(())
    }
}

fn label(id: u64) -> String {
    format!("game-effect-{id}")
}
pub(super) fn install(app: &AppHandle) {
    app.manage(Display::default());
}

fn bundled_page(url: &tauri::Url) -> bool {
    url.path() == "/game-effect.html"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            (url.scheme(), url.host_str()),
            ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
        )
}

#[tauri::command]
pub(crate) fn game_effect_ack(
    window: WebviewWindow,
    phase: String,
    bounds: Option<[f64; 4]>,
    second: Option<u8>,
) -> Result<(), String> {
    if !window.url().is_ok_and(|url| bundled_page(&url)) {
        return Err("trollUnavailable".into());
    }
    let display = window
        .app_handle()
        .try_state::<Display>()
        .ok_or("trollCancelled")?;
    #[cfg(windows)]
    if phase == "tick" {
        return countdown::tick(window.label(), second)
            .then_some(())
            .ok_or_else(|| "trollCancelled".into());
    }
    #[cfg(not(windows))]
    let _ = second;
    let ack = display.acknowledge(window.label(), &phase, bounds)?;
    ack.send(()).map_err(|_| "trollCancelled".into())
}

fn to_obs(app: &AppHandle, event: crate::model::RelayEvent) {
    if let Some(core) = app.try_state::<std::sync::Arc<crate::state::AppCore>>() {
        let _ = core.relay_tx.send(event);
    }
}

pub(super) fn dismiss(app: &AppHandle, id: u64) {
    if let Some(display) = app.try_state::<Display>()
        && display.withdraw(id)
    {
        to_obs(app, crate::model::RelayEvent::GameEffectEnd(id));
    }
    let handle = app.clone();
    // Resolve the unique label on the window-creation thread. No foreign or recycled HWND is hidden.
    let _ = app.run_on_main_thread(move || {
        if let Some(popup) = handle.get_webview_window(&label(id)) {
            #[cfg(windows)]
            if let Ok(hwnd) = popup.hwnd() {
                super::windows_target::hide_popup(hwnd, id);
            }
            let _ = popup.destroy();
        }
    });
}

#[cfg(windows)]
async fn on_popup_thread(
    window: &WebviewWindow,
    work: impl FnOnce(&WebviewWindow, windows::Win32::Foundation::HWND) -> Result<(), &'static str>
    + Send
    + 'static,
) -> Result<(), &'static str> {
    let (done, result) = oneshot::channel();
    let popup = window.clone();
    window
        .run_on_main_thread(move || {
            let outcome = popup
                .hwnd()
                .map_err(|_| "trollUnavailable")
                .and_then(|hwnd| work(&popup, hwnd));
            let _ = done.send(outcome);
        })
        .map_err(|_| "trollUnavailable")?;
    result.await.map_err(|_| "trollCancelled")?
}

// DWM continues composing the cloaked popup. Only remove Relay's own cloak;
// a window hidden by the shell or inherited from a hidden owner cannot prove visibility.
#[cfg(windows)]
fn mask_countdown(
    hwnd: windows::Win32::Foundation::HWND,
    target: &Target,
    masked: bool,
) -> Result<(), &'static str> {
    use windows::Win32::{
        Graphics::Dwm::{
            DWM_CLOAKED_APP, DWMWA_CLOAK, DWMWA_CLOAKED, DwmGetWindowAttribute,
            DwmSetWindowAttribute,
        },
        UI::WindowsAndMessaging::{GW_OWNER, GetWindow, GetWindowThreadProcessId},
    };
    let get_mask = || {
        let mut flags = 0u32;
        // The size and type match the documented DWORD cloak-reason attribute.
        unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut flags as *mut u32).cast(), 4) }
            .ok()?;
        Some(flags)
    };
    let mut pid = 0;
    let (before, after) = if masked {
        (0, DWM_CLOAKED_APP)
    } else {
        (DWM_CLOAKED_APP, 0)
    };
    if unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) } == 0
        || pid != std::process::id()
        || unsafe { GetWindow(hwnd, GW_OWNER) }.ok() != Some(super::windows_target::hwnd(target))
        || get_mask() != Some(before)
    {
        return Err("trollUnavailable");
    }
    let value = u32::from(masked);
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&value as *const u32).cast(), 4) }
        .map_err(|_| "trollUnavailable")?;
    (get_mask() == Some(after))
        .then_some(())
        .ok_or("trollUnavailable")
}

#[cfg(windows)]
pub(super) async fn present(
    app: &AppHandle,
    id: u64,
    target: &Target,
    kind: Kind,
    seconds: u8,
    language: &str,
    reveal: super::executor::Reveal,
) -> Result<tokio::time::Instant, &'static str> {
    use super::windows_target;
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    if windows_target::foreground().as_ref() != Some(target)
        || !windows_target::visual_possible(target)
    {
        return Err("trollForeground");
    }
    let display = app.state::<Display>();
    let (ready, loaded) = oneshot::channel();
    let (painted, mut frame) = oneshot::channel();
    {
        let mut slot = display.0.lock().map_err(|_| "trollUnavailable")?;
        if slot.is_some() {
            return Err("trollBusy");
        }
        *slot = Some(Presentation {
            id,
            ready: Some(ready),
            painted: Some(painted),
            shown: false,
            warning: None,
            mirrored: false,
        });
    }
    struct PendingWindow<'a> {
        app: &'a AppHandle,
        id: u64,
        handed_off: bool,
    }
    impl Drop for PendingWindow<'_> {
        fn drop(&mut self) {
            if !self.handed_off {
                dismiss(self.app, self.id);
            }
        }
    }
    let mut cleanup = PendingWindow {
        app,
        id,
        handed_off: false,
    };
    let emojis = rain_emojis(kind);
    let params = serde_json::json!({"kind":kind.code(),"seconds":seconds,"language":language,"emojis":emojis});
    let window =
        WebviewWindowBuilder::new(app, label(id), WebviewUrl::App("game-effect.html".into()))
            .owner_raw(windows_target::hwnd(target))
            .title("Relay")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .skip_taskbar(true)
            .focusable(false)
            .focused(false)
            .visible(false)
            .minimizable(false)
            .maximizable(false)
            .initialization_script(format!("window.__RELAY_GAME_EFFECT__ = {params};"))
            .build()
            .map_err(|_| "trollUnavailable")?;
    window
        .set_ignore_cursor_events(true)
        .map_err(|_| "trollUnavailable")?;
    loaded.await.map_err(|_| "trollCancelled")?;
    let countdown = kind == Kind::Countdown;
    let warning = if countdown {
        let expected = target.clone();
        on_popup_thread(&window, move |popup, hwnd| {
            let display = popup.app_handle().state::<Display>();
            display.reveal(id, || {
                if windows_target::foreground().as_ref() != Some(&expected)
                    || !windows_target::visual_possible(&expected)
                    || !windows_target::show_owned(hwnd, &expected)
                {
                    return Err("trollForeground");
                }
                mask_countdown(hwnd, &expected, true)
            })?;
            popup
                .eval("window.prepareRelayCountdown()")
                .map_err(|_| "trollUnavailable")
        })
        .await?;
        (&mut frame).await.map_err(|_| "trollUnavailable")?;
        let slot = display.0.lock().map_err(|_| "trollUnavailable")?;
        Some(
            slot.as_ref()
                .filter(|p| p.id == id)
                .and_then(|p| p.warning)
                .ok_or("trollUnavailable")?,
        )
    } else {
        None
    };

    let expected = target.clone();
    let (visible, visibility) = oneshot::channel();
    on_popup_thread(&window, move |popup, hwnd| {
        let display = popup.app_handle().state::<Display>();
        display.reveal(id, || {
            if windows_target::foreground().as_ref() != Some(&expected)
                || !windows_target::visual_possible(&expected)
            {
                return Err("trollForeground");
            }
            if warning.is_none() && !windows_target::show_owned(hwnd, &expected) {
                return Err("trollUnavailable");
            }
            let duration = std::time::Duration::from_secs(u64::from(seconds));
            // Protect a stalled transition as well as ordinary effects whose first paint may never arrive.
            let watchdog = tokio::time::Instant::now() + duration;
            if !windows_target::arm_hard_hide(hwnd, &expected, id, watchdog) {
                return Err("trollUnavailable");
            }
            let start = if let Some(bounds) = warning {
                let area = countdown::region(hwnd, bounds).ok_or("trollUnavailable")?;
                let transition = tokio::time::Instant::now();
                mask_countdown(hwnd, &expected, false)?;
                let start = countdown::start(id, hwnd, &expected, area, reveal, seconds)?;
                // Never grant extra display time for a slow or uncertain reveal. A prepared frame
                // gets a single deadline shared by Win32 and the executor once it is visibly confirmed.
                if start.duration_since(transition) > super::executor::CHECK_EVERY
                    || !windows_target::arm_hard_hide(hwnd, &expected, id, start + duration)
                {
                    windows_target::hide_popup(hwnd, id);
                    return Err("trollUnavailable");
                }
                start
            } else {
                reveal.begin()?
            };
            let _ = visible.send(start);
            Ok(())
        })?;
        popup
            .eval("window.beginRelayGameEffect()")
            .map_err(|_| "trollUnavailable")
    })
    .await?;
    let confirmed = if countdown {
        visibility.await.map_err(|_| "trollCancelled")?
    } else {
        frame.await.map_err(|_| "trollUnavailable")?;
        tokio::time::Instant::now()
    };
    if !still_showing(app, id, target) {
        return Err("trollUnavailable");
    }
    // A game capture never shows this popup, so viewers get the same effect on Relay Visual.
    let text = match kind {
        Kind::Lost => crate::poll::label(language, "trollConnectionLost"),
        Kind::Countdown => crate::poll::label(language, "trollCountdown"),
        Kind::Ink | Kind::Rain | Kind::Black => "",
    };
    display.mirror(id, || {
        to_obs(
            app,
            crate::model::RelayEvent::GameEffect(crate::model::GameEffectEvent {
                id,
                kind: kind.code(),
                seconds,
                text,
                emojis,
            }),
        );
    });
    cleanup.handed_off = true;
    Ok(confirmed)
}

#[cfg(windows)]
pub(super) fn record_countdown_hide(hwnd: windows::Win32::Foundation::HWND, id: u64) {
    countdown::record_hide(hwnd, id);
}

pub(super) fn countdown_complete(
    id: u64,
    target: &Target,
    start: tokio::time::Instant,
    duration: std::time::Duration,
) -> bool {
    #[cfg(windows)]
    {
        countdown::complete(id, target, start, duration)
    }
    #[cfg(not(windows))]
    {
        let _ = (id, target, start, duration);
        false
    }
}

#[cfg(windows)]
pub(super) fn still_showing(app: &AppHandle, id: u64, target: &Target) -> bool {
    app.get_webview_window(&label(id))
        .and_then(|w| w.hwnd().ok())
        .is_some_and(|w| {
            super::windows_target::track_owned(w, target) && countdown::uninterrupted(w, id)
        })
}

#[cfg(not(windows))]
pub(super) async fn present(
    _: &AppHandle,
    _: u64,
    _: &Target,
    _: Kind,
    _: u8,
    _: &str,
    _: super::executor::Reveal,
) -> Result<tokio::time::Instant, &'static str> {
    Err("trollUnavailable")
}
#[cfg(not(windows))]
pub(super) fn still_showing(_: &AppHandle, _: u64, _: &Target) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revealing_on_the_ui_loop_keeps_the_display_lock_free_and_rechecks_after_shutdown() {
        let display = Display::default();
        let (ready, _) = oneshot::channel();
        let (painted, _) = oneshot::channel();
        *display.0.lock().unwrap() = Some(Presentation {
            id: 42,
            ready: Some(ready),
            painted: Some(painted),
            shown: false,
            warning: None,
            mirrored: false,
        });
        assert_eq!(
            display.reveal(42, || {
                assert!(display.0.try_lock().is_ok(), "show must not hold Display");
                display.withdraw(42);
                Ok(())
            }),
            Err("trollCancelled")
        );
        assert!(
            display
                .acknowledge("game-effect-42", "painted", None)
                .is_err()
        );
    }
    #[test]
    fn obs_copies_only_a_shown_current_effect_and_its_end_follows_it() {
        let display = Display::default();
        let present = |shown| Presentation {
            id: 7,
            ready: None,
            painted: None,
            shown,
            warning: None,
            mirrored: false,
        };
        let sent = std::cell::Cell::new(0);
        *display.0.lock().unwrap() = Some(present(false));
        display.mirror(7, || sent.set(sent.get() + 1));
        assert!(!display.withdraw(7), "never shown, nothing to end on OBS");
        *display.0.lock().unwrap() = Some(present(true));
        display.mirror(8, || sent.set(sent.get() + 1));
        display.mirror(7, || sent.set(sent.get() + 1));
        assert_eq!(sent.get(), 1);
        assert!(!display.withdraw(8));
        assert!(display.withdraw(7));
        assert!(!display.withdraw(7), "ended once");
    }
    #[test]
    fn only_the_bundled_private_effect_document_can_acknowledge() {
        for good in [
            "tauri://localhost/game-effect.html",
            "http://tauri.localhost/game-effect.html",
        ] {
            assert!(bundled_page(&tauri::Url::parse(good).unwrap()));
        }
        for bad in [
            "http://localhost:4590/game-effect.html",
            "https://example.invalid/game-effect.html",
            "http://tauri.localhost:9900/game-effect.html",
            "tauri://localhost/panel.html",
            "http://user@tauri.localhost/game-effect.html",
        ] {
            assert!(!bundled_page(&tauri::Url::parse(bad).unwrap()));
        }
    }
}
