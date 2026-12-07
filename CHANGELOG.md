# Changelog

All notable user-facing changes to Relay are documented in this file.

This changelog is maintained in English. Interface translations are maintained in the application.

## Versioning policy

- A major Relay update increments the middle number: `1.0.0` → `1.1.0`.
- A minor update, bug fix, or simple addition increments the patch number: `1.0.0` → `1.0.1`.
- The updater also accepts lettered corrective tags with a lowercase suffix after the patch number, such as `v1.3.6g`.
- Changes remain under `Unreleased` until the matching GitHub release is published.

## [Unreleased]

## [1.6.1] - 2026-12-06

### English

#### Fixed

- **Game Troll arming.** When Game Troll cannot be armed, the Arm button now looks disabled and Live says what is missing: an allowed channel and role, an enabled effect that works in one of your games, or the end of Panic. Disabled buttons now look disabled everywhere in the panel.
- **YouTube daily quota.** The quota typed on the Music page is now saved. Before, the panel said Saved and the field went back to 10,000.
- **Reaction access.** Removing an allowed channel or role for reactions is now saved.
- **Emptied number fields.** Emptying a number field on the Music, Reactions or Game Troll page keeps the last valid value. Before, Music and Reactions saved 0, and Game Troll could stop saving the whole page.
- **Game Troll page.** A field left invalid inside a hidden block no longer stops the page from saving, and a change made just before the panel is hidden is saved at once.
- **Welcome and poll messages.** `/relay clear` now keeps the welcome messages of its channel and the message of a running poll. The 24-hour cleanup also keeps a running poll.
- **Settings file.** `config.json` now records the Relay version that wrote it. When a newer Relay wrote the file, this version copies it to `config.v<version>.json` before saving and shows an alert. When one setting is invalid, Relay resets that setting only, keeps a copy of the file and shows an alert. Before, it fell back to the default settings.
- **Start after an update.** Relay now starts even when it cannot save the migrated settings file.
- **Size and position.** An answer to an earlier save no longer puts a slider back while you keep moving it.
- **Moderation presets.** A preset, an AI proposal or Undo is no longer partly overwritten by unsaved changes on the Moderation page. Extra channels changed on the Discord page are no longer lost when the settings reload before they are saved.
- **Widget position.** Relay no longer saves the position of a minimized widget. Before, the widget could reopen off every screen.
- **Game Troll cooldowns.** An unreadable cooldown file is now reported in `relay.log`, and the file is written to disk before it replaces the previous one.
- **Notifications after a pin.** Notification cards no longer stop for good when a pinned message arrives while a card waits for its turn.
- **Media after Clear or Panic.** A media that was waiting for its turn when the screen was cleared no longer keeps the place, so the next media plays.
- **Live queue.** A waiting reaction or featured message whose start fails or takes more than 20 seconds is dropped and the queue goes on. Before, the whole stage could stop until Relay restarted. After a pause, one item whose check is slow no longer keeps the others waiting.
- **Panic and reactions.** Saving the Reactions page no longer makes Panic, Skip and `/relay reaction` wait for Discord.
- **Music during Panic.** A track requested at the moment Panic starts is refused. Before, it could leave a false "Now playing" card.
- **OBS scenes.** Each OBS command now has one 5-second limit, so a busy or silent OBS can no longer hang the scene commands.
- **Media checks.** Counting the frames of a long video no longer stalls until the 30-second limit, which sent the media to review. A helper program (`ffmpeg`, `deno`, `node`) that does not answer in 10 seconds is now stopped.
- **Combined OBS sources after a port change.** The combined sources now move as a whole to the new port. Before, they went blank until the source was refreshed.
- **Polls and the system clock.** A change of the Windows clock during a poll no longer closes the votes early or keeps the finished poll on screen.
- **Review list.** Held videos and MP4 or WebM GIFs now show their thumbnail in the review list. A held text now appears there without opening the Moderation page first.
- **Notification sound.** Media volume 0 now mutes the notification sound. Before, it played at 50 %. Skip, Clear and Panic now stop the sound.
- **Looped tracks in the queue.** Remove, Move up and Move down now work on a looped track that waits in the queue again. Removing a track now refreshes the queue cards.
- **YouTube quota.** Pasted YouTube links now count against the daily quota, so searches stop before Google refuses them. `C++`, `C#` and `C` no longer share one cached search.
- **Game Troll cooldown.** An effect that stops after it began, for example when the game leaves the foreground, now starts the member's cooldown. Panic and disarm still start none.
- **Media limits.** Each GIF link in a message now counts toward the per-member maximum. A post that is not shown, during Panic or refused by moderation, no longer uses the member's delay.
- **`/relay lock`.** Unlock now works when a saved role was deleted. Two locks sent at the same time no longer save the locked state as the original.
- **Custom commands.** Custom `/relay` commands now answer Discord at once and then send their result, so they no longer miss Discord's 3-second limit.
- **AI providers.** A spend limit or a refused key now stops only the provider concerned. Before, a success from the other provider cleared it.
- **Live preset.** Clearing the live preset now turns the live indicator off. `relay.log` records the preset only when it really changes the settings.
- **Audio card.** The audio card now stays on screen when it appears. On `/youtube` it uses the size and the anchor of the YouTube page settings.
- **Soft pause.** When the soft-pause buffer is full, `relay.log` now records each dropped media, without its text.
- **Game Troll and the mouse.** Holding the left or right mouse button no longer makes effects that press Shift, Ctrl or Alt refuse. Any other held key or button still refuses them.
- **YouTube searches.** A search that fails because of the network or Google now gives back its place in the daily and hourly limits.
- **YouTube downloads.** A download now stops as soon as a file passes 4 GiB. Before, yt-dlp could write past the limit when YouTube did not announce the size.
- **Memory during a flood.** Relay now keeps at most 2,000 message verdicts and 2,000 warnings in memory. Before, a flood of messages within 10 minutes could grow them without limit.
- **Voice check after a crash.** A transcript that a crash left in the Whisper folder is removed when Relay starts.
- **Failed saves.** A failed save of the settings or of a custom notification sound no longer leaves a temporary file behind.
- **Media limits and slow queues.** A slow queue read no longer makes the media posts of other members wait.

#### Security

- **Name filter.** The name filter now also covers GIFs that Discord embeds after the message arrives, the name of the member who requested a song and the Discord server tag. A filtered name shows as Anonymous and a filtered tag is hidden.
- **Ignored members and Panic.** Ignored members can no longer use the music buttons, the clip window or **Show on stream**, and their messages cannot be shown with it. Music buttons answer only in a music channel. A music message sent during Panic no longer searches YouTube.
- **Edited messages.** A GIF link added by an edit is now checked with the media rules: cooldown, duplicates and raid limit. A GIF link counts for **Block duplicates** as soon as the message arrives. A message blocked by a later scan stays blocked for its later updates.
- **Roles on updated messages.** When Discord updates a message, Relay now keeps its server and looks up its member, so exempt and staff roles still apply and the timeout escalation still runs.
- **Word filter.** Combining marks, Braille blanks and Greek or Cyrillic look-alike letters no longer hide a filtered word. An allowlist entry now matches whole words only, so a short entry no longer hides a longer word that contains it.
- **Music titles.** The music title filter now applies to every requester, including members with an exempt role.
- **Logs.** A page error that quotes a Browser Source URL is written to `relay.log` without its secret.
- **Game Troll.** The input layer can no longer encode Alt+F4 or any other key combination.
- **Show on stream from other channels.** **Show on stream** now works only on a message from the Relay channel or an extra Relay channel. Before, it worked on a message from any channel of the server.
- **Custom commands.** Ignored members can no longer run or confirm custom `/relay` commands. They get the usual refusal.
- **Media limit race.** A post that reaches the screen queue while another post of the same member is checked now still counts toward the per-member maximum. Before, the second post could pass the maximum.

## [1.6.0] - 2026-12-05

### English

#### Added

- **Private media review.** On Live, open a separate window to see the next held item. Hover to reveal its blurred preview. Approve with Ctrl+Alt+A or reject with Ctrl+Alt+R. Both shortcuts are editable. Check the window's capture privacy in your OBS setup.
- **Pause incoming posts** lets the current item finish. Filters still run on arrival. Relay holds up to 50 new items, drops further arrivals while full and plays the held items in arrival order on resume. Closing the panel keeps the pause active. Panic clears the buffer. Pause has no default shortcut because Ctrl+Alt+P is already Panic.
- **Media limits per member** can set a minimum delay between posts and a maximum number of waiting media. Both limits start off. Staff and trusted members are exempt. An extra post gets only an hourglass reaction.
- **Show on stream** is an optional Discord message action for the server owner and authorized moderators or roles. It shows approved text as a larger card for 20 seconds by default. A new selection replaces the last one, including during soft pause. Skip removes a featured card before it skips a reaction, music or media.
- **Up next** can show the number of approved media and stickers waiting on OBS, with up to three upcoming senders' avatars. Hiding authors hides the avatars. The item already playing and items awaiting review are excluded.
- **Live polls** accept a question and two to four answers from Live or from `/relay poll`, which any server member can use except blocked members. The notification filters check the question and answers before Relay posts voting buttons in the Relay channel; staff and trusted members skip the AI watch's member checks, as for their messages. Members can change their vote. OBS shows anonymous totals and keeps the final result for ten seconds. Your own notification window shows the poll too: a message card takes its place while it shows, then the poll comes back. The result remains in Discord. Soft pause prevents new polls. Panic ends an active poll.
- **Game Troll** lets members with an allowed role use `/relay troll` in an allowed channel while a game selected by the owner is in the foreground. It starts off and must be armed on Live each session. Choose movement, weapon keys, mouse turns, shake or scrolling, or screen effects: ink, emoji rain, a fake alert or a black screen. Each game has its own bindings, and known games start with standard keys and mouse distances. Every effect lasts up to 30 seconds (the black screen at least 5), and Jump keeps jumping for its whole duration, twice a second. You can require OBS to be live and set cooldowns. OBS can show who triggered an effect, and Relay logs the requester's Discord ID and the outcome locally. The Game Troll page saves itself a moment after each change. Enabling polls or Game Troll requires a free Discord command slot and a name that does not conflict with an existing custom command.
- **`/relay troll` follows the game you play.** Discord suggests only the effects that work in the allowed game in front, using its saved keys and mouse distances, plus screen effects, shake, mouse wheel and roulette. With no allowed game in front, it suggests every effect one of your games can run. Typing filters the list, and sending a suggested name typed in full also works.
- **Game Troll on Relay Visual.** An OBS game capture does not show Relay's window over the game, so Relay Visual repeats the screen effects (ink, emoji rain, black screen, fake alert and the close countdown) for viewers. The copy ends with the effect or on Panic, and sits under the notifications, media and stickers that arrive meanwhile, so viewers see both. Keep Relay Visual above the game in the OBS scene. Alt-tabbing out of the game does not stop a running screen effect: it keeps its full duration on OBS and stays behind your other window until you return. The close countdown still stops if the game leaves the foreground.
- The **emoji rain** can use **Discord** emojis: pick up to 50 from your server, or paste `<:name:id>` codes from any server. With none picked, all your server's emojis rain, on screen and on Relay Visual.
- **Mouse effects** move the camera smoothly over a fraction of a second, so games do not cut a turn short. Distances go up to 12,500; the turn distance is a U-turn (half a turn), and spin repeats it every half second. In a game that holds the cursor inside its window, as GTA V does, a turn, look or shake keeps going when the cursor reaches the window edge; GTA V needs about 7,200 for a U-turn, its standard value. In a game that recentres a free cursor, such as Minecraft, Relay checks again from where the cursor is, for up to 50 ms, before the effect and before each step it sends. Look, U-turn, spin and shake also run while you hold Shift, Ctrl or Alt (sprinting or crouching); key effects and the mouse wheel wait until those keys are released.
- **Game Troll cooldowns in minutes, hours or days.** Every cooldown on the Game Troll page (global, per member, roulette and per effect) has a unit, seconds to days, up to 365 days, so you can limit how often a member trolls you. Running cooldowns survive a Relay restart.
- **Stay armed** (Game Troll page, off by default) arms Game Troll when Relay starts and keeps it armed when you save its settings. Panic still disarms it until you arm it again or restart Relay, and turning Game Troll off disarms it.
- **Any full-screen game** (Game Troll page, off by default) also trolls a full-screen game that is not in your list, such as Minecraft, with standard keys (W A S D, Space, Escape, 1 to 3) and starting mouse distances. This includes custom launchers and clients built on Chromium or Java, or without a product name, as long as they cover the whole screen. Browsers, Discord, OBS, Windows itself, code editors, note apps and messaging apps stay excluded by name.
- **`relay.exe --quit`** closes the running Relay cleanly, like **Quit** in its tray menu. Closing the window only hides Relay in the tray.

