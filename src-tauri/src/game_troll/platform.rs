//! Game Troll operates only on the owner's selected foreground process instance.
use super::Action;
use futures_util::future::BoxFuture;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::AppHandle;
use tokio::sync::watch;

mod executor;
pub(crate) mod visual;
#[cfg(windows)]
mod windows_input;
#[cfg(windows)]
mod windows_target;
#[cfg(windows)]
pub(crate) use windows_target::{game_icon, game_labels};

pub(crate) fn input_available() -> bool {
    #[cfg(all(windows, not(test)))]
    {
        windows_input::capable()
    }
    #[cfg(any(not(windows), test))]
    {
        false
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Target {
    pub hwnd: isize,
    pub pid: u32,
    pub started: u64,
    pub exe: PathBuf,
    pub full_screen_only: bool,
}

impl Target {
    pub(super) fn matches(
        &self,
        current: Option<Self>,
        full_screen: impl FnOnce() -> bool,
    ) -> bool {
        current.is_some_and(|other| {
            self.hwnd == other.hwnd
                && self.pid == other.pid
                && self.started == other.started
                && self.exe == other.exe
        }) && (!self.full_screen_only || full_screen())
    }
}

pub(crate) trait Platform: Send + Sync {
    fn foreground(&self) -> Option<Target>;
    fn input_available(&self) -> bool;
    /// Whether the window covers its whole monitor, as a full-screen or borderless game does.
    fn full_screen(&self, _target: &Target) -> bool {
        false
    }
    fn started(&self) -> bool {
        false
    }
    fn eligible(&self, target: &Target, action: &Action) -> Result<(), &'static str> {
        if !target.matches(self.foreground(), || self.full_screen(target)) {
            return Err("trollForeground");
        }
        if (action.is_input() || matches!(action, Action::CloseCountdown))
            && !self.input_available()
        {
            return Err("trollInputUnavailable");
        }
        Ok(())
    }
    fn run<'a>(
        &'a self,
        target: &'a Target,
        action: &'a Action,
        cancel: watch::Receiver<bool>,
        language: &'a str,
    ) -> BoxFuture<'a, Result<(), &'static str>>;
    fn stop(&self);
    /// Process-exit/panic cleanup does not require the desktop, a window or an async runtime.
    fn release_input(&self) {
        self.stop();
    }
}

/// Owner opt-in: an unlisted full-screen window may also be a Chromium or Java window, or carry
/// no product name. Excluded products (browsers, Discord, OBS...) are still refused by name.
static ANY_FULL_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_any_full_screen(on: bool) {
    ANY_FULL_SCREEN.store(on, std::sync::atomic::Ordering::Release);
}

#[cfg_attr(not(windows), allow(dead_code))]
fn any_full_screen() -> bool {
    ANY_FULL_SCREEN.load(std::sync::atomic::Ordering::Acquire)
}

/// Window classes Chromium and Electron use for every app, games included.
#[cfg_attr(not(windows), allow(dead_code))]
fn chromium_class(class: &str) -> bool {
    class.to_ascii_lowercase().starts_with("chrome_")
}

fn browser_host(value: &str) -> bool {
    let identity: String = value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    [
        "browser",
        "webview",
        "webengine",
        "webkit",
        "chromium",
        "firefox",
        "geckoview",
        "electron",
    ]
    .iter()
    .any(|token| identity.contains(token))
}

