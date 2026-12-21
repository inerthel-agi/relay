//! Only a fully visible, progressing five-second warning can authorize a roulette close.
use super::super::{Target, executor::Reveal, windows_target};
use std::sync::Mutex;
use std::time::Duration;
use tokio::time::Instant;
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        GW_HWNDNEXT, GW_OWNER, GetPropW, GetTopWindow, GetWindow, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    },
};

#[derive(Clone, Copy)]
pub(super) struct Region {
    frame: RECT,
    warning: RECT,
}

fn rect(window: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(window, &mut r) }.ok()?;
    Some(r)
}

fn warning_region(frame: RECT, [l, t, r, b]: [f64; 4]) -> Option<Region> {
    if ![l, t, r, b].iter().all(|n| (0.0..=1.0).contains(n))
        || l >= r
        || t >= b
        || frame.right <= frame.left
        || frame.bottom <= frame.top
    {
        return None;
    }
    let w = f64::from(frame.right) - f64::from(frame.left);
    let h = f64::from(frame.bottom) - f64::from(frame.top);
    let warning = RECT {
        left: (f64::from(frame.left) + l * w).floor() as i32,
        top: (f64::from(frame.top) + t * h).floor() as i32,
        right: (f64::from(frame.left) + r * w).ceil() as i32,
        bottom: (f64::from(frame.top) + b * h).ceil() as i32,
    };
    Some(Region { frame, warning })
}

pub(super) fn region(popup: HWND, bounds: [f64; 4]) -> Option<Region> {
    warning_region(rect(popup)?, bounds)
}

fn intersects(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

// Partition the warning at physical monitor edges; a gap or an off-screen strip is invisible.
fn on_displays(warning: RECT, mut screen_at: impl FnMut(i32, i32) -> Option<RECT>) -> bool {
    let mut parts = vec![warning];
    while let Some(part) = parts.pop() {
        let Some(screen) = screen_at(part.left, part.top) else {
            return false;
        };
        if !(screen.left..screen.right).contains(&part.left)
            || !(screen.top..screen.bottom).contains(&part.top)
        {
            return false;
        }
        let right = part.right.min(screen.right);
        let bottom = part.bottom.min(screen.bottom);
        if right < part.right {
            parts.push(RECT {
                left: right,
                ..part
            });
        }
        if bottom < part.bottom {
            parts.push(RECT {
                right,
                top: bottom,
                ..part
            });
        }
    }
    true
}

fn screen_at(x: i32, y: i32) -> Option<RECT> {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint},
    };
    let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (!monitor.0.is_null() && unsafe { GetMonitorInfoW(monitor, &mut info).as_bool() })
        .then_some(info.rcMonitor)
}

fn cloaked(window: HWND) -> Option<bool> {
    let mut flags = 0u32;
    unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut flags as *mut u32).cast(), 4) }
        .ok()?;
    Some(flags != 0)
}

/// Check just the measured warning, allowing an unrelated window elsewhere on the desktop.
fn unobscured(popup: HWND, warning: RECT) -> bool {
    let mut next = unsafe { GetTopWindow(None) }.ok();
    // A changing or unreasonably long Z order cannot prove visibility.
    for _ in 0..1024 {
        let Some(window) = next else { return false };
        if window == popup {
            return true;
        }
        if unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() } {
            let Some(bounds) = rect(window) else {
                return false;
            };
            if intersects(bounds, warning) && cloaked(window) != Some(true) {
                return false;
            }
        }
        next = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
    }
    false
}

#[derive(Clone)]
struct Observation {
    id: u64,
    popup: isize,
    target: Target,
    region: Region,
    from: Instant,
    interrupted: bool,
    last_digit: u8,
    hidden: Option<(Instant, bool)>,
}
static ACTIVE: Mutex<Option<Observation>> = Mutex::new(None);

fn visible(id: u64, popup: HWND, target: &Target, region: Region) -> bool {
    let mut pid = 0;
    windows_target::current_window(target)
        && windows_target::visual_possible(target).is_ok()
        && unsafe {
            IsWindowVisible(popup).as_bool()
                && !IsIconic(popup).as_bool()
                && GetWindowThreadProcessId(popup, Some(&mut pid)) != 0
                && pid == std::process::id()
                && GetWindow(popup, GW_OWNER).ok() == Some(windows_target::hwnd(target))
                && windows_target::timer_tag(id)
                    == Some(
                        GetPropW(popup, windows::core::w!("Relay.GameEffect.Generation")).0
                            as usize,
                    )
        }
        && rect(popup) == Some(region.frame)
        && cloaked(popup) == Some(false)
        && on_displays(region.warning, screen_at)
        && unobscured(popup, region.warning)
}

pub(super) fn start(
    id: u64,
    popup: HWND,
    target: &Target,
    region: Region,
    reveal: Reveal,
    seconds: u8,
) -> Result<Instant, &'static str> {
    if seconds != 5 || !visible(id, popup, target, region) {
        return Err("trollUnavailable");
    }
    let mut active = ACTIVE.lock().map_err(|_| "trollUnavailable")?;
    let from = reveal.begin()?;
    *active = Some(Observation {
        id,
        popup: popup.0 as isize,
        target: target.clone(),
        region,
        from,
        interrupted: false,
        last_digit: seconds,
        hidden: None,
    });
    Ok(from)
}

fn expected_tick(last: u8, second: u8, elapsed: Duration) -> bool {
    (1..=4).contains(&second) && last == second + 1 && elapsed.as_secs() == u64::from(5 - second)
}