#### Changed

- The panel has five destinations: Home, Live, Features, Protection and Settings. Home shows the next setup step and active alerts. Feature cards show what is on, off or still needs setup. Advanced settings expand in place, replacing the Simple/Advanced switch. Settings search opens the matching control. Media history is under Features → Media.
- A text notification can appear as soon as its word, personal-data and AI checks pass, while Relay is still checking the attachments. Text configured as a media caption stays with the first media on that output. Held or rejected text stays off screen.
- Relay sets the end time when it sends a timed image, GIF or sticker, or audio or video with a configured time limit. Opening or reconnecting an output does not restart the item's full display time. Audio and video without a time limit still play to the end. Waiting for a processing slot no longer uses up a queued item's preparation time. The 20-second wait before other ready media can pass it and the five-minute abandonment timer now start when processing begins.
- The panel opens before Relay finishes loading, and Discord connects alongside widget restoration. The panel loads the selected language with English fallback. Language changes still apply immediately in the panel, tray and review window.
- **Settings → Outputs → On-screen cards** has separate height limits for OBS notification cards and the Windows notification widget. Zero keeps the existing layout. A positive OBS limit can clip long text. The widget can resize to its content up to its limit, then return to its saved height.
- **Stickers and small images show at once.** A Discord sticker or a still image up to 512×512 px no longer waits behind a long video or song: it shows straight away on Relay Visual, beside the media playing, for the sticker duration (8 s by default). The **Windows media widget** now shows them too: over the whole widget when nothing plays, or in its top-left corner over a media. Larger images, GIFs and a small image that carries the message text still wait their turn as media.
- The **Windows media widget's anchor** now also moves its window to that corner of your screen, like the notifications, instead of leaving it where it was dragged. "Current placement" keeps it where you dragged it. New setups and **Reset** start in the top right corner; a saved anchor is kept.
- **Output presets** (Outputs page, in each output's card, including the notification outputs) now list Relay presets: the seven placements (corners, top and bottom centre, centre) and a smaller or larger size. They move or resize the output and keep its width, height and crop. Your own presets show below them.
- **More YouTube searches a day.** The Music page has a new **Daily quota** field for your Google Cloud project's quota (10,000 units by default, Google's free amount). Relay keeps a tenth of it for pasted links, which cost 1 unit each, and uses the rest for searches, which cost 101: 89 searches a day by default (was 60), and more if Google grants your project more quota. A search is now remembered for 24 hours (was 6), and the same words typed with other capitals or punctuation reuse it at no cost. Each member can search 10 times an hour (was 8), and a search compares 50 results (was 40) for the same cost. When the day's searches are used up, the bot tells members to paste a YouTube link instead: links keep working. The quota section of `docs/youtube-api-setup.md` explains how to ask Google for more.
- **`relay.log` explains slow media.** Each "Discord media to first display" line gives the media type, its place on screen, and the time spent reaching Relay, waiting for a download slot, downloading and checking, waiting for its place on screen (and behind what: music, media or an earlier message), and loading in the OBS page. It never includes message text, file names or links. A refused Game Troll effect logs the precise reason, such as a key held down by the streamer.

#### Fixed

- **Nude or sexual GIFs and images no longer pass the AI image check.** When OpenAI's free filter flags nudity or sexual content, the paid model can no longer clear it: the media waits for review at least, and is blocked when either check is sure. The paid model is now told that implied or partly covered nudity, sexualized poses and slurs written in the image (captions included) are clear problems on a public stream, whatever the cosplay, art or meme context. An answer that calls an image a clear problem without naming a category now holds it instead of showing it.
- **Text notifications in the Windows widget are readable again.** With an anchor other than "Current layout", the vertical margin took 32 px of a 90 px widget window, and a long message shrank to about 8 px to fit what was left. The widget now ignores the vertical margin (its window is placed by hand), so the same message shows at about 12 px; a taller widget shows it larger.
- Text notifications show the whole message instead of three lines ending in "…": OBS cards grow with the text, and the Windows widget shrinks it to fit its window. "Message character limit" still shortens long messages when set.
- When 24-hour cleanup is enabled, the first pass runs 30 seconds after Discord connects and repeats every five minutes while connected. Pin messages in Discord to keep them. Previously configured welcome messages remain protected even when unpinned. A missing welcome message, a message already deleted or a refused deletion no longer blocks the rest of the sweep. Protection shows the last result, the next pass and **Clean now**.
- A Discord disconnect now shows as reconnecting. The panel lists failures separately, so a recovered feature clears its own alert. After an unclean exit, the warning can be dismissed for the session. `relay.log` records startup to window and bot connection, Discord media to first display, and cleanup durations. Saving unchanged settings avoids a repeat write and refresh.
- Relay refreshes its own OBS browser sources on startup when it can reach OBS. An unresponsive page is disconnected after 90 seconds of unanswered heartbeat checks. Automatic live-status checks no longer overlap when OBS is slow.
- A stalled local image decoder or text scan can now be stopped in its own process. FFmpeg frame extraction keeps its processing slot until it exits. Discord music buttons and custom clip submissions acknowledge the interaction before starting work, avoiding a spurious failure while a track is being prepared.
- A widget on a disconnected monitor returns to the primary display. Widgets on connected monitors keep their position, and older saved notification-widget sizes are respected at startup.
- Discord showed "This command is outdated" on `/relay` after each Relay start or settings save, because Relay registered the commands again every time. It now registers them only when they change.
- Under a narrow media, such as a phone screenshot, the sender's name was cut to a few letters. The card under it is now at least wide enough for the name, and a long name wraps instead of being cut.
- The **Presets** list on the Outputs page was empty until you saved a preset, and opened as a thin empty box.
- Interface spacing: cards no longer touch on the Outputs, Discord and Live pages, the live preview header matches the other sections, and the **Media history** icon lines up with its text. On the **Reactions** page, the switches line up with the fields beside them, each sound's row spans its card, and the notes no longer touch the settings below. On the **Protection** page, **Trusted roles**, **Trusted members** and **Ignored members** are separated like the settings above them. The hints under fields read at the size of the field text instead of a smaller one, and the **Help**, **About** and **Changelog** pages line up with their titles at any window width. The reactions' note about OBS now points to **Outputs → OBS Browser Sources**, where the link is, and three English headings (**Default commands**, **Custom commands**, **Windows notification widget**) use sentence case like the others.

#### Security

- Protection can optionally apply the AI sexual-content check to media from staff and trusted members too. It requires the image check and its sexual-content category to be enabled. Such media can be held or blocked. The image-check settings also indicate when the word filter is off for media. A separate opt-in local trace records the time, accepted decision and available scores for 24 hours, without images or member identities. The panel shows the latest 100. Turning recording off hides the history and lets existing entries expire.
- Game Troll sends real keyboard and relative mouse input through Windows `SendInput`. Both Relay and the game must run with standard user permissions. Letters and digits use physical US QWERTY positions. Some online games forbid automated input and may sanction the account. The owner decides separately for each game. Automated checks have never exercised this input in a real game.
- Relay checks focus immediately before and after sending. Input can still reach another window if focus changes at the instant of delivery. On detected focus loss it cancels without charging a cooldown and tries to release the keys it pressed. Panic disarms Game Troll, and so does a settings change unless **Stay armed** is on. After a forced exit, a stuck key may need to be pressed and released manually.
- `/relay troll` suggestions show only to members allowed to troll in that channel.
- **Any full-screen game** no longer sends keys to Cursor, Windsurf, Zed, Sublime Text, Notepad++, Obsidian, Notion, Telegram, WhatsApp or Signal when one of them fills the screen.
- Ignored members can no longer vote in polls or trigger reactions with `/relay reaction`. Their vote is refused and the tally on stream stays unchanged.
- Only optional roulette can close the game, after a full five-second visible countdown that Panic can cancel. It ends the game like Task Manager's **End task**, so a quit confirmation cannot keep it open, and unsaved progress is lost. Keys held while playing do not cancel the countdown. Roulette never closes a game trolled only through **Any full-screen game**. The base chance is configurable from 0% to 10%. In the preceding ten minutes, each spin by the same member doubles their roulette cooldown and each spin by anyone halves the close chance.

#### Release and documentation

- The README and user guide cover Game Troll permissions and risks, starting and voting in a poll, the OBS queue indicator and notification height limits. Optional panel warnings identify a former messages channel or an OBS source still using an older Relay address.

## [1.5.8] - 2026-12-02

### English

#### Fixed

- Reopening the control panel from the tray, a few seconds after closing it, no longer freezes Relay: the panel stayed blank, the tray stayed on "Checking" and "Quit Relay" did nothing until Relay was ended from the Task Manager. This is the freeze 1.5.7 meant to fix.

## [1.5.7] - 2026-12-02

### English

#### Fixed

- The tray and the control panel could stay on "Checking" for good after Relay connected to Discord: reading the status at the same moment as the Discord channel list refresh blocked both. Relay now reads them one at a time.

## [1.5.6] - 2026-12-02

### English

#### Changed

- Images, GIFs and videos now show their sender in a card glued under the media, at its width, as Discord shows a message: the profile picture, the name, the server tag and the time sent, then the message. The image is no longer covered, and nothing floats beside it. Audio files and voice messages show the same name, server tag and time inside their card. Under a narrow media, the server tag and time move to the next line instead of cutting the name.
- When "Show media message" is on for OBS or the widget, the text of a message with an image, a video or an audio file goes on its media card instead of a separate notification. With the option off, the text stays a notification as before.
- The media message shows under the first media of a Discord message only, no longer under each of its images, videos or GIFs.

#### Added

- Media → Display → Time on media and notifications: show the time a message was sent in 24-hour (14:30, the default) or 12-hour (2:30 PM) format, on media cards and on text notifications.
- Relay now posts a warning in each compromised-account trap channel, in the interface language: writing there gets the author kicked, banned or timed out, following the chosen action. It updates the same message when the action or the language changes, and needs Send Messages in that channel. The Discord permission check now asks for it.
- Settings → Design → Afterglow: a violet night under a pink and peach sunset, or warm cream in light mode. The sunset gradient marks the main button, the open page and the line under the top bar; OBS cards draw the name on it. Pick the pink accent color to match it.
- The server owner and administrators are never sanctioned by the trap channel: their message is only removed, like the roles the trap ignores.
- Relay now keeps a log file, `relay.log` in its settings folder, with errors, crashes and errors of the OBS pages. Help → Still stuck? → Open log folder opens it; the last logged error is shown there and added to the copied diagnostic. The log never contains tokens, message text or user names.

#### Fixed

