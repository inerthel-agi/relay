use super::{
    MonitorBounds, configured_size, dodge_position, next_position_for_size_change,
    preserve_or_rescue_position, rescue_target, right_anchored_position, saved_position,
    write_position,
};
use crate::config::AppConfig;
use tauri::{PhysicalPosition, PhysicalSize};

#[test]
fn the_notification_window_moves_off_the_media_window_only_when_they_meet() {
    let size = PhysicalSize::new(400, 104);
    let media = (PhysicalPosition::new(1480, 28), PhysicalSize::new(420, 236));
    let screen = Some((0, 1040));
    // Same corner: just below the media window.
    assert_eq!(
        dodge_position(PhysicalPosition::new(1492, 28), size, media, screen),
        PhysicalPosition::new(1492, 272)
    );
    // Apart: the window stays where the user put it.
    assert_eq!(
        dodge_position(PhysicalPosition::new(100, 28), size, media, screen),
        PhysicalPosition::new(100, 28)
    );
    // No room below a media window at the bottom: just above it.
    let low = (
        PhysicalPosition::new(1480, 800),
        PhysicalSize::new(420, 236),
    );
    assert_eq!(
        dodge_position(PhysicalPosition::new(1492, 900), size, low, screen),
        PhysicalPosition::new(1492, 688)
    );
    // A media window as tall as the screen leaves no room: it stays.
    let tall = (PhysicalPosition::new(1480, 0), PhysicalSize::new(420, 1040));
    assert_eq!(
        dodge_position(PhysicalPosition::new(1492, 28), size, tall, screen),
        PhysicalPosition::new(1492, 28)
    );
}

fn primary_1080p() -> MonitorBounds {
    MonitorBounds {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        scale: 1.0,
    }
}

#[test]
fn notification_widget_defaults_remain_compact() {
    assert_eq!(
        (
            crate::config::DEFAULT_NOTIFICATION_WIDGET_WIDTH,
            crate::config::DEFAULT_NOTIFICATION_WIDGET_HEIGHT,
        ),
        (400.0, 104.0)
    );
}

#[test]
fn notification_widget_allows_compact_overlay_heights() {
    const {
        assert!(crate::config::MIN_WIDGET_HEIGHT <= 100.0);
    }
    assert_eq!(crate::config::MIN_WIDGET_HEIGHT, 90.0);
}

#[test]
fn configured_size_uses_notification_dimensions() {
    let config = AppConfig {
        notification_widget_width: 540.0,
        notification_widget_height: 112.0,
        ..AppConfig::default()
    };
    assert_eq!(configured_size(&config), (540.0, 112.0));
}

#[test]
fn right_anchored_resize_keeps_the_right_edge() {
    let next = right_anchored_position(
        PhysicalPosition::new(1400, 40),
        530.0,
        160.0,
        980.0,
        180.0,
        1.0,
    );
    assert_eq!(next, PhysicalPosition::new(950, 40));
}

#[test]
fn height_resize_keeps_the_top_edge_fixed() {
    let next = right_anchored_position(
        PhysicalPosition::new(1400, 40),
        980.0,
        160.0,
        980.0,
        280.0,
        1.0,
    );
    assert_eq!(next, PhysicalPosition::new(1400, 40));
}

#[test]
fn non_anchored_resize_keeps_exact_top_left() {
    let saved = PhysicalPosition::new(2020, 0);
    let next = next_position_for_size_change(saved, 460.0, 90.0, 540.0, 360.0, 1.0, false);
    assert_eq!(next, saved);
}

#[test]
fn panel_resize_still_right_anchors_when_requested() {
    let next = next_position_for_size_change(
        PhysicalPosition::new(2020, 0),
        460.0,
        90.0,
        540.0,
        360.0,
        1.0,
        true,
    );
    assert_eq!(next, PhysicalPosition::new(1940, 0));
}

#[test]
fn restore_keeps_flush_right_edge_dock() {
    let width = 980.0;
    let height = 180.0;
    let monitor = primary_1080p();
    let x = monitor.width - (width as i32);
    let saved = PhysicalPosition::new(x, 12);
    let restored = preserve_or_rescue_position(saved, width, height, &[monitor], Some(monitor));
    assert_eq!(restored, saved);
}

#[test]
fn restore_does_not_nudge_when_frame_extends_past_work_area_inset() {
    // Simulate docking flush to the true screen right while an 8px work-area
    // inset exists on that edge — old clamp_position_to_area shifted left.
    let monitor = primary_1080p();
    let width = 980.0;
    let height = 180.0;
    let x = monitor.width - (width as i32);
    let saved = PhysicalPosition::new(x, 20);
    let restored = preserve_or_rescue_position(saved, width, height, &[monitor], Some(monitor));
    assert_eq!(restored, saved);
    assert_eq!(restored.x + width as i32, monitor.width);
}