fn forbidden_name(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    let n = n.strip_suffix(".exe").unwrap_or(&n);
    browser_host(n)
        || matches!(
            n,
            "relay"
                | "obs"
                | "obs32"
                | "obs64"
                | "chrome"
                | "chromium"
                | "firefox"
                | "waterfox"
                | "librewolf"
                | "floorp"
                | "zen"
                | "msedge"
                | "msedgewebview2"
                | "iexplore"
                | "opera"
                | "opera_gx"
                | "brave"
                | "vivaldi"
                | "thorium"
                | "duckduckgo"
                | "browser"
                | "arc"
                | "whale"
                | "yandex"
                | "palemoon"
                | "tor"
                | "torbrowser"
                | "safari"
                | "cmd"
                | "powershell"
                | "powershell_ise"
                | "pwsh"
                | "wt"
                | "windowsterminal"
                | "openconsole"
                | "conhost"
                | "terminal"
                | "bash"
                | "sh"
                | "wsl"
                | "wscript"
                | "cscript"
                | "mshta"
                | "rundll32"
                | "regsvr32"
                | "regedit"
                | "reg"
                | "mmc"
                | "taskmgr"
                | "explorer"
                | "applicationframehost"
                | "shellexperiencehost"
                | "startmenuexperiencehost"
                | "searchhost"
                | "searchapp"
                | "svchost"
                | "dwm"
                | "csrss"
                | "winlogon"
                | "services"
                | "lsass"
                | "logonui"
                | "systemsettings"
                | "runtimebroker"
                | "dllhost"
                | "notepad"
                | "wordpad"
                | "mspaint"
                | "calculatorapp"
                | "winword"
                | "excel"
                | "powerpnt"
                | "outlook"
                | "devenv"
                | "code"
                | "codex"
                | "cursor"
                | "windsurf"
                | "zed"
                | "sublime_text"
                | "notepad++"
                | "obsidian"
                | "notion"
                | "slack"
                | "teams"
                | "ms-teams"
                | "telegram"
                | "whatsapp"
                | "signal"
                | "steam"
                | "steamwebhelper"
                | "epicgameslauncher"
                | "epicwebhelper"
                | "battle.net"
                | "ubisoftconnect"
                | "launcher"
                | "java"
                | "javaw"
                | "node"
                | "electron"
                | "python"
                | "pythonw"
                | "autohotkey"
                | "mstsc"
        )
        || n.starts_with("discord")
        || n.starts_with("obs-")
        || n.starts_with("relay_lib-")
}

fn forbidden_product(value: &str) -> bool {
    let name = value.trim().to_ascii_lowercase();
    forbidden_name(&name)
        || [
            "discord",
            "google chrome",
            "microsoft edge",
            "microsoft-edge",
            "mozilla firefox",
            "tor browser",
            "brave browser",
            "opera browser",
            "opera gx",
            "vivaldi",
            "chromium",
            "webview2",
            "obs studio",
            "obs-studio",
            "open broadcaster software",
            "windows terminal",
            "windows powershell",
            "command processor",
            "windows explorer",
            "microsoft office",
            "visual studio code",
            "electron",
            "relay stream",
            "remote desktop connection",
        ]
        .iter()
        .any(|product| name.contains(product))
}

fn forbidden_class(class: &str) -> bool {
    let name = class.to_ascii_lowercase();
    browser_host(&name)
        || name.starts_with("chrome_")
        || name.starts_with("mozilla")
        || name.starts_with("cef-")
        || matches!(
            name.as_str(),
            "cabinetwclass"
                | "internet explorer_server"
                | "explorewclass"
                | "progman"
                | "workerw"
                | "shell_traywnd"
                | "shell_secondarytraywnd"
                | "consolewindowclass"
                | "cascadia_hosting_window_class"
                | "applicationframewindow"
                | "taskmanagerwindow"
                | "#32770"
                | "#32768"
                | "tooltips_class32"
        )
}

fn local_path(path: &Path) -> bool {
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return false;
        }
    }
    path.components().all(|c| match c {
        std::path::Component::Normal(name) => name
            .to_str()
            .is_some_and(|s| !s.contains(':') && !s.contains('\0')),
        std::path::Component::ParentDir => false,
        _ => true,
    })
}

fn java_executable(name: &str) -> bool {
    name.eq_ignore_ascii_case("java.exe") || name.eq_ignore_ascii_case("javaw.exe")
}

fn executable_path(path: &Path, allow_java: bool) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let java = allow_java && java_executable(name);
    if !local_path(path) || (!java && forbidden_name(name)) {
        return None;
    }
    let path = std::fs::canonicalize(path).ok()?;
    let resolved = path.file_name()?.to_str()?;
    let allowed = if java {
        java_executable(resolved)
    } else {
        !forbidden_name(resolved)
    };
    if !local_path(&path) || !path.is_file() || !allowed {
        return None;
    }
    if path
        .ancestors()
        .skip(1)
        .filter_map(Path::file_name)
        .filter_map(|s| s.to_str())
        .any(|component| {
            let c = component.to_ascii_lowercase();
            c.starts_with("discord")
                || matches!(
                    c.as_str(),
                    "obs-studio"
                        | "obs studio"
                        | "chromium"
                        | "bravesoftware"
                        | "googlechrome"
                        | "firefox"
                        | "mozilla firefox"
                        | "microsoftedge"
                        | "microsoft edge"
                        | "edgewebview"
                        | "vivaldi"
                        | "opera gx"
                )
        })
    {
        return None;
    }
    #[cfg(windows)]
    if windows_target::system_image(&path) {
        return None;
    }
    Some(path)
}