- A frozen OBS page that keeps its connection open no longer blocks the other OBS output: Relay gives up sending to it after 5 seconds and frees its place.
- When the local server restarts on the same port and Windows still holds the port for a moment, Relay tries again a few times instead of staying offline.
- Two Discord connections can no longer start at once (Relay starting while Connect is clicked), which relayed every message twice.
- A damaged settings file no longer stops Relay from starting: it is kept aside as `config.broken-<time>.json`, and the last saved copy, or the default settings, are used instead. A damaged settings file from an old version is skipped too.
- A slow Discord reply to an edited message can no longer hold up the other media.
- A YouTube track whose player never starts no longer holds images and stickers for the whole length of the track: the page gives up after 20 seconds.
- `/relay clear` no longer stops when a message was deleted by someone else during the purge; when it stops for another reason, it says how many messages it deleted.
- A media item that a failed check never finished no longer holds the rest of its Discord message forever: it is dropped after 5 minutes.
- Music no longer stops a few seconds after the outputs are resumed from a long pause: paused time does not count as playing time.
- FFmpeg is stopped when Relay can no longer watch it, and the voice check status no longer waits forever on a broken FFmpeg.
- OBS pages waiting for Relay on a new port try less and less often (up to every 10 seconds) instead of every second.
- Cover art kept for audio cards is capped at 50 MB.
- An error in one part of the local server or of the media widget no longer leaves every later OBS page connection, or the widget, broken until Relay restarts.
- A Discord request that never answers (deleting a blocked message, a timeout, a warning, a music card update) now gives up after 30 seconds instead of holding that action forever.
- `/relay clear`, `nuke`, `lock` and the other `/relay` commands no longer show "The application did not respond" when they take more than 3 seconds: Discord shows that Relay is working, then the result.
- Opening a large video of the media library in the Reactions preview no longer freezes every Relay window.
- Long music titles on Discord cards end with "…" when they are cut.
- When `/relay lock` fails half-way and the permissions cannot all be put back, Relay says so and asks to run `/relay lock` again, which restores them.
- When `/relay nuke` cannot delete the old channel, Relay says it now uses the new one and that the old one must be deleted by hand; if the setting cannot be saved, the new channel is removed again.
- During an OpenAI outage or with a refused key, the free image check no longer makes every image wait 10 seconds: images go to review at once until the provider is back. A provider that never answers now pauses AI checks like other failures.
- Word filters with many custom patterns no longer slow down every message: each pattern is prepared once.
- Videos from the media library are read from disk only for the part OBS asks for, instead of the whole file each time.
- The media library repairs what a crash left in its folder when Relay starts.
- After an update, the old installer no longer stays in the temporary folder; an unfinished voice model download is removed too. Clicking Install twice no longer starts two downloads.
- The moderation log in the panel is no longer rebuilt every 3 seconds when nothing changed, so a text selection in it stays.
- Discord mentions show the member's name (`@name`, or `@Anonymous` when it matches the word filter) instead of `<@123456789>`, on notifications and media captions. Custom emojis in a media caption show as `:name:`.

#### Release and documentation

- The README requires OBS 31 or later to show the outputs as designed, and lists what is missing with OBS 28 to 30. It also covers the log file, the design, the time format, the trap action and the trap channel limits.
- The user guide describes the sender card under media, the time format, the trap channel and its warning, the Afterglow design and its matching accent color, and two new troubleshooting entries: a missing trap warning, and the log file.
- The contributing guide explains how to build and verify a signed release.
- The website shows the 1.5.6 changes, with panel screenshots taken in 1.5.6, an Afterglow tab, and counts 15 designs.

## [1.5.5] - 2026-12-02

### English

#### Fixed

- The voice check transcribes audio files and video sound much faster: about 1 s instead of 4.5 s for a short clip, and 2 s instead of 30 s for a 4-minute song. It now uses the graphics card when available (a brief load of under 40 % on an RTX 5070 Ti) and otherwise at most four processor threads, so it slows down less while a game or the stream encoder runs. If the graphics card fails, the sound is transcribed again on the processor instead of waiting for review.
- Closing the control panel frees its memory a few seconds later, unless something typed in it is not saved yet; a Windows startup launch frees it too. Relay keeps running in the tray. Reopening rebuilds the panel on its last page, at the same place and size, in about a second, also when it was closed minimized or maximized.
- A large audio file on a slow connection keeps its title and artwork and is downloaded once: Relay waits up to 45 seconds for it, like a video, instead of 12.
- Relay deletes the 181 MB voice model left by earlier versions; the voice check uses the 60 MB one.
- The control panel opens on the last page you used again. It always opened on Overview, because showing the first page replaced the saved one before it was read.

## [1.5.4] - 2026-12-01

### English

#### Fixed

- Update cookie to 0.18.3 and url to 2.5.9 to address RUSTSEC-2026-0594 and RUSTSEC-2026-0592.
- The open Windows tray menu refreshes Discord, output and moderation status every 1.5 seconds. Older status responses no longer overwrite newer ones.
- After the control panel reconnects, late messages from the previous connection can no longer replace the current history or settings.
- Tab or moving focus away cancels capture of the Panic and Skip shortcuts. New shortcuts require a modifier unless they use F1–F24. Existing shortcuts are kept, and the panel identifies any that could not be registered at startup.
- Stickers in a former message channel now pass the same AI image check as stickers in the Relay channel.
- Withdrawing a multipart Discord message keeps its on-screen item in place until it finishes or is skipped.
- The tray popup identifies failed actions, including Panic, opening the control panel and quitting.
- Edits to moderation word packs, aliases and patterns survive a settings save that was already in progress.
- Bursts of moderation decisions now share background log writes. Normal exit waits for the last atomic replacement.
- When the cooldown table fills, Relay evicts the oldest entries and retains recent members’ cooldowns.
- Concurrent deliveries of the same message share one moderation decision. Relay recovers a poisoned moderation lock and removes cached names once their log entries expire.
- The notification character limit counts visible characters and custom emoji, including captions sent with stickers.
- If the YouTube player API takes more than ten seconds to load, the output reports a failed track and releases the stage for the next item.
- YouTube export checks each helper against its named checksum. FFmpeg uses the digest of the matching Gyan release archive and extracts correctly from paths containing typographic apostrophes.
- The moderation log records a missing GIF preview once the two-minute Discord edit window expires.
- Status updates keep Reject all disabled while its confirmation is open or the action is running.
- Discord music controls and cooldown notices also use Italian, Portuguese, Polish and Turkish. Daily YouTube quota messages follow all 13 interface languages.
- Closing a reaction page stops reconnection attempts. Sticker outputs discard a pending port move when the configuration returns to the current port.
- The Control room queue preserves keyboard focus across updates and moves it to the next available item after removal. Removal errors appear in the toast.
- Inline confirmations announce the question to screen readers. Escape cancels, and cancelling returns focus to the original button. The tray startup switch reports its checked state.
- Playback labels and unnamed Discord audio follow the output language. The panel translates recognized backend errors and retains details for unknown errors.
- The panel polls message and music data on their respective pages, keeps sidebar status current while visible, and resumes polling when the window returns.
- Arrow keys select accent presets, and leaving settings search closes its results.

#### Release and documentation

- The signed release script prints SHA-256 checksums for the installer, its detached signature and the portable executable.
- The README and security guide explain how other programs on the same PC can read the output secret from local OBS pages. The control panel uses a separate session token.
- Changelog links now cover versions 1.4.2 through 1.5.3, including entries for versions without a tag. The website identifies which version the screenshots show.

## [1.5.3] - 2026-11-11

### English

#### Security

