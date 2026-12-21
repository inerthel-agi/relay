# Relay architecture

Relay is a Windows desktop application that relays Discord media to local OBS Browser Sources and optional Windows widgets. Its desktop shell is Tauri 2, its core is Rust, and its interface is static HTML, CSS, and JavaScript.

## Runtime components

| Component | Location | Responsibility |
|---|---|---|
| Desktop shell | `src-tauri/src/lib.rs` | Tauri lifecycle, system tray, windows, shortcuts, command registration, startup migration |
| Discord gateway | `src-tauri/src/bot.rs`, `src-tauri/src/bot/` | Serenity client, channel events, Discord commands, media classification and deletion requests |
| Application state | `src-tauri/src/state.rs` | Configuration updates, privacy gate, queues, history, replay, caches and relay events |
| Privacy scanner | `src-tauri/src/privacy.rs` | Local text, EXIF, GPS and OCR analysis with risk classification and sanitized decisions |
| Local server | `src-tauri/src/server.rs` | Local output pages, protected media and WebSocket routes |
| Output clients | `overlay/`, `notifications/`, `stickers/`, `reactions/`, `outputs/` | OBS Browser Sources and widget-facing playback clients; `outputs/layout.js` holds shared placement; `outputs/theme.css` and `outputs/theme.js` hold the shared stream style |
| Sound reactions | `src-tauri/src/reactions.rs`, `src-tauri/src/reaction_*.rs` | Reaction library, trimming, access rules and playback leases |
| Panic button | `src-tauri/src/panic.rs`, `src-tauri/src/stage_scheduler.rs` | Clears every output and pauses the scheduler; paused content is dropped, reactions and music requests are refused |
| Bot check | `src-tauri/src/discord_check.rs` | Message Content Intent state and missing channel permissions per feature |
| OBS setup | `src-tauri/src/obs.rs` | obs-websocket 5 client on 127.0.0.1: authentication, scene list, Browser Source creation and update |
| Control panel | `gui/` | Tauri control interface, translations, personalization and local moderation controls |

## Media path

1. Serenity receives a Discord message in the Relay channel or an extra Relay channel (`extra_relay_channel_ids`, usually in another server of the same bot; it feeds exactly like the Relay channel). Music and the security trap use their own channels, each with optional extra ones (`AppConfig::is_music_channel`, `is_honeypot_channel`); the trap action applies in the server of the channel posted in. Two different former media and message channels keep their single role until the user chooses one (`AppConfig::channel_feeds`). The 24-hour cleanup runs in the main Relay channel and, while it remains separate, in the former messages channel if its cleanup is enabled. Extra Relay channels are outside its scope. Lock, AutoMod and `/relay` commands use the Relay channel and its server.
2. Relay splits the message (`RelayMessagePlan` in `bot/relay_channel.rs`). Text and Discord PNG, APNG and GIF stickers share a notification when the channel feeds notifications. Typed commands, system messages and GIF-only links do not supply notification text. Attachments and GIF embeds keep separate outputs. The moderation gate checks both the notification and media lanes for inline stickers.
3. The privacy scanner checks message text with the word filter of every output the message feeds, then attachment names and applicable local image metadata or OCR signals. With the voice check on (`voice_scan.rs`), audio and video attachments are transcribed on this PC by FFmpeg's whisper filter (`media_compat::transcribe`: graphics card when available, low priority, one at a time, 120 s at most) and the text goes through the same scan; a sound that cannot be checked holds the message (`voice_unchecked`), except for server staff and trusted roles or members, whose holds and privacy reviews publish (`state::skips_review`); only a block stops them. With the AI message watch on, a member's transcript that passed the local scan is read by the chosen provider (`ai::watch::transcript_hold_advice`, personal data included), which can only hold it (`ai_flagged`). When the user turned them on and chose a provider, the AI image check and the personal-data relay (`ai/image_guard.rs`) then look at each image, or three FFmpeg frames of a GIF or video (attachments, stickers, GIF links and embeds), according to their configured member policy. Library GIFs (Tenor, Giphy, Klipy) skip the personal-data relay: a block deletes the message and cancels all its parts, a hold sends the rest of the message to review. Plain text passes the word, personal-data and AI text checks before acquiring a media ingest slot. A notification containing stickers waits for their media checks and then passes the same text checks. A sticker held for media review can appear separately in a notification after approval. When text belongs under a media, it stays with that media through its checks.
4. `AppCore` applies the current privacy policy before a media item reaches history, cache, moderation approval, WebSocket, OBS, or a widget.
5. Allowed media enters the relevant local FIFO queue. Medium-risk items can enter the existing local moderation queue. Blocked items remain out of public Relay outputs.
6. The local Axum server broadcasts authorized events to connected output clients. Browser Sources and Windows widgets keep independent display state where required.

