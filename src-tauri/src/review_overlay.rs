use crate::{model::MediaKind, state::AppCore};
use serde::Serialize;
use std::sync::{Arc, atomic::Ordering};
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindowBuilder,
};

const LABEL: &str = "review-overlay";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    id: u64,
    preview: Option<String>,
    video: bool,
}

#[derive(Serialize)]
pub struct ReviewSnapshot {
    item: Option<ReviewItem>,
    language: String,
}

#[tauri::command]
pub async fn get_review_overlay(
    window: tauri::WebviewWindow,
    core: State<'_, Arc<AppCore>>,
    displayed_id: Option<u64>,
) -> Result<ReviewSnapshot, String> {
    if window.label() != LABEL {
        return Err("liveReviewUnavailable".into());
    }
    Ok(snapshot(&core, displayed_id).await)
}

pub(crate) async fn snapshot(core: &AppCore, displayed_id: Option<u64>) -> ReviewSnapshot {
    let enabled = core.config.read().await.live_comfort.review_overlay_enabled;
    let item = if enabled {
        core.pending_media.read().await.front().map(|pending| {
            let media = &pending.media;
            let preview = [&media.proxy_url, &media.url].into_iter().find(|url| {
                reqwest::Url::parse(url).is_ok_and(|url| crate::artwork::url_allowed(&url))
            });
            ReviewItem {
                id: pending.id,
                preview: preview
                    .filter(|_| !matches!(media.kind, MediaKind::Audio))
                    .cloned(),
                video: matches!(media.kind, MediaKind::Video)
                    || media.content_type.starts_with("video/"),
            }
        })
    } else {
        None
    };
    // A key acts only on the id actually painted in this private window.
    let presented = item
        .as_ref()
        .map(|item| item.id)
        .filter(|id| Some(*id) == displayed_id);
    core.review_shown
        .store(presented.unwrap_or(0), Ordering::Release);
    ReviewSnapshot {
        item,
        language: core.interface_preferences.read().await.language.clone(),
    }
}

pub async fn decide(core: &AppCore, approve: bool) {
    let id = core.review_shown.swap(0, Ordering::AcqRel);
    if id == 0
        || !core.config.read().await.live_comfort.review_overlay_enabled
        || core
            .pending_media
            .read()
            .await
            .front()
            .is_none_or(|item| item.id != id)
    {
        return;
    }
    if approve {
        core.approve_media(id).await;
    } else {
        core.reject_media(id).await;
    }
    core.review_changed.notify_one();
}

fn show(app: &AppHandle) -> tauri::Result<()> {
    let window = match app.get_webview_window(LABEL) {
        Some(window) => window,
        None => WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("review.html".into()))
            .title("Relay")
            .inner_size(340.0, 164.0)
            .decorations(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focusable(false)
            .focused(false)
            .content_protected(true)
            .visible(false)
            .build()?,
    };
    window.set_content_protected(true)?;
    if let Some(monitor) = app.primary_monitor()? {
        let area = monitor.work_area();
        let size = window.outer_size()?;
        let gap = (16.0 * monitor.scale_factor()).round() as i32;
        window.set_position(PhysicalPosition::new(
            area.position.x + (area.size.width.saturating_sub(size.width) as i32 - gap).max(0),
            area.position.y + gap,
        ))?;
    }
    window.show()?;
    window.emit("review-changed", ())?;
    Ok(())
}

pub async fn run(app: AppHandle, core: Arc<AppCore>) {
    let mut shown = None;
    loop {
        let enabled = core.config.read().await.live_comfort.review_overlay_enabled;
        let next = if enabled {
            core.pending_media.read().await.front().map(|item| item.id)
        } else {
            None
        };
        if next != shown {
            core.review_shown.store(0, Ordering::Release);
            let result = if next.is_some() {
                show(&app)
            } else {
                app.get_webview_window(LABEL)
                    .map_or(Ok(()), |window| window.hide())
            };
            core.set_alert(
                "reviewOverlay",
                result.is_err().then(|| "liveReviewUnavailable".to_owned()),
            )
            .await;
            shown = next;
        }
        if enabled {
            tokio::select! { _=core.review_changed.notified()=>{}, _=tokio::time::sleep(Duration::from_millis(500))=>{} }
        } else {
            core.review_changed.notified().await;
        }
    }
}