- **One member can no longer use up the AI request limit.** The message check, the voice transcript check and the image check made for a Discord member now use at most a third of the hourly AI request limit per member (at least one request). Beyond it, that member's texts are shown as when the limit is reached, and their images wait for review as "could not be checked". Other members and requests asked from the panel are not affected.
- **YouTube searches are capped.** Each member can send 8 searches per rolling hour, and all members together 60 per rolling day (6,000 of YouTube's default 10,000 daily units). A search repeated within 6 hours and a pasted YouTube link do not count. The member is told how long to wait; the daily cap answers with the usual quota message. The counts restart with Relay.
- **FFmpeg reads members' media as local files only.** Every FFmpeg run on a member's media (frame check, HEVC conversion, voice check) now refuses network protocols, so a playlist or a reference inside the file cannot make FFmpeg fetch a URL.

#### Fixed

- **A media with a long description no longer stalls frame checks.** A GIF or video with many metadata tags blocked its frame check for 30 s while holding the only frame-check slot, so other members' GIFs and videos waited too.
- **An HEVC video no longer holds up other members' media.** While a member's HEVC video is converted for the outputs (up to two minutes), other messages' media are checked meanwhile instead of waiting for one of the two media check slots. The order on stage is unchanged.
- **Text notifications fit their Windows widget.** In a short widget window or with a large content size, the name and message spilled over the card's top and bottom edges. The text now shrinks until the card holds it; a taller widget keeps the chosen size.
- **GIFs no longer all go to manual review when the word filter skips media.** With the word filter limited to some outputs (media left out) and a word list, concept or link filter on, every GIF link or embed was held as "scan settings changed", and stickers of a former message channel too when its text was left out. They are checked once, with the right filter scope, again.
- **Expired GIF links are shown again.** A pasted `.gif` link that can no longer be downloaded (for example an old Discord CDN link) now falls back to the fresh URLs of the preview Discord attaches to the message, and waits for that preview when it is not there yet, instead of going straight to manual review. A GIF that no source could download still goes to review, never on stream unchecked.
- **Everyday messages are no longer taken for personal data.** The local privacy scan blocked or held ordinary chat: a number with "live", "chez" or "home" anywhere in the message ("3 personnes en live"), everyday words such as "place", "way" or "bd" read as a street ("il reste 1 place pour ce soir"), dates, times and amounts with ten digits ("11/11/2026 14h"), number pairs such as "Ping 12.5, 13.75" read as GPS coordinates, "en 100 ms" read as a licence plate, "Build 1.5.2.1" read as an IP address, "date" and "carte" next to a long number or a Discord link read as an identity document, and the tokens of Discord, Giphy and similar links read as a phone number. A home word now counts only just before the house number, a generic street word needs a capitalized name or a postcode and city, a phone number must be international or ten digits starting with 0, and number pairs with three decimals and no GPS word are reviewed instead of blocked.
- **A text found once is counted once.** A caption was scored with the message, again with the image scan and again at the last check, and a file name with and without its extension, so a single phone number could reach the block level and delete the message. Each finding now counts once per media; different findings still add up.
- **Lottie stickers are no longer always held.** Relay never draws them (outputs show the Relay logo), so they are now checked on their name and the message text and wait for review only when that check asks for it.
- **A doubt of OpenAI's free filter no longer holds an image the paid model cleared.** When the free filter flagged an image below its block score, the image waited for review even after your provider's paid model looked at it and found nothing harmful among the categories turned on. It is now shown. The paid model is also asked about graphic violence. A clear block by either check still blocks, a paid-model doubt still holds, and personal data the model lists still holds the image.
- **The AI image check works without an OpenAI key.** With Anthropic as the provider and no OpenAI key, every image was held as "could not be checked" while sexual content, violence or self-harm was turned on. Your Anthropic model now checks those categories too, with one paid request per image; the panel says so next to the OpenAI key.
- **Photos with camera details can be sent to the AI check.** A photo whose metadata only named the camera model or the date was kept on the PC as if it held a location, and waited for review. Only a GPS position, or metadata that names a person or a device (author, owner, serial numbers, comment), keeps it on the PC now. Any personal data read in the image still keeps it there.
- **A busy moment no longer holds images as unchecked.** An image check waited at most 12 s for one of the two request slots, so a GIF or video (three frames each) sent with other media could be held as "could not be checked". It now waits up to 36 s; a provider error or a reached request limit still holds it.
- **Unevenly timed animations are checked instead of held.** A GIF or video with three frames or more whose frames are unevenly timed (a long last frame, a low frame rate) gave no frames to check, so it went to review. Three frames are now picked by their number, spread over the media; one with fewer than three frames is still checked whole, and a sample that cannot be completed still goes to review.
- **Every item Relay drops leaves a line in the decision log.** A GIF link or embed blocked by the privacy scan after a message update was deleted without a log line, a warning or the repeated-block timeout; it now counts like any other block. Media removed from the review queue because you unticked its type or turned manual review off, media of a type left out of manual review, content discarded while outputs are paused (Panic) or because the pinned messages' queue is full, and held texts pushed out of a full review queue are now logged too, with a translated reason.
- **The media history lists only what reached the outputs.** Media discarded while outputs were paused appeared in the history, where it could be replayed or saved, although it was never shown.
- **The former message channel shows the same text as the Relay channel.** While you have not chosen between your two old channels, the former message channel showed typed commands such as `/relay status`, system messages and GIF links as text notifications. They are now left out, as in the Relay channel.
- **A link preview no longer makes a message a repeat.** With "Ignore repeated media" on, a member's second message with the same link inside the window was dropped as repeated media, text included, when Discord had already attached the link preview. Only GIF embeds count as media for this check now.
- **Bot errors clear once the action works again.** "Privacy deletion failed", "AI image deletion failed", "Automatic timeout failed" and the two music cleanup errors stayed in the bot status until the bot reconnected. The next success of the same action now clears them.
- **Messages keep their Discord order while media checks are busy.** A message with media that waited for one of the two media check slots let a later text-only message show first. Its places on stage are now reserved before it waits; a later text waits at most 20 s for it, as for any slow media.
- **A YouTube track that cannot play no longer freezes the jukebox and media.** When the YouTube player failed (embed refused, player not loaded, page closed without disconnecting), the track never ended: the queue and every media waited until a manual skip. A page whose player fails now tells Relay, which ends the track (next track or idle) once no other output can play it; and Relay ends any track whose end no output reported 30 s after its expected end, without repeating a looped track.
- **Moving a queued track works however long it waited.** Moving a track up or down in the music queue failed once it had waited more than 20 s.
- **A custom range sent during a pause keeps the selection.** Choosing a custom start and end while Relay was paused (Panic) answered "paused" but used up the selection, so it was "expired" after the pause. It now stays available, as with the Preview and Full buttons.
- **Clicking the tray icon closes the tray panel.** The click that took the focus from the open panel hid it and then opened it again.
- **The bot check no longer reports permissions it could not read as missing.** When Discord had not sent the server or the bot's member yet, every permission was listed as missing; the channel now says it could not be verified yet. A channel hidden from the bot is reported as a missing View Channel permission instead of "channel not found".
- **Stickers are centred again.** The sticker output kept room for both the sticker and the Relay logo shown for animated (Lottie) stickers, so a sticker appeared in the top half of the source and the logo in the bottom half. The one shown is now in the middle.
- **Text size applies to the media and audio cards.** Personalization › Text size changed only the text notifications: the name and caption under a media, the audio card's label, title and artist, and the YouTube Now playing card kept a fixed size. They now follow it, and the media leaves room for a larger caption.
- **A content scale below 100% no longer shrinks large media.** On a media output, a content scale under 100% made a big image or video smaller (about 82% of its size at 80%), while a scale above 100% left it unchanged. The media size now depends only on the canvas, the anchor, the margins and Maximum media size; the content scale sizes the name, caption and audio card.
- **A text card on the Windows widget fits again when a setting changes.** A card already on screen, such as a pinned message, kept its old fit when you changed the content scale, the text size, the style or the author display; it is now fitted again at once. At a very large content scale in a small widget, the text can shrink further so it stays inside the card.
- **Sticker-only text cards grow with the content scale.** A text card holding only a sticker was capped at 360 px, so at a large content scale its sticker was cut off.
- **A wrong Discord ID is never saved in a moderation list.** In trusted roles, trusted members, ignored members, roles the trap ignores and the filter's exempt roles, any run of 17 to 20 digits was taken from the text: two IDs pasted without a separator saved the first 20 digits, another account, and a mistyped ID vanished without a word. Each entry must now be a whole ID, or a mention of the right kind (`<@…>` for members, `<@&…>` for roles), separated by spaces, commas, semicolons or lines; otherwise the list is not saved and the panel names the entries to fix under the field. Going over the limit is reported instead of cutting the list.
- **Review queue errors show where you act.** A failed approve, reject, "Reject all", more actions or AI check in the Control room wrote its error on the Moderation page. It now shows in a notice on the current page, and the queue reloads so an item that no longer exists disappears.
- **The tray counts held texts.** The tray's "awaiting moderation" reminder counted held media only; held text messages now count too.
- **A filter word too short says why it is not saved.** A custom filter word with fewer than 3 letters left the filter "unsaved" with no reason. The panel now names it under the field; nothing is saved until it is fixed, as before.
- **The reaction display menus follow the language.** The places of the Reaction anchor menu and the "No visual" choice stayed in the previous language until a restart.
- **A date with an hour is no longer a phone number.** "01/11/2026 20h" (any date whose day starts with 0, with `/`, `-` or `.`) was read as a ten-digit phone number and held for review.
- **"I live 2 hours away" is no longer an address.** A home word followed by a number and an everyday word ("chez moi 3 potes") was read as a probable address. Without a street word, the word after the number must now be a capitalized name ("j'habite 12 Victor Hugo"); a street word ("12 rue …") still counts as before.
- **A GIF dropped for an unknown member age is logged.** With a minimum member age set, a GIF from a message update that Discord sent without the member's join date was dropped without a trace. It now leaves one line in the decision log per message.

#### Changed

- **Moderators and trusted roles never wait for manual review.** Messages from the server owner, from members with Administrator, Manage Server or Manage Messages, and from the trusted roles and members set in Moderation › Approve before showing are no longer held when a scan is incomplete or unavailable, a download fails, the scan settings changed, a sound cannot be checked, or the privacy scan only asks for a review: their images, GIFs, stickers, sounds and texts are shown directly. Personal data that reaches the block threshold still blocks their message.
- **Animated images are checked instead of always held.** A GIF or other animated image that does not come from Tenor, Giphy or Klipy is now scanned on three frames spread over the animation (FFmpeg needed). When they are clean, it is no longer held for review because only its first frame was read. Text shown only on other frames can be missed. Without FFmpeg, or when the frames cannot be read, it is held as before.
- **A doubt of the AI image check holds the image instead of deleting it.** Clearly harmful images are still blocked (and their message deleted when that option is on). When the paid model is unsure, or OpenAI's free filter flags an image with a score below 0.9, the image now waits for your approval in the review queue.
- **A word close to a filter word waits for review instead of being blocked.** A look-alike of a filter word (a swapped letter, repeated letters) no longer deletes the message: on its own it counts as a medium risk, held for your approval like other medium risks, at every protection level and whatever the weight of near matches. Filter words, their spaced or symbol variants and regular expressions still block.
- **The cooldown notice says what the delay counts.** The delay between two messages applies to texts and to media separately; the reply sent to the member now says "one text and one media every N s" instead of "one message".
- **Oversized or unrecognised images wait for review instead of being blocked.** An image over the scan limits (12 MiB, 256 frames or the decoded size cap) or in a format Relay does not recognise now goes to the review queue. It is still never decoded beyond those limits.
- **Clearing the decision log asks first.** "Clear log" now asks for a confirmation next to the button, and says so when clearing fails.
- **"Reject all" asks first.** Rejecting the whole review queue now asks for a confirmation next to the button.
- **Hiding the Windows media widget ends the media it shows.** Before, the image, video or sound on the widget started again from the beginning, with its sound, when you showed the widget later, without taking its turn on stage. Hiding it now ends that item, as a skip does, and frees its place on stage; media still waiting in the widget's queue play when it is shown again.

## [1.5.2] - 2026-11-05

### English

#### Added

- **Four new designs:** Titanium (bento panels), Aether (spatial glass with a floating sidebar), Orbital (sci-fi HUD) and Oled (absolute black, 1px laser edge). Each has a light and a dark variant for the panel, the tray and the OBS outputs (opaque edges, no blurred shadow).
- **Includes 1.5.1.** Version 1.5.1 was never published, so its changes below ship with this release.

#### Security

- **`/relay` bound to the Relay channel's server.** While no Relay channel was set, an administrator of any other server where the bot runs could use `/relay channel` to choose the stream's source, or run `/relay test`, `status`, `show` and `url`. These commands now ask to choose the Relay channel in the application first; once it is set, they only work from that channel's server.
- **Held text keeps its media off stream.** When a message's text is held for review or dropped (privacy scan, AI message check), its images, GIFs and stickers that were already checked no longer appear on their own.
- **Look-alike characters no longer hide personal data or filtered words.** The scanner and the word filter now read fullwidth and mathematical letters and digits, and digits of other scripts, as ordinary ones, and ignore invisible variation selectors, tag characters and Hangul filler letters. A phone or card number written as `０６ １２ …`, or a filtered word written in fullwidth letters or with invisible fillers, is caught again.

## [1.5.1] - 2026-10-31

### English

#### Added

- **Extra Relay channels.** In Advanced mode, the Discord page can add up to 10 more Relay channels, usually in other servers where the same bot was added. Their messages and media go to the same OBS sources and widgets, in arrival order, through the same filters, privacy scan, AI check, manual review and Panic. Cleanup, the welcome message, `/relay lock`, AutoMod and `/relay` commands stay on the main Relay channel and its server. The bot check lists each extra channel, and `/relay show` names them.
- **Extra music and trap channels.** The music requests and security trap groups take up to 10 extra channels each, in the same way. Requests from an extra music channel join the same queue with the same rules, and automatic music cleanup removes their requests and result lists there too; the welcome message and the channel cleanup button stay on the main music channel. An account that posts in an extra trap channel gets the trap action in that channel's server.
- **Voice check before a sound plays.** Moderation → Personal data protection can listen to Discord voice messages, audio files and the sound of videos before they reach the stream. The sound is transcribed on this PC by FFmpeg 8's Whisper filter, on the processor only and at low priority, so the graphics card stays free for the game and the encoder; the text then goes through the personal-data scan and the word filter, which can block the message. The voice never leaves the PC. With AI → Check messages before they appear on, the AI provider you chose (Anthropic or OpenAI) also reads the transcript of a member's sound, with the message limits and caps, and looks for personal data the local rules miss, such as a school or where someone will be; it can only hold the sound for review, and a failed request leaves the local decision alone. The 60 MB voice model (Whisper base, about 3 s for 28 s of sound on a recent processor) downloads from the panel and is checked against its SHA-256. A number dictated with pauses ("06, 12, 34, 56, 78") is still found. A sound that cannot be checked (FFmpeg without Whisper, no model, more than about two minutes of processing or several minutes of speech) waits for review. Off by default.
- **Built-in notification sounds.** Outputs → Messages now offers a Sound menu: Soft chime and Chat ping, both built into Relay, or My audio file. A Listen button plays the chosen sound. A chosen audio file is copied into Relay's folder, so moving or deleting the original no longer breaks the sound; Remove sound deletes that copy and goes back to Soft chime. A file chosen in an earlier version stays the sound.

#### Changed

- **Text and media at the same time.** A message card no longer holds back images, GIFs, videos, stickers or music, and they no longer hold it back: the card shows next to them. Each side keeps the Discord order, and the parts of one message still appear only once every part passed its checks. Skip hides both. When the card would cover a media, it moves just below it, or just above when there is no room below: inside the OBS Relay Visual source, and for the Windows widgets the Messages window moves off the Media window without changing its saved place. A media that fills the whole screen leaves no room, and the card stays.

#### Fixed

- **Concurrent media processing.** Relay processes at most two Discord media messages at a time, so a burst of large videos can no longer pile up downloads in memory. A message with text only never waits for them.
- **Media after a skipped track.** When a track ends or is skipped, the images and videos sent while it played are shown before the next queued track starts. Before, a track requested shortly before them could play first and keep them waiting for its whole length.
- **Old GIFs coming back.** A message edited more than two minutes after it was sent no longer shows its GIF again, even after Relay restarts. Discord adds a GIF preview within seconds, so a new GIF link still shows.
- **Faster AI check of GIFs and videos.** Their three sample frames are checked at the same time instead of one after the other.
- **Incomplete animated-media checks.** With the AI image check on, a GIF or video waits for review when FFmpeg cannot extract all three sample frames. A still GIF, or an animation with fewer than three frames, is checked whole.

## [1.5.0] - 2026-10-27

### English

#### Added

- **AI image check.** Moderation → AI assistant → Block harmful images checks each image of a member before it appears. OpenAI's free moderation filter looks for sexual content, violence and self-harm (with your OpenAI key, even when Anthropic is your provider); your provider's paid model looks for hate and extremism, harassment, and spam, with one request per image. An image the AI finds or suspects harmful is blocked, and its Discord message is deleted unless you turn that off; the moderation log names the category that matched (for example Hate and extremism). An image with personal data (found on your PC and never sent, or seen by the AI) or an image the AI cannot check (no key, limit reached, provider down) is held for review, and the log says which case it was. For a GIF or a video, every frame is checked, so a harmful frame is blocked even when an earlier frame was only held. Moderators and trusted members are not checked. Optionally, GIFs and videos are checked from three frames each, including GIF links and GIFs picked in Discord. Choosing Off as the provider stops every image check, even with these options left on. Off by default; the AI can make mistakes.
- **AI help for personal data.** Moderation → Personal data protection → Ask the AI when the scan finds nothing sends images the local scan found nothing in (or could not finish) to your provider, which looks for anything that could locate or identify someone, such as a house number, a street sign, a plate, a document or a screen. Choose which images go: photos, screenshots, GIFs and videos (three frames), images the scan could not finish. GIFs from Tenor, Giphy and Klipy are public and never sent for this. Anything found is held for review; data the local scan finds is never sent. Off by default.
- **Simple and Advanced modes.** A switch at the top of the sidebar shows only the essentials (Simple, the default) or every page and setting (Advanced). Simple only hides things: every setting keeps its value, and opening a hidden page or search result switches to Advanced.
- **Control room.** A new Live page gathers what you touch during a stream: the pinned message, the current media with Skip, the waiting queue and the media waiting for your approval.
- **Foldable sidebar groups.** Click a group title (Get started, Live, Content…) to fold it; the open page always stays visible. Folding is ignored in the compact sidebar.
- **Quick fixes in Help.** Help starts with "Something does not work?": pick a symptom (media, message, sound, blank OBS source, bot offline) to see the steps and open the right page. Ask the AI now allows one question every 5 minutes and 10 a day. Relay itself applies this pace (a question that never reached the AI does not count), and the time left is shown under the button.
- **Cooldown notice.** When a member's message is ignored because it came before the delay between two messages, the bot replies in the channel with a mention, saying the delay and that faster messages are not shown, then deletes its reply after 10 seconds (Discord has no private reply to a plain message). At most once a minute per member and five times a minute in all, so a spammer or a raid cannot make the bot flood the channel. On by default; turn it off under Moderation → Spam and links → Tell the member. It needs Send Messages in the Relay channel, and the Discord check now says so when a delay is set.
- **No AI wait for one-word messages.** With Check messages before they appear on, a single short word without a link or mention (test, gg, salut) is shown at once instead of waiting for the AI; single-word insults are left to the word filter.
- **Member names in the decision log.** The Moderation log shows each author's Discord name instead of the raw ID when Relay can find it; the ID stays in the tooltip and still filters the log. Names are looked up for display only and never saved.
- **Windows widgets move together.** Dragging the unlocked media widget or the notification widget moves the other one (when shown) by the same amount, so both stay on the same screen.
- **Accent color presets.** Eight ready-made colors, a HEX field and a picker in Relay's style replace the grey Windows color window; the RGB fields are folded. The panel says whether button text will be dark or light.
- **Four designs.** Midnight and Ember (dark only), Dawn and Cloud, in the panel, the tray and the OBS and widget outputs.
- **Four languages.** Italiano, Português (Brasil), Polski and Türkçe, in the panel and the tray. Discord replies stay in English for these languages for now.
- **Skip from the tray.** The tray menu has a Skip button next to Panic, with your shortcuts shown when the panel has set them.
- **Moderation says why.** Each waiting item and each line of the decision log now explains in one sentence why Relay held, ignored or blocked it, and names the setting that changes it, with its current value (for example the delay between two messages). The explanation comes only from Relay's own rules; nothing leaves your PC.
- **AI assistant settings (groundwork).** Moderation → AI assistant lets you choose OpenAI or Anthropic, a fast or a more precise model, and hourly and daily request limits, and save one API key per provider in Windows Credential Manager. Keys are never shown again, never stored in the configuration file, and the diagnostic report only says whether one is saved. Content will only ever go to the provider you choose.
- **AI advice on held messages (off by default).** With Moderation → AI assistant → Advise me on held messages turned on, each text message held for review gets a short advisory line: clear problem, ambiguous or nothing spotted, with categories (harassment, threat, hate, sexual content, spam, filter evasion, self-harm) and a one-sentence reason. The advice never publishes, rejects or blocks anything, and "nothing spotted" is never presented as a guarantee. Only the message text is sent, without author, Discord IDs, channel or role names, or link details; a message that may hold personal data is never sent, even if the privacy scan is off for the stream. Trusted members and server staff are skipped, and nothing is asked while Relay is paused. The message tester also gets an Ask the AI button once a provider is chosen.
- **AI advice on held images (on demand).** Once a provider is chosen, each image or GIF waiting for review has an Ask the AI button. The answer adds two categories, private conversation and personal data, and is advice only: it never publishes, rejects or releases the item. Only the image itself is sent, never its file name, message text, author or Discord link. Relay first scans the bytes locally with every privacy rule on, even rules turned off for the stream, and sends nothing when the file holds a location or camera metadata, shows readable personal data, cannot be checked, is animated (only the first frame of an animated GIF, PNG or WebP can be checked on the PC), is not a PNG, JPEG, GIF or WebP, or is heavier than 7 MB. Videos and sounds are never sent either, and the panel says why nothing was sent.
- **AI settings assistant.** Once a provider is chosen, Moderation → Statistics, test a message, my presets has a box where you describe the settings you want in one sentence (for example "show GIFs directly, but review videos"). The AI proposes values for the settings a preset controls, and Relay shows which ones would change, in the same confirmation box as presets, with a warning in its own words when the proposal turns off manual review, the anti-doxxing scan, the deletion of blocked messages, the review of MEDIUM cases or a personal data category, or makes the scan less strict. Applying it only writes the settings the AI changed, so a setting you changed while waiting is kept, and an answer that arrives after you opened a preset is dropped. Nothing changes until you click Apply, and Undo stays available for 30 seconds. Only those settings and your sentence are sent, never channels, roles, members, your own words, the allowlist or private patterns; a sentence that may hold personal data is not sent. A proposal with a value Relay does not accept is refused as a whole.
- **AI troubleshooting help.** Help → Still stuck? has a box to ask the AI why something does not work (for example "why does my GIF not show on stream?"). Relay builds the report it sends itself, field by field: connection states, output counters, the moderation and privacy settings that hold or hide media, waiting items and the recent decision log as rule codes, never your token, links, paths, Discord IDs, channel, server or member names, or message text. Each finding is labelled by Relay: "From the report" only when the AI points to report lines that exist, "Guess" otherwise, followed by a first thing to try. The exact report sent is shown under the answer. A question that may hold personal data is not sent.
- **AI watch before publishing messages (off by default).** With Moderation → AI assistant → Check messages before they appear turned on, each text notification of a member that Relay would publish is first sent to the AI, waiting at most 6 seconds. When the AI sees a clear problem, the message waits in the review queue with the reason "flagged by the AI watch" and the AI's advice; an ambiguous message, a slow answer, a reached limit or any failure publishes it exactly as Relay would without AI. The AI can only hold a message: it never publishes, rejects, blocks or deletes anything, and it never sees messages that are already held or blocked, messages from trusted members or server staff, messages that may hold personal data, or anything while Relay is paused. Media are not watched. Each watched message costs one request and counts toward the hourly and daily limits.
- **AI connection test.** A Test the connection button sends one short fixed message (never Discord content) to the chosen provider and reports the model, response time and tokens used, or the cause of a failure in plain words: refused key, spend limit or credit reached, rate limit, outage, timeout. Relay retries a short outage once at most, never follows redirects, never keeps the provider's answers there (OpenAI `store: false`), pauses the AI for five minutes after three outages in a row, and stops calling a provider whose key was refused or whose spend limit was reached until a new key is saved or a test succeeds. The hourly and daily limits apply to every request, a retry included.

#### Changed

- **New logo.** The radar is replaced by a message card breaking out of a stream frame, in Relay green: in the taskbar, the notification area, the panel, the tray and the OBS outputs' placeholder images. A simplified drawing keeps it readable at 16 px.
- **Maximum media size.** Outputs → Media in OBS and Media widget have a Maximum media size (%) slider. A media fits in that share of the OBS source or the widget window (10 to 100 percent, 100 by default, so nothing changes until you lower it). With the current layout, a smaller media stays on the right and centred in the height; with an anchor, it is placed at that anchor.
- **Repeated media window.** With Ignore repeated media on, the same file, sticker or link is now ignored for 1 minute instead of 10, and you can set this time under Moderation → Spam and links → Repeated media window (5 seconds to 1 hour). The decision log says the time in use.
- **Clearer menu.** Pages are grouped by task: Get started (Overview, Discord, Discord commands), Live (Control room), Content (Messages, Media with History, Music, Sounds and reactions), Broadcast (Outputs), Safety (Moderation) and App (Settings, Help, Changelog, About). Overlay is now Outputs and Personalization is now Settings.
- **Outputs grouped by content.** The OBS message overlay switch, the music output note and the notification style moved to Outputs, under Media, Messages, Music and All outputs headings. The Relay channel is chosen only on the Discord page; Messages and Media no longer repeat it.
- **Simpler Moderation.** The page opens on four protection levels, each with one line saying what it does. Statistics, the message tester, your own presets and the AI suggestions are folded into one block, and the parts have plain names (Blocked words, Approve before showing, Personal data protection, Sanctions, During a stream) with an On/Off badge where one switch decides.
- **AI assistant in three steps.** Choose a provider, paste its key, then choose what the AI does; the model, limits and connection test are folded.
- **One entry per language.** English (UK) and English (India) are merged into English, and Español (Latinoamérica) into Español; a saved regional choice keeps its language.
- **Tray layout.** Discord and OBS are shown side by side, Open control panel is the main action, and the version is shown under Relay.
- Section numbers (01, 02…) and moderation letters (A, B…) are removed.
- Privacy, scan and manual review reasons in the queue and the decision log now use translated names (for example "manual review", "postal addresses" or "incomplete check") instead of internal codes.

#### Fixed

- **Media shown twice in OBS.** The YouTube layer of the Relay Visual source also played Discord images, GIFs and videos, on top of the media layer: each one was drawn twice, and the author's name could appear twice at two sizes. The YouTube layer now leaves them to the media layer. It still shows the Now playing card of a Discord sound, but silently: the sound itself comes only from the Relay Audio source, so it is no longer played twice.
- After a language change, the media library's storage line and search field no longer keep the previous language until Relay restarts.

## [1.4.2] - 2026-09-28

### English

#### Changed

- A separator line in the panel sidebar now sets the page list apart from the language, theme and update controls.

The music jukebox uses much less of the daily YouTube Data API quota, so more Discord requests fit in a day before the quota runs out. Playback in OBS and the Windows widget is unchanged.

- **Fewer calls per search.** A music search now makes one YouTube search call instead of two, which halves its cost (about 100 quota units instead of 200). Results keep YouTube's relevance order; very recent uploads that are not among the most relevant results no longer appear.
- **Repeated searches are free.** The same search asked again within 6 hours reuses its first results instead of calling YouTube, so it costs no quota and answers at once. Case and extra spaces are ignored, the word filter still applies to every request, and the results are kept in memory only, until Relay restarts.
- **Pasted links are almost free.** A YouTube link posted alone in the music channel (watch, youtu.be, Shorts, embed, live or YouTube Music) now picks that exact video instead of searching its address as text. It costs about 1 quota unit instead of 100, and the video follows the same duration, spam and embedding rules as search results.

#### Fixed

- A message that took more than 20 seconds to prepare (for example a large audio file) no longer loses its notification and media when a GIF embed from the same message arrives later.
- **Blocked messages no longer leak a media.** When a Relay channel message with text and several attachments had a later part refused, an earlier attachment that was already checked could still reach the stream before the whole message was cancelled. The message is now cancelled in one step.
- **No more stuck media queue.** When one part of a message was still being prepared after 20 seconds while another part was already playing, the queue could stop releasing the remaining parts. They now play after the current one.
- **Media word filter respected at the final check.** With the word filter turned off for media, an attachment or sticker whose name contains a filtered word is no longer blocked by the last check.

## [1.4.1] - 2026-09-28

### English

#### Changed

- Replaced legacy branding in public metadata, documentation and test fixtures with inerthel.
- Messages and media now share one Relay channel, chosen on the Discord page. In that channel, text becomes a notification and each supported image, GIF, video, audio file and sticker goes to its output once, in Discord order, up to three attachments per message as before. A message with text and media shows one notification, then its media, without repeating the text on the media cards. Media alone never creates an empty notification. GIF links are shown as GIFs, not as notifications. Slash commands typed as text and Discord system messages are never shown as notifications. Stickers posted in the Relay channel use the sticker output. Music, reactions and the security trap keep their own channels.
- A message with text and media passes the moderation checks of both: spam, cooldown, duplicate and raid protection, and the word filter of every output it feeds. If one part is blocked, no part of the message reaches the stream.
- Existing settings move to the Relay channel automatically when only one channel was set, or when both were the same. When the media and message channels were different, both keep working as before until you choose which one to keep on the Discord page. `/relay channel` waits for that choice. `/relay status`, `/relay show`, the bot check and the diagnostic report show the Relay channel.
- The server owner and members allowed to moderate the server (Administrator, Manage Server or Manage Messages) are treated like trusted members: the delay between two messages, spam checks and manual review no longer hold back their media and messages. Privacy checks still apply to them.
- Size and crop has two YouTube outputs with a live preview. YouTube video in OBS scales the video from 10% to 400%, anchors it with margins and crops its edges. YouTube card in OBS scales and anchors the Now playing card, which follows the visible video. The YouTube source no longer follows the Media in OBS settings.
- OBS pages left open while Relay restarts, for example after an update, now reload themselves once they reconnect, so new settings and fixes apply without refreshing each Browser Source by hand.
- On OBS & widgets, Content scale now goes up to 400% so notifications and media can be made much larger on a 1080p or 4K canvas. With the Current layout anchor, the margin controls are greyed out because only an anchored position uses them.
- Animated GIFs from Tenor, Giphy and Klipy no longer wait for review only because text recognition reads their first frame. Every other privacy check still applies, and other animated images still wait for review when text recognition is on.
- The Commands page and Help describe the single Relay channel: `/relay channel` chooses it, `/relay lock` locks it, and the troubleshooting steps point to it.
- `/relay status` no longer shows a "Messages preparing" line that always read 0.
- The panel test files are no longer bundled into the application.
- Moderation → filter words has a "Weight of near matches" setting (1 to 100, 4 by default), which could only be changed by editing the configuration file.
- Settings still named after the removed speech feature are renamed in the configuration file, for example `notificationQueueLimit` instead of `ttsQueueLimit`. Relay converts older files on first start and keeps their values.
- Opening the bare local address (`http://localhost:<port>/`) now leads to Relay Visual instead of a page that required the secret.
- The application identifier is now `eu.inerthel.relay`. On first start, Relay copies its settings, decision log, media library, reactions and panel preferences from the previous `eu.stealthylabs.relay` folders, which stay in place, and moves the saved Discord, YouTube, OBS and Relay secrets to the new Windows Credential Manager entries.

#### Fixed

- Restored the Relay logo next to the `Relay` title in Windows taskbar previews; the app's own title bar still shows no icon.
- The skip shortcut and skip button now also end a sticker on screen instead of waiting for its display time.
- The control panel can show the reaction image preview and Tenor media again: its own security policy now matches the application's.
- HEVC video conversion finds FFmpeg installed with WinGet even when Windows has not refreshed the PATH yet, like audio trimming already did.

## [1.4.0] - 2026-09-26

### English

#### Added

- Panic button in the top bar, in the tray and on a global shortcut (Ctrl+Alt+P by default, configurable under Media → Keyboard controls). It clears every output, stops music and reactions, hides the media widget and pauses Relay. While paused, new media, messages, music requests and reactions are ignored instead of queued, and a banner offers Resume. Media awaiting moderation are kept.
- OBS & widgets can add Relay to OBS automatically through the OBS WebSocket server: connect with its password, pick a scene, and Relay creates or updates Relay Visual, Relay Audio and optionally Sounds and reactions, with audio routed to the OBS mixer. The password is stored in Windows Credential Manager and only 127.0.0.1 is contacted.
- Moderation presets (Relaxed, Standard, Strict, Big event) set the moderation switches in one click. Relay summarizes what will change first, offers Undo for 30 seconds, and never touches channels, your own words, private data or exempt roles. Your own presets can be saved on this PC.
- Built-in word lists in English and French (hate, scams, sexual content, harassment, verbal doxxing) matched like your own filter words, with per-word exceptions and hidden content unless you ask to see it.
- Message tester on the Moderation page: paste a message to see whether Relay would show, hold or block it and why, without publishing anything.
- Decision log: what Relay blocked, held, ignored, approved, expired or sanctioned over the last 7 days, with a last-24-hours summary and a filter by member. It stores the rule and the author's ID, never message content.
- Spam and link protection: a delay between two messages per member, raid protection that holds every media above a per-minute limit, repeated media detection, notification spam detection, and blocking of Discord invites, link shorteners and fake Discord or Steam domains.
- Trust settings: trusted roles and members skip manual review and spam checks, ignored members never reach the stream, and media from recent Discord accounts or recent arrivals can wait for review.
- Safety delay: every media can wait a few seconds in the queue before going on stream, with a countdown and a Reject button.
- Review queue actions: reject and delete the Discord message, reject and time out or ban the author, or approve and trust the author, plus keyboard shortcuts (A approve, R reject, arrows) and blurred previews of risky images.
- Sanctions: an optional translated warning when a message is blocked, automatic timeouts after repeated blocks, and Discord AutoMod synchronization of your words and the enabled lists.
- Live protection: an automatic live mode that applies a preset while OBS is streaming and restores your settings afterwards, a maximum length for videos and sounds on stream, and a loudness limiter for the audio card.
- Advanced editor for the variants and regular expressions of your filter words, and a choice of which channels (media, notifications, music) the word filter applies to.
- Personalization → Notification style chooses how notifications, the music card and media captions look on stream and in the widgets. Automatic follows the Relay design and theme; any design or the new Subtitle style (outlined text without a card) can be chosen instead, with a light, dark or automatic background, a live preview and a Back to automatic button.
- Signal design for the panel, the tray and the outputs: black and white, square edges, condensed capitals and the accent color as an on-air marker.
- Discord → Bot check reports whether Message Content Intent is enabled and which channel permissions each feature is missing (media, message notifications, music, security trap), with a button to re-invite the bot with the right permissions.
- Added YouTube music entries to History, with replay preserving the selected playback range.
- Added YouTube downloads from History through a Download menu in the panel offering MP3 audio or MP4 video, with automatic setup of missing download tools in Relay's per-user cache.
- Help → Troubleshooting has a Copy diagnostic button. The report lists versions, Discord and output status, widgets, enabled features and recent panel errors, and never includes the bot token, private OBS links, Discord IDs or the Windows user name.
- The tray shows a shortcut when media awaits moderation or Discord is not connected, and opens the control panel directly on the matching page.
- Overview offers a trial mode until Discord is connected: show the media widget or connect OBS, then send sample images, GIFs, videos, audio or notifications locally.
- The updater recognizes lettered release tags, such as `v1.3.6g`, and their signed installer names.
- Direct Tenor GIF links, including masked Discord links, are now accepted by Relay and allowed in OBS and Windows outputs.
- Results of history, widget and OBS actions appear in a notification visible from any page.
- Overview is now a setup checklist: connect the bot, invite it, choose the media channel, add the OBS sources and send a test. Each step shows its state and opens the matching setting. A short dashboard follows once setup is done.
- A new Discord page holds the bot connection, bot status and every channel (media, message notifications, music and the security trap) with one Save button. Other pages show their channel with a Change link.
- The sidebar shows a badge when Discord needs attention, when OBS is not connected, or when media awaits moderation. The status pills in the top bar open the matching page.
- OBS & widgets lists all three OBS links, including Sounds and reactions, with a short setup procedure. Output readiness includes the reactions source.

#### Changed

- Reduced the README to installation, usage, configuration and limitations; removed promotional copy and decorative content.

- The Moderation page now opens with presets, a last-24-hours summary and the tester, shows the review queue before the settings, and groups the settings into word filters, manual review, spam and links, anti-doxxing, sanctions and live protection, followed by the decision log.
- The compromised account trap can time out instead of kicking or banning, ignores roles you choose, logs its actions and sends its notice in the interface language.
- Unchecked media types in manual review can now be shown directly instead of being dropped.
- Message notifications are more compact: the card follows its text between 220 and 340 px instead of a fixed 400 × 88 px, the message is the main text and the name a smaller label, the avatar is smaller, the always-on presence dot is gone, and long messages stop at three lines.
- Notifications, the music card, media captions and the YouTube credit now share one style per design: same surfaces, borders, corners, fonts and motion. The YouTube equalizer and progress bar use the accent color instead of a fixed red. Edges stay opaque, so OBS draws no dark halo.
- Redesigned tray: a Live / Paused / Problem state pill, readable Discord and local relay lines, a Panic or Resume button, real widget icons with switches, and a clear Start with Windows switch.
- The bot invitation now also asks for Send Messages and Embed Links (music replies), plus Kick or Ban Members when the security trap is enabled.
- Music requests made while Relay is paused get a translated reply in Discord instead of queuing.
- Error messages from Relay are shown in the interface language by type (bot offline, invalid Discord ID, missing permission, file too large, network, and more). The original English message stays available as a tooltip.
- Settings now save automatically: switches and menus at once, typed values when you leave the field or press Enter. Save buttons are gone except for the Discord token, the YouTube API key and custom commands.
- Start with Windows is now also available under Personalization → System.
- Turning off Show author now hides media and music requester credits and displays messages as Anonymous with a neutral avatar and no guild tag. Changes apply to current and pinned messages in OBS and Windows.
- The sidebar groups pages by task: Get started, Content, Broadcast, Safety and App. Overlay is renamed OBS & widgets. Section numbers restart at 01 on each page, and Relay reopens the last page once setup is complete.
- Each setting now has a single home: the Music page links to Overlay for the OBS URL and media widget size, and the local port moved to Personalization → System.
- Keyboard focus is visible on every switch and text area, the active page is announced to screen readers, and language lists support arrow keys.
- Text size now also applies to history rows and module cards rendered after the change. The smallest text is 11px.
- The "OpenAI" and "Anthropic" designs are renamed "Graphite" and "Paper". Your saved choice is kept.
- Help steps open the pages they describe, the YouTube Data API guide is translated, and settings search now finds reaction, library and music queue settings.
- Settings search now exposes its expanded state to screen readers, and page navigation moves keyboard focus to the page title.
- Panel corners and layering are harmonized, and secondary labels use the theme’s readable text color.
- The music channel cleanup confirmation now uses a danger-styled button to distinguish message deletion.
- History and moderation thumbnails are larger, and YouTube entries show the video thumbnail. The media type label no longer covers the thumbnail.
- Creator and project links now point to `inerthel-agi` and the `inerthel-agi/relay` repository, including update checks and the changelog.

#### Fixed

- Updated rustls to 0.23.45 and rustls-webpki to 0.103.15 to address RUSTSEC-2026-0285.
- Bind Discord control commands to the server of the channel they control, including channel-lock restoration.
- Apply member admission rules to deferred GIF updates and preserve rejected or held decisions without counting accepted updates twice.
- Normalize URL authorities before checking invite, shortener and scam-domain filters.
- Require review for animated images when OCR has inspected only the first frame, while retaining detected privacy blocks.

- The bot invitation link opened from the panel was rejected as an unsupported link because its permission value no longer matched a fixed number. Any permission set is now accepted except Administrator.
- Fixed YouTube playback drift between OBS and the Windows widget by synchronizing both outputs to a shared server clock, including after delayed iframe readiness, buffering, and reconnects.
- A panic no longer empties the History list shown in the panel.
- Message notifications now slide in without bouncing and fade out instead of disappearing at once.
- Names shown on stream now go through the word filter; an offensive name appears as Anonymous.
- Notification messages flagged for review now wait in the review queue instead of disappearing silently.
- YouTube search results whose title or channel contains a filter word are no longer offered.
- The Discord bot check now requires Manage Messages whenever blocked messages are deleted, including by filter words alone.
- Filter words saved automatically no longer leave the Moderation page marked as unsaved.
- OBS outputs and widgets now follow the light theme and the chosen design instead of always drawing dark cards.
- Right-clicking Relay, its tray menu or a widget no longer opens the browser menu (Back, Refresh, Print). Text fields keep Copy and Paste.
- Incomplete image privacy scans now enter moderation when scanning is enabled, including when intermediate-risk review is disabled.
- Valid GIFs no longer enter moderation solely because the EXIF reader does not support GIF containers; image and OCR checks still apply.
- The Sounds and reactions output backs off between reconnection attempts and checks a moved server before switching port.

#### Removed

- Removed the unused speech page (`/tts`), two unused internal commands and obsolete configuration fields.

#### Security

- Local HTTP and WebSocket outputs now reject unexpected hosts and origins. Pages carrying the Relay output secret are no longer cached.

## [1.3.6] - 2026-09-08

### English

#### Added

- Reactions now play on Windows through an invisible audio receiver as well as OBS, using the reaction volume and working with the panel hidden.
- Added named output presets, persistent anchors/margins and local portrait, landscape, GIF, video, audio, notification and sticker previews/tests.
- Added a waiting queue with guarded removal, searchable/filterable history and output diagnostics.
- Added message pinning so the displayed message stays visible while media and music continue; queued messages resume after removal.
- Added a persistent local media library for importing, renaming, replaying and deleting copied images, GIFs and videos.
- Added music request limits and duplicate protection, with controls to move or remove pending tracks.
- Added sounds and reactions, disabled by default, with local tests, OBS and Windows output, named Discord channel and role selectors, cooldowns, and an optional protected instructions message.
- Added a sound excerpt chooser for sounds longer than 30 seconds, with preview, a 30-second limit and preservation of the original file.
- Added bounded FIFO reaction playback with up to 25 waiting requests, localized queue feedback, queue-full handling, and reaction-first behavior for the global skip shortcut; stopping clears all queued reactions.

#### Changed

- Separated module cards and controls with consistent spacing, and moved media channel routing to the Media page.
- Grouped reaction settings into collapsible sections while keeping sounds and playback controls accessible.
- Replaced the heavy native scrollbars with slim rounded handles, transparent tracks, and accent feedback on hover.
- Widened the expanded navigation sidebar so longer module names remain readable.
- Reaction names now stay in the control panel. OBS and Windows outputs display only the optional visual; sound-only reactions remain invisible.
- Refactored localization, preset storage, output layout, audio styles, HTTP handlers, Discord music and state caches/playback; separated tests across 19 Rust modules.
- Increased audio artwork to 112 px and reduced the audio card right margin to 4 px.
- Slightly enlarged audio artwork and increased text notification width, height, avatar and text size while retaining right alignment.
- Aligned fitted media and audio to the right edge with a 12 px margin; reduced the notification presence indicator, including its border.
- Removed unintended padding from audio metadata and shifted media and audio farther right within the available space.
- Reduced audio and notification card sizes and nudged fitted media right without changing the YouTube layout.
- Enlarged stickers, compacted sticker-only notifications, matched notification styling to audio cards, and attached author credits below fitted media or inside the audio card while preserving aspect ratios.
- Settings saves now preserve drafts on other pages and edits made while a save is pending. Automatic word filters save only the filter list; queued form saves use the latest saved configuration.
- Reduced introductory headings, removed empty disclosure columns, kept connection status visible in narrow windows, and distinguished unsaved, saved, and error feedback. Failed URL copies now offer a retry.
- Made the protected music welcome message optional, including when automatic cleanup is enabled. An empty field protects no welcome message; a supplied message is never deleted. Routing saves no longer recheck an unchanged music welcome message.

#### Fixed

- Fixed local reaction previews with Web Audio decoding and immediate audio activation; failed playback on one output no longer stops the others.
- Fixed excerpt preview playback with direct Web Audio decoding and immediate audio activation on click, preserving stop and cancellation behavior.
- Fixed reaction audio trimming when the desktop app inherits an outdated PATH by detecting installed WinGet FFmpeg; removed the widget move arrow and kept dragging on its content.
- Fixed embedded audio artwork in Now Playing and history with CSP-compatible image loading and bounded shared caching.

#### Removed

- Removed the Windows reaction widget; reactions use the OBS source.
- Removed Windows speech synthesis and voice controls. Message, emoji and sticker notifications, optional sounds and channel cleanup remain available; existing voice settings migrate to visual-only mode.

## [1.3.3] - 2026-09-04

### English

#### Added

- Added separate opt-in 24-hour cleanup for the media and TTS channels under Input routing, with optional protected welcome messages and five-minute history checks.
- Added automatic music channel cleanup with a verified, protected welcome message, 120-second result expiration, and a separate preview and confirmation for historical messages.
- Added a requester-only Loop button alongside Skip. Repeats keep the selected range, reuse the Discord card, and yield to queued work. Media volume help now explicitly includes YouTube.
- Added collapsible sections in Overview, Music, and Overlay, including size and crop controls.

#### Changed

- Updated release, changelog, and updater links to the official Relay repository.
- Notifications are wider and display up to six text lines, wrapping long text even without spaces.
- The OBS music credit shows the track title and Discord requester instead of the YouTube channel name.

#### Fixed

- Fixed scroll containment in short windows so expanded settings and their save buttons remain reachable; the sidebar scrolls independently.
- Automatically delete the triggering honeypot message after the kick or ban attempt, including when the action fails. Report deletion failures in the bot status.

#### Removed

- Removed the unused notification YouTube player and its styles; test-only Rust helpers are excluded from release builds.

## [1.3.2] - 2026-09-03

### English

#### Changed

- The native window title bar now follows the selected interface theme and its colors instead of switching between fixed light and dark styles.
- The GitHub profile link in the panel now points to the current creator profile.
- Automatic moderation now includes a configurable compromised account trap with a Discord channel selector, Kick or Ban action, and an English security notice for affected users.

#### Fixed

- Fixed inherited application icons lingering on the native title bar after theme changes.
- Restored the Relay logo and `Relay` title in Windows taskbar previews while keeping both hidden from the app's native title bar.

## [1.3.1] - 2026-08-17

### English

#### Added

- Added `/relay nuke <channel>` for Discord administrators to recreate a text or announcement channel and permanently remove its complete message history. Relay updates its configured channel references automatically; the bot requires **Manage Channels**.

#### Fixed

- Fixed the TTS notification card leaving an unused transparent strip in wide or resized Windows widgets.
- Fixed live media previews rendering transparency as white in the Relay panel. Previews now use a black backdrop without affecting OBS transparency.

#### Security

- Stopped using the vulnerable transitive versions `quick-xml 0.39.4` and `rustls-webpki 0.102.8` by moving file dialogs and Discord TLS to Windows-native backends.

## [1.3.0] - 2026-08-17

### English

#### Added

- Added YouTube music search in a configurable Discord channel, with up to 15 relevant results between one and five minutes long.
- Added 30-second previews, full-track playback, queueing, and a Now Playing card for OBS and the Windows widget.
- Added unified **Relay Visual** and **Relay Audio** OBS Browser Sources for media, stickers, TTS notifications, YouTube playback, Discord audio, and TTS voice. Legacy source URLs remain available during migration.
- Added History downloads, a configurable global media skip shortcut, and an English YouTube API setup guide in the Music panel and project documentation.
- Added the **Gridline** and **Lumen** interface designs, compact and dynamic sidebar layouts, and a collapsible design picker.
- Added CI dependency auditing for the Rust crate so known high-severity issues are checked on every verification run.
- Added an in-app **Changelog** page that shows bundled release notes in the current interface language.

#### Changed

- Media, TTS, and YouTube playback now share output scheduling so competing items do not play over one another.
- YouTube playback now respects widget sound settings and wakes the Windows audio output when needed.
- Media captions now stay compact and anchored to the active media or player card, with independent OBS and Windows widget visibility settings.
- Windows TTS notifications now use a denser toast (400×104 by default) that stays compact instead of stretching across leftover empty space. Existing generated 980×180 and 480×112 sizes migrate automatically; custom sizes are kept.
- Overlay move labels and preview copy now follow every Relay interface language, including Russian, Simplified Chinese, Korean, Japanese, and Indonesian.
- Language, theme, accent, and font-scale choices are now saved with Relay config and restored on launch, including tray-only and `--startup` sessions.

#### Fixed

- Fixed YouTube playback restoration after output wake-up and stop/start transitions.
- Fixed skip shortcut registration failures without discarding the previous shortcut.
- Fixed canceled media downloads leaving History actions in a busy state.
- Fixed GIF downloads accepting responses that were not GIF files.
- Fixed TTS and sticker Browser Sources dropping their queued items after a brief WebSocket drop.
- Fixed TTS and sticker outputs starting before the server granted the shared stage, which could overlap media or music.
- Fixed OBS TTS and sticker sources navigating blindly after a Relay port change. They now probe the new server first, with a timeout, so a failed load does not leave the Browser Source dead.
- Fixed the Windows media widget forgetting its position when hidden or locked immediately after a move.
- Fixed deferred Discord GIF updates ignoring privacy filter exemptions because role information was missing.
- Fixed YouTube track selections being discarded when the jukebox queue was already full.
- Fixed Relay reporting a Windows TTS failure after a successful visual fallback.

#### Security

- YouTube API keys are stored locally in Windows Credential Manager and are not shown again after saving.
- YouTube playback controls are restricted to the user who requested the track or a Discord administrator.
- Panel and overlay Tauri windows now use separate permission sets: overlay widgets can no longer invoke control-panel commands.
- Discord overlay URLs posted by the bot no longer include the local Relay secret. Short pages inject a page-local secret instead of a host-wide cookie.
- Unused privacy-threshold settings that no longer affected filtering were removed from the interface and config schema.

## [1.2.7] - 2026-08-14

### English

#### Added

- Added a local settings search bar with `Ctrl+K`, keyboard-accessible results, and page-aware Back and Forward controls.
- Added regional language choices with bundled SVG flags for English (US, UK, and India), French, German, Spanish, and Latin American Spanish while preserving the complete English, French, Spanish, and German dictionaries.
- Added Russian, Simplified Chinese, Korean, Japanese, and Indonesian choices with bundled SVG flags, translated core Relay controls, moderation, privacy protection, custom commands, and the system tray.
- Added eight locally bundled interface fonts: Bricolage Grotesque, DM Sans, Figtree, Inter, JetBrains Mono, Manrope, Poppins, and Space Grotesk. Font files never load from a remote service at runtime.

#### Changed

- Reorganized Moderation into three independent collapsible sections for automatic filtering, manual moderation, and anti-doxxing protection. The existing settings and save behavior are unchanged.
- Completed and corrected the Moderation translations in English, French, Spanish, and German, including protection profiles and input placeholders.

#### Fixed

- HEVC/H.265 Discord videos are now transcoded locally to an H.264-compatible cache when FFmpeg is available, allowing playback in Windows WebView2 widgets. Relay falls back to the original source if conversion cannot complete.

## [1.2.6] - 2026-08-14

### English

#### Fixed

- Discord messages blocked by an automatic filter word are now deleted when **Delete blocked Discord messages** is enabled and Relay has the **Manage Messages** permission, including when the local privacy scan is disabled.

## [1.2.5] - 2026-08-14

### English

#### Added

- Added a fully local anti-doxxing scanner with `SAFE`, `LOW`, `MEDIUM`, `HIGH`, and `CRITICAL` risk levels for Discord text, attachment names, images, and metadata.
- Added configurable Balanced, Strict, and Paranoid protection levels, per-category controls, an automatic block threshold, a local review option, an allowlist, and a private-data protection list.
- Added detection for email addresses, phone numbers, IP addresses, GPS coordinates, postal addresses, IBANs, validated payment cards, license plates, sensitive URLs, administrative-document signals, and user-protected strings.
- Added local Windows OCR and EXIF/GPS inspection for supported images without sending detected content to an external service.
- Added automatic deletion of Discord messages blocked by the selected privacy threshold when the bot has the **Manage Messages** permission.
- Added automatic filter words and phrases with configurable aliases, bounded regular expressions, cautious obfuscation handling, and role-based exemptions.
- Split the Commands page into **Default Commands** and **Custom Commands**, with up to 16 locally configured `/relay <name>` subcommands synchronized for the Relay bot.
- Added predefined Ban, Unban, Kick, Timeout, Remove timeout, Clear messages, Add role, Remove role, and Reply actions with required, optional, or fixed parameters and user, role, channel, and permission restrictions.

#### Security

- Privacy checks now run before sensitive Discord content can enter visible history, WebSocket or OBS output, Windows widgets, media caches, replay, or moderation approval paths.
- Image inspection now enforces trusted Discord CDN hosts, bounded downloads, file-signature checks, size, pixel and frame limits, concurrency limits, and timeouts.
- Privacy logs contain only the risk level, detected category codes, and action; detected addresses, contact details, OCR text, metadata values, and protected strings are not copied into logs.
- Custom moderation actions derive non-disableable Discord permissions, require a one-time 60-second confirmation, recheck authorization and role hierarchy before execution, and suppress mentions in predefined replies.
- Custom-command synchronization validates Discord's candidate schema before local persistence, restores the previous schema if persistence fails, and logs only the command name, action code, and sanitized outcome.

#### Fixed

- Postal addresses are now recognized across punctuation, unusual separators, obfuscated street types, and multiline layouts, including probable addresses without a postcode.
- Intermediate-risk media now uses the existing local moderation queue even when general manual moderation is disabled.
- OCR, malformed metadata, and image-decoder failures no longer interrupt Relay or expose scanned private values in errors.
- Custom Ban and Timeout commands now accept the camelCase action fields sent by the desktop editor while retaining compatibility with previously serialized snake_case fields.
- Custom Ban commands now accept either a current member or a verified Discord user ID that is not yet in the server, allowing a preemptive ban without bypassing hierarchy checks for present members.

## [1.2.1] - 2026-07-28

### English

#### Added

- Added `/relay status` to report the live Discord connection, local relay, OBS outputs, queues, and Windows widget state directly in Discord.
- Added `/relay test` for isolated local tests of media, audio, TTS, notifications, and stickers without posting to Discord or adding history entries.
- Added independent options to show up to 180 characters from the Discord media message in OBS and the Windows media widget.
- Added a **Start with Windows** toggle to the system tray; automatic launches now open Relay directly in the tray without showing the control panel.

#### Fixed

- Local media tests and incoming live media now wake the Windows widget before playback so their output is immediately visible.
- The Windows media widget now restores active media after hide/show and avoids WebView2 edge artifacts around videos.
- OBS media and audio outputs no longer overlap during playback.
- Discord invitation links now open reliably in the default web browser instead of File Explorer.

## [1.2.0] - 2026-07-21

### English

#### Added

- Added three selectable interface styles in Personalization: OpenAI, Anthropic, and Playful Neo-Brutalism, each with light and warm dark variants, keyboard focus, reduced-motion support, and narrow layouts.
- Added Discord guild tags and badges beside author names in TTS notifications when the user enables their primary guild identity.

#### Changed

- The system tray now follows the interface language, theme, and selected design, including translated live status and widget controls.

#### Fixed

- Interface text scaling now applies the selected factor exactly once, preventing oversized or overflowing OpenAI text above 100%.
- Narrow layouts now remain constrained to the viewport when using the Neo-Brutalism design.

## [1.1.23] - 2026-07-14

### English

#### Added

- Added an in-app update menu that can check for a new Relay release, then download and install it on confirmation.

#### Fixed

- Audio and video outputs now use an exclusive playback lease so music cannot start while a video is still playing.
- Relay now verifies every downloaded updater installer with an independently stored, pinned signing key before execution.
- Windows notification widgets now grow to the minimum height required by their content scale, preventing the card from disappearing at 135% and above.

## [1.1.22] - 2026-07-12

### English

#### Added

- Added an Output readiness center showing connection status for visual, audio, TTS, notification, and sticker outputs.
- Added separate OBS, preview, and Windows widget connection tracking for every output.
- Added isolated local output tests that never post to Discord or add entries to Relay history.

#### Changed

- The top-bar OBS source count now excludes internal previews and connection probes.

## [1.1.21] - 2026-07-12

### English

#### Added

- Added persistent live previews for media and notification output geometry in the Relay panel.
- Added a synchronized top-bar audio player with previous, pause/resume, and skip controls.

#### Fixed

- History now loads a first-frame thumbnail for videos and MP4 GIFs; the Relay logo is used only when loading fails.
- Discord stickers posted in the TTS channel now render in notification cards without speech synthesis.
- Notification content scaling keeps cards inside the viewport.

## [1.1.1] - 2026-07-12

### English

#### Added

- Added persistent resizing for the media and notification Windows widgets, with monitor-aware limits and an optional 16:9 ratio for media.
- Added independent crop controls (0–40% per side) and content scaling (50–200%) for media and notifications in OBS and Windows widgets.
- Added configurable Discord bot online status and activity text for custom, playing, listening, watching, and competing activities.
- Added optional media sound in the Windows widget and configurable notification sounds for the widget and OBS.

#### Changed

- Output geometry, crop, scale, and bot presence changes now apply live without reloading overlays or interrupting playback.
- Audio cards, notification cards, and author details now scale cleanly while preserving readable, bounded text.
- Remote artwork downloads now accept only approved HTTPS media hosts and safe redirects.

## [1.1.0] - 2026-07-12

### English

#### Added

- Added a dedicated Commands page with individual availability switches.
- Added `/relay clear` to delete messages from the configured Discord media and TTS channels without clearing Relay history.
- Added `/relay lock` as a reversible toggle for the configured Discord media channel.
- Added `/relay changelog <channel>` to post the latest release notes, fetched live from GitHub, into a chosen Discord channel.
- Preserved access for Discord administrators and moderation roles while a channel is locked.
- Stored channel permission snapshots locally so unlock restores the previous state.
- Added a dedicated `/stickers` OBS Browser Source with its own 50-item FIFO queue and configurable duration.
- Added Discord PNG, APNG, GIF, and Lottie sticker capture with bounded local caching and a safe visual fallback.
- Added visual rendering for Unicode, static custom, and animated custom emojis in TTS notifications.
- Added a "TTS voice" playback switch; when disabled, TTS messages become silent notifications.
- Added a configurable notification duration (1 to 60 seconds) controlling how long silent TTS notifications stay visible in OBS and the Windows widget.

#### Changed

- Reorganized the playback settings into collapsible categories: display durations, audio and TTS, display.
- Updated the Discord invitation URL with the permissions required for media reading, channel permission overwrites, and message cleanup.
- Documented command permissions in English, French, Spanish, and German.
- Messages containing an emoji now skip speech synthesis while preserving the author and message in the notification output.

#### Fixed

- TTS notifications now appear immediately and stay visible even when audio playback fails in OBS or the widget.
- Fixed visual emoji notifications blocking the following spoken TTS message.
- Added a synthesis timeout so a stalled Windows voice cannot freeze the global TTS queue.
- Added automatic fallback to the default Windows voice and preserved notifications when synthesis fails.
- Fixed `/relay clear` by requiring one explicit Discord channel and a message count from 1 to 1000.
- Fixed delayed Discord GIF embeds that arrived through partial message updates.
- Fixed favorite GIFs represented by Discord as thumbnail-only image embeds.
- Added support for direct thumbnail GIFs without a known GIF provider.

## [1.0.0] - 2026-07-12

### English

#### Added

- First public release of Relay for Windows.
- Discord media relay for OBS Browser Sources and Windows widgets.
- Separate media, audio, TTS, and notification outputs.
- Local moderation, playback controls, history, personalization, and multilingual interface.

[Unreleased]: https://github.com/inerthel-agi/relay/compare/v1.5.5...HEAD
[1.5.5]: https://github.com/inerthel-agi/relay/compare/v1.5.4...v1.5.5
[1.5.4]: https://github.com/inerthel-agi/relay/compare/v1.5.3...v1.5.4
[1.5.3]: https://github.com/inerthel-agi/relay/compare/v1.5.2...v1.5.3
[1.5.2]: https://github.com/inerthel-agi/relay/compare/v1.5.0...v1.5.2
[1.5.1]: https://github.com/inerthel-agi/relay/blob/v1.5.2/CHANGELOG.md#151---2026-10-31
[1.5.0]: https://github.com/inerthel-agi/relay/compare/v1.4.1...v1.5.0
[1.4.2]: https://github.com/inerthel-agi/relay/blob/v1.5.0/CHANGELOG.md#142---2026-09-28
[1.4.1]: https://github.com/inerthel-agi/relay/compare/v1.4.0...v1.4.1
[1.4.0]: https://github.com/inerthel-agi/relay/compare/v1.3.7...v1.4.0
[1.3.7]: https://github.com/inerthel-agi/relay/compare/v1.3.6...v1.3.7
[1.3.6]: https://github.com/inerthel-agi/relay/compare/v1.3.3...v1.3.6
[1.3.3]: https://github.com/inerthel-agi/relay/compare/v1.3.2...v1.3.3
[1.3.2]: https://github.com/inerthel-agi/relay/compare/v1.3.1...v1.3.2
[1.3.1]: https://github.com/inerthel-agi/relay/compare/v1.3.0...v1.3.1
[1.3.0]: https://github.com/inerthel-agi/relay/compare/v1.2.7...v1.3.0
[1.2.7]: https://github.com/inerthel-agi/relay/compare/v1.2.6...v1.2.7
[1.2.6]: https://github.com/inerthel-agi/relay/compare/v1.2.5...v1.2.6
[1.2.5]: https://github.com/inerthel-agi/relay/compare/v1.2.1...v1.2.5
[1.2.1]: https://github.com/inerthel-agi/relay/compare/v1.2.0...v1.2.1
[1.2.0]: https://github.com/inerthel-agi/relay/compare/v1.1.23...v1.2.0
[1.1.23]: https://github.com/inerthel-agi/relay/compare/v1.1.22...v1.1.23
[1.1.22]: https://github.com/inerthel-agi/relay/compare/v1.1.21...v1.1.22
[1.1.21]: https://github.com/inerthel-agi/relay/releases/tag/v1.1.21
[1.1.1]: https://github.com/inerthel-agi/relay/releases/tag/v1.1.1
[1.1.0]: https://github.com/inerthel-agi/relay/releases/tag/v1.1.0
[1.0.0]: https://github.com/inerthel-agi/relay/releases/tag/v1.0.0
