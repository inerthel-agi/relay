use std::sync::{Arc, atomic::Ordering};

use anyhow::{Context, Result};
use serde::Serialize;
use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::{
    config::{MIN_WIDGET_HEIGHT, MIN_WIDGET_WIDTH},
    credentials::load_or_create_relay_secret,
    state::AppCore,
};

pub(crate) const WINDOW_LABEL: &str = "notification-widget";
const DEFAULT_MARGIN: i32 = 28;
/// Space left between the media window and a notification window moved off it.
const DODGE_GAP: i32 = 8;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationWidgetState {
    pub visible: bool,
    pub locked: bool,
}

/// Transient content sizes must never become the owner's saved window size or position.
#[derive(Default)]
pub(crate) struct ContentFit {
    size: Option<PhysicalSize<u32>>,
    home: Option<PhysicalPosition<i32>>,
    placed: Option<PhysicalPosition<i32>>,
    size_events: Vec<PhysicalSize<u32>>,
    move_events: Vec<PhysicalPosition<i32>>,
    manual_pending: bool,
}

impl ContentFit {
    fn owner_position(&self, current: PhysicalPosition<i32>) -> PhysicalPosition<i32> {
        if self.placed == Some(current) || self.move_events.contains(&current) {
            self.home.unwrap_or(current)
        } else {
            current
        }
    }

    fn resize_anchor(
        &self,
        current: PhysicalPosition<i32>,
        before: LogicalSize<f64>,
        after: LogicalSize<f64>,
        scale: f64,
        keep_right: bool,
    ) -> (PhysicalPosition<i32>, PhysicalPosition<i32>) {
        let home = if keep_right {
            self.owner_position(current)
        } else {
            current
        };
        let destination = next_position_for_size_change(
            home,
            before.width,
            before.height,
            after.width,
            after.height,
            scale,
            keep_right,
        );
        (home, destination)
    }

    fn expect_move(&mut self, home: PhysicalPosition<i32>, destination: PhysicalPosition<i32>) {
        self.home = Some(home);
        self.placed = Some(destination);
        self.move_events.push(destination);
    }

    fn owner_moved(&mut self, current: PhysicalPosition<i32>, dodged: bool) -> bool {
        if let Some(index) = self
            .move_events
            .iter()
            .rposition(|expected| *expected == current)
        {
            self.move_events.drain(..=index);
            return false;
        }
        if self.placed == Some(current) || dodged {
            return false;
        }
        self.home = None;
        self.placed = None;
        self.move_events.clear();
        true
    }

    fn owner_resize(&mut self, size: PhysicalSize<u32>) -> Option<bool> {
        if let Some(index) = self
            .size_events
            .iter()
            .rposition(|expected| *expected == size)
        {
            self.size_events.drain(..=index);
            return None;
        }
        if self.size == Some(size) {
            return None;
        }
        self.size_events.clear();
        let height_changed = self.size.is_none_or(|old| old.height != size.height);
        self.size = (!height_changed).then_some(size);
        self.manual_pending = true;
        Some(height_changed)
    }
}

fn fit_state(core: &AppCore) -> std::sync::MutexGuard<'_, ContentFit> {
    core.notification_fit
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn widget_caller(label: &str, url: &tauri::Url, port: u16, secret: &str) -> bool {
    label == WINDOW_LABEL
        && url.scheme() == "http"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str() == Some(crate::widget::youtube_embed_host())
        && url.port_or_known_default() == Some(port)
        && url.path() == "/notifications"
        && url
            .query_pairs()
            .any(|(key, value)| key == "target" && value == "widget")
        && !url
            .query_pairs()
            .any(|(key, value)| key == "preview" && value == "1")
        && url.query_pairs().any(|(key, value)| {
            key == "secret" && crate::server::secret_matches(Some(value.as_ref()), secret)
        })
}

