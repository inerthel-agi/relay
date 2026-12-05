# Relay: guide for coding agents

Relay is a Windows desktop app (Tauri 2) that relays Discord media and messages to local OBS Browser Sources and Windows widgets. It also runs live features: polls, sound reactions, a YouTube jukebox and Game Troll, which lets allowed Discord members send real input to the streamer's game. The Rust core is in `src-tauri/src/`. The control panel is static HTML, CSS and JavaScript in `gui/`. The output pages are in `overlay/`, `notifications/`, `stickers/`, `reactions/` and `outputs/`.

This file holds the working rules and the traps found while building 1.6.0. It does not repeat the other documents: read them for the details.

## Read first

1. [CONTRIBUTING.md](CONTRIBUTING.md): setup, checks, change scope and commit style.
2. [docs/architecture.md](docs/architecture.md): components, media path, trust boundaries, Game Troll and a source map by type of change.
3. [docs/moderation-design.md](docs/moderation-design.md) before touching moderation or privacy, and [docs/windows-smoke-tests.md](docs/windows-smoke-tests.md) for manual checks.
4. The latest handoff, `docs/v1.6.0-handoff.md`, section "8. State". It records what is done, what is open and what comes next. Update it before you end a session.

## Build, run and relaunch

- Development: `cargo tauri dev` from `src-tauri/`.
- Release binary without an installer: `cargo tauri build --no-bundle` from `src-tauri/`. It takes about 1 to 2 minutes and writes `src-tauri/target/release/relay.exe`.
- Relay runs as a single instance and Windows locks its executable. Stop it before a rebuild with `src-tauri/target/release/relay.exe --quit`.
- Start it again with `explorer.exe "<repo>\src-tauri\target\release\relay.exe"`. Explorer starts it apart from your shell or agent host, so closing them does not stop Relay.
- `CHANGELOG.md` is built into the app (`include_str!`). The in-app Changelog page changes only after a rebuild.
- A build or a passing test does not prove that the interface works. Check a UI change in the real app.

## Checks

Run them from the repository root, as written in CONTRIBUTING.md:

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
node --test "gui-tests/*.test.cjs" "overlay/*.test.cjs" "notifications/*.test.cjs" "stickers/*.test.cjs" "reactions/*.test.cjs"
```

- Always include `reactions/*.test.cjs`, which is easy to forget.
- Baseline at commit `171f329`: `cargo test` gives 793 passed and 5 ignored, and Node gives 409 passed.
- Panel tests read slices of `gui/panel.js` between function names and markers, such as `// Page modules` and `function formSaveState` to `function setCredentials` (see `gui-tests/panel-save-state.test.cjs`). If you move or rename code, or add top-level code inside a slice, the tests can fail with "X is not defined". Put new top-level code outside the slices, or add a stub to the test fixture.
- For a security fix, add a regression test. Make sure it fails without the fix and passes with it.

## Conventions

- Write code, comments, docs and commit messages in English.
- Use Conventional Commits, such as `fix(troll): ...`. Do not add attribution lines.
- GitHub: `inerthel-agi/relay`, public, remote `origin`, branch `main`. Push only when the owner asks, and never force-push `main`.
- Make the smallest correct change and reuse existing helpers and patterns.
- Do not add a dependency or change `Cargo.lock` without the owner's approval.
- Keep each file's line endings: some files use CRLF and others LF. For multi-line edits, read the file and write it back with the same endings.
- Every panel text key lives in all 13 locale files in `gui/locales/*.mjs` (de, en, es, fr, id, it, ja, ko, pl, pt, ru, tr, zh). Add new keys to all of them.
- The app version appears in `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `let currentAppVersion` in `gui/panel.js` and twice as `data-app-version` in `gui/panel.html`. The installer names in `README.md` and `Cargo.lock` change with it.
- Changelog:
  - Keep `## [Unreleased]` at the top, then the versions, newest first.
  - Every `###` heading must be `### English`, followed by `####` groups (Added, Changed, Fixed, Security, ...).
  - The first released section must match the app version, unless `Unreleased` contains `Target version: X.Y.Z.`.
  - The in-app renderer (`gui/changelog-markdown.mjs`) shows neither links nor nested lists. Use backticks for names and paths.
- `.impeccable/hook.cache.json` files are tool caches that hold local paths. They are ignored. Never commit them.

## Security rules to keep

The 1.6.0 security review (`docs/v1.6.0-handoff.md`, section 8) checked these rules. Keep them in every change.

- **Discord is untrusted.** Every action a member can start must check, on the server side:
  - the allowed channel, and for the Relay channel also its server (`channel_in_guild`);
  - the allowed roles;
  - the ignored members in `moderation.blocked_user_ids`;
  - Panic (`outputs_paused`);
  - the notification and word filters for any text shown on stream.

  These actions are messages, polls and their votes, `/relay reaction`, `/relay troll` and featured messages. Button `custom_id` values and autocomplete values are hints only, so check them again.
- **Local server.** It listens on `127.0.0.1` only. Media and the WebSocket need the output secret. Never log, print or publish Browser Source URLs, tokens or secrets.
- **Window permissions** (`src-tauri/capabilities/`). Only `main` and `tray-panel` have the full app commands. The other windows get only what they need. Do not widen these permissions. Adding a host to the CSP is a security change.
- **Pages.** Show untrusted text with `textContent`, never with `innerHTML`.
- **Logs.** `relay.log` and the moderation logs never contain message text, API keys or private strings. YouTube network errors are replaced with generic messages.
- **Game Troll.**
  - The effects never press Enter or the Windows key, and never send key combinations.
  - The roulette never closes a window trolled through **Any full-screen game** (`general_game()` has an empty executable).
  - The exclusion lists in `src-tauri/src/game_troll/platform.rs` (`forbidden_name`, `forbidden_product`, `forbidden_class`) keep browsers, terminals, editors, note apps, messaging apps, Discord, OBS and Windows out. They work by name, so they are never complete. Extend them, never loosen the checks.
  - Process checks (`end_process`, integrity levels, foreground checks before and after each send) must stay in place.
- **Secrets.** `config.json`, `.env` and `relay.log` stay local and are ignored by git. Do not read or print them. To check a setting, look only at the fields you need and hide their values. Credentials live in Windows Credential Manager.

## Do not

- Do not run `scripts/build-signed-release.ps1`. It needs the updater key and its password, and only the maintainer runs it.
- Do not use real people's data, tokens or private Discord content in tests, screenshots or logs.
- Do not send Relay's credentials or private URLs to an outside service.