## Trust boundaries

- Discord is external. Relay receives messages, attachments, stickers, and gateway events through Discord.
- Relay's local HTTP and WebSocket server binds to `127.0.0.1` only.
- Short OBS pages load without authentication on loopback. Relay supplies the output secret in an HTML meta tag and expires the legacy cookie. Output clients use the secret for protected media and WebSocket requests. The control panel uses a separate session token.
- Credentials and Relay's local secret use Windows Credential Manager. The persisted application configuration does not contain the Discord token.
- Media downloads are bounded. Direct media and redirect targets are restricted to approved HTTPS host families.
- Privacy logs store classifications, category codes, and actions. They do not reproduce detected text, coordinates, OCR output, metadata values, or configured private strings.

## Persistence and lifetime

- Application configuration is stored in Relay's Tauri application configuration directory and is atomically replaced after validation.
- Discord credentials and the local Relay secret are stored separately in Windows Credential Manager.
- History, pending moderation items, audio, artwork, media compatibility output, and output queues are memory-backed and bounded. They are not intended to survive a restart.
- Interface language, theme, design, font, and sidebar preferences are local UI preferences.

## Local output routes

The local server serves the OBS composites and their output pages. Access to cached media and the WebSocket event stream requires authorization. Message notifications are visual only; Relay has no speech synthesis. Relay displays the exact private Browser Source URLs in the application; contributors must not invent, publish, or log them.

## On-screen cards and image decisions

The optional settings are under `AppConfig.screen`. An all-default group is omitted from the saved configuration. Zero height limits preserve the existing OBS card and window sizing.

- **Up next.** `stage_scheduler.rs` counts ready media and stickers waiting for display. It excludes active tickets and items held for moderation. The notification output receives the count and up to three upcoming senders’ avatars. Hiding authors also hides the avatars.
- **Live polls.** The Live panel and `/relay poll` use the same validated draft in `poll.rs`. The question and two to four answers pass the notification text checks before `bot/poll.rs` posts voting buttons in the Relay channel. Each member can change their vote. Member IDs remain in the private, in-memory tally. The output receives only the question, answers, counts and timing. After voting closes, the OBS result stays for ten seconds and the Discord message keeps the final result.
- **Card height.** `notifications/notifications.js` applies the configured OBS cap to notification cards. The Windows notification widget requests a temporary content height through its own window capability. `notification_widget.rs` bounds that height and restores the saved base size after the card closes.
- **Image decisions.** The optional trusted-member check uses only the enabled sexual-content category. Enabling the accepted-check trace records the check time, the clear or release decision and any numeric sexual-content, violence or self-harm scores the provider returned. `state/image_check_trace.rs` writes these fields in local JSON segments, expires them after 24 hours while Relay is running and prunes them at startup. The panel receives up to the latest 100 decisions. Turning off recording stops new entries and hides the panel history. Existing entries expire at their original deadlines, including while recording is off. The existing moderation log keeps its own retention policy.
- **Legacy connections.** Optional panel warnings use the configured former message channel and the active count of OBS clients on standalone legacy output pages.

## Game Troll

