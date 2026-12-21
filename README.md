# Relay

Relay is a Windows desktop application that relays Discord media and messages to OBS Browser Sources and local widgets. Streamers configure channels, playback and moderation from a local control panel.

## Requirements

- Windows 10 or 11 with Microsoft Edge WebView2 Runtime.
- A Discord bot with Message Content Intent enabled and access to the selected channels.
- OBS Studio on the same computer for Browser Sources. Automatic setup uses obs-websocket 5 (OBS 28 or later).
- OBS Studio 31 or later to show Browser Sources as designed (Chromium 127 or later). With OBS 28 to 30 (Chromium 103), outputs work, but some theme borders, tints and the server tag background are missing, and cards appear without their entry animation.
- For source builds: Rust, Tauri CLI 2 and the Windows build tools described in [CONTRIBUTING.md](CONTRIBUTING.md).

## Install

Download the installer or portable executable from [Releases](https://github.com/inerthel-agi/relay/releases/latest).

Run the downloaded installer:

```powershell
.\Relay_1.6.2_x64-setup.exe
```

Or run `Relay_1.6.2_x64-portable.exe` directly.

To build from source with the prerequisites installed:

```powershell
git clone https://github.com/inerthel-agi/relay.git
cd relay/src-tauri
cargo tauri build --no-bundle
```

The executable is written to `src-tauri/target/release/relay.exe`.

## Usage

1. Open Relay and enter the bot credentials on the Discord page.
2. Invite the bot and select the Relay channel. Its text messages become notifications; its images, GIFs, videos, audio and stickers go to OBS. Music uses a separate optional channel.
3. On OBS & widgets, add the sources to OBS or copy their URLs into Browser Sources.
4. Keep Relay running and post media in the selected channel.

On **Live**, enable a poll and enter a question and two to four answers. Members vote in the Relay channel. Relay Visual shows the anonymous totals. **Settings → Outputs → On-screen cards** controls the optional **Up next** queue indicator and separate height limits for OBS notification cards and the Windows notification widget. Both limits default to zero, which keeps the current layout.

Under **Features → Game Troll**, choose permitted game executables, Discord roles and channels, then configure the effects and bindings. Arm it on **Live** for each session. Authorized members can request an effect with `/relay troll` while an allowed game is in front. Game Troll and its roulette option start off.

The Panic button disarms Game Troll, clears outputs and pauses new playback. Resume restores playback admission. To let the current item finish and keep incoming posts for later, use **Pause incoming posts** on Live.

Relay writes errors and crashes to `relay.log` in `%APPDATA%\eu.inerthel.relay`. The file holds 1 MB, and the previous one is kept as `relay.log.1`. To open the folder, go to Help, Still stuck?, then Open log folder. The log never contains tokens, message text or user names.

See the [user guide](USAGE.md) for moderation, widgets, reactions and YouTube setup, and the [changelog](CHANGELOG.md) for release changes.

## Configuration

Edit settings in Relay. Configuration is stored in the application configuration directory; credentials use Windows Credential Manager.

| Setting | Type | Default | Effect |
|---|---|---|---|
| Local port | Integer | `4590` | HTTP and WebSocket server port; loopback only |
| Extra Relay, music and trap channels | Channel lists | Empty | Up to 10 more channels per feature, usually in other servers of the same bot, handled like the main channel of that feature (expand its extra-channel settings) |
| Image / GIF / sticker / message duration | Seconds | `8` | Display time for each output type |
| Media volume | Percentage | `50` | Audio and video playback volume |
| Design | One of 15 designs | Graphite | Look of the panel, the tray and the OBS cards. Midnight and Ember stay dark. The others, including Afterglow (pink and peach sunset on a violet night, or on warm cream in light mode), follow the light or dark appearance |
| Time format | 24-hour or 12-hour | 24-hour | Format of the time a message was sent, shown on media cards and notifications |
| Trap action | Kick, Ban or Timeout | Kick | Sanction for a member who posts in the compromised-account trap channel. Relay posts a warning in that channel, in the interface language |
| Manual moderation | Boolean | Off | Holds selected media for approval |
| Voice check | Boolean | Off | Transcribes voice messages, audio files and video sound on this PC, then checks the text for personal data and filter words before they play |
| Reactions | Boolean | Off | Enables configured sounds and visuals |

## Limitations

- Windows only. OBS must run on the same computer.
- Game Troll uses Windows `SendInput`. Run Relay and the game with standard user permissions. Letters and digits use physical US QWERTY positions. A focus change at delivery can send input to another window. Some online games prohibit automated input and may sanction the account. Automated checks use a simulated device and have never sent input to a real game.
- One bot runs per instance. Extra channels must be in servers where that bot was added. Cleanup, welcome messages, lock, AutoMod and `/relay` commands only apply to the main channels and the Relay channel's server.
- History is limited to 50 entries and is lost on exit.
- OCR is limited to available French and English Windows language packs. Animated images are scanned on three frames spread over the animation (FFmpeg needed), so text shown only on other frames can be missed; without FFmpeg, or when the frames cannot be read, they require review. GIFs from Tenor, Giphy and Klipy are scanned on their first frame. Videos are not fully frame-scanned.
- The voice check needs FFmpeg 8 built with Whisper (for example `winget install Gyan.FFmpeg`; the essentials build lacks it) and a 60 MB model. It uses the graphics card when available, otherwise the processor. Sounds that take more than about two minutes to transcribe are held for review, except from server staff (see below).
- Server staff (the server owner and members with Administrator, Manage Server or Manage Messages) and the trusted roles and members normally bypass manual review. The optional sexual-content image check can hold or block their media. Personal data that reaches the block threshold still blocks it.
- The trap channel never sanctions the server owner or administrators: it only deletes their message. Relay recognizes them from the bot's cache, so until the bot has loaded the server, it attempts the sanction. Its warning needs Send Messages in the channel. Removing a trap channel leaves the warning there.
- Short OBS pages open without authentication and include the output secret in their HTML. Other programs on the same PC can read it. Relay talks to whatever program listens on the OBS WebSocket port. OBS pages use `localhost` because YouTube refuses `127.0.0.1`, while Relay listens on `127.0.0.1` only. Both limits matter only if a hostile program already runs on the PC.
- YouTube export may download external helpers. These use provider checksums; Relay installers use a separate pinned update signature.

See [SECURITY.md](SECURITY.md) for private vulnerability reporting and [docs/architecture.md](docs/architecture.md) for implementation details.

## License

[MIT with the No Claude condition](LICENSE).