#[test]
fn restore_rescues_only_when_completely_off_every_monitor() {
    let monitor = primary_1080p();
    let rescued = preserve_or_rescue_position(
        PhysicalPosition::new(8000, 4000),
        980.0,
        180.0,
        &[monitor],
        Some(monitor),
    );
    assert_eq!(rescued, PhysicalPosition::new(monitor.width - 980, 0));
}

#[test]
fn write_position_synchronizes_the_shared_widget_dock() {
    let mut config = AppConfig {
        notification_widget_x: Some(100),
        notification_widget_y: Some(20),
        ..AppConfig::default()
    };

    write_position(&mut config, PhysicalPosition::new(2100, 12));
    assert_eq!(config.notification_widget_x, Some(2100));
    assert_eq!(config.notification_widget_y, Some(12));
}

#[test]
fn saved_position_uses_the_shared_widget_dock() {
    let config = AppConfig {
        notification_widget_x: Some(100),
        notification_widget_y: Some(20),
        ..AppConfig::default()
    };
    assert_eq!(saved_position(&config), Some((100, 20)));
}

#[test]
fn persist_position_keys_round_trip_through_config_store() {
    use crate::config::ConfigStore;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let store = ConfigStore::new(path.clone());
    let config = AppConfig {
        notification_widget_x: Some(2020),
        notification_widget_y: Some(48),
        ..AppConfig::default()
    };
    store.save(&config).unwrap();

    let loaded = ConfigStore::new(path.clone()).load().unwrap();
    assert_eq!(loaded.notification_widget_x, Some(2020));
    assert_eq!(loaded.notification_widget_y, Some(48));

    let persisted: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(persisted["notificationWidgetX"], 2020);
    assert_eq!(persisted["notificationWidgetY"], 48);
    assert!(persisted.get("musicWidgetX").is_none());
}

#[test]
fn dodged_widget_positions_cannot_start_a_save() {
    let directory = tempfile::tempdir().unwrap();
    let core = crate::state::AppCore::load(directory.path().join("config.json")).unwrap();
    core.notification_widget_dodged
        .store(true, std::sync::atomic::Ordering::Relaxed);
    super::persist_position(core.clone(), PhysicalPosition::new(50, 60));
    assert_eq!(super::begin_position_save(&core), None);
    core.notification_widget_dodged
        .store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(super::begin_position_save(&core), Some(1));
}

#[test]
fn layout_change_only_rescues_a_fully_disconnected_widget() {
    let left = MonitorBounds {
        x: -1280,
        y: 0,
        width: 1280,
        height: 720,
        scale: 1.0,
    };
    let primary = MonitorBounds {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        scale: 1.5,
    };
    let size = tauri::PhysicalSize::new(400, 104);
    assert!(
        rescue_target(
            PhysicalPosition::new(-900, 22),
            size,
            &[left, primary],
            primary
        )
        .is_none()
    );
    assert!(rescue_target(PhysicalPosition::new(-399, 22), size, &[primary], primary).is_none());
    assert_eq!(
        rescue_target(PhysicalPosition::new(-900, 22), size, &[primary], primary),
        Some(PhysicalPosition::new(1520, 0))
    );
}

#[test]
fn content_growth_preserves_base_and_shifts_only_as_far_as_the_current_monitor_requires() {
    let home = PhysicalPosition::new(-1200, 850);
    assert_eq!(
        super::content_geometry(home, 104., 800, 350, 1.0, 0, 1080),
        (350, PhysicalPosition::new(-1200, 730))
    );
    assert_eq!(
        super::content_geometry(home, 104., 80, 350, 1.0, 0, 1080),
        (104, home)
    );
    assert_eq!(
        super::content_geometry(home, 104., 0, 350, 1.0, 0, 1080),
        (104, home)
    );
    assert_eq!(
        super::content_geometry(home, 104., 500, 90, 1.0, 0, 1080),
        (90, home)
    );
    assert_eq!(
        super::content_geometry(
            PhysicalPosition::new(0, -700),
            100.,
            800,
            600,
            2.0,
            -900,
            900
        ),
        (900, PhysicalPosition::new(0, -900))
    );
}