- `game_troll/settings.rs` defines the fixed catalogue and each game's bindings, weapon digits and relative mouse distances. Before the owner selects an executable, Relay explains that some online games prohibit automated input and may sanction the account. The owner makes that choice separately for each game. Only the bundled main window has the configuration, picker and arming permissions. The default `gameTroll` group is omitted from saved settings. Arming is session state. Panic, a settings change and shutdown disarm it. With `stayArmed` enabled, startup and Game Troll settings changes arm a ready configuration. If Windows input alone prevents startup arming, Relay retries every two seconds. Stop and Panic block automatic arming until a successful manual arm or a restart. The opt-in `anyFullScreenGame` setting treats a foreground window that passes the same product checks and whose client area matches its monitor within one pixel per edge as `general_game()` (standard keys, starting mouse distances, empty executable); the roulette close is limited to listed games. With that setting on, a full-screen window may also use a Chromium window class, run on `java`/`javaw` or have no version resource (`loose_product_allowed`); file and version names of excluded products still refuse it.
- `bot/game_troll.rs` registers the `/relay troll` choice as autocomplete, answered from `Runtime::suggestions` (enabled effects the allowed game in front can run, else any allowed game, then roulette). Autocomplete is only a hint: a typed value is parsed against the fixed effect ids. The handler acknowledges `/relay troll` before checking a named choice, allowed channel and allowed role. `game_troll/mod.rs` checks the foreground game and optional OBS live requirement, applies the notification filters to the announcement and records who requested which effect and its outcome in the timestamped local log. The OBS receipt carries the notification author and filtered effect text. The executable allowlist and per-game bindings stay in the owner configuration.
- The Windows platform matches the foreground window and process instance against the exact allowlisted executable. It requires a readable product or original-filename identity and rejects unknown identities and known generic hosts, browsers, Discord, and OBS. These version fields are self-reported metadata. Relay does not verify an Authenticode signature.
- `inputAvailable` describes the current Windows context. Relay requires standard user permissions, a readable foreground process with an eligible integrity level, and access to the input desktop. Each physical action also checks the actual foreground game. Configured letters and digits use physical US QWERTY positions. For example, the A binding refers to the key marked Q on a French AZERTY keyboard.
- The Windows adapter uses `SendInput` for keyboard, relative mouse movement and wheel events. It checks the foreground game, focused child and mouse capture immediately before and after each ordinary batch. It reads held keys with `GetAsyncKeyState`. Windows routes input to the foreground without taking a destination window handle. Focus can change between the checks and delivery, so an event can reach another window. On a detected focus change the executor cancels without charging a cooldown. It releases only the keys whose down records Windows accepted. Hold and Dance also check focus every 20 ms. Panic, disarming, settings changes, task unwinding and normal exit all attempt that same cleanup. The process-exit path is synchronous. If Windows refuses key-up or forcibly terminates Relay, the owner may need to press and release a remaining key. Automated tests use a fake device. Native behavior in real games remains unverified.
- Screen effects use a Relay window above the game for the ink stain, emoji rain, silent fake alert and black screen. Every effect lasts at most 30 seconds, the black screen at least 5. In Discord style the emoji rain gets image addresses built in Rust from validated `<:name:id>` codes (`settings::emoji_url`), or from the bot cache's server emojis when none is picked; both pages draw only `cdn.discordapp.com/emojis` images. An OBS game capture does not show that window, so once it is confirmed on screen `visual.rs` broadcasts `gameEffect` (kind, seconds, fixed localized words) and the notification layer of Relay Visual repeats it, the close countdown included. Dismissing the window broadcasts `gameEffectEnd` for that id; Panic, Clear and a disabled Game Troll also hide the copy. Once shown, a screen effect survives alt-tab: it sends no input, its owned, non-topmost popup stays with the game behind the other window, and its clock keeps running. The close countdown still fails when the game leaves the foreground. Borderless windowed mode allows that window to appear over the game.
- `game_troll/policy.rs` keeps separate global, member and effect cooldowns. Roulette is a separate opt-in. Each member's spins in the preceding ten minutes double their roulette cooldown, and each spin by anyone halves the configured close probability. The base is 1%, configurable from 0% to 10%. Closing the game requires a roulette draw, the input capability and a five-second countdown that Panic can cancel. Held keys do not block it because the close presses none: it ends the game process like Task Manager's End task (`TerminateProcess`), so the game's own quit prompt cannot stop it. The opened handle must match the target's start time, executable and ordinary integrity, and the game must still be in front. Relay paints the first countdown frame in its own DWM-cloaked popup, checks the same foreground game again, then reveals that frame and starts the five-second deadline. Windows and the executor use the same reveal deadline. Each remaining digit must acknowledge a painted frame in its own second. An obscured or off-screen warning, an early hide, a missing frame or an expired proof cancels the close.

## Source map for contributors