pub(super) fn tick(label: &str, second: Option<u8>) -> bool {
    let Ok(mut active) = ACTIVE.lock() else {
        return false;
    };
    let Some(o) = active
        .as_mut()
        .filter(|o| label == super::label(o.id) && !o.interrupted && o.hidden.is_none())
    else {
        return false;
    };
    if let Some(second) = second
        && expected_tick(o.last_digit, second, o.from.elapsed())
    {
        o.last_digit = second;
        return true;
    }
    o.interrupted = true;
    false
}

fn observation(id: u64, popup: HWND) -> Option<Observation> {
    ACTIVE
        .lock()
        .ok()?
        .as_ref()
        .filter(|o| o.id == id && o.popup == popup.0 as isize)
        .cloned()
}

pub(super) fn uninterrupted(popup: HWND, id: u64) -> bool {
    let Some(o) = observation(id, popup) else {
        return true;
    }; // Other visual effects use their ordinary visibility checks.
    let ok = !o.interrupted && o.hidden.is_none() && visible(id, popup, &o.target, o.region);
    if !ok
        && let Ok(mut active) = ACTIVE.lock()
        && let Some(live) = active.as_mut().filter(|s| s.id == id)
    {
        live.interrupted = true;
    }
    ok
}

/// Called on the popup's own UI thread immediately before either hide path.
/// Keep the first hide: a second cleanup cannot turn an early cutoff into five seconds.
pub(super) fn record_hide(popup: HWND, id: u64) {
    let at = Instant::now();
    let Some(o) = observation(id, popup) else {
        return;
    };
    if o.hidden.is_some() {
        return;
    }
    let seen = visible(id, popup, &o.target, o.region);
    if let Ok(mut active) = ACTIVE.lock()
        && let Some(live) = active.as_mut().filter(|s| s.id == id)
    {
        live.hidden.get_or_insert((at, seen));
    }
}

fn full_interval(
    start: Instant,
    duration: Duration,
    interrupted: bool,
    end: (Instant, bool),
) -> bool {
    !interrupted && end.1 && duration == Duration::from_secs(5) && end.0 >= start + duration
}

pub(super) fn complete(id: u64, target: &Target, start: Instant, duration: Duration) -> bool {
    let o = match ACTIVE.lock() {
        Ok(active) => active
            .as_ref()
            .filter(|o| o.id == id && &o.target == target && o.from == start)
            .cloned(),
        Err(_) => None,
    };
    let Some(o) = o else { return false };
    let now = Instant::now();
    let live = o.hidden.is_none() && visible(id, HWND(o.popup as *mut _), target, o.region);
    let Ok(mut active) = ACTIVE.lock() else {
        return false;
    };
    let Some(actual) = active.take_if(|last| last.id == id) else {
        return false;
    };
    actual.last_digit == 1
        && full_interval(
            start,
            duration,
            actual.interrupted,
            actual.hidden.unwrap_or((now, live)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_frozen_frame_skipped_number_or_late_paint_cannot_finish_the_warning() {
        assert!(expected_tick(5, 4, Duration::from_millis(1030)));
        assert!(expected_tick(2, 1, Duration::from_millis(4400)));
        assert!(!expected_tick(5, 3, Duration::from_millis(2030)));
        assert!(!expected_tick(5, 4, Duration::from_millis(2030)));
        assert!(!expected_tick(5, 4, Duration::from_millis(900)));
        assert!(!expected_tick(1, 0, Duration::from_secs(5)));
    }
    #[test]
    fn every_part_of_the_warning_must_lie_on_a_connected_monitor() {
        let left = RECT {
            left: -300,
            top: -200,
            right: 0,
            bottom: 400,
        };
        let right = RECT {
            left: 0,
            top: 0,
            right: 400,
            bottom: 400,
        };
        let at = |x, y| {
            [left, right]
                .into_iter()
                .find(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
        };
        let spanning = RECT {
            left: -20,
            top: 0,
            right: 50,
            bottom: 20,
        };
        assert!(on_displays(spanning, at));
        assert!(!on_displays(
            RECT {
                top: -10,
                ..spanning
            },
            at
        ));
        assert!(!on_displays(
            RECT {
                left: 500,
                right: 600,
                ..spanning
            },
            at
        ));
    }
    #[test]
    fn only_a_complete_uninterrupted_interval_after_visible_confirmation_counts() {
        let before_unmask = Instant::now();
        let confirmed = before_unmask + Duration::from_millis(100);
        let five = Duration::from_secs(5);
        assert!(!full_interval(
            confirmed,
            five,
            false,
            (before_unmask + five, true)
        ));
        assert!(full_interval(
            confirmed,
            five,
            false,
            (confirmed + five, true)
        ));
        assert!(!full_interval(
            confirmed,
            five,
            true,
            (confirmed + five, true)
        ));
        assert!(!full_interval(
            confirmed,
            five,
            false,
            (confirmed + five, false)
        ));
    }
    #[test]
    fn only_intersections_with_the_actual_warning_count_on_a_secondary_monitor() {
        let frame = RECT {
            left: -1600,
            top: -600,
            right: 0,
            bottom: 400,
        };
        let r = warning_region(frame, [0.25, 0.4, 0.75, 0.6])
            .unwrap()
            .warning;
        assert_eq!(
            r,
            RECT {
                left: -1200,
                top: -200,
                right: -400,
                bottom: 0
            }
        );
        assert!(intersects(
            r,
            RECT {
                left: -900,
                top: -150,
                right: -600,
                bottom: -20
            }
        ));
        assert!(!intersects(
            r,
            RECT {
                left: -400,
                top: -200,
                right: 0,
                bottom: 0
            }
        ));
        assert!(warning_region(frame, [f64::NAN, 0.0, 1.0, 1.0]).is_none());
        assert!(warning_region(frame, [0.0, 0.5, 1.0, 0.5]).is_none());
    }
}