fn content_geometry(
    home: PhysicalPosition<i32>,
    base: f64,
    requested: u32,
    maximum: u32,
    scale: f64,
    top: i32,
    available: u32,
) -> (u32, PhysicalPosition<i32>) {
    let desired = if requested > 0 && maximum > 0 {
        base.max(f64::from(requested)).min(f64::from(maximum))
    } else {
        base
    };
    let height = ((desired * scale).round() as u32).min(available).max(1);
    let mut position = home;
    if requested > 0 && height as f64 > base * scale {
        let bottom = top.saturating_add(available as i32);
        position.y = home
            .y
            .min(bottom.saturating_sub(height as i32))
            .max(top.min(home.y));
    }
    (height, position)
}

#[tauri::command]
pub async fn fit_notification_widget(
    window: WebviewWindow,
    core: tauri::State<'_, Arc<AppCore>>,
    height: u32,
) -> Result<bool, String> {
    async fn fit(window: &WebviewWindow, core: &Arc<AppCore>, height: u32) -> Result<bool> {
        let (port, base, maximum) = {
            let config = core.config.read().await;
            (
                config.port,
                config.notification_widget_height,
                u32::from(config.screen.notification_widget_max_height),
            )
        };
        if !widget_caller(
            window.label(),
            &window.url()?,
            port,
            &load_or_create_relay_secret()?,
        ) {
            anyhow::bail!("Unexpected widget window.");
        }
        if maximum == 0 || height == 0 {
            let fit = fit_state(core);
            if fit.size.is_none() && fit.home.is_none() {
                return Ok(true);
            }
        }
        let current = window.inner_size()?;
        let position = window.outer_position()?;
        let monitor = window.current_monitor()?.context("no widget monitor")?;
        let scale = window.scale_factor()?;
        let (size, destination) = {
            let mut fit = fit_state(core);
            let home = fit.owner_position(position);
            if fit.manual_pending {
                return Ok(false);
            }
            let (h, destination) = content_geometry(
                home,
                base,
                height,
                maximum,
                scale,
                monitor.work_area().position.y,
                monitor.work_area().size.height,
            );
            let next = PhysicalSize::new(current.width, h);
            if next != current {
                fit.size = Some(next);
                fit.size_events.push(next);
            }
            if destination != position {
                fit.expect_move(home, destination);
            }
            (next, destination)
        };
        if position != destination {
            crate::widget::place(window, destination)?;
        }
        if size != current {
            window.set_size(size)?;
        }
        Ok(true)
    }
    fit(&window, &core, height)
        .await
        .map_err(|error| error.to_string())
}

fn configured_size(config: &crate::config::AppConfig) -> (f64, f64) {
    (
        config.notification_widget_width,
        config.notification_widget_height,
    )
}

fn saved_position(config: &crate::config::AppConfig) -> Option<(i32, i32)> {
    config
        .notification_widget_x
        .zip(config.notification_widget_y)
}

fn write_position(config: &mut crate::config::AppConfig, position: PhysicalPosition<i32>) {
    if crate::widget::parked(position) {
        return;
    }
    config.notification_widget_x = Some(position.x);
    config.notification_widget_y = Some(position.y);
}

pub async fn state(app: &AppHandle, core: &Arc<AppCore>) -> NotificationWidgetState {
    let config = core.config.read().await;
    let visible = app
        .get_webview_window(WINDOW_LABEL)
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(config.notification_widget_visible);
    NotificationWidgetState {
        visible,
        locked: config.notification_widget_locked,
    }
}

pub async fn restore(app: &AppHandle, core: Arc<AppCore>) -> Result<()> {
    if core.config.read().await.notification_widget_visible {
        let window = ensure_window(app, core.clone()).await?;
        show_with_saved_placement(app, &core, &window).await?;
    }
    Ok(())
}

pub async fn set_visible(
    app: &AppHandle,
    core: Arc<AppCore>,
    visible: bool,
) -> Result<NotificationWidgetState> {
    if visible {
        let window = ensure_window(app, core.clone()).await?;
        show_with_saved_placement(app, &core, &window).await?;
        if !core.config.read().await.notification_widget_locked {
            let _ = window.set_focus();
        }
    } else if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        // Capture live coords before hide — Windows may not emit a final Moved.
        flush_live_position(&window, &core).await?;
        window.hide()?;
    }
    update_visibility(&core, visible).await?;
    Ok(state(app, &core).await)
}

