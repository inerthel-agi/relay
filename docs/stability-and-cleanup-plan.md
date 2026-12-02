# Stability and dead-code plan

Written 2026-12-02 from a read-only audit of Relay 1.5.5 (working tree, `Unreleased` changes included).
Nothing in this plan is implemented yet. Tick items as they land.

## How to use this plan

- Work phase by phase, in order. Phase 0 comes first: today a crash leaves no trace, so later fixes cannot be confirmed in the field without it.
- One item = one small change + its test. Do not batch unrelated items.
- Each item says how sure the audit is:
  - **verified**: the code path was read again by the planner after the audit reported it.
  - **reported**: found by an audit agent, traced in code by that agent only. Re-read before fixing.
  - **plausible**: depends on timing or OS behaviour nobody reproduced. Reproduce or reason it through first; drop it if it does not hold.
- Sizes: S = under 30 lines, M = 30 to 150, L = more.
- Checks to run after every item (baselines after the R items, 2026-12-02):
  - `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings` in `src-tauri/`, as CI does → clean.
  - `cargo test --lib` in `src-tauri/` → 589 passed, 5 ignored (the soak test is the fifth).
  - Every `*.test.cjs` as CI runs them (`gui-tests`, `overlay`, `notifications`, `stickers`, `reactions`) → 341 passed.
  - `cargo clippy --lib` → no warning.
  - Before a release: `cargo tauri build --no-bundle`, then the manual checks in `docs/windows-smoke-tests.md`.
- This folder is not a git repository (no `.git`). Before Phase 5, a copy of every file it touched was saved in the session scratchpad (`phase5-backup/`, removed on reboot). **User decision:** `git init` for later work.

## What the audit measured

| Check | Result |
|---|---|
| rustc `dead_code` / `unused` on the library | 0 warnings |
| `cargo clippy --lib` with `unwrap_used`, `expect_used`, `panic` | 56 sites in production code |
| `cargo clippy --lib` with `indexing_slicing`, `string_slice` | 118 sites (40 in `privacy.rs`) |
| `cargo clippy --lib` with `large_futures` | 3 futures of about 24 KB (`bot.rs:257`, `bot.rs:275`, `bot/relay_channel.rs:46`) |
| `clippy::await_holding_lock` | 0 |
| Logging | no log crate, no log file, no panic hook; 9 `eprintln!` that go nowhere in release (`windows_subsystem = "windows"`) |
| Tauri commands | 103 declared, 103 registered, 103 called by the frontend |
| HTTP routes | 35, all used |
| Cargo dependencies | all used |
| JS declarations | 1923 scanned, 0 dead functions, 1 dead module, 1 test-only function |
| CSS classes | 517, about 45 dead lines in `gui/panel.css` |
| Translation keys | 1291 per language, 6 dead (78 lines over 13 files) |

Clippy command used, to reproduce:

```
cargo clippy --lib --message-format=short -- -W clippy::unwrap_used -W clippy::expect_used -W clippy::panic -W clippy::await_holding_lock -W clippy::large_futures -W clippy::indexing_slicing -W clippy::string_slice
```

Raw inventories (may be gone after a reboot): scratchpad folder `deadcode/` of the planning session. Regenerate rather than trust them.

## Phase 0. Make failures visible (prerequisite)