pub(crate) fn canonical_game(path: &Path) -> Option<PathBuf> {
    let path = executable_path(path, false)?;
    #[cfg(windows)]
    if !windows_target::product_allowed(&path) {
        return None;
    }
    Some(path)
}

pub(crate) fn matches_game(target: &Target, executable: &str) -> bool {
    target.hwnd != 0
        && target.pid != 0
        && target.started != 0
        && executable_path(Path::new(executable), false).as_ref() == Some(&target.exe)
}

pub(crate) struct NativePlatform(executor::Runner<NativeDevice>);

impl NativePlatform {
    pub(crate) fn new(app: AppHandle) -> Self {
        visual::install(&app);
        Self(executor::Runner::new(NativeDevice {
            app,
            last_product: Mutex::new(None),
        }))
    }
}

fn native_full_screen(target: &Target) -> bool {
    #[cfg(windows)]
    {
        windows_target::fills_monitor(target)
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        false
    }
}

impl Platform for NativePlatform {
    fn foreground(&self) -> Option<Target> {
        self.0.foreground()
    }
    fn input_available(&self) -> bool {
        input_available()
    }
    fn full_screen(&self, target: &Target) -> bool {
        native_full_screen(target)
    }
    fn started(&self) -> bool {
        self.0.started()
    }
    fn eligible(&self, target: &Target, action: &Action) -> Result<(), &'static str> {
        self.0.eligible(target, action)
    }
    fn run<'a>(
        &'a self,
        target: &'a Target,
        action: &'a Action,
        cancel: watch::Receiver<bool>,
        language: &'a str,
    ) -> BoxFuture<'a, Result<(), &'static str>> {
        self.0.run(target, action, cancel, language)
    }
    fn stop(&self) {
        self.0.stop();
    }
    fn release_input(&self) {
        self.0.release_input();
    }
}