pub async fn set_locked(
    app: &AppHandle,
    core: Arc<AppCore>,
    locked: bool,
) -> Result<NotificationWidgetState> {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        // Unlock → move → lock is the normal edit session. Flush immediately on
        // lock so a debounced Moved write cannot be lost if the app quits next.
        if locked {
            flush_live_position(&window, &core).await?;
        }
        core.update_config(|config| config.notification_widget_locked = locked)
            .await?;
        crate::widget::apply_lock(&window, locked)?;
    } else {
        core.update_config(|config| config.notification_widget_locked = locked)
            .await?;
    }
    Ok(state(app, &core).await)
}

pub fn clamp_requested_size(app: &AppHandle, width: f64, height: f64) -> Result<(f64, f64)> {
    let monitor = app
        .get_webview_window(WINDOW_LABEL)
        .and_then(|window| window.current_monitor().ok().flatten())
        .or(app.primary_monitor()?)
        .or_else(|| app.available_monitors().ok()?.into_iter().next())
        .context("no display is available")?;
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    // Honor the Overlay size fields down to MIN_WIDGET_HEIGHT (90). Do not
    // re-inflate from content-scale — that previously locked height around
    // 144–160 and made "Saved" 100px appear to do nothing.
    Ok((
        width.clamp(MIN_WIDGET_WIDTH, area.size.width as f64 / scale),
        height.clamp(MIN_WIDGET_HEIGHT, area.size.height as f64 / scale),
    ))
}

pub fn apply_configured_size(
    app: &AppHandle,
    core: &Arc<AppCore>,
    width: f64,
    height: f64,
    preserve_right_edge: bool,
) -> Result<()> {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        if preserve_right_edge {
            core.notification_widget_resize_generation
                .fetch_add(1, Ordering::Relaxed);
            fit_state(core).manual_pending = false;
        }
        crate::widget::apply_monitor_constraints(&window)?;
        let scale = window.scale_factor().unwrap_or(1.0);
        if let (Ok(current_size), Ok(current_pos)) = (window.inner_size(), window.outer_position())
        {
            let current = current_size.to_logical::<f64>(scale);
            let (home, position) = fit_state(core).resize_anchor(
                current_pos,
                current,
                LogicalSize::new(width, height),
                scale,
                preserve_right_edge,
            );
            // Never nudge inward from a docked edge — only rescue if the
            // resized window would be completely invisible.
            let position = ensure_partially_visible(app, position, width, height)?;
            if position != current_pos {
                if preserve_right_edge {
                    fit_state(core).expect_move(position, position);
                }
                crate::widget::place(&window, position)?;
            }
            if preserve_right_edge && position != home {
                persist_position(core.clone(), position);
            }
        }
        window.set_size(LogicalSize::new(width, height))?;
    }
    Ok(())
}

/// Physical top-left for a size change. Panel edits may keep the right edge;
/// notification-only resizes otherwise keep the user's top-left.
fn next_position_for_size_change(
    current_pos: PhysicalPosition<i32>,
    current_width: f64,
    current_height: f64,
    next_width: f64,
    next_height: f64,
    scale: f64,
    preserve_right_edge: bool,
) -> PhysicalPosition<i32> {
    if preserve_right_edge {
        right_anchored_position(
            current_pos,
            current_width,
            current_height,
            next_width,
            next_height,
            scale,
        )
    } else {
        let _ = (
            current_width,
            current_height,
            next_width,
            next_height,
            scale,
        );
        current_pos
    }
}

/// Physical top-left that keeps the previous right edge when width changes.
fn right_anchored_position(
    current_pos: PhysicalPosition<i32>,
    current_width: f64,
    current_height: f64,
    next_width: f64,
    next_height: f64,
    scale: f64,
) -> PhysicalPosition<i32> {
    let _ = (current_height, next_height);
    let width_delta = ((next_width - current_width) * scale).round() as i32;
    PhysicalPosition::new(current_pos.x - width_delta, current_pos.y)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MonitorBounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f64,
}