#[test]
fn automatic_sizes_and_positions_never_replace_the_owners_saved_geometry() {
    let home = PhysicalPosition::new(40, 850);
    let moved = PhysicalPosition::new(40, 730);
    let mut fit = super::ContentFit {
        size: Some(PhysicalSize::new(400, 350)),
        home: Some(home),
        placed: Some(moved),
        ..Default::default()
    };
    assert_eq!(fit.owner_resize(PhysicalSize::new(400, 350)), None);
    assert_eq!(fit.owner_resize(PhysicalSize::new(420, 350)), Some(false));
    assert_eq!(fit.owner_resize(PhysicalSize::new(430, 350)), Some(false));
    assert_eq!(fit.owner_resize(PhysicalSize::new(430, 200)), Some(true));
    assert_eq!(fit.owner_position(moved), home);
    let dragged = PhysicalPosition::new(42, 730);
    assert_eq!(fit.owner_position(dragged), dragged);
}

#[test]
fn content_resize_accepts_only_the_authenticated_relay_notification_window() {
    let parse = |value: &str| tauri::Url::parse(value).unwrap();
    let good = parse("http://localhost:4590/notifications?target=widget&secret=fixture");
    assert!(super::widget_caller(
        super::WINDOW_LABEL,
        &good,
        4590,
        "fixture"
    ));
    assert!(!super::widget_caller("main", &good, 4590, "fixture"));
    assert!(!super::widget_caller("widget", &good, 4590, "fixture"));
    assert!(!super::widget_caller(
        super::WINDOW_LABEL,
        &good,
        4591,
        "fixture"
    ));
    assert!(!super::widget_caller(
        super::WINDOW_LABEL,
        &good,
        4590,
        "different"
    ));
    for url in [
        "http://localhost:4590/notifications?target=obs&secret=fixture",
        "https://example.invalid/notifications?target=widget&secret=fixture",
        "http://localhost:4590/medias?target=widget&secret=fixture",
    ] {
        assert!(!super::widget_caller(
            super::WINDOW_LABEL,
            &parse(url),
            4590,
            "fixture"
        ));
    }
}

#[test]
fn asynchronous_windows_resize_events_never_persist_an_intermediate_fit() {
    let a = PhysicalSize::new(500, 208);
    let b = PhysicalSize::new(500, 300);
    let home = PhysicalPosition::new(12, 910);
    let mid = PhysicalPosition::new(12, 872);
    let end = PhysicalPosition::new(12, 780);
    let mut fit = super::ContentFit {
        size: Some(b),
        size_events: vec![a, b],
        home: Some(home),
        placed: Some(end),
        move_events: vec![mid, end],
        ..Default::default()
    };
    assert_eq!(fit.owner_resize(a), None);
    assert_eq!(fit.owner_resize(b), None);
    assert_eq!(fit.owner_position(mid), home);
    assert!(!fit.owner_moved(mid, false));
    assert!(!fit.owner_moved(end, false));
    assert_eq!(fit.owner_position(end), home);
    assert!(fit.owner_moved(PhysicalPosition::new(3, 4), false));
    assert_eq!(
        fit.owner_position(PhysicalPosition::new(3, 4)),
        PhysicalPosition::new(3, 4)
    );
}

#[test]
fn width_only_panel_edit_preserves_the_bottom_docked_home_while_a_card_is_lifted() {
    let home = PhysicalPosition::new(-500, 950);
    let lifted = PhysicalPosition::new(-500, 780);
    let mut fit = super::ContentFit {
        home: Some(home),
        placed: Some(lifted),
        size: Some(PhysicalSize::new(400, 300)),
        ..Default::default()
    };
    let (owner, resized) = fit.resize_anchor(
        lifted,
        tauri::LogicalSize::new(400., 300.),
        tauri::LogicalSize::new(460., 104.),
        1.0,
        true,
    );
    assert_eq!(owner, home);
    assert_eq!(resized, PhysicalPosition::new(-560, 950));
    fit.expect_move(resized, resized);
    assert!(
        !fit.owner_moved(resized, false),
        "the panel move must not persist as a drag"
    );
    assert_eq!(fit.owner_position(resized), resized);
    let (height, shown) = super::content_geometry(resized, 104., 300, 400, 1., 0, 1080);
    assert_eq!((height, shown), (300, PhysicalPosition::new(-560, 780)));
    fit.expect_move(resized, shown);
    assert_eq!(fit.owner_position(shown), resized);
}

#[test]
fn the_position_of_a_minimized_notification_widget_is_not_saved() {
    let mut config = AppConfig::default();
    write_position(&mut config, PhysicalPosition::new(2100, 12));
    write_position(&mut config, PhysicalPosition::new(-32000, -32000));
    assert_eq!(
        (config.notification_widget_x, config.notification_widget_y),
        (Some(2100), Some(12))
    );
}
