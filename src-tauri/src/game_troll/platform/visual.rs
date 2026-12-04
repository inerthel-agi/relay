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
}
impl Kind {
    #[cfg(windows)]
    fn code(self) -> &'static str {
        match self {
            Self::Ink => "ink",
            Self::Rain => "rain",
            Self::Lost => "lost",
            Self::Countdown => "countdown",
        }
    }
}

#[derive(Default)]
struct Display(Mutex<Option<Presentation>>);
struct Presentation {
    id: u64,
    ready: Option<oneshot::Sender<()>>,
    painted: Option<oneshot::Sender<()>>,
    shown: bool,
}
impl Display {
    fn acknowledge(
        &self,
        window_label: &str,
        phase: &str,
    ) -> Result<oneshot::Sender<()>, &'static str> {
        let mut slot = self.0.lock().map_err(|_| "trollUnavailable")?;
        let state = slot
            .as_mut()
            .filter(|state| window_label == label(state.id))
            .ok_or("trollCancelled")?;
        match phase {
            "ready" if !state.shown => state.ready.take(),
            "painted" if state.shown => state.painted.take(),
            _ => None,
        }
        .ok_or("trollCancelled")
    }

    fn withdraw(&self, id: u64) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take_if(|p| p.id == id);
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
pub(crate) fn game_effect_ack(window: WebviewWindow, phase: String) -> Result<(), String> {
    if !window.url().is_ok_and(|url| bundled_page(&url)) {
        return Err("trollUnavailable".into());
    }
    let display = window
        .app_handle()
        .try_state::<Display>()
        .ok_or("trollCancelled")?;
    let ack = display.acknowledge(window.label(), &phase)?;
    ack.send(()).map_err(|_| "trollCancelled".into())
}

pub(super) fn dismiss(app: &AppHandle, id: u64) {
    if let Some(display) = app.try_state::<Display>() {
        display.withdraw(id);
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
    let (painted, frame) = oneshot::channel();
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
    let params = serde_json::json!({"kind":kind.code(),"seconds":seconds,"language":language});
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
    let (shown, revealed) = oneshot::channel();
    let popup = window.clone();
    let expected = target.clone();
    app.run_on_main_thread(move || {
        let result = (|| {
            let hwnd = popup.hwnd().map_err(|_| "trollUnavailable")?;
            let display = popup.app_handle().state::<Display>();
            display.reveal(id, || {
                if windows_target::foreground().as_ref() != Some(&expected)
                    || !windows_target::visual_possible(&expected)
                    || !windows_target::show_owned(hwnd, &expected)
                {
                    return Err("trollUnavailable");
                }
                Ok(())
            })?;
            // Arm the OS timer before the evaluation that first makes any content visible.
            if !windows_target::arm_hard_hide(hwnd, &expected, id, seconds) {
                return Err("trollUnavailable");
            }
            reveal.begin()?;
            popup
                .eval("window.beginRelayGameEffect()")
                .map_err(|_| "trollUnavailable")
        })();
        let _ = shown.send(result);
    })
    .map_err(|_| "trollUnavailable")?;
    revealed.await.map_err(|_| "trollCancelled")??;
    frame.await.map_err(|_| "trollUnavailable")?;
    let confirmed = tokio::time::Instant::now();
    if !still_showing(app, id, target) {
        return Err("trollUnavailable");
    }
    cleanup.handed_off = true;
    Ok(confirmed)
}

#[cfg(windows)]
pub(super) fn still_showing(app: &AppHandle, id: u64, target: &Target) -> bool {
    app.get_webview_window(&label(id))
        .and_then(|w| w.hwnd().ok())
        .is_some_and(|w| super::windows_target::track_owned(w, target))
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
        });
        assert_eq!(
            display.reveal(42, || {
                assert!(display.0.try_lock().is_ok(), "show must not hold Display");
                display.withdraw(42);
                Ok(())
            }),
            Err("trollCancelled")
        );
        assert!(display.acknowledge("game-effect-42", "painted").is_err());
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