impl MonitorBounds {
    fn from_monitor(monitor: &tauri::Monitor) -> Self {
        // Use the full display rect (not work_area). Work-area clamping was
        // pulling edge-docked widgets inward on every restore.
        let size = monitor.size();
        let position = monitor.position();
        Self {
            x: position.x,
            y: position.y,
            width: size.width as i32,
            height: size.height as i32,
            scale: monitor.scale_factor(),
        }
    }

    fn contains_point(self, position: PhysicalPosition<i32>) -> bool {
        position.x >= self.x
            && position.y >= self.y
            && position.x < self.x + self.width
            && position.y < self.y + self.height
    }

    fn intersects_window(
        self,
        position: PhysicalPosition<i32>,
        physical_width: i32,
        physical_height: i32,
    ) -> bool {
        let right = position.x.saturating_add(physical_width);
        let bottom = position.y.saturating_add(physical_height);
        position.x < self.x + self.width
            && right > self.x
            && position.y < self.y + self.height
            && bottom > self.y
    }
}

/// Restore saved x/y exactly. Only move when the window would have zero
/// intersection with every monitor (e.g. display unplugged) — never inset from
/// work-area edges or keep the full frame inside the work area.
fn ensure_partially_visible(
    app: &AppHandle,
    position: PhysicalPosition<i32>,
    width: f64,
    height: f64,
) -> Result<PhysicalPosition<i32>> {
    let monitors = app.available_monitors()?;
    let bounds: Vec<MonitorBounds> = monitors.iter().map(MonitorBounds::from_monitor).collect();
    let primary = app
        .primary_monitor()?
        .map(|monitor| MonitorBounds::from_monitor(&monitor));
    Ok(preserve_or_rescue_position(
        position, width, height, &bounds, primary,
    ))
}

/// Pure placement policy used for notification restore and resize.
fn preserve_or_rescue_position(
    position: PhysicalPosition<i32>,
    width: f64,
    height: f64,
    monitors: &[MonitorBounds],
    primary: Option<MonitorBounds>,
) -> PhysicalPosition<i32> {
    if monitors.is_empty() {
        return position;
    }
    let scale_hint = monitors
        .iter()
        .find(|monitor| monitor.contains_point(position))
        .or(monitors.first())
        .map(|monitor| monitor.scale)
        .unwrap_or(1.0);
    let physical_width = (width * scale_hint).round().max(1.0) as i32;
    let physical_height = (height * scale_hint).round().max(1.0) as i32;
    if monitors
        .iter()
        .any(|monitor| monitor.intersects_window(position, physical_width, physical_height))
    {
        return position;
    }
    // Completely off-screen: park flush top-right on the primary/first monitor
    // with no decorative margin.
    let fallback = primary.unwrap_or(monitors[0]);
    let physical_width = (width * fallback.scale).round().max(1.0) as i32;
    PhysicalPosition::new(fallback.x + fallback.width - physical_width, fallback.y)
}

pub async fn refresh(app: &AppHandle, core: &Arc<AppCore>) -> Result<()> {
    crate::widget::navigate_open_window(app, WINDOW_LABEL, widget_url(core).await?)
}

async fn ensure_window(app: &AppHandle, core: Arc<AppCore>) -> Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        // Do not rewrite saved x/y here; a refit can clamp against stale
        // geometry and wipe the user's placement across relaunch.
        crate::widget::apply_monitor_constraints(&window)?;
        return Ok(window);
    }

    *fit_state(&core) = ContentFit::default();
    let config = core.config.read().await.clone();
    let (configured_width, configured_height) = configured_size(&config);
    let url = widget_url(&core).await?;
    let (position, max_width, max_height) =
        resolved_geometry(app, saved_position(&config), configured_width)?;
    let width = configured_width.clamp(MIN_WIDGET_WIDTH, max_width);
    let height = configured_height.clamp(MIN_WIDGET_HEIGHT, max_height);
    // Keep exact saved coords when still partially visible; only rescue if
    // the placement would be completely off every monitor.
    let position = ensure_partially_visible(app, position, width, height)?;
    let window = WebviewWindowBuilder::new(app, WINDOW_LABEL, WebviewUrl::External(url.parse()?))
        .title("Relay - Notifications")
        .inner_size(width, height)
        .min_inner_size(MIN_WIDGET_WIDTH, MIN_WIDGET_HEIGHT)
        .max_inner_size(max_width, max_height)
        .resizable(!config.notification_widget_locked)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .minimizable(false)
        .maximizable(false)
        .focused(false)
        // Relay Visual already draws notifications over the captured desktop.
        .content_protected(true)
        .visible(false)
        .build()?;

    crate::widget::place(&window, position)?;
    crate::widget::apply_lock(&window, config.notification_widget_locked)?;
    crate::widget::apply_monitor_constraints(&window)?;
    watch_geometry(&window, core.clone());
    // Persist only when rescue changed placement; never rewrite a valid edge dock.
    if saved_position(&config) != Some((position.x, position.y)) {
        core.update_config(|config| write_position(config, position))
            .await?;
    }
    Ok(window)
}