struct NativeDevice {
    app: AppHandle,
    #[allow(dead_code)]
    last_product: Mutex<Option<(Target, (bool, bool))>>,
}
impl executor::Device for NativeDevice {
    fn window_in_front(&self, target: &Target) -> bool {
        #[cfg(windows)]
        {
            windows_target::window_in_front(target)
        }
        #[cfg(not(windows))]
        {
            let _ = target;
            false
        }
    }
    fn full_screen(&self, target: &Target) -> bool {
        native_full_screen(target)
    }
    fn foreground(&self) -> Option<Target> {
        #[cfg(windows)]
        {
            let target = windows_target::foreground()?;
            let (strict, loose) = {
                let mut last = self.last_product.lock().ok()?;
                if let Some((old, ok)) = &*last
                    && *old == target
                {
                    *ok
                } else {
                    let ok = (
                        windows_target::product_allowed(&target.exe),
                        windows_target::loose_product_allowed(&target.exe),
                    );
                    *last = Some((target.clone(), ok));
                    ok
                }
            };
            let allowed =
                strict || (any_full_screen() && loose && windows_target::fills_monitor(&target));
            (allowed && windows_target::current_window(&target)).then_some(target)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
    fn input_available(&self) -> bool {
        input_available()
    }
    fn down(&self, key: executor::Key) -> Option<bool> {
        #[cfg(all(windows, not(test)))]
        {
            windows_input::down(key)
        }
        #[cfg(any(not(windows), test))]
        {
            let _ = key;
            None
        }
    }
    fn other_key_down(&self, owned: &[executor::Key]) -> Option<bool> {
        #[cfg(all(windows, not(test)))]
        {
            windows_input::other_down(owned)
        }
        #[cfg(any(not(windows), test))]
        {
            let _ = owned;
            None
        }
    }
    fn send(
        &self,
        target: &Target,
        events: &[executor::Input],
        owned: &[executor::Key],
        active: &dyn Fn() -> bool,
        commit: &executor::Submit<'_>,
    ) -> executor::Dispatch {
        #[cfg(all(windows, not(test)))]
        {
            windows_input::send(self, target, events, owned, active, commit)
        }
        #[cfg(any(not(windows), test))]
        {
            let _ = (target, events, owned, active, commit);
            executor::Dispatch {
                accepted: 0,
                target_unchanged: false,
            }
        }
    }
    fn release(&self, keys: &[executor::Key]) -> usize {
        #[cfg(all(windows, not(test)))]
        {
            windows_input::release(keys)
        }
        #[cfg(any(not(windows), test))]
        {
            let _ = keys;
            0
        }
    }
    fn pointer_allows(&self, target: &Target, dx: i32, dy: i32) -> bool {
        #[cfg(all(windows, not(test)))]
        {
            windows_target::pointer_allows(target, dx, dy)
        }
        #[cfg(any(not(windows), test))]
        {
            let _ = (target, dx, dy);
            false
        }
    }
    fn end_process(&self, target: &Target, active: &dyn Fn() -> bool) -> bool {
        #[cfg(all(windows, not(test)))]
        {
            windows_target::end_process(target, active)
        }
        #[cfg(any(not(windows), test))]
        {
            let _ = (target, active);
            false
        }
    }
    fn present<'a>(
        &'a self,
        id: u64,
        target: &'a Target,
        kind: visual::Kind,
        seconds: u8,
        language: &'a str,
        reveal: executor::Reveal,
    ) -> BoxFuture<'a, Result<tokio::time::Instant, &'static str>> {
        Box::pin(visual::present(
            &self.app, id, target, kind, seconds, language, reveal,
        ))
    }
    fn still_showing(&self, id: u64, target: &Target) -> bool {
        visual::still_showing(&self.app, id, target)
    }
    fn countdown_complete(
        &self,
        id: u64,
        target: &Target,
        start: tokio::time::Instant,
        duration: std::time::Duration,
    ) -> bool {
        visual::countdown_complete(id, target, start, duration)
    }
    fn dismiss(&self, id: u64) {
        visual::dismiss(&self.app, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_apps_remain_forbidden_if_selected_or_known_only_by_class_or_version_strings() {
        assert!(forbidden_name("otter-browser.exe"));
        assert!(forbidden_product("Otter Browser"));
        assert!(forbidden_product("Qt WebEngine Process"));
        assert!(forbidden_name("QtWebEngineProcess.exe"));
        assert!(forbidden_class("WebViewHost"));
        // Qt itself is also used by ordinary custom games.
        assert!(!forbidden_class("Qt5QWindowIcon"));

        for name in [
            "DISCORD.EXE",
            "DiscordCanary.exe",
            "msedgewebview2.exe",
            "chrome.exe",
            "firefox.exe",
            "obs64.exe",
            "obs-browser-page.exe",
            "powershell.exe",
            "WindowsTerminal.exe",
            "cmd.exe",
            "ApplicationFrameHost.exe",
            "Relay.exe",
            "javaw.exe",
            "mshta.exe",
            "Cursor.exe",
            "Obsidian.exe",
            "Notion.exe",
            "Telegram.exe",
            "WhatsApp.exe",
            "Signal.exe",
        ] {
            assert!(forbidden_name(name), "{name}");
        }
        for metadata in [
            "Google Chrome",
            "Discord Inc.",
            "OBS Studio",
            "Microsoft Edge WebView2",
            "Open Broadcaster Software",
            "Windows Command Processor",
        ] {
            assert!(forbidden_product(metadata), "{metadata}");
        }
        for class in [
            "Chrome_WidgetWin_1",
            "MozillaWindowClass",
            "Shell_TrayWnd",
            "ConsoleWindowClass",
            "CASCADIA_HOSTING_WINDOW_CLASS",
        ] {
            assert!(forbidden_class(class), "{class}");
        }
        assert!(!forbidden_class("Fictional_Custom_Render_Window"));
        assert!(!forbidden_product("Fictional Space Adventure"));
    }

    #[test]
    fn matches_only_the_selected_existing_canonical_executable_and_a_complete_instance_identity() {
        let temp = tempfile::tempdir().unwrap();
        let a = temp.path().join("Fictional Adventure.exe");
        let b = temp.path().join("Fictional Editor.exe");
        std::fs::write(&a, []).unwrap();
        std::fs::write(&b, []).unwrap();
        let mut target = Target {
            full_screen_only: false,
            hwnd: 1,
            pid: 2,
            started: 3,
            exe: std::fs::canonicalize(&a).unwrap(),
        };
        assert!(matches_game(&target, a.to_str().unwrap()));
        assert!(!matches_game(&target, b.to_str().unwrap()));
        target.started = 0;
        assert!(!matches_game(&target, a.to_str().unwrap()));
        assert!(canonical_game(&temp.path().join("missing.exe")).is_none());
        let forbidden = temp.path().join("chrome.exe");
        std::fs::write(&forbidden, []).unwrap();
        assert!(canonical_game(&forbidden).is_none());
        assert!(!local_path(Path::new("relative.exe")));
        #[cfg(windows)]
        {
            assert!(!local_path(Path::new(r"\\server\share\game.exe")));
            assert!(!local_path(Path::new(r"\\.\C:\game.exe")));
            assert!(!local_path(Path::new(r"C:\game.exe:alternate.exe")));
        }
    }
}