| Change | Primary files |
|---|---|
| Discord message handling | `src-tauri/src/bot.rs`, `src-tauri/src/bot/`, `src-tauri/src/model.rs` |
| Moderation and privacy | `src-tauri/src/privacy.rs`, `src-tauri/src/state.rs`, `gui/panel.js` |
| Config migration and validation | `src-tauri/src/config.rs`, `src-tauri/src/commands.rs` |
| Custom Discord actions | `src-tauri/src/custom_commands.rs`, `src-tauri/src/bot.rs` |
| Local output server | `src-tauri/src/server.rs` and the matching output directory |
| Windows widgets | `src-tauri/src/widget.rs`, `src-tauri/src/notification_widget.rs` |
| Message notifications | `src-tauri/src/state.rs`, `notifications/` |
| UI, themes, and translations | `gui/panel.html`, `gui/panel.css`, `gui/panel.js`, `gui/translations.mjs`, `gui/tray.*` |
| Panel destinations, breadcrumbs, saved routes and card states | `gui/navigation-layout.mjs`, `gui/panel.html` and `gui/settings-search.mjs` |
| Help quick fixes and AI help pace | `gui/help-ui.mjs` (display), `ai/troubleshoot.rs` (`HelpPace`, applied by Relay) |
| AI image check and personal-data relay | `src-tauri/src/ai/image_guard.rs`, `ai/client.rs` (`moderate_image`), `media_compat.rs` (`frames_from_url`) |
| Accent color picker | `gui/accent-picker.mjs` |

## Validation layers

- Rust unit and integration tests: `cargo test` from `src-tauri`.
- Rust style and static analysis: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` from `src-tauri`.
- Interface and Browser Source tests: `node --test "gui-tests/*.test.cjs" "overlay/*.test.cjs" "notifications/*.test.cjs" "stickers/*.test.cjs" "reactions/*.test.cjs"` from the repository root.
- Windows-dependent checks such as signed installer verification remain optional local smoke checks because they require configured Windows or release state.

## Refactored modules and output controls

Panel translations, output presets, privacy filter parsing (`gui/privacy-filters.mjs`) and changelog rendering (`gui/changelog-markdown.mjs`) use native JavaScript modules. `gui/panel.js` keeps startup, configuration forms, history and outputs; page features live in their own modules:

| Module | Role |
|---|---|
| `gui/overview.mjs` | Setup checklist, dashboard, sidebar badges, channel links, trial mode |
| `gui/custom-commands.mjs` | Custom command editor and its pure helpers |
| `gui/settings-search.mjs` | Top bar search and the `reveal` helper used by internal links |
| `gui/autosave.mjs` | Automatic saving of settings forms and the Start with Windows switch |
| `gui/diagnostics.mjs` | Translated error categories and the sanitized diagnostic report |
| `gui/panic.mjs` | Top bar panic button and the paused banner |
| `gui/discord-check.mjs` | Discord → Bot check results |
| `gui/obs-setup.mjs` | Automatic OBS source setup on OBS & widgets |

Each module exports an `initialize…` function that receives the panel helpers it needs (`$`, `t`, `invoke`, `setSaveState`, getters for shared state) and returns a small API. `panel.js` creates them after the `// Page modules` marker. Panel tests live in `gui-tests/` so they are not bundled with the app; `gui-tests/test-source.cjs` lists the panel modules that tests read alongside `panel.js`. Moderation lives in `src-tauri/src/moderation.rs` (gate, word lists, link and spam rules, presets, decision log, live mode) with its queue helpers in `src-tauri/src/state/moderation_queue.rs`, its commands in `src-tauri/src/commands/moderation.rs` and its page in `gui/moderation-ui.mjs`; see [Moderation](moderation-design.md). Shared output placement lives in `outputs/layout.js` and the stream style in `outputs/theme.css`/`outputs/theme.js`, served at `/output-theme.css`, `/output-theme.js` and `/output-fonts/{file}` (bundled fonts only, allowed by `font-src 'self'`); generated local samples live in `outputs/samples/`. HTTP handlers live in `src-tauri/src/server/http_routes.rs`, Discord music handlers in `src-tauri/src/bot/music_handlers.rs`, and state music/cache operations in `src-tauri/src/state/`. Rust tests are stored in each module directory.

See [Output controls and refactoring](refactoring-and-output-controls.md) for feature locations, compatibility and validation boundaries.