fn watch_geometry(window: &WebviewWindow, core: Arc<AppCore>) {
    let window = window.clone();
    window.clone().on_window_event(move |event| match event {
        tauri::WindowEvent::Moved(position) => {
            let _ = crate::widget::apply_monitor_constraints(&window);
            let unlocked = core
                .config
                .try_read()
                .map(|config| !config.notification_widget_locked)
                .unwrap_or(true);
            crate::widget::follow_move(&window, *position, unlocked);
            if fit_state(&core).owner_moved(
                *position,
                core.notification_widget_dodged.load(Ordering::Relaxed),
            ) {
                persist_position(core.clone(), *position);
            }
        }
        tauri::WindowEvent::Resized(size) => {
            crate::widget::remember_size(&window);
            persist_size(core.clone(), &window, *size);
        }
        tauri::WindowEvent::ScaleFactorChanged { .. } => {
            let _ = crate::widget::apply_monitor_constraints(&window);
        }
        _ => {}
    });
}

fn begin_position_save(core: &AppCore) -> Option<u64> {
    // A place taken to clear the media window is not the user's.
    if core.notification_widget_dodged.load(Ordering::Relaxed) {
        return None;
    }
    Some(
        core.notification_widget_move_generation
            .fetch_add(1, Ordering::Relaxed)
            + 1,
    )
}

fn persist_position(core: Arc<AppCore>, position: PhysicalPosition<i32>) {
    let Some(generation) = begin_position_save(&core) else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        // Short debounce coalesces drag spam; lock/hide also flush immediately.
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        if core
            .notification_widget_move_generation
            .load(Ordering::Relaxed)
            != generation
        {
            return;
        }
        let _ = core
            .update_config(|config| write_position(config, position))
            .await;
    });
}

async fn flush_live_position(window: &WebviewWindow, core: &Arc<AppCore>) -> Result<()> {
    let Ok(position) = window.outer_position() else {
        return Ok(());
    };
    if begin_position_save(core).is_none() {
        return Ok(());
    }
    let position = fit_state(core).owner_position(position);
    core.update_config(|config| write_position(config, position))
        .await?;
    Ok(())
}

/// Windows often ignores SetWindowPos while the window is still hidden. Show
/// first, then re-apply the saved physical top-left from config.
async fn show_with_saved_placement(
    app: &AppHandle,
    core: &Arc<AppCore>,
    window: &WebviewWindow,
) -> Result<()> {
    let was_visible = window.is_visible().unwrap_or(false);
    let config = core.config.read().await.clone();
    let (width, height) = configured_size(&config);
    window.show()?;
    // Do not yank an in-progress drag back to the last flushed config when the
    // notification window is already on-screen.
    if was_visible {
        return Ok(());
    }
    if let Some((x, y)) = saved_position(&config) {
        let position = ensure_partially_visible(app, PhysicalPosition::new(x, y), width, height)?;
        // Invalidate stale debounced writes from before hide, then place.
        core.notification_widget_move_generation
            .fetch_add(1, Ordering::Relaxed);
        crate::widget::place(window, position)?;
        if position.x != x || position.y != y {
            core.update_config(|config| write_position(config, position))
                .await?;
        }
    }
    Ok(())
}