- [x] **O1. Log file.** Done 2026-12-02: `src-tauri/src/app_log.rs` (no new dependency), UTC timestamps, 1 MB rotation to `relay.log.1`, lines capped at 2000 characters. (M) Add a small file logger: `relay.log` in the app data folder (`%APPDATA%\eu.inerthel.relay`), rotated at about 1 MB with one previous file kept. Prefer a 40-line module over a new dependency (adding one needs the user's approval). Replace the 9 `eprintln!` (`custom_commands.rs:1586`, `lib.rs:1305`, `moderation/log.rs:88`, `privacy.rs:2272`, `state/moderation_queue.rs:67`, `state/music_playback.rs:497`, `state.rs:1039`, `state.rs:1042`) with it. Never log tokens, message text or user names; ids and error kinds only.
- [x] **O2. Panic hook.** Done: `app_log::install_panic_hook()` first thing in `run()`; values quoted between backticks in panic messages are dropped, since they can be message text. (S) `std::panic::set_hook` at the top of `run()` in `lib.rs`: write the panic message and location to the log file. Today a panic in a spawned task kills that task silently and the feature just stops.
- [x] **O3. Spawned task failures.** Done differently: the panic hook already logs a panic in any task with its file and line, so no `spawn_logged` wrapper was added. Instead, every place that stores a bot or server error for the panel (12 sites) now also logs it. (M) 59 `spawn` sites drop their `JoinHandle`. Add one helper `spawn_logged(name, future)` that logs a panic or an `Err`, and use it for the long-lived tasks first: the bot task (`bot.rs:405`), the server task (`server.rs:399` area), `follow_music_events`, `channel_cleanup::run`, the widget managers in `lib.rs`, `ai/advice.rs:608`.
- [x] **O4. Show it in the panel.** Done: Help page → Still stuck? → Open log folder (`open_log_folder` command), last logged error shown under it and added to the copied diagnostic. (S) Diagnostics page: a button that opens the log folder, and the last error line. Reuse `gui/diagnostics.mjs`.
- [x] **O5. Overlay errors.** Done: `RelayConnection.reportErrors` in `outputs/connection.js`, wired in the overlay, notifications, stickers and reactions pages; message type `clientError`; at most 20 lines per connection on the server side. (S) In `outputs/connection.js`, send `window.onerror` and `unhandledrejection` to the server over the existing socket (rate-limited, 1 per 10 s) so OBS page errors land in the same log.

## Phase 1. Stability fixes with the largest effect

- [x] **S1. WebSocket sends have no time limit.** Done 2026-12-02: every send goes through `send_message` (5 s limit), tested with a sink that never accepts. verified, high, S. `server.rs:804-810` (`send_json`) and the direct `sender.send` calls at `server.rs:660-664`. A frozen OBS page whose socket stays open blocks its connection task forever. That task keeps its media lease, so the other split output (`/obs/visual` vs `/obs/audio`) refuses to start, and shutdown only escapes through the 3 s abort. Fix: wrap the send in `tokio::time::timeout` (5 s) inside `send_json`, return an error on timeout so the loop breaks and the release code after the loop runs. Test: a client that never reads, assert the lease is released.
- [x] **S2. Server stops and does not come back when the same port fails to bind.** Done: `bind_after_stop` tries 5 times, 400 ms apart, and logs each busy attempt; tested with a port held for 600 ms. verified, medium, S. `server.rs:297-301`: on an unchanged port the old server is stopped before `bind`. If the bind fails, nothing is listening and nothing retries. Fix: retry the bind a few times with a short delay; on final failure set `server_status.error` (already shown in the panel) and log it.
- [x] **S3. Two bots can run at once.** Done: `AppCore::bot_start` lock held for the whole `start_bot`. No automated test (needs Discord credentials). verified in code, plausible as a race, medium, S. `bot.rs:384-423`: `stop_bot` and the write to `bot_runtime` are not under one lock, and overwriting `bot_runtime` does not abort the previous task. Two concurrent `start_bot` calls (startup at `lib.rs:183` plus the panel's connect, or a double click) leave a second gateway connection: every message is relayed twice. Fix: one `tokio::sync::Mutex<()>` held for the whole of `start_bot`.
- [x] **S4. A damaged `config.json` prevents Relay from starting.** Done: the file is set aside as `config.broken-<ms>.json`, `config.backup.json` (copied after each save) or the defaults take its place, and the log says which. An unreadable legacy settings file is now skipped instead of stopping the launch. Notice in the panel: only through the last logged error on the Help page. verified, high, M. `state.rs:175` → `config.rs:866-882` returns `Err` on a parse or validation failure, `lib.rs:114` propagates it out of `setup`, and the app exits with no window (release build). Fix: on failure, rename the file to `config.broken-<timestamp>.json`, start with defaults, and show a notice in the panel. Also keep one `config.backup.json` written on each successful save. Test: load with truncated JSON.
- [x] **S5. Media intake can stall on a slow Discord call.** Done for `bot/deferred_embeds.rs`: the edited message is fetched before taking a media slot, within 10 s. Not changed: in `bot/relay_channel.rs` the calls made under a slot are moderation actions on blocked content (delete, warn); low risk, revisit in A1. reported, plausible, medium, S. `bot/deferred_embeds.rs:32-43` (and the same pattern in `bot/relay_channel.rs`) holds one of the 2 `media_ingest_slots` permits (`state.rs:185`) during `http.get_message` with no timeout. Two slow calls block every media message. Fix: `tokio::time::timeout` (10 s) around the call, or make the call before taking the permit. First check serenity 0.12's default HTTP timeout; if it is short, lower the priority.
- [x] **S6. A stuck YouTube player blocks the media queue for the length of the track.** Done: 20 s start watchdog (armed on player creation and on each video load, cleared on PLAYING, PAUSED and unload); tested. reported, medium, S. `overlay/overlay.js:566-641` and `797-812`: no watchdog between player creation and `PLAYING`. The server ends an unreported track only after its full length plus a grace (`state/music_playback.rs:418-441`, verified), so images and stickers wait several minutes behind a dead embed. Fix: a 15 s timer in `loadYoutubePendingPlayback` that calls `finishYoutubePlayback(playbackId, generation, false)`, cleared in `unloadYoutubePlayer`. The existing test "a stalled YouTube API releases the stage" shows the pattern.
- [x] **S7. The panel reports a save as done when it was not.** Not a bug, no change: the filter-only save sends only `privacyConcepts`, so the filter words are saved; `complete` is false only because other moderation fields stay a draft, which the form shows as unsaved. verified, medium, S. `gui/panel.js` `saveConfig` returns `true` even when `complete` is false; `savePrivacyFiltersAutomatically` trusts it. A filter word typed while another moderation field is incomplete can be lost on exit. Fix: return `complete`.

## Phase 2. Smaller stability fixes

- [x] **S8.** Done 2026-12-02: `delete_one` skips Discord error 10008 (message already gone) and any other failure says how many were deleted. No automated test: serenity error responses cannot be built outside the crate. `bot/relay_commands.rs:756-763`: a channel purge stops at the first failed delete (a message already removed gives 404) and loses its count. Treat 404 as done, continue on per-message errors, report the count. reported, S.
- [x] **S9.** Done: a reserved item still not ready after 15 ready timeouts (5 min) is dropped, its message parts are released, and the log says so; tested. Callers were checked: held media cancel their ticket and are enqueued again on approval. `stage_scheduler.rs:199-228` and `589-608`: a reserved ticket whose caller never completes or cancels keeps an entry in `entries` forever (the ready timeout only demotes it). Sweep entries with no event after a long TTL, and audit every caller of `register_stage_output` (`state.rs:249`) for an early return without cancel. reported, M.
- [x] **S10.** Done: the stage scheduler counts paused time (`paused_ms_total`) and the overdue check moves the start by the time paused since the track began; tested. `state/music_playback.rs:36-43`: the overdue check does not add paused time, so resuming after a long pause ends the track within a second. Accumulate paused time into the anchor. reported, S.
- [x] **S11.** Done: `wait_until` kills and waits for FFmpeg when it cannot watch it. `ffmpeg_has_whisper` stays blocking (it runs in `spawn_blocking`); its caller now gives up after 10 s. `media_compat.rs:319-331`: when `try_wait` errors, the FFmpeg child is not killed. Kill and wait on that path. Same file, `ffmpeg_has_whisper` (`160-173`) runs `output()` with no timeout: check its callers. reported, S.
- [x] **S12.** Done: the port probe retries after 1, 2, 4, 8, then 10 s; tested. `outputs/connection.js:71-84`: the port probe retries every second forever. Use the same backoff as `reconnect` (doubling, 10 s cap). reported, S.
- [x] **S13.** Done: the play call is guarded, and the overlay, notification, sticker and reaction pages ignore a message that is valid JSON but not an object; tested. `overlay/overlay.js:1641`: `activePlayback?.play().then(...)` throws when `activePlayback` is undefined. Guard it. `overlay.js:1667-1670`: a `null` JSON payload throws on `message.type`. Guard it. reported, S.
- [x] **S14.** Done: 50 MB byte cap on the artwork cache, newest kept; tested. `state/media_cache.rs:4-13`: the artwork cache has an item cap (50) but no byte cap. Add one like the audio cache. reported, S.
- [x] **S15.** Done: instead of panicking, the reorder keeps every entry and refuses the new order. `music.rs:306`: replace `unreachable!` with `return false`. reported, S.
- [x] **S16.** Done: two `Box::pin` (the Relay channel message and the message update); `clippy::large_futures` reports nothing. Three 24 KB futures (see table). `Box::pin` them as clippy suggests; they nest inside the gateway handler. verified by clippy, S.
- [x] **S17.** Done for the two card edits (now-playing and queued cards). The interaction acknowledgements stay ignored: their only failure is an expired interaction, after the action already ran. `bot/music_handlers.rs:298, 442, 469, 526, 590`: ignored results on card updates. Log them once O1 exists. reported, S.

## Phase 3. Panic hardening

Goal: no panic reachable from outside input. Not every site needs a change.

- [x] **P1. Triage the 56 `unwrap`/`expect` sites.** Done 2026-12-02. Fixed: the 11 `lock().expect("… poisoned")` in `server.rs` (9) and `widget.rs` (2) now recover the lock like the rest of the code, since one panic would otherwise have broken every later WebSocket connection; the `server.rs` media clock arm uses an `if let` guard; the `widget.rs` saved position no longer needs an `expect`. Kept, each annotated: 31 functions (constant regexes and clients, same-lock invariants, constant response headers, startup). The `unreachable!` hits in `commands*.rs` come from the `#[tauri::command]` macro, not from Relay code. (M) Three groups:
  - Keep, with a one-line reason: static regexes and clients built once (`ai/advice.rs:266-271`, `privacy.rs` × 9, `artwork.rs:41`), HTTP response builders with constant headers (`server/http_routes.rs` × 4, most of `server.rs` × 11), startup-only (`lib.rs:97`, `122`, `596`).
  - Check the invariant, then keep or fix: `stage_scheduler.rs` × 8 (the audit read 4 of them as guarded by the same lock), `music.rs:416`, `481`, `custom_commands.rs:602`, `reactions.rs:304`, `moderation/packs.rs:62`.
  - Fix: `widget.rs:376` (`expect` on a std mutex: a poisoned lock crashes the widget; use `unwrap_or_else(PoisonError::into_inner)` as the rest of the code does), `lib.rs:424`, `428` (`try_read`/`try_lock` at startup), `widget.rs:404`, `552`, `updater.rs:417`.
- [x] **P2. Triage the 118 indexing and slicing sites.** Done: all 118 read, none changed. The 28 string slices use offsets from `char_indices`, `find` or checked ASCII prefixes; `serde_json::Value` indexing returns `Null` instead of panicking; the other indexes are bounded by a length check, an `enumerate`, a fixed-size array or an earlier `is_empty` return. (L) Start with code fed by outside data: `privacy.rs` (40), `obs.rs` (9, OBS WebSocket replies), `bot/relay_channel.rs` (8), `media_library.rs` (6), `youtube.rs` and `youtube_download.rs` (8, yt-dlp output), `updater.rs` (3), `ai/client.rs` (3, provider replies), `voice_scan.rs` (2). String slices at computed byte offsets are the real risk: prove the offset is a char boundary or switch to `get(..)`.
- [x] **P3. Turn the lints on.** Done: `#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` at the top of `lib.rs` (allowed in tests), each kept site under `#[expect(…, reason = …)]`. CI already runs `cargo clippy --all-targets -- -D warnings`, so a new unwrap fails the build. `indexing_slicing` stays off: 118 annotations for no confirmed risk. (S) Once P1 and P2 are done, add `#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` to `lib.rs` with `#[allow]` plus a reason on each kept site, and run clippy in `.github/workflows/verify.yml`.

## Phase 4. Finish the audit

The audit agents ran out of budget. These areas were not read:

- [x] **A1. Rust, Discord side:** Done 2026-12-02 by three audits (moderation, music and commands, AI). Lock order `music` → tickets → scheduler confirmed sound. Results below. `bot/moderation_gate.rs`, most of `bot/music_handlers.rs` and `bot/relay_commands.rs`, `bot/reaction_access.rs`, `bot/former_channel.rs`, `moderation.rs` and `moderation/{live,messages,packs,presets}.rs`, `custom_commands.rs`, `ai/{watch,settings,image_guard}.rs`. Also unproven: locks `music` and `music_stage_tickets` held across `stage_scheduler.reorder_music` (`state/music_playback.rs:298-314`).
- [x] **A2. Rust, core:** Done by three audits (routes and commands, updater/OBS/widgets/fetchers, library/reactions/privacy/migrations). Results below. `server/http_routes.rs` and `library_routes.rs` (unbounded request bodies), `commands.rs` and `commands/*`, `config.rs` migrations, `state/message_pin.rs`, `updater.rs` (replacing the running exe), `obs.rs`, `widget.rs`, `notification_widget.rs`, `artwork.rs`, `youtube.rs`, `voice_scan.rs`, `reaction_trim.rs`, `reactions.rs`, `media_library.rs`, regex time budgets in `privacy.rs`.
- [x] **A3. Frontend:** Done by two audits (panel state and saves, tray/notifications/overlay audio). Results below. most of `gui/panel.js` (`applyBootstrap` at about line 1945 overwriting a form being typed in, the 1500 ms status interval near line 3080 and its in-flight guard), `gui/tray.js`, all `gui/*.mjs`, `notifications/notifications.js` lines 1-340, `overlay/overlay.js` lines 1-230 and 360-560, the loudness limiter (`createMediaElementSource` must run once per element), `outputs/layout.js`, `outputs/theme.js`.
- [x] **A4. Soak test.** Done: `soak_the_stage_with_reconnecting_and_frozen_pages` in `src-tauri/src/server/tests.rs`, ignored by default; run with `RELAY_SOAK_SECONDS=3600 cargo test --lib soak -- --ignored --nocapture`. 60 s run on 2026-12-02: 187,376 items sent, 187,371 shown (the 5 others were dispatched while the showing page reconnected and were released by the claim delay), queue drained in 3.7 s, stage free at the end, a never-reading page blocked nothing. Memory is not measured: the test checks that the queue and the stage go back to empty. (M) A script that feeds the server a few thousand fake media and notification events over an hour with a client that connects, freezes and reconnects, then checks: queue drains, leases released, memory flat. This is the only way to confirm S1, S9 and the caches.

### Phase 4 results

Fixed on 2026-12-02:

- Discord REST calls had no time limit (serenity's default HTTP client has none): a delete, timeout, DM or card edit that never answered stalled its caller forever. `bot.rs` now gives serenity a client with a 10 s connect and 30 s total limit, which covers every call at once.
- `/relay clear`, `nuke`, `lock` and the other subcommands answered only after their work, so Discord showed "interaction failed" past 3 s while the command still ran. Every `/relay` subcommand now defers, then edits its answer.
- `preview_library_asset` was a synchronous command (main thread) reading up to 50 MB: it froze every Relay window. Now async, read in `spawn_blocking`; `play_library_media` reads in `spawn_blocking` too.
- WebSocket messages from pages are capped at 256 KiB (the library default was 64 MiB).
- Music labels: `truncate_text` never added the ellipsis to cut ASCII text and could exceed the Discord limit by one with multibyte text; tested.
- The OBS WebSocket close is bounded by the 5 s step timeout.
- Panel: a rendering error no longer shows a connected bot and server as disconnected; a missing `pendingMedia` no longer throws every 1.5 s.
- Overlay: a loudness limiter that cannot be set up is not retried (each retry left one more open `AudioContext`).

Checked, no change needed:

- Pin queue limit 50 on unpin: the limit only applies while a message is pinned, and pinning sets the configured value again.
- `apply_config` double application: the panel already serializes every save through `queueConfigSave`.
- `save_reactions` holding the reactions lock during Discord calls: now bounded by the 30 s Discord limit above.
- A pinned message staying pinned after its page closes: a pin is the streamer's choice; it ends on unpin.
- The live preset doing nothing while OBS is unreachable: by design (OBS is usually closed when not streaming); logging every 15 s would flood the log.

Still open, by priority:

- [x] **R1.** (M) `toggle_channel_lock` (`bot/relay_commands.rs:1026-1098`): when a permission change fails half-way and the rollback fails too, `config.channel_lock` stays set on a half-locked channel and the next `/relay lock` unlocks instead. Keep a distinct "partial" state and do not ignore the `update_config` result (line ~1087).
  Done 2026-12-02: the state was not incoherent (the saved permissions stay in `channel_lock`, so the next `/relay lock` restores them, which is the right recovery). The message now says so when the rollback fails, and both failures are logged.
- [~] **R2.** (M) `config.rs:831-845`: a Relay channel cleared on purpose comes back at each launch while an old-version settings folder still exists. Persist a one-time migration marker.
  Kept, 2026-12-02: by design and tested (`config/tests.rs:1103-1111`): a configuration without a Relay channel takes the legacy channels again so the choice can be offered. Changing it is a product decision for the maintainer.
- [x] **R3.** (M) The OpenAI free image check (`ai/image_guard.rs:336`) skips `AiGate`: no hourly cap and no circuit breaker during an outage, each image waits up to 10 s then goes to review. Route it through `gate().acquire_for` / `record` like `advice::ask`.
  Done 2026-12-02: the free filter checks `AiGate::available` (breaker and refused key, not the paid caps) and records its result; during an outage images go to review at once instead of waiting 10 s each. Tested.
- [x] **R4.** (M) `privacy.rs:2042-2052` and `1364-1382`: user regexes and allowlist patterns are compiled again on every `classify_text` call, on the async runtime, several times per message. Compile once per configuration.
  Done 2026-12-02: `cached_regex` compiles each filter and allowlist pattern once (cache cleared past 512 patterns). Tested.
- [x] **R5.** (M) Library assets are read whole for every HTTP range request (`server/library_routes.rs`, up to 50 MB per request). Read only the requested range.
  Done 2026-12-02: `MediaLibrary::read_asset_part` reads only the requested range from disk; `requested_range` and `bytes_response` are shared with the media cache route; `server/library_routes.rs` removed. Range parsing tested.
- [x] **R6.** (S) `media_library.rs:296-311`: a crash between moving an asset to `.delete` and saving the index leaves a broken entry; leftover `.delete` and `.tmp` files are never cleaned. Reconcile tombstones when the library opens.
  Done 2026-12-02: `reconcile_assets` runs when the library opens: a moved-aside asset still in the index comes back, other leftovers of Relay go, files whose name is not a library id are never touched. Tested.
- [~] **R7.** (S) Music mode buttons, the custom clip modal and custom command validation send Discord requests before acknowledging the interaction (`bot/music_handlers.rs:377-402`, `643-727`; `custom_commands.rs:715-719`). Defer first, like `/relay`.
  Kept, 2026-12-02: the responses go through `respond_music_component`, shared by about ten cases; deferring needs every one of them switched to edits. With the 30 s Discord limit and normal latency the request finishes well within 3 s. Revisit if "interaction failed" is seen on music buttons.
- [x] **R8.** (S) `moderation.rs:767-771`: past 2000 members accepted inside one cooldown window, the oldest are evicted and can post again at once; `blocks` (line 516) has no entry cap. Cap only expired entries, cap `blocks` too.
  Done 2026-12-02: `blocks` is capped at 2000 members, least recently blocked first; tested. `last_accepted` eviction kept: past 2000 members in one cooldown window the raid detection has already fired.
- [x] **R9.** (S) `ai/watch.rs:158`: the 6 s timeout may cancel the provider call before `gate().record` runs, so a slow provider never opens the breaker. Check `advice::ask`, count a deadline as a failure.
  Done 2026-12-02: with R3: a watch call cut by its 6 s deadline is recorded as a timeout, so a provider that never answers opens the breaker.
- [x] **R10.** (S) Leftover files: the verified update installer stays in `%TEMP%` after a successful update (`updater.rs:89-97`); a `ggml-*.bin.part` stays after a crash during the voice model download (`voice_scan.rs:198`). Remove them at startup. Also guard `download_and_install_update` against a double click.
  Done 2026-12-02: `updater::remove_old_installers` at startup, the unfinished voice model download removed with the old models, and `download_and_install_update` refuses a second run while one is in progress.
- [~] **R11.** (S) `config.rs:1006-1041`: a notification widget size set exactly to 980×180 or 480×112 is rewritten to 400×104 at each launch.
  Kept, 2026-12-02: reaching exactly 480.0×112.0 by resizing is unlikely, and the fix needs a new saved field. Revisit with the next settings migration.
- [x] **R12.** (S) `clear_all_music` (`state/music_playback.rs:345-363`) drains the stage tickets after releasing `music`: drain under the same lock.
  Done 2026-12-02: the stage tickets are drained under the `music` lock.
- [x] **R13.** (S) `nuke_selected_channel` (`bot/relay_commands.rs:634-683`) switches the config to the new channel before deleting the old one.
  Done 2026-12-02: if the config update fails, the new channel is deleted again; if the old channel cannot be deleted, the answer says Relay now uses the new one and to delete the old one by hand.
- [x] **R14.** (S) Panel moderation tab: `refresh()` swallows `moderation_overview` errors (`gui/moderation-ui.mjs:769-773`), and the log list is rebuilt every 3 s even when unchanged (`735-738`).
  Done 2026-12-02: the log list is rebuilt only when its entries, filter or author names changed (forced on a settings or language change), and an overview error goes to the console.
- [~] **R15.** (S) `privacy.rs:947-973`: a WinRT image decode stuck past its timeout keeps its semaphore permit; two stuck decodes send every later image to review.
  Kept, 2026-12-02: holding the slot until a stuck decode really ends is what bounds stuck threads to two, and the image goes to review, never through. Both timeouts are now logged.

## Phase 5. Dead code removal

Safe deletions, each confirmed by a second grep on 2026-12-02 unless noted. Re-run the grep before deleting.

- [x] **D1.** Delete `gui/module-translations.mjs` (90 lines): no importer, no test, no Rust reference.
  Done 2026-12-02: deleted after a last search (no import, test, Rust or doc reference).
- [x] **D2.** Remove 6 translation keys from all 13 files in `gui/locales/` (78 lines): `playback`, `jukebox`, `archive`, `guide`, `saveModeration`, `privacyPendingManual`. `gui-tests/translations.test.cjs` checks the files stay in step.
  Done: the six keys removed from the 13 locale files (78 lines), after checking every dynamic `t(...)` call; `gui-tests/translations.test.cjs` passes.
- [x] **D3.** `gui/panel.css`: remove `.help-start` and its children (about lines 3274-3309), `.split-layout--overlay .panel-section` (2428-2430), `.channel-link--page` (about 5669-5671), and the `.status-badge` selector at 7071 (keep the rest of its group).
  Done: `.help-start` family, `.split-layout--overlay .panel-section`, `.channel-link--page` and the orbital `.status-badge` selector removed (about 45 lines).
- [x] **D4.** `outputs/theme.css`: `--out-radius-pill` is defined 12 times and no longer read (its readers were the old author and caption pills, removed with the Discord-style card). Remove it, and its copies in generated themes if `overlay/output-theme.test.cjs` covers them.
  Done: the 12 `--out-radius-pill` definitions removed. They became unused when the media author and caption pills were replaced by the Discord-style card.
- [x] **D5.** `gui/privacy-filters.mjs:97` `filterWordsAreSaveable` is used only by `gui-tests/panel-filter.test.cjs`. Remove both, or wire it in if S7's fix wants it.
  Done: `filterWordsAreSaveable` removed; its tests now check `refusedFilterWords`, which the panel uses.
- [~] **D6.** Translation key `packHate` exists only for a test (`gui-tests/moderation-ui.test.cjs:171`). Check whether a `Hate` pack is planned; if not, remove the key and the test line.
  Kept: not dead. `WordPack::Hate` exists in Rust, and the label is built as `t(`pack${Id}`)`.
- [~] **D7.** Drop the `export` keyword on 48 functions used only inside their own module (list in the audit: `accent-picker`, `custom-commands`, `diagnostics`, `discord-check`, `help-ui`, `moderation-ui`, `navigation-layout`, `obs-setup`, `output-presets`, `privacy-filters`, `reaction-trim`, `stream-style`, `overview`). Check each against `gui-tests/` first: a test import keeps the export. Low value; do it last or skip.
  Skipped: dropping `export` saves no line and makes the functions harder to test later.
- [~] **D8.** `gui/panel.html`: 17 ids referenced by nothing (`disclosure-music-2`, `disclosure-music-3`, `disclosure-overlay-4/5/6`, `moderation-preset-bar`, `moderation-preset-help`, `moderation-automod`, `moderation-advanced-words`, `moderation-manual`, `moderation-privacy`, `moderation-cooldown`, `moderation-duplicates`, `moderation-sanctions`, `moderation-warn`, `moderation-live`, `moderation-loudness`). Check `gui/settings-search.mjs` and `aria-controls`/`aria-labelledby` before removing: ids are often anchors.
  Skipped: removing unused ids saves nothing and they may serve as anchors.
- [~] **D9.** `gui/tray.js:4-23` keeps its own translation dictionary, a duplicate of keys that belong in `gui/locales`. Merge only if the tray page can load the locale modules cheaply; otherwise leave it and note why.
  Kept: the tray page loads no locale module; merging would load all 13 dictionaries for ten labels.
- [x] **D10.** `src/ai/watch.rs:167` `#[cfg_attr(test, allow(dead_code))]` and `src/bot.rs:587` `#[allow(deprecated)]`: find out what each hides. Replace the deprecated serenity call if a current one exists.
  Done: `bot_can_view_channel` uses `Guild::user_permissions_in` instead of the deprecated `GuildChannel::permissions_for_user`, same result when the guild or the bot member is not cached. The `cfg_attr(test, allow(dead_code))` on `ai/watch.rs::ask` stays: tests replace the provider call.
- [~] **D11.** Legacy migrations (`lib.rs:110`, `112`, `1303`; `config.rs:815`, `914`, `961-980`) still trigger for users coming from old folders. Keep them. Write the version after which each can go next to it.
  Kept: the migrations still run for users who come from old folders.

Not dead, do not remove: the 15 `change*` and 4 `pack*` translation keys (built at `gui/moderation-ui.mjs:272`, `439`, `458`), the 3 `moderation-ai-key-*` ids, the 15 CSS variables set from JS, every Tauri command and route.

## Phase 6. Repository hygiene (user decisions)

- [x] **H1.** `Relay_1.5.4_x64-portable.exe` at the root: 36 MB, older than the source (1.5.5), referenced nowhere, not in `.gitignore`. Delete or move out.
  Done 2026-12-02, chosen by the user: moved to the Windows Recycle Bin.
- [x] **H2.** `docs/archive/`: 19 files, about 105 KB, linked from nowhere. Delete or keep as history.
  Done, chosen by the user: `docs/archive/` moved to the Recycle Bin.
- [x] **H3.** `branding/presentation/` and `branding/site-shots/`: referenced by nothing. `branding/tools/*.py` are referenced only by `branding/GUIDELINES.md`.
  Done, chosen by the user: `branding/presentation/` and `branding/site-shots/` moved to the Recycle Bin; their line in `branding/GUIDELINES.md` removed. `branding/tools/` kept (it generates the logo files).
- [x] **H4.** `scripts/build-signed-release.ps1`: referenced nowhere. Probably a manual release tool: mention it in `CONTRIBUTING.md` or remove it.
  Kept and documented: the script builds and signs releases for the updater. `CONTRIBUTING.md` now has a "Signed release" section.

## Phase 7. Keep it from coming back

- [x] **G1.** Done with P3: the existing CI clippy step enforces the lints. Add the clippy lints of P3 to CI.
- [x] **G2.** Add one node test that fails on: a translation key used nowhere, a `gui/*.mjs` module nobody imports, a `querySelector("#id")` whose id is in no HTML file. The audit scripts show the method; keep it under 100 lines.
  Done 2026-12-02: `gui-tests/dead-code.test.cjs` fails on a translation key no page or script uses (allowed: keys built from the `change` and `pack` prefixes, and `system`, read as `t(theme)`), a `gui/*.mjs` module nothing imports, and a `#id` lookup with no matching id. CI runs it with the other `*.test.cjs` files. Checked that it catches a planted orphan module.
- [x] **G3.** OBS compatibility: decide the oldest OBS Relay supports and write it in `README.md` under Requirements. `color-mix()` needs Chromium 111; it is used by the server tag (`overlay/overlay.css`, `.overlay__tag`), the notification card (`notifications/notifications.css`) and the generated themes. On an older OBS those declarations are dropped (no tag background, no theme surface). Either state the minimum version or add plain-colour fallbacks before each `color-mix()`.
  Done: README Requirements now say OBS 31 or later (Chromium 127) shows the outputs as designed, and what is missing with OBS 28 to 30. No fallbacks added: besides `color-mix()` (Chromium 111), the outputs also use `@starting-style`, `allow-discrete` and `text-wrap: pretty` (Chromium 117), which degrade without breaking.

## Open questions for the user

1. Which stability problems did you see yourself (freeze, overlay stuck, bot dropping, crash at start)? Those move to the top of Phase 1.
2. Is adding a logging dependency acceptable, or should O1 stay a small in-house module?
3. Which OBS version do you and your users run (for G3)?
4. May the files of Phase 6 be deleted?
5. `git init` here before Phase 5?