fn persist_size(core: Arc<AppCore>, window: &WebviewWindow, size: PhysicalSize<u32>) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let Some(write_height) = fit_state(&core).owner_resize(size) else {
        return;
    };
    let generation = core
        .notification_widget_resize_generation
        .fetch_add(1, Ordering::Relaxed)
        + 1;
    let logical = size.to_logical::<f64>(scale);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        if core
            .notification_widget_resize_generation
            .load(Ordering::Relaxed)
            != generation
        {
            return;
        }
        let _ = core
            .update_config(|config| {
                config.notification_widget_width = logical.width;
                if write_height {
                    config.notification_widget_height = logical.height;
                }
            })
            .await;
        if core
            .notification_widget_resize_generation
            .load(Ordering::Relaxed)
            == generation
        {
            fit_state(&core).manual_pending = false;
        }
    });
}

fn resolved_geometry(
    app: &AppHandle,
    saved: Option<(i32, i32)>,
    width: f64,
) -> Result<(PhysicalPosition<i32>, f64, f64)> {
    let monitors = app.available_monitors()?;
    // Match against the full display bounds so an edge-docked top-left that
    // sits in the taskbar strip (outside work_area) still resolves to that
    // monitor instead of falling back to the default inset position.
    let saved_monitor = saved.and_then(|(x, y)| {
        monitors.iter().find(|monitor| {
            MonitorBounds::from_monitor(monitor).contains_point(PhysicalPosition::new(x, y))
        })
    });
    let monitor = match saved_monitor {
        Some(monitor) => monitor.clone(),
        None => app
            .primary_monitor()?
            .or_else(|| monitors.into_iter().next())
            .context("no display is available")?,
    };
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let max_width = area.size.width as f64 / scale;
    let max_height = area.size.height as f64 / scale;
    let position = if let Some((x, y)) = saved {
        // Keep exact coords even if the owning monitor vanished — rescue runs
        // in ensure_partially_visible without inventing a default inset.
        PhysicalPosition::new(x, y)
    } else {
        let physical_width = (width.min(max_width) * scale).round() as i32;
        PhysicalPosition::new(
            area.position.x + area.size.width as i32 - physical_width - DEFAULT_MARGIN,
            area.position.y + DEFAULT_MARGIN,
        )
    };
    Ok((position, max_width, max_height))
}

/// While media is on screen, a locked notification window that would cover
/// the media window moves just below it, or above when the screen has no room
/// below, then goes back to its saved place. Polled: the two windows move,
/// resize and show on their own.
pub fn keep_clear_of_media_widget(app: AppHandle, core: Arc<AppCore>) {
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(250));
        let mut previous_layout = Vec::new();
        let mut layout_tick = tokio::time::interval(std::time::Duration::from_secs(2));
        layout_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = tick.tick() => { let _ = dodge_media_widget(&app, &core).await; }
                _ = layout_tick.tick() => { let _ = rescue_after_display_change(&app, &mut previous_layout); }
            }
        }
    });
}

fn rescue_after_display_change(app: &AppHandle, previous: &mut Vec<MonitorBounds>) -> Result<()> {
    let labels = [crate::widget::WIDGET_LABEL, WINDOW_LABEL];
    let windows: Vec<_> = labels
        .iter()
        .filter_map(|label| app.get_webview_window(label))
        .collect();
    if windows.is_empty() {
        previous.clear();
        return Ok(());
    }
    let mut layout: Vec<_> = app
        .available_monitors()?
        .iter()
        .map(MonitorBounds::from_monitor)
        .collect();
    layout.sort_by_key(|m| (m.x, m.y, m.width, m.height));
    if layout.is_empty() || layout == *previous {
        return Ok(());
    }
    let primary = app
        .primary_monitor()?
        .map(|m| MonitorBounds::from_monitor(&m))
        .unwrap_or(layout[0]);
    for window in windows {
        let position = window.outer_position()?;
        let size = window.outer_size()?;
        if let Some(target) = rescue_target(position, size, &layout, primary) {
            crate::widget::place(&window, target)?;
        }
    }
    *previous = layout;
    Ok(())
}

fn rescue_target(
    position: PhysicalPosition<i32>,
    size: tauri::PhysicalSize<u32>,
    layout: &[MonitorBounds],
    primary: MonitorBounds,
) -> Option<PhysicalPosition<i32>> {
    if layout
        .iter()
        .any(|m| m.intersects_window(position, size.width as i32, size.height as i32))
    {
        return None;
    }
    Some(PhysicalPosition::new(
        primary.x + (primary.width - size.width as i32).max(0),
        primary.y,
    ))
}

async fn dodge_media_widget(app: &AppHandle, core: &Arc<AppCore>) -> Result<()> {
    let Some(window) = app.get_webview_window(WINDOW_LABEL) else {
        return Ok(());
    };
    let (home, locked) = {
        let config = core.config.read().await;
        (saved_position(&config), config.notification_widget_locked)
    };
    let Some((x, y)) = home else {
        return Ok(());
    };
    let home = PhysicalPosition::new(x, y);
    let media = app
        .get_webview_window(crate::widget::WIDGET_LABEL)
        .filter(|media| media.is_visible().unwrap_or(false))
        .and_then(|media| Some((media.outer_position().ok()?, media.outer_size().ok()?)));
    let target = match media {
        Some(media)
            if locked && window.is_visible()? && core.stage_scheduler.media_on_screen().await =>
        {
            let screen = window.current_monitor()?.map(|monitor| {
                let area = monitor.work_area();
                (area.position.y, area.position.y + area.size.height as i32)
            });
            dodge_position(home, window.outer_size()?, media, screen)
        }
        _ => home,
    };
    let dodged = target != home;
    // Going home only follows a dodge: a window being dragged is left alone.
    if !dodged && !core.notification_widget_dodged.load(Ordering::Relaxed) {
        return Ok(());
    }
    core.notification_widget_dodged
        .store(dodged, Ordering::Relaxed);
    if window.outer_position()? != target {
        let scale = window.scale_factor()?;
        let size = window.outer_size()?.to_logical::<f64>(scale);
        let visible = ensure_partially_visible(app, target, size.width, size.height)?;
        crate::widget::place(&window, visible)?;
    }
    Ok(())
}

/// Top-left that keeps the notification window off the media window: just
/// below it, or above when the screen (`top`, `bottom` of the work area) has
/// no room below. Home when the windows do not meet or nothing fits.
fn dodge_position(
    home: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    (media_position, media_size): (PhysicalPosition<i32>, PhysicalSize<u32>),
    screen: Option<(i32, i32)>,
) -> PhysicalPosition<i32> {
    let (width, height) = (size.width as i32, size.height as i32);
    let media_bottom = media_position.y + media_size.height as i32;
    let meets = home.x < media_position.x + media_size.width as i32
        && home.x + width > media_position.x
        && home.y < media_bottom
        && home.y + height > media_position.y;
    if !meets {
        return home;
    }
    let (top, bottom) = screen.unwrap_or((i32::MIN / 2, i32::MAX / 2));
    [
        media_bottom + DODGE_GAP,
        media_position.y - DODGE_GAP - height,
    ]
    .into_iter()
    .filter(|y| *y >= top && *y + height <= bottom)
    .min_by_key(|y| (y - home.y).abs())
    .map_or(home, |y| PhysicalPosition::new(home.x, y))
}

async fn update_visibility(core: &Arc<AppCore>, visible: bool) -> Result<()> {
    core.update_config(|config| config.notification_widget_visible = visible)
        .await
        .map(|_| ())
}

async fn widget_url(core: &Arc<AppCore>) -> Result<String> {
    let config = core.config.read().await.clone();
    let secret = load_or_create_relay_secret()?;
    let preferences = core.interface_preferences.read().await;
    Ok(format!(
        "http://{}:{}/notifications?secret={secret}&target=widget&locked={}&lang={}",
        crate::widget::youtube_embed_host(),
        config.port,
        if config.notification_widget_locked {
            1
        } else {
            0
        },
        preferences.language,
    ))
}

#[cfg(test)]
mod tests;
