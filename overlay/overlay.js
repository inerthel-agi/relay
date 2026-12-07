const imageElement = document.querySelector("#image");
const videoElement = document.querySelector("#video");
const audioElement = document.querySelector("#audio");
const audioCardElement = document.querySelector("#audio-card");
const audioArtworkElement = document.querySelector("#audio-artwork");
const audioTitleElement = document.querySelector("#audio-title");
const audioArtistElement = document.querySelector("#audio-artist");
const audioMediaTextElement = document.querySelector("#audio-media-text");
const audioTimeElement = document.querySelector("#audio-time");
const audioProgressElement = document.querySelector("#audio-progress");
const audioProgressFillElement = document.querySelector("#audio-progress-fill");
let youtubePlayerElement = document.querySelector("#youtube-player");
const youtubeCreditElement = document.querySelector("#youtube-credit");
const youtubeCreditLabelElement = document.querySelector("#youtube-credit-label");
const youtubeCreditChannelElement = document.querySelector("#youtube-credit-channel");
const youtubeCreditSourceElement = document.querySelector("#youtube-credit-source");
const youtubeCreditAddedElement = document.querySelector("#youtube-credit-added");
const youtubeCreditTimeElement = document.querySelector("#youtube-credit-time");
const youtubeCreditProgressFillElement = document.querySelector("#youtube-credit-progress-fill");
const audioAuthorElement = document.querySelector("#audio-author");
const audioAuthorAvatarElement = document.querySelector("#audio-author-avatar");
const audioAuthorNameElement = document.querySelector("#audio-author-name");
const creditElement = document.querySelector("#media-credit");
const authorElement = document.querySelector("#author");
const authorNameElement = document.querySelector("#author-name");
const mediaTextElement = document.querySelector("#media-text");
// Avatar, name, server tag and time: under images and videos, and in the audio card.
const mediaIdentity = {
  root: authorElement,
  avatar: document.querySelector("#author-avatar"),
  name: authorNameElement,
  tag: document.querySelector("#author-tag"),
  badge: document.querySelector("#author-tag-badge"),
  tagName: document.querySelector("#author-tag-name"),
  time: document.querySelector("#author-time"),
};
const audioIdentity = {
  root: audioAuthorElement,
  avatar: audioAuthorAvatarElement,
  name: audioAuthorNameElement,
  tag: document.querySelector("#audio-author-tag"),
  badge: document.querySelector("#audio-author-tag-badge"),
  tagName: document.querySelector("#audio-author-tag-name"),
  time: document.querySelector("#audio-author-time"),
};
const widgetParameters = new URLSearchParams(window.location.search);
const relaySecret = RelayConnection.secret(widgetParameters);
// Reloads a page kept open across a Relay restart (often an update).
const reloadAfterRelayRestart = RelayConnection.reloadOnRestart();
RelayConnection.reportErrors((message) => {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message));
});
const isWidgetWindow = widgetParameters.get("widget") === "1";
const isPreview = widgetParameters.get("preview") === "1";
document.documentElement.classList.toggle("overlay-preview", isPreview);
let interfaceLanguage = widgetParameters.get("lang") || "en";
const relayMode = document.querySelector('meta[name="relay-mode"]')?.content || "all";
const outputClient = isPreview ? "preview" : isWidgetWindow ? "widget" : "obs";
const coordinatesSplitOutputs = outputClient === "obs"
  && (relayMode === "visual" || relayMode === "audio");
const moveLabelElement = document.querySelector("#widget-move-label");
const moveLabels = {
  en: "Move overlay",
  fr: "Déplacer l’overlay",
  es: "Mover overlay",
  de: "Overlay verschieben",
  ru: "Переместить оверлей",
  zh: "移动叠加层",
  ko: "오버레이 이동",
  ja: "オーバーレイを移動",
  id: "Pindahkan overlay",
  it: "Sposta overlay",
  pt: "Mover overlay",
  pl: "Przesuń nakładkę",
  tr: "Katmanı taşı",
};
const playbackLabels = {
  en: { nowPlaying: "Now playing", discordAudio: "Discord audio" },
  fr: { nowPlaying: "En lecture", discordAudio: "Audio Discord" },
  es: { nowPlaying: "En reproducción", discordAudio: "Audio de Discord" },
  de: { nowPlaying: "Aktuelle Wiedergabe", discordAudio: "Discord-Audio" },
  it: { nowPlaying: "In riproduzione", discordAudio: "Audio di Discord" },
  pt: { nowPlaying: "Tocando agora", discordAudio: "Áudio do Discord" },
  pl: { nowPlaying: "Teraz odtwarzane", discordAudio: "Dźwięk z Discorda" },
  tr: { nowPlaying: "Şimdi çalıyor", discordAudio: "Discord sesi" },
  ru: { nowPlaying: "Сейчас играет", discordAudio: "Аудио из Discord" },
  zh: { nowPlaying: "正在播放", discordAudio: "Discord 音频" },
  ko: { nowPlaying: "재생 중", discordAudio: "Discord 오디오" },
  ja: { nowPlaying: "再生中", discordAudio: "Discord の音声" },
  id: { nowPlaying: "Sedang diputar", discordAudio: "Audio Discord" },
};
function playbackLabel(key) { return (playbackLabels[interfaceLanguage] || playbackLabels.en)[key]; }
const previewLabels = {
  en: "Live preview",
  fr: "Aperçu en direct",
  es: "Vista previa",
  de: "Live-Vorschau",
  ru: "Предпросмотр",
  zh: "实时预览",
  ko: "실시간 미리보기",
  ja: "ライブプレビュー",
  id: "Pratinjau langsung",
  it: "Anteprima dal vivo",
  pt: "Prévia ao vivo",
  pl: "Podgląd na żywo",
  tr: "Canlı önizleme",
};
const previewCaptionLabels = {
  en: "Discord message shown with the media",
  fr: "Message Discord affiché avec le média",
  es: "Mensaje de Discord mostrado con el medio",
  de: "Discord-Nachricht zum Medium",
  ru: "Сообщение Discord рядом с медиа",
  zh: "随媒体显示的 Discord 消息",
  ko: "미디어와 함께 표시되는 Discord 메시지",
  ja: "メディアと一緒に表示されるDiscordメッセージ",
  id: "Pesan Discord yang ditampilkan bersama media",
  it: "Messaggio Discord mostrato con il media",
  pt: "Mensagem do Discord exibida com a mídia",
  pl: "Wiadomość Discord wyświetlana z mediami",
  tr: "Medyayla birlikte gösterilen Discord mesajı",
};
const youtubeAddedByLabels = {
  en: "Added by",
  fr: "Ajouté par",
  es: "Añadido por",
  de: "Hinzugefügt von",
  ru: "Добавил",
  zh: "添加者",
  ko: "추가한 사용자",
  ja: "追加者",
  id: "Ditambahkan oleh",
  it: "Aggiunto da",
  pt: "Adicionado por",
  pl: "Dodane przez",
  tr: "Ekleyen",
};

window.setWidgetLocked = (locked) => {
  document.documentElement.classList.toggle("widget-window", isWidgetWindow);
  document.documentElement.classList.toggle("widget-edit", isWidgetWindow && !locked);
};

window.setWidgetLocked(widgetParameters.get("locked") === "1");

const FADE_DURATION_MS = 320;
const FALLBACK_AVATAR = "/overlay-assets/relay-radar.png";
const VIDEO_COMPOSITOR_INSET_PX = 4;
/** Card under a narrow (portrait) media: room for the avatar and a name. */
const MIN_CREDIT_WIDTH_PX = 240;
const VISUAL_MEDIA_KINDS = new Set(["image", "gif", "video"]);
const queue = [];

let config = {
  displayDurationMs: 8000,
  gifDurationMs: 8000,
  mediaVolume: 50,
  showAuthor: true,
  showMediaTextObs: false,
  showMediaTextWidget: false,
  clock12h: false,
  widgetSoundEnabled: false,
  mediaObsGeometry: {},
  mediaWidgetGeometry: {},
};
let currentMedia;
let activeVisual;
let activePlayback;
let clearLoadListeners = () => {};
let displayTimer;
let fadeTimer;
let mediaWatchdog;
let playbackGeneration = 0;
let socket;
let widgetPlaybackVisible = true;
let lastAudioPlaybackReport = "";
let stageClockReady = true;
let mediaClockReady = !coordinatesSplitOutputs;
let videoOutputBusy = false;
let audioOutputBusy = false;
let outputLeaseHeld = false;
let outputLeasePending = false;
let waitingForOutputLease = false;
let youtubePlayer;
let youtubePlayerReady = false;
let youtubeApiPromise;
let youtubePendingPlayback;
let youtubePlaybackId;
let youtubeGeneration = 0;
let youtubeActivePlayback;
let youtubeSyncTimer;
const YOUTUBE_SYNC_INTERVAL_MS = 500;
const YOUTUBE_SYNC_TOLERANCE_SECONDS = 0.75;
/** YouTube payloads waiting because media or a notification is currently on screen. */
let deferredYoutubeQueue = [];
const DEFERRED_YOUTUBE_LIMIT = 20;
/**
 * Peer Discord media occupancy from the server stage clock.
 * On split OBS outputs (/medias vs /youtube) this is the only way the YouTube
 * iframe learns that an image/GIF/video/audio is already on stage.
 */
let mediaBusy = false;
/**
 * Authoritative jukebox occupancy from the server (`stageClock.musicBusy`).
 * Prefer this over local musicPlay flags so a lagged socket cannot strand media.
 */
let musicBusy = false;
let reportedMediaStageBusy = false;
let mediaStageClaimPending = false;
let lastStageClockPayload = {};
let reconnectHydrationPending = false;
let youtubeCreditTimer;
let youtubeCreditRange;
let youtubeCreditRequester = "";

function outputSocketUrl(
  host,
  client = outputClient,
  protocol = window.location.protocol === "https:" ? "wss:" : "ws:",
) {
  return `${protocol}//${host}/ws?role=overlay&source=${encodeURIComponent(relayMode)}&client=${encodeURIComponent(client)}&secret=${encodeURIComponent(relaySecret)}&deadlines=1${RelayConnection.legacySource(client)}`;
}

function reportAudioPlayback(status, media = currentMedia) {
  if (isPreview || media?.kind !== "audio" || socket?.readyState !== 1) return;
  const reportKey = `${status}:${media.url}`;
  if (reportKey === lastAudioPlaybackReport) return;
  socket.send(JSON.stringify({
    type: "audioPlayback",
    payload: { status, target: isWidgetWindow ? "widget" : "obs", media },
  }));
  lastAudioPlaybackReport = reportKey;
}

function loadYoutubeApi() {
  if (!youtubePlayerElement) {
    return Promise.reject(new Error("YouTube player element is unavailable"));
  }
  if (window.YT?.Player) return Promise.resolve(window.YT);
  if (youtubeApiPromise) return youtubeApiPromise;

  youtubeApiPromise = new Promise((resolve, reject) => {
    const script = document.createElement("script");
    const previousReady = window.onYouTubeIframeAPIReady;
    const timeout = window.setTimeout(failed, 10_000);
    function cleanup() {
      window.clearTimeout(timeout);
      script.removeEventListener("error", failed);
      if (window.onYouTubeIframeAPIReady === ready) window.onYouTubeIframeAPIReady = previousReady;
    }
    function failed() {
      cleanup();
      script.remove();
      reject(new Error("YouTube player API failed to load"));
    }
    function ready() {
      try {
        if (typeof previousReady === "function") previousReady();
      } finally {
        if (window.YT?.Player) {
          cleanup();
          resolve(window.YT);
        } else {
          failed();
        }
      }
    }
    window.onYouTubeIframeAPIReady = ready;
    script.src = "https://www.youtube.com/iframe_api";
    script.async = true;
    script.addEventListener("error", failed);
    document.head.appendChild(script);
  }).catch((error) => {
    youtubeApiPromise = undefined;
    throw error;
  });
  return youtubeApiPromise;
}

function decodeBasicHtmlEntities(value) {
  return String(value ?? "")
    .replace(/&#x([0-9a-f]+);/gi, (match, hex) => {
      const code = Number.parseInt(hex, 16);
      try {
        return Number.isFinite(code) ? String.fromCodePoint(code) : match;
      } catch {
        return match;
      }
    })
    .replace(/&#(\d+);/g, (match, dec) => {
      const code = Number(dec);
      try {
        return Number.isFinite(code) ? String.fromCodePoint(code) : match;
      } catch {
        return match;
      }
    })
    .replace(/&quot;/g, "\"")
    .replace(/&apos;/g, "'")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&");
}

function showYoutubeCredit(payload = {}) {
  if ((relayMode !== "youtube" && !isWidgetWindow) || !youtubeCreditElement) return;
  window.clearTimeout(youtubeCreditTimer);
  youtubeCreditTimer = undefined;
  const title = decodeBasicHtmlEntities(payload.title || "").trim();
  const channel = decodeBasicHtmlEntities(payload.channelTitle || "").trim();
  const primary = title;
  youtubeCreditRequester = decodeBasicHtmlEntities(payload.requestedBy || "").trim();
  if (!primary && !(config.showAuthor && youtubeCreditRequester)) {
    hideYoutubeCredit();
    return;
  }
  youtubeCreditElement.classList.toggle("youtube-credit--widget", isWidgetWindow);
  if (youtubeCreditChannelElement) {
    youtubeCreditChannelElement.textContent = primary;
    youtubeCreditChannelElement.hidden = !primary;
  }
  updateYoutubeCreditAuthor();
  if (isWidgetWindow) {
    if (youtubeCreditSourceElement) {
      youtubeCreditSourceElement.textContent = channel;
      youtubeCreditSourceElement.hidden = !channel;
    }
    const start = Math.max(0, Number(payload.startSeconds) || 0);
    const configuredEnd = Number(payload.endSeconds);
    const duration = Number(payload.durationSeconds);
    const end = Number.isFinite(configuredEnd) && configuredEnd > start
      ? configuredEnd
      : Math.max(start, Number.isFinite(duration) ? duration : 0);
    youtubeCreditRange = end > start ? { start, end } : undefined;
    updateYoutubeCreditProgress();
  }
  youtubeCreditElement.hidden = false;
  youtubeCreditElement.setAttribute("aria-hidden", "false");
  youtubeCreditElement.classList.add("is-visible");
}

function updateYoutubeCreditAuthor() {
  if (!youtubeCreditAddedElement) return;
  const requester = config.showAuthor ? youtubeCreditRequester : "";
  const label = youtubeAddedByLabels[interfaceLanguage] || youtubeAddedByLabels.en;
  youtubeCreditAddedElement.textContent = requester ? `${label} ${requester}` : "";
  youtubeCreditAddedElement.hidden = !requester;
}

function updateYoutubeCreditProgress() {
  window.clearTimeout(youtubeCreditTimer);
  youtubeCreditTimer = undefined;
  if (!isWidgetWindow || !youtubeCreditRange) {
    if (youtubeCreditTimeElement) youtubeCreditTimeElement.hidden = true;
    if (youtubeCreditProgressFillElement) youtubeCreditProgressFillElement.style.width = "0%";
    return;
  }
  const { start, end } = youtubeCreditRange;
  const playerTime = Number(youtubePlayer?.getCurrentTime?.());
  const current = Math.min(end, Math.max(start, Number.isFinite(playerTime) ? playerTime : start));
  const percent = ((current - start) / (end - start)) * 100;
  if (youtubeCreditTimeElement) {
    youtubeCreditTimeElement.textContent = `${formatAudioClock(current)} → ${formatAudioClock(end)}`;
    youtubeCreditTimeElement.hidden = false;
  }
  if (youtubeCreditProgressFillElement) {
    youtubeCreditProgressFillElement.style.width = `${percent.toFixed(2)}%`;
  }
  youtubeCreditTimer = window.setTimeout(updateYoutubeCreditProgress, 1000);
}

function hideYoutubeCredit() {
  if (!youtubeCreditElement) return;
  window.clearTimeout(youtubeCreditTimer);
  youtubeCreditTimer = undefined;
  youtubeCreditRange = undefined;
  youtubeCreditRequester = "";
  youtubeCreditElement.classList.remove("is-visible");
  youtubeCreditElement.classList.remove("youtube-credit--widget");
  youtubeCreditElement.hidden = true;
  youtubeCreditElement.setAttribute("aria-hidden", "true");
  if (youtubeCreditChannelElement) {
    youtubeCreditChannelElement.textContent = "";
    youtubeCreditChannelElement.hidden = false;
  }
  if (youtubeCreditSourceElement) {
    youtubeCreditSourceElement.textContent = "";
    youtubeCreditSourceElement.hidden = true;
  }
  if (youtubeCreditAddedElement) {
    youtubeCreditAddedElement.textContent = "";
    youtubeCreditAddedElement.hidden = false;
  }
  if (youtubeCreditTimeElement) {
    youtubeCreditTimeElement.textContent = "";
    youtubeCreditTimeElement.hidden = true;
  }
  if (youtubeCreditProgressFillElement) youtubeCreditProgressFillElement.style.width = "0%";
}

function youtubePlaybackEnd(playback) {
  const start = Math.max(0, Number(playback?.startSeconds) || 0);
  const configuredEnd = Number(playback?.endSeconds);
  if (Number.isFinite(configuredEnd) && configuredEnd > start) return configuredEnd;
  const duration = Number(playback?.durationSeconds);
  return Number.isFinite(duration) && duration > start ? duration : undefined;
}

function youtubePlaybackPosition(playback, now = Date.now()) {
  const start = Math.max(0, Number(playback?.startSeconds) || 0);
  const startedAt = Number(playback?.serverStartedAtMs);
  const elapsed = Number.isFinite(startedAt) && startedAt > 0
    ? Math.max(0, (now - startedAt) / 1000)
    : 0;
  const position = start + elapsed;
  const end = youtubePlaybackEnd(playback);
  return Number.isFinite(end) ? Math.min(end, position) : position;
}

function clearYoutubePlaybackSync() {
  window.clearTimeout(youtubeSyncTimer);
  youtubeSyncTimer = undefined;
}

function syncYoutubePlayback() {
  const playback = youtubeActivePlayback;
  if (
    !youtubePlayerReady
    || !youtubePlayer
    || !playback
    || playback.generation !== youtubeGeneration
    || playback.playbackId !== youtubePlaybackId
    || !Number.isFinite(Number(playback.serverStartedAtMs))
    || typeof youtubePlayer.getCurrentTime !== "function"
    || typeof youtubePlayer.seekTo !== "function"
  ) return;
  const actual = Number(youtubePlayer.getCurrentTime());
  if (!Number.isFinite(actual)) return;
  const expected = youtubePlaybackPosition(playback);
  if (Math.abs(expected - actual) <= YOUTUBE_SYNC_TOLERANCE_SECONDS) return;
  youtubePlayer.seekTo(expected, true);
}

function scheduleYoutubePlaybackSync() {
  clearYoutubePlaybackSync();
  if (
    !youtubeActivePlayback
    || !Number.isFinite(Number(youtubeActivePlayback.serverStartedAtMs))
  ) return;
  youtubeSyncTimer = window.setTimeout(() => {
    youtubeSyncTimer = undefined;
    syncYoutubePlayback();
    scheduleYoutubePlaybackSync();
  }, YOUTUBE_SYNC_INTERVAL_MS);
}

// A player that never starts (blocked embed, frozen iframe, stuck buffering)
// would hold the media stage for the whole track: this page ends it as failed.
const YOUTUBE_START_TIMEOUT_MS = 20000;
let youtubeStartTimer;

function armYoutubeStartWatchdog(playbackId, generation) {
  window.clearTimeout(youtubeStartTimer);
  youtubeStartTimer = window.setTimeout(() => {
    youtubeStartTimer = undefined;
    if (finishYoutubePlayback(playbackId, generation, false)) playDeferredYoutubeOrNextMedia();
  }, YOUTUBE_START_TIMEOUT_MS);
}

function clearYoutubeStartWatchdog() {
  window.clearTimeout(youtubeStartTimer);
  youtubeStartTimer = undefined;
}

function loadYoutubePendingPlayback() {
  if (
    !youtubePlayerReady
    || !youtubePlayer
    || !youtubePendingPlayback
    || youtubePendingPlayback.generation !== youtubeGeneration
    || typeof youtubePlayer.loadVideoById !== "function"
  ) return;
  const pending = youtubePendingPlayback;
  const end = youtubePlaybackEnd(pending);
  if (Number.isFinite(end) && youtubePlaybackPosition(pending) >= end) {
    youtubePendingPlayback = undefined;
    finishYoutubePlayback(pending.playbackId, pending.generation, true);
    return;
  }
  youtubePendingPlayback = undefined;
  youtubeActivePlayback = pending;
  const options = {
    videoId: pending.videoId,
    startSeconds: youtubePlaybackPosition(pending),
  };
  if (Number.isFinite(end) && end > options.startSeconds) options.endSeconds = end;
  showYoutubeCredit(pending);
  armYoutubeStartWatchdog(pending.playbackId, pending.generation);
  youtubePlayer.loadVideoById(options);
  if (typeof youtubePlayer.playVideo === "function") youtubePlayer.playVideo();
  scheduleYoutubePlaybackSync();
}

function applyYoutubeAudioSettings() {
  if (!youtubePlayer) return;
  const muted = isWidgetWindow && !config.widgetSoundEnabled;
  if (muted) youtubePlayer.mute?.();
  else youtubePlayer.unMute?.();
  youtubePlayer.setVolume?.(
    muted ? 0 : Math.min(100, Math.max(0, Number(config.mediaVolume) || 0)) * reactionMusicFactor,
  );
}

function allowYoutubeAutoplay() {
  const frame = youtubePlayer?.getIframe?.();
  if (!frame?.setAttribute) return;
  frame.setAttribute("allow", "autoplay; encrypted-media; picture-in-picture");
  frame.setAttribute("referrerpolicy", "strict-origin-when-cross-origin");
}

/** Soft CC / annotations off. Burned-in hardsubs in the video file cannot be removed. */
function disableYoutubeCaptions() {
  if (!youtubePlayer) return;
  try {
    youtubePlayer.unloadModule?.("captions");
  } catch {
    // Optional API; ignore when unavailable.
  }
  try {
    youtubePlayer.setOption?.("captions", "track", {});
  } catch {
    // Optional API; ignore when unavailable.
  }
}

function unloadYoutubePlayer() {
  clearYoutubeStartWatchdog();
  clearYoutubePlaybackSync();
  hideYoutubeCredit();
  if (youtubePlayer) {
    try {
      if (typeof youtubePlayer.stopVideo === "function") youtubePlayer.stopVideo();
    } catch {
      // Ignore stop failures during teardown.
    }
    try {
      const frame = youtubePlayer.getIframe?.();
      if (frame) {
        // Blank the iframe before destroy so OBS/CEF drops the last frame / chrome.
        try {
          frame.src = "about:blank";
        } catch {
          // Ignore navigation failures on a tearing-down frame.
        }
        frame.removeAttribute("src");
        frame.style.display = "none";
        frame.setAttribute("aria-hidden", "true");
      }
    } catch {
      // Optional API; continue with destroy.
    }
    try {
      if (typeof youtubePlayer.destroy === "function") youtubePlayer.destroy();
    } catch {
      // Ignore destroy failures; still clear local state below.
    }
  }
  youtubePlayer = undefined;
  youtubePlayerReady = false;

  // Nuclear unload for OBS Browser Source: destroy alone can leave compositor
  // cache (play button corner chrome). Replace the host node with a fresh shell.
  const host = youtubePlayerElement || document.querySelector("#youtube-player");
  if (host?.parentNode) {
    const next = document.createElement("div");
    next.id = "youtube-player";
    next.className = "youtube-player";
    next.setAttribute("aria-hidden", "true");
    host.parentNode.replaceChild(next, host);
    youtubePlayerElement = next;
  } else if (host) {
    host.classList.remove("youtube-player--obs");
    host.setAttribute("aria-hidden", "true");
    host.style.display = "none";
    if (typeof host.replaceChildren === "function") host.replaceChildren();
    else host.innerHTML = "";
    youtubePlayerElement = host;
  }
}

function createYoutubePlayer() {
  if (!youtubePlayerElement || youtubePlayer || !window.YT?.Player) return;
  // Dedicated OBS /youtube and the combined Windows widget show the full video.
  const showVideo = relayMode === "youtube" || isWidgetWindow;
  const playbackId = youtubePendingPlayback?.playbackId || youtubePlaybackId;
  const generation = youtubePendingPlayback?.generation || youtubeGeneration;
  let createdPlayer;
  const isCurrentPlayer = () => (
    createdPlayer === youtubePlayer
    && playbackId === youtubePlaybackId
    && generation === youtubeGeneration
  );
  youtubePlayerReady = false;
  youtubePlayerElement.style.display = "";
  if (showVideo) {
    youtubePlayerElement.classList.add("youtube-player--obs");
    youtubePlayerElement.setAttribute("aria-hidden", "false");
  }
  createdPlayer = new window.YT.Player(youtubePlayerElement.id || "youtube-player", {
    width: showVideo ? "100%" : "1",
    height: showVideo ? "100%" : "1",
    playerVars: {
      autoplay: 1,
      cc_load_policy: 0,
      controls: 0,
      disablekb: 1,
      fs: 0,
      iv_load_policy: 3,
      modestbranding: 1,
      mute: 1,
      origin: window.location.origin,
      playsinline: 1,
      rel: 0,
    },
    events: {
      onReady: () => {
        if (!isCurrentPlayer()) return;
        youtubePlayerReady = true;
        allowYoutubeAutoplay();
        disableYoutubeCaptions();
        // Mute first so OBS/CEF autoplay is allowed, then apply intended volume.
        youtubePlayer.mute?.();
        loadYoutubePendingPlayback();
        applyYoutubeAudioSettings();
        syncYoutubePlayback();
      },
      onStateChange: (event) => {
        if (!isCurrentPlayer()) return;
        // Playing or paused: the player works, the start watchdog can stop.
        if (event.data === (window.YT?.PlayerState?.PAUSED ?? 2)) clearYoutubeStartWatchdog();
        if (event.data === (window.YT?.PlayerState?.PLAYING ?? 1)) {
          clearYoutubeStartWatchdog();
          allowYoutubeAutoplay();
          disableYoutubeCaptions();
          applyYoutubeAudioSettings();
          syncYoutubePlayback();
          scheduleYoutubePlaybackSync();
          return;
        }
        if (event.data === (window.YT?.PlayerState?.BUFFERING ?? 3)) {
          syncYoutubePlayback();
          scheduleYoutubePlaybackSync();
          return;
        }
        if (event.data === window.YT?.PlayerState?.ENDED) {
          finishYoutubePlayback(playbackId, generation, true);
        }
      },
      onError: () => {
        // A failed embed (e.g. OBS still on 127.0.0.1 getting YouTube error 150) reports
        // completed: false; the server ends the track only when no other output plays it.
        if (finishYoutubePlayback(playbackId, generation, false)) {
          playDeferredYoutubeOrNextMedia();
        }
      },
    },
  });
  youtubePlayer = createdPlayer;
  // Covers an iframe that never reports ready.
  if (playbackId) armYoutubeStartWatchdog(playbackId, generation);
}

/** `completed` is false when this page could not play the track (embed or API failure). */
function finishYoutubePlayback(playbackId, generation, completed = true) {
  if (!playbackId || playbackId !== youtubePlaybackId || generation !== youtubeGeneration) return false;
  if (
    !isPreview
    && (outputClient === "obs" || outputClient === "widget")
    && socket?.readyState === 1
  ) {
    socket.send(JSON.stringify({ type: "musicEnded", payload: { playbackId, completed } }));
  }
  youtubePendingPlayback = undefined;
  youtubeActivePlayback = undefined;
  youtubePlaybackId = undefined;
  unloadYoutubePlayer();
  syncMediaStageBusy();
  // Server may reply with musicPlay (next queued track) or musicIdle (resume media).
  // Do not advance media here — that would race a following MusicPlay.
  return true;
}

function removeDeferredYoutubePlayback(playbackId) {
  if (!playbackId) return false;
  const previousLength = deferredYoutubeQueue.length;
  deferredYoutubeQueue = deferredYoutubeQueue.filter(
    (playback) => playback.playbackId !== playbackId,
  );
  return deferredYoutubeQueue.length !== previousLength;
}

function stopYoutubePlayback(playbackId) {
  const removedDeferred = removeDeferredYoutubePlayback(playbackId);
  const activeId = youtubePlaybackId || youtubePendingPlayback?.playbackId;
  if (playbackId && activeId !== playbackId) {
    return removedDeferred;
  }
  if (!activeId && !youtubePlayer) {
    return removedDeferred;
  }
  youtubeGeneration += 1;
  youtubePendingPlayback = undefined;
  youtubeActivePlayback = undefined;
  youtubePlaybackId = undefined;
  unloadYoutubePlayer();
  syncMediaStageBusy();
  return true;
}

function mediaStageOccupied() {
  return Boolean(
    currentMedia
    || youtubePlaybackId
    || youtubePendingPlayback
    || mediaStageClaimPending
  );
}

function syncMediaStageBusy() {
  if (isPreview || socket?.readyState !== 1) return;
  const busy = mediaStageOccupied();
  if (busy === reportedMediaStageBusy) return;
  reportedMediaStageBusy = busy;
  // Clear optimistic local grant when we release; peer occupancy arrives via stageClock.
  if (!busy) mediaBusy = false;
  socket.send(JSON.stringify({
    type: "stageClock",
    payload: { lane: "media", busy },
  }));
}

function mediaStageBlocked() {
  // musicBusy: YouTube jukebox. Text cards have their own place on screen.
  // Peer mediaBusy: Discord file audio on /audios, or Windows Now Playing
  // reporting the media lane — ignore our own occupancy echo.
  return musicBusy || (mediaBusy && !mediaStageOccupied());
}

function youtubeStageBlocked() {
  // Ignore our own media-lane report while we already hold YouTube on this page.
  return mediaBusy && !mediaStageOccupied();
}

function resolveMediaStageClaim() {
  if (!mediaStageClaimPending) return;
  if (
    (lastStageClockPayload.granted === false && lastStageClockPayload.lane === "media")
    || musicBusy
  ) {
    mediaStageClaimPending = false;
    reportedMediaStageBusy = false;
    return;
  }
  if (!mediaBusy) return;
  activateQueuedMedia();
  mediaStageClaimPending = false;
  syncMediaStageBusy();
}

function playDeferredYoutubeOrNextMedia() {
  if (
    !stageClockReady
    || currentMedia
    || youtubePlaybackId
    || mediaStageClaimPending
  ) return;
  if (deferredYoutubeQueue.length > 0) {
    if (youtubeStageBlocked()) return;
    const next = deferredYoutubeQueue.shift();
    beginYoutubeMusic(next);
    return;
  }
  if (mediaStageBlocked()) return;
  showNextMedia();
}

function activateQueuedMedia() {
  if (
    !stageClockReady
    || (isWidgetWindow && !widgetPlaybackVisible)
    || currentMedia
    || youtubePlaybackId
    || musicBusy
    || !mediaClockReady
  ) {
    syncMediaStageBusy();
    return;
  }
  if (deferredYoutubeQueue.length > 0) {
    playDeferredYoutubeOrNextMedia();
    return;
  }
  if (queue.length === 0) {
    syncMediaStageBusy();
    return;
  }
  currentMedia = queue.shift();
  const generation = ++playbackGeneration;
  setAuthor(currentMedia);
  setMediaText(currentMedia);
  syncMediaStageBusy();
  if (isCoordinatedMedia(currentMedia) && !outputLeaseHeld) {
    waitingForOutputLease = true;
    requestOutputLease();
    return;
  }
  startCurrentMedia(generation);
}

function beginYoutubeMusic(payload = {}) {
  const videoId = typeof payload.videoId === "string" ? payload.videoId : "";
  const playbackId = typeof payload.playbackId === "string" ? payload.playbackId : "";
  if (!/^[A-Za-z0-9_-]{11}$/.test(videoId) || !playbackId) return;

  // Only interrupt other YouTube / stray media when actually starting playback.
  // Media must not be interrupted when we are deferring (handled in startYoutubeMusic).
  if (youtubePlaybackId || youtubePendingPlayback) {
    stopYoutubePlayback();
  }

  const generation = ++youtubeGeneration;
  youtubePlaybackId = playbackId;
  youtubePendingPlayback = { ...payload, videoId, playbackId, generation };
  syncMediaStageBusy();
  loadYoutubeApi()
    .then(() => {
      if (generation !== youtubeGeneration || !youtubePendingPlayback) return;
      createYoutubePlayer();
      loadYoutubePendingPlayback();
    })
    .catch(() => {
      if (finishYoutubePlayback(playbackId, generation, false)) playDeferredYoutubeOrNextMedia();
    });
}

function startYoutubeMusic(payload = {}) {
  // Discord file audio stays on /audios. YouTube uses /youtube in OBS and the
  // combined media widget on Windows.
  if (isPreview || !["youtube", "all"].includes(relayMode)) return;
  const videoId = typeof payload.videoId === "string" ? payload.videoId : "";
  const playbackId = typeof payload.playbackId === "string" ? payload.playbackId : "";
  if (!/^[A-Za-z0-9_-]{11}$/.test(videoId) || !playbackId) return;

  // While media holds the stage, queue YouTube instead of interrupting it.
  // `mediaBusy` covers peer OBS iframes (/medias) that share the stage clock.
  if (!stageClockReady || currentMedia || youtubeStageBlocked()) {
    if (deferredYoutubeQueue.length >= DEFERRED_YOUTUBE_LIMIT) return;
    deferredYoutubeQueue.push({ ...payload, videoId, playbackId });
    return;
  }

  beginYoutubeMusic(payload);
}

function sendOutputLeaseState(busy) {
  if (
    !coordinatesSplitOutputs
    || socket?.readyState !== 1
  ) return;
  socket.send(JSON.stringify({ type: "mediaClock", payload: { busy } }));
}

function isCoordinatedMedia(media) {
  return (relayMode === "visual" && VISUAL_MEDIA_KINDS.has(media?.kind))
    || (relayMode === "audio" && media?.kind === "audio");
}

function opposingOutputBusy() {
  return relayMode === "visual" ? audioOutputBusy : videoOutputBusy;
}

function requestOutputLease() {
  if (
    !waitingForOutputLease
    || outputLeaseHeld
    || outputLeasePending
    || !mediaClockReady
    || opposingOutputBusy()
    || socket?.readyState !== 1
  ) return;
  outputLeasePending = true;
  sendOutputLeaseState(true);
}

function releaseOutputLease() {
  const shouldNotifyServer = outputLeaseHeld || outputLeasePending;
  outputLeaseHeld = false;
  outputLeasePending = false;
  if (shouldNotifyServer) sendOutputLeaseState(false);
}

function mediaSources(media) {
  if (media.cachedMediaId) {
    return [`/media-cache/${encodeURIComponent(media.cachedMediaId)}?secret=${encodeURIComponent(relaySecret)}`];
  }
  if (media.kind === "audio" && media.audioId) {
    return [`/media-audio/${encodeURIComponent(media.audioId)}?secret=${encodeURIComponent(relaySecret)}`];
  }
  return [media.url, media.proxyUrl].filter(
    (source, index, sources) => source && sources.indexOf(source) === index,
  );
}

function setAudioArtwork(media) {
  audioArtworkElement.onerror = () => {
    audioArtworkElement.onerror = null;
    audioArtworkElement.src = FALLBACK_AVATAR;
  };
  audioArtworkElement.src = media.artworkId
    ? `/media-artwork/${encodeURIComponent(media.artworkId)}?secret=${encodeURIComponent(relaySecret)}`
    : FALLBACK_AVATAR;
}

function formatAudioClock(seconds) {
  const total = Math.max(0, Math.floor(Number(seconds) || 0));
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

function clearAudioTransport() {
  if (audioTimeElement) {
    audioTimeElement.textContent = "";
    audioTimeElement.hidden = true;
  }
  if (audioProgressFillElement) audioProgressFillElement.style.width = "0%";
  if (audioProgressElement) {
    audioProgressElement.hidden = true;
    audioProgressElement.setAttribute("aria-valuenow", "0");
  }
}

function updateAudioTransport(playbackElement = audioElement) {
  if (!audioTimeElement || !audioProgressElement || !audioProgressFillElement) return;
  const duration = Number(playbackElement?.duration);
  if (!Number.isFinite(duration) || duration <= 0) {
    clearAudioTransport();
    return;
  }
  const current = Math.min(duration, Math.max(0, Number(playbackElement.currentTime) || 0));
  const percent = Math.min(100, Math.max(0, (current / duration) * 100));
  audioTimeElement.textContent = `${formatAudioClock(current)} → ${formatAudioClock(duration)}`;
  audioTimeElement.hidden = false;
  audioProgressFillElement.style.width = `${percent}%`;
  audioProgressElement.hidden = false;
  audioProgressElement.setAttribute("aria-valuenow", String(Math.round(percent)));
}

function setAuthor(media) {
  const audio = media?.kind === "audio";
  const shown = config.showAuthor && Boolean(media?.author);
  // Audio shows it inside its card, the other media in the card under them.
  if (audioAuthorElement) setIdentity(audioIdentity, audio && shown ? media : undefined);
  setIdentity(mediaIdentity, !audio && shown ? media : undefined);
  syncMediaCredit();
}

/** Discord-style identity: avatar, name, server tag and time sent. */
function setIdentity(parts, media) {
  parts.root.hidden = !media;
  parts.avatar.hidden = !media;
  parts.name.textContent = media ? media.author.username : "";
  if (media) {
    parts.avatar.onerror = () => {
      parts.avatar.onerror = null;
      parts.avatar.src = FALLBACK_AVATAR;
    };
    parts.avatar.src = media.author.displayAvatarUrl || FALLBACK_AVATAR;
  } else {
    parts.avatar.onerror = null;
    parts.avatar.removeAttribute("src");
  }
  const tag = media && typeof media.guildTag?.name === "string" ? media.guildTag.name.trim() : "";
  parts.tagName.textContent = tag;
  parts.tag.hidden = !tag;
  const badge = tag && typeof media.guildTag.badgeUrl === "string" ? media.guildTag.badgeUrl : "";
  parts.badge.hidden = !badge;
  parts.badge.onerror = badge ? () => { parts.badge.hidden = true; } : null;
  if (badge) parts.badge.src = badge;
  else parts.badge.removeAttribute("src");
  const sentAt = Number(media?.timestamp);
  parts.time.textContent = sentAt > 0 ? sentTime(sentAt) : "";
  parts.time.hidden = !parts.time.textContent;
}

/** Hour and minute in the interface language, 24-hour (14:30) or 12-hour (2:30 PM). */
function sentTime(timestamp) {
  const hour12 = Boolean(config.clock12h);
  const options = { hour: hour12 ? "numeric" : "2-digit", minute: "2-digit", hour12 };
  try {
    return new Date(timestamp).toLocaleTimeString(interfaceLanguage, options);
  } catch {
    // A malformed language tag from the URL: the system language instead.
    return new Date(timestamp).toLocaleTimeString([], options);
  }
}

/** The card under the media shows when it has a text or an author. */
function syncMediaCredit() {
  creditElement.hidden = authorElement.hidden && mediaTextElement.hidden;
}

function setMediaText(media) {
  const enabled = isWidgetWindow ? config.showMediaTextWidget : config.showMediaTextObs;
  const text = enabled && typeof media?.text === "string" ? media.text.trim() : "";
  const isAudio = media?.kind === "audio";
  mediaTextElement.textContent = isAudio ? "" : text;
  mediaTextElement.hidden = isAudio || !text;
  syncMediaCredit();
  audioMediaTextElement.textContent = isAudio ? text : "";
  audioMediaTextElement.hidden = !isAudio || !text;
  audioMediaTextElement.classList.toggle(
    "is-visible",
    isAudio && Boolean(text) && (isPreview || activeVisual?.classList.contains("is-visible")),
  );
}

function clearMediaTextPlacement() {
  creditElement.style.left = "";
  creditElement.style.top = "";
  creditElement.style.width = "";
}

function positionAudioCard() {
  if (!audioCardElement.style) return;
  // The same geometry that sets --content-scale; the transform is often mid-transition
  // here, so the size is the layout box times the settled scale.
  const geometry = outputGeometry();
  const scale = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--content-scale")) || 1;
  const placement = RelayLayout.position(audioCardElement.offsetWidth * scale, audioCardElement.offsetHeight * scale,
    window.innerWidth, window.innerHeight, geometry);
  audioCardElement.style.left = placement ? placement.left + "px" : "";
  audioCardElement.style.right = placement ? "auto" : "";
  audioCardElement.style.top = placement ? placement.top + "px" : "";
  audioCardElement.style.transformOrigin = placement ? "left top" : "";
}

function positionMediaText() {
  positionAudioCard();
  if (activeVisual === imageElement) {
    fitVisualToViewport(imageElement, imageElement.naturalWidth, imageElement.naturalHeight);
  } else if (activeVisual === videoElement) {
    fitVisualToViewport(videoElement, videoElement.videoWidth, videoElement.videoHeight, VIDEO_COMPOSITOR_INSET_PX);
  }
}

function showPreview() {
  const sample = widgetParameters.get("sample");
  if (sample === "music" && youtubeCreditElement) {
    // Panel preview of the OBS YouTube video and "Now playing" card (Size and crop).
    youtubePlayerElement?.classList.add("youtube-player--obs", "youtube-player--sample");
    if (youtubeCreditChannelElement) youtubeCreditChannelElement.textContent = `Relay — ${playbackLabel("nowPlaying")}`;
    youtubeCreditRequester = "Relay";
    updateYoutubeCreditAuthor();
    youtubeCreditElement.hidden = false;
    youtubeCreditElement.classList.add("is-visible");
    return;
  }
  if (sample === "audio") {
    audioCardElement.hidden = false;
    audioTitleElement.textContent = "Relay audio test";
    audioArtistElement.textContent = "Relay"; audioArtistElement.hidden = false;
    audioArtworkElement.src = "/output-samples/landscape";
    audioCardElement.classList.add("is-visible");
    activeVisual = audioCardElement;
    setAuthor({ kind: "audio", author: { username: "Relay", displayAvatarUrl: FALLBACK_AVATAR } });
    positionMediaText();
    return;
  }
  if (sample === "video") {
    activeVisual = videoElement;
    videoElement.muted = true; videoElement.loop = true;
    videoElement.onloadeddata = () => { positionMediaText(); videoElement.classList.add("is-visible"); };
    if (!videoElement.src.endsWith("/output-samples/video")) {
      videoElement.src = "/output-samples/video";
      videoElement.play().catch(() => {});
    }
    setAuthor({ author: { username: "Relay", displayAvatarUrl: FALLBACK_AVATAR } });
    positionMediaText();
    return;
  }
  activeVisual = imageElement;
  imageElement.onload = positionMediaText;
  imageElement.src = ["portrait", "landscape", "gif"].includes(sample) ? "/output-samples/" + sample : FALLBACK_AVATAR;
  imageElement.alt = "Relay preview";
  imageElement.style.width = "auto";
  imageElement.style.height = "100%";
  imageElement.classList.add("is-visible");
  setAuthor({
    author: {
      username: previewLabels[interfaceLanguage] || previewLabels.en,
      displayAvatarUrl: FALLBACK_AVATAR,
    },
  });
  setMediaText({
    text: previewCaptionLabels[interfaceLanguage] || previewCaptionLabels.en,
  });
  positionMediaText();
}

function mediaLayout(width, height, viewportWidth, viewportHeight, scale, footerHeight, insetPx = 0, geometry = {}) {
  const margin = Math.max(12, insetPx);
  const custom = geometry.anchor && geometry.anchor !== "legacy";
  const marginX = custom ? Math.max(insetPx, Number(geometry.marginX) || 0) : margin;
  const marginY = custom ? Math.max(insetPx, Number(geometry.marginY) || 0) : margin;
  // Maximum media size: the media fits in this share of the area (Rust `max_size`).
  const share = Math.min(100, Math.max(10, Number(geometry.maxSize) || 100)) / 100;
  const areaHeight = Math.max(1, viewportHeight - marginY * 2 - footerHeight);
  const availableWidth = Math.max(1, (viewportWidth - marginX * 2) * share);
  const availableHeight = Math.max(1, areaHeight * share);
  const ratio = Math.min(availableWidth / width, availableHeight / height);
  const displayedWidth = width * ratio;
  const displayedHeight = height * ratio;
  // "Current layout" keeps a smaller media on the right, centred in the height.
  return {
    width: displayedWidth / scale, height: displayedHeight / scale,
    centerY: marginY + areaHeight / 2,
    left: viewportWidth - displayedWidth - marginX,
    bottom: marginY + (areaHeight + displayedHeight) / 2,
    displayedWidth,
  };
}

function fitVisualToViewport(element, width, height, insetPx = 0) {
  if (!width || !height || !window.innerWidth || !window.innerHeight) return;
  const rootStyle = getComputedStyle(document.documentElement);
  const scale = Math.max(0.5, Number.parseFloat(rootStyle.getPropertyValue("--content-scale")) || 1);
  const fontScale = Number.parseFloat(rootStyle.getPropertyValue("--font-scale")) || 1;
  // The glued card: its padding, then the name line (two under a narrow
  // media) and three caption lines, which grow with the text size, beside a
  // 40 px avatar.
  const lines = (mediaTextElement.hidden ? 0 : 64) + (authorElement.hidden ? 0 : 42);
  const avatar = authorElement.hidden ? 0 : 40;
  const creditHeight = creditElement.hidden ? 0 : (24 + Math.max(avatar, lines * fontScale)) * scale;
  const geometry = isWidgetWindow ? config.mediaWidgetGeometry : config.mediaObsGeometry;
  const layout = mediaLayout(width, height, window.innerWidth, window.innerHeight,
    scale, creditHeight, insetPx, geometry);
  const placement = RelayLayout.position(layout.displayedWidth, layout.height * scale + creditHeight,
    window.innerWidth, window.innerHeight, geometry);
  if (placement) {
    layout.left = placement.left;
    layout.centerY = placement.top + layout.height * scale / 2;
    layout.bottom = placement.top + layout.height * scale;
  }
  element.style.width = layout.width + "px";
  element.style.height = layout.height + "px";
  element.style.top = layout.centerY + "px";
  element.style.left = (layout.left + layout.displayedWidth / 2) + "px";
  // Glued to the media's bottom edge, at its width. A narrow media gets a
  // wider card so the name fits: centred under it, or flush with the media
  // edge nearest the screen edge, and always on screen.
  const creditWidth = Math.min(window.innerWidth / scale, Math.max(layout.displayedWidth / scale, MIN_CREDIT_WIDTH_PX));
  const shownWidth = creditWidth * scale;
  const fits = (left) => left >= 0 && left + shownWidth <= window.innerWidth;
  const creditLeft = [
    layout.left + (layout.displayedWidth - shownWidth) / 2,
    layout.left + layout.displayedWidth - shownWidth,
    layout.left,
  ].find(fits) ?? Math.max(0, window.innerWidth - shownWidth);
  element.classList.toggle("has-credit", !creditElement.hidden);
  creditElement.classList.toggle("is-wider", shownWidth > layout.displayedWidth + 0.5);
  creditElement.style.left = creditLeft + "px";
  creditElement.style.top = layout.bottom + "px";
  creditElement.style.width = creditWidth + "px";
}

// The OBS /youtube page (and its panel preview) has its own size and place.
const isMusicObsOutput = !isWidgetWindow
  && (relayMode === "youtube" || (isPreview && widgetParameters.get("sample") === "music"));

function outputGeometry() {
  return isWidgetWindow
    ? config.mediaWidgetGeometry
    : isMusicObsOutput ? config.musicObsGeometry : config.mediaObsGeometry;
}

function applyOutputGeometry() {
  const geometry = outputGeometry();
  const crop = (value) => Math.min(40, Math.max(0, Number(value) || 0));
  // Widget: never zoom past 100% — that was cropping images at the edges.
  let scale = Math.min(400, Math.max(50, Number(geometry?.contentScale) || 100));
  if (isWidgetWindow) {
    scale = Math.min(scale, 100);
  }
  const rootStyle = document.documentElement.style;
  // Windows media widget always shows the full frame (no user crop); the OBS
  // YouTube page crops the video itself, not the whole canvas.
  if (isWidgetWindow || isMusicObsOutput) {
    rootStyle.setProperty("--crop-top", "0%");
    rootStyle.setProperty("--crop-right", "0%");
    rootStyle.setProperty("--crop-bottom", "0%");
    rootStyle.setProperty("--crop-left", "0%");
  } else {
    rootStyle.setProperty("--crop-top", `${crop(geometry?.cropTop)}%`);
    rootStyle.setProperty("--crop-right", `${crop(geometry?.cropRight)}%`);
    rootStyle.setProperty("--crop-bottom", `${crop(geometry?.cropBottom)}%`);
    rootStyle.setProperty("--crop-left", `${crop(geometry?.cropLeft)}%`);
  }
  rootStyle.setProperty("--content-scale", String(scale / 100));
  if (isMusicObsOutput) {
    placeYoutubeCredit(geometry, scale / 100);
    placeYoutubeVideo(config.musicVideoObsGeometry);
  }
}

/**
 * Scales, anchors and crops the OBS YouTube video. The YouTube API recreates the
 * player for each video, so the setting lives in CSS variables on the page.
 */
function placeYoutubeVideo(geometry = {}) {
  const rootStyle = document.documentElement.style;
  const scale = Math.min(400, Math.max(10, Number(geometry?.contentScale) || 100)) / 100;
  const anchor = geometry?.anchor && geometry.anchor !== "legacy" ? geometry.anchor : "center";
  const margin = (value) => Math.min(200, Math.max(0, Number(value) || 0));
  const crop = (value) => Math.min(40, Math.max(0, Number(value) || 0));
  const horizontal = anchor.endsWith("Left") ? "left" : anchor.endsWith("Right") ? "right" : "center";
  const vertical = anchor.startsWith("top") ? "top" : anchor.startsWith("bottom") ? "bottom" : "center";
  const shiftX = horizontal === "left" ? margin(geometry?.marginX) : horizontal === "right" ? -margin(geometry?.marginX) : 0;
  const shiftY = vertical === "top" ? margin(geometry?.marginY) : vertical === "bottom" ? -margin(geometry?.marginY) : 0;
  const crops = ["Top", "Right", "Bottom", "Left"].map((side) => crop(geometry?.[`crop${side}`]));
  // The video grows or shrinks from its anchor; margins stay in canvas pixels.
  rootStyle.setProperty("--video-scale", String(scale));
  rootStyle.setProperty("--video-origin", `${horizontal} ${vertical}`);
  rootStyle.setProperty("--video-shift-x", `${shiftX}px`);
  rootStyle.setProperty("--video-shift-y", `${shiftY}px`);
  ["top", "right", "bottom", "left"].forEach((side, index) => {
    rootStyle.setProperty(`--video-crop-${side}`, `${crops[index]}%`);
  });
  // Distance from each canvas edge to the visible video, so the Now playing
  // card follows it. Percentages resolve on the matching canvas axis.
  const fx = { left: 0, center: 0.5, right: 1 }[horizontal];
  const fy = { top: 0, center: 0.5, bottom: 1 }[vertical];
  const inset = (percent, pixels) => `max(0px, calc(${Number(percent.toFixed(3))}% + ${pixels}px))`;
  rootStyle.setProperty("--video-inset-top", inset(fy * (1 - scale) * 100 + crops[0] * scale, shiftY));
  rootStyle.setProperty("--video-inset-right", inset((1 - fx) * (1 - scale) * 100 + crops[1] * scale, -shiftX));
  rootStyle.setProperty("--video-inset-bottom", inset((1 - fy) * (1 - scale) * 100 + crops[2] * scale, -shiftY));
  rootStyle.setProperty("--video-inset-left", inset(fx * (1 - scale) * 100 + crops[3] * scale, shiftX));
  // Default settings keep the untouched full-canvas player.
  document.documentElement.classList.toggle(
    "youtube-video-sized",
    scale !== 1 || shiftX !== 0 || shiftY !== 0 || crops.some(Boolean),
  );
}

/**
 * Scales the OBS "Now playing" card from the chosen anchor and pins it there.
 * Anchors and margins are measured from the visible YouTube video, not the canvas.
 */
function placeYoutubeCredit(geometry = {}, scale = 1) {
  if (!youtubeCreditElement) return;
  document.documentElement.style.setProperty("--credit-scale", String(scale));
  const style = youtubeCreditElement.style;
  for (const property of ["left", "right", "top", "bottom", "marginInline", "marginBlock", "width", "height", "transformOrigin"]) {
    style[property] = "";
  }
  const anchor = geometry.anchor || "legacy";
  if (anchor === "legacy") return;
  const edge = (side, value) => `calc(var(--video-inset-${side}, 0px) + ${Math.min(200, Math.max(0, Number(value) || 0))}px)`;
  const horizontal = anchor.endsWith("Left") ? "left" : anchor.endsWith("Right") ? "right" : "center";
  const vertical = anchor.startsWith("top") ? "top" : anchor.startsWith("bottom") ? "bottom" : "center";
  // The card grows from its anchored corner, so margins stay in canvas pixels.
  style.transformOrigin = `${horizontal} ${vertical}`;
  if (horizontal === "center") {
    Object.assign(style, { left: edge("left", 0), right: edge("right", 0), marginInline: "auto", width: "fit-content" });
  } else {
    style.left = horizontal === "left" ? edge("left", geometry.marginX) : "auto";
    style.right = horizontal === "right" ? edge("right", geometry.marginX) : "auto";
  }
  if (vertical === "center") {
    Object.assign(style, { top: edge("top", 0), bottom: edge("bottom", 0), marginBlock: "auto", height: "fit-content" });
  } else {
    style.top = vertical === "top" ? edge("top", geometry.marginY) : "auto";
    style.bottom = vertical === "bottom" ? edge("bottom", geometry.marginY) : "auto";
  }
}

function resetElements() {
  clearLoadListeners();
  clearLoadListeners = () => {};
  window.clearTimeout(displayTimer);
  window.clearTimeout(fadeTimer);
  window.clearTimeout(mediaWatchdog);

  for (const element of [imageElement, videoElement]) {
    element.classList.remove("is-visible", "is-hiding");
    element.removeAttribute("src");
    element.style.width = "";
    element.style.height = "";
  }
  for (const element of [videoElement, audioElement]) {
    element.pause();
    element.removeAttribute("src");
    element.load();
  }
  videoElement.loop = false;
  audioCardElement.classList.remove("is-visible", "is-hiding");
  audioCardElement.hidden = true;
  audioTitleElement.textContent = "";
  audioArtistElement.textContent = "";
  audioArtistElement.hidden = true;
  audioMediaTextElement.classList.remove("is-visible");
  audioMediaTextElement.hidden = true;
  audioMediaTextElement.textContent = "";
  clearAudioTransport();
  setAudioArtwork({});
  setIdentity(mediaIdentity, undefined);
  mediaTextElement.hidden = true;
  mediaTextElement.textContent = "";
  syncMediaCredit();
  clearMediaTextPlacement();
  activeVisual = undefined;
  activePlayback = undefined;
}

function revealMedia({ timed = false } = {}) {
  if (!currentMedia || !activeVisual) {
    return;
  }
  const remaining = currentMedia.endsAt == null ? null : currentMedia.endsAt - Date.now();
  if (remaining !== null && remaining <= 0) { finishCurrentMedia(); return; }
  activeVisual.classList.add("is-visible");
  if (!isPreview && currentMedia.displayTicket != null && socket?.readyState === 1) {
    socket.send(JSON.stringify({ type: "mediaDisplayed", payload: currentMedia.displayTicket }));
  }
  positionMediaText();
  if (!audioMediaTextElement.hidden) audioMediaTextElement.classList.add("is-visible");
  if (remaining !== null) {
    const generation = playbackGeneration;
    displayTimer = window.setTimeout(() => finishCurrentMedia(generation), remaining);
  } else if (timed) {
    const durationMs = currentMedia.kind === "gif"
      ? config.gifDurationMs
      : config.displayDurationMs;
    displayTimer = window.setTimeout(hideCurrentMedia, durationMs);
  } else if (Number(config.maxMediaSeconds) > 0) {
    // Moderation → live protection: long videos and sounds are cut on stream.
    displayTimer = window.setTimeout(hideCurrentMedia, Number(config.maxMediaSeconds) * 1000);
  }
}

// Loudness limiter (Moderation → live protection). Web Audio can only process
// same-origin audio, which is what the audio card plays (/media-audio, /media-cache).
let loudness;
let loudnessUnavailable = false;
function applyLoudnessLimiter(playbackElement, source) {
  if (playbackElement !== audioElement || typeof AudioContext !== "function") return;
  const local = String(source).startsWith("/");
  if (!loudness) {
    if (loudnessUnavailable || !config.loudnessLimiter || !local) return;
    let context;
    try {
      context = new AudioContext();
      const compressor = context.createDynamicsCompressor();
      context.createMediaElementSource(playbackElement).connect(compressor).connect(context.destination);
      loudness = { context, compressor };
    } catch {
      // Not retried: each attempt would leave one more open AudioContext, and
      // browsers cap how many a page may have.
      context?.close?.();
      loudnessUnavailable = true;
      return;
    }
  }
  // Once routed, remote audio needs CORS to stay audible through the graph.
  if (local) playbackElement.removeAttribute("crossorigin");
  else playbackElement.crossOrigin = "anonymous";
  const on = Boolean(config.loudnessLimiter);
  loudness.compressor.threshold.value = on ? -20 : 0;
  loudness.compressor.knee.value = on ? 6 : 0;
  loudness.compressor.ratio.value = on ? 12 : 1;
  loudness.compressor.attack.value = 0.003;
  loudness.compressor.release.value = 0.25;
  loudness.context.resume().catch(() => {});
}

function finishCurrentMedia(expectedGeneration = playbackGeneration) {
  if (!currentMedia || expectedGeneration !== playbackGeneration) return;
  const finishedMedia = currentMedia;
  resetElements();
  currentMedia = undefined;
  waitingForOutputLease = false;
  syncMediaStageBusy();
  if (!stageClockReady) return;
  if (deferredYoutubeQueue.length > 0) {
    if (isCoordinatedMedia(finishedMedia)) releaseOutputLease();
    if (finishedMedia.kind === "audio") reportAudioPlayback("idle", finishedMedia);
    if (youtubeStageBlocked()) return;
    const next = deferredYoutubeQueue.shift();
    beginYoutubeMusic(next);
    return;
  }
  showNextMedia();
  if (isCoordinatedMedia(finishedMedia) && !isCoordinatedMedia(currentMedia)) {
    releaseOutputLease();
  }
  if (finishedMedia.kind === "audio" && currentMedia?.kind !== "audio") {
    reportAudioPlayback("idle", finishedMedia);
  }
}

function hideCurrentMedia(expectedGeneration = playbackGeneration) {
  if (!currentMedia || expectedGeneration !== playbackGeneration) {
    return;
  }
  window.clearTimeout(displayTimer);
  activePlayback?.pause();
  activeVisual?.classList.remove("is-visible");
  activeVisual?.classList.add("is-hiding");
  fadeTimer = window.setTimeout(() => finishCurrentMedia(expectedGeneration), FADE_DURATION_MS);
}

function skipCurrentMedia() {
  if (stopYoutubePlayback()) {
    // Server skip/promote may follow with musicPlay; musicIdle resumes media if not.
    return;
  }
  // IDs may already be cleared while the iframe still shows paused chrome.
  if (youtubePlayer) unloadYoutubePlayer();
  if (currentMedia) {
    finishCurrentMedia();
  } else {
    playDeferredYoutubeOrNextMedia();
  }
}

function loadImage(media, generation) {
  activeVisual = imageElement;
  const sources = mediaSources(media);
  let sourceIndex = 0;
  let revealed = false;

  const clear = () => {
    imageElement.removeEventListener("load", onLoad);
    imageElement.removeEventListener("error", onError);
  };
  const onLoad = () => {
    if (revealed || generation !== playbackGeneration) {
      return;
    }
    revealed = true;
    window.clearTimeout(mediaWatchdog);
    fitVisualToViewport(imageElement, imageElement.naturalWidth, imageElement.naturalHeight);
    clear();
    revealMedia({ timed: true });
  };
  const onError = () => {
    if (generation !== playbackGeneration) return;
    clear();
    sourceIndex += 1;
    if (sourceIndex < sources.length) {
      trySource();
    } else {
      hideCurrentMedia(generation);
    }
  };
  const trySource = () => {
    imageElement.addEventListener("load", onLoad, { once: true });
    imageElement.addEventListener("error", onError, { once: true });
    imageElement.src = sources[sourceIndex];
  };

  clearLoadListeners = clear;
  mediaWatchdog = window.setTimeout(() => hideCurrentMedia(generation), 15000);
  if (sources.length === 0) {
    hideCurrentMedia();
    return;
  }
  trySource();
  if (imageElement.complete && imageElement.naturalWidth > 0) {
    onLoad();
  }
}

function loadPlayback(media, playbackElement, visualElement, generation) {
  activePlayback = playbackElement;
  activeVisual = visualElement;
  const isTimedGif = media.kind === "gif";
  // /youtube only shows the audio card: the sound comes from /audios.
  const mustMute = (isWidgetWindow && !config.widgetSoundEnabled) || isTimedGif || relayMode === "youtube";
  playbackElement.loop = isTimedGif;
  playbackElement.muted = mustMute;
  playbackElement.volume = mustMute
    ? 0
    : Math.min(1, Math.max(0, config.mediaVolume / 100)) * (media.kind === "audio" ? reactionMusicFactor : 1);
  const sources = mediaSources(media);
  let sourceIndex = 0;

  const clearSourceListeners = () => {
    playbackElement.removeEventListener("loadeddata", onLoaded);
    playbackElement.removeEventListener("error", onError);
  };
  const clear = () => {
    clearSourceListeners();
    playbackElement.removeEventListener("ended", onEnded);
    for (const eventName of ["playing", "timeupdate", "waiting", "stalled", "abort", "emptied"]) {
      playbackElement.removeEventListener(eventName, playbackStateChanged);
    }
  };
  const armWatchdog = (delay = 20000) => {
    window.clearTimeout(mediaWatchdog);
    mediaWatchdog = window.setTimeout(() => hideCurrentMedia(generation), delay);
  };
  const playbackStateChanged = (event) => {
    if (generation !== playbackGeneration) return;
    if (event.type === "playing" || event.type === "timeupdate") {
      armWatchdog(20000);
      reportAudioPlayback("playing");
      if (visualElement === audioCardElement) updateAudioTransport(playbackElement);
    }
    else armWatchdog(15000);
  };
  const onEnded = () => {
    if (!isTimedGif) hideCurrentMedia(generation);
  };
  const onLoaded = () => {
    if (generation !== playbackGeneration) return;
    if (visualElement === videoElement) {
      fitVisualToViewport(
        videoElement,
        videoElement.videoWidth,
        videoElement.videoHeight,
        VIDEO_COMPOSITOR_INSET_PX,
      );
    }
    clearSourceListeners();
    revealMedia({ timed: isTimedGif });
    armWatchdog();
    playbackElement.play().catch((error) => {
      if (
        error?.name !== "NotAllowedError"
        || generation !== playbackGeneration
        || !isWidgetWindow
        || visualElement !== videoElement
        || playbackElement.muted
      ) {
        hideCurrentMedia(generation);
        return;
      }
      playbackElement.muted = true;
      playbackElement.volume = 0;
      playbackElement.play().catch(() => hideCurrentMedia(generation));
    });
  };
  const onError = () => {
    clearSourceListeners();
    sourceIndex += 1;
    if (sourceIndex < sources.length) {
      trySource();
    } else {
      hideCurrentMedia(generation);
    }
  };
  const trySource = () => {
    playbackElement.addEventListener("loadeddata", onLoaded, { once: true });
    playbackElement.addEventListener("error", onError, { once: true });
    applyLoudnessLimiter(playbackElement, sources[sourceIndex]);
    playbackElement.src = sources[sourceIndex];
    playbackElement.load();
  };

  playbackElement.addEventListener("ended", onEnded, { once: true });
  for (const eventName of ["playing", "timeupdate", "waiting", "stalled", "abort", "emptied"]) {
    playbackElement.addEventListener(eventName, playbackStateChanged);
  }
  clearLoadListeners = clear;
  armWatchdog(15000);
  if (sources.length === 0) {
    hideCurrentMedia();
    return;
  }
  trySource();
}

function startCurrentMedia(generation = playbackGeneration) {
  if (!currentMedia || generation !== playbackGeneration) return;
  if (
    currentMedia.kind === "video"
    || (currentMedia.kind === "gif" && currentMedia.contentType?.startsWith("video/"))
  ) {
    loadPlayback(currentMedia, videoElement, videoElement, generation);
  } else if (currentMedia.kind === "audio") {
    audioTitleElement.textContent = currentMedia.title || currentMedia.filename || playbackLabel("discordAudio");
    audioArtistElement.textContent = currentMedia.artist || "";
    audioArtistElement.hidden = !currentMedia.artist;
    setAudioArtwork(currentMedia);
    clearAudioTransport();
    audioCardElement.hidden = false;
    loadPlayback(currentMedia, audioElement, audioCardElement, generation);
  } else {
    loadImage(currentMedia, generation);
  }
}

function showNextMedia() {
  if (
    !stageClockReady
    || (isWidgetWindow && !widgetPlaybackVisible)
    || currentMedia
    || youtubePlaybackId
    || mediaStageBlocked()
    || !mediaClockReady
    || mediaStageClaimPending
  ) return;
  if (deferredYoutubeQueue.length > 0) {
    playDeferredYoutubeOrNextMedia();
    return;
  }
  if (queue.length === 0) return;
  mediaStageClaimPending = true;
  syncMediaStageBusy();
}

function clearOverlay() {
  queue.length = 0;
  deferredYoutubeQueue.length = 0;
  stopYoutubePlayback();
  finishCurrentMedia();
  waitingForOutputLease = false;
  releaseOutputLease();
  // Nothing is left to show: a claim still waiting for its grant is void.
  mediaStageClaimPending = false;
  syncMediaStageBusy();
}

const MEDIA_QUEUE_LIMIT = 50;

function enqueueMedia(mediaEvent) {
  if (
    (relayMode === "visual" && mediaEvent.kind === "audio")
    || (relayMode === "audio" && mediaEvent.kind !== "audio")
    // In the Relay Visual source, /medias shows images, GIFs and videos: /youtube
    // showed them a second time. /youtube keeps the audio card, the only visible
    // part of a Discord sound (/audios plays it in an invisible source).
    || (relayMode === "youtube" && mediaEvent.kind !== "audio")
    || (mediaEvent.endsAt != null && mediaEvent.endsAt <= Date.now())
    || queue.length >= MEDIA_QUEUE_LIMIT
  ) {
    return;
  }
  queue.push(mediaEvent);
  showNextMedia();
}

function expireMedia(ticket) {
  for (let index = queue.length - 1; index >= 0; index--) {
    if (queue[index].displayTicket === ticket) queue.splice(index, 1);
  }
  if (currentMedia?.displayTicket === ticket) finishCurrentMedia();
  if (!currentMedia && !queue.length && mediaStageClaimPending) {
    mediaStageClaimPending = false;
    syncMediaStageBusy();
  }
}

document.addEventListener("visibilitychange", () => {
  if (!document.hidden && currentMedia?.endsAt != null && currentMedia.endsAt <= Date.now()) finishCurrentMedia();
});

function interruptPlayback() {
  stopYoutubePlayback();
  if (!currentMedia) {
    waitingForOutputLease = false;
    releaseOutputLease();
    syncMediaStageBusy();
    return;
  }
  const interruptedMedia = currentMedia;
  reportAudioPlayback("idle", interruptedMedia);
  waitingForOutputLease = false;
  if (isCoordinatedMedia(interruptedMedia)) releaseOutputLease();
  playbackGeneration += 1;
  resetElements();
  currentMedia = undefined;
  syncMediaStageBusy();
}

function applyStageClock(payload = {}) {
  stageClockReady = true;
  lastStageClockPayload = payload && typeof payload === "object" ? payload : {};
  mediaBusy = Boolean(payload.mediaBusy);
  const isReconnectHydration = reconnectHydrationPending;
  reconnectHydrationPending = false;
  // Prefer server musicBusy when present so a missed musicIdle cannot strand media.
  if (Object.prototype.hasOwnProperty.call(payload, "musicBusy")) {
    musicBusy = Boolean(payload.musicBusy);
  }
  if (isReconnectHydration && payload.musicBusy === false) {
    deferredYoutubeQueue.length = 0;
  }
  resolveMediaStageClaim();
  if (isWidgetWindow && widgetPlaybackVisible && currentMedia && !activeVisual) {
    setAuthor(currentMedia);
    setMediaText(currentMedia);
    startCurrentMedia();
    return;
  }
  playDeferredYoutubeOrNextMedia();
}

function controlAudio(control = {}) {
  if (control.action === "previous" && control.media?.kind === "audio") {
    queue.unshift(control.media);
    if (currentMedia?.kind === "audio") finishCurrentMedia();
    else showNextMedia();
    return;
  }
  if (currentMedia?.kind !== "audio") return;
  if (control.action === "pause") {
    window.clearTimeout(mediaWatchdog);
    activePlayback?.pause();
    reportAudioPlayback("paused");
  } else if (control.action === "resume") {
    if (activePlayback) {
      activePlayback.play().then(() => reportAudioPlayback("playing")).catch(() => hideCurrentMedia());
    }
  } else if (control.action === "skip") {
    finishCurrentMedia();
  }
}

function applyMediaClock(payload = {}) {
  mediaClockReady = true;
  videoOutputBusy = Boolean(payload.videoBusy);
  audioOutputBusy = Boolean(payload.audioBusy);
}

let reactionMusicFactor = 1;
let reactionRestoreTimer;
function applyReactionDucking(playback) {
  window.clearTimeout(reactionRestoreTimer);
  reactionMusicFactor = playback && playback.endsAt > Date.now() ? Math.min(1, Math.max(0, playback.musicPercent / 100)) : 1;
  audioElement.volume = audioElement.muted ? 0 : Math.min(1, Math.max(0, config.mediaVolume / 100)) * reactionMusicFactor;
  applyYoutubeAudioSettings();
  if (playback && playback.endsAt > Date.now()) reactionRestoreTimer = window.setTimeout(() => applyReactionDucking(null), playback.endsAt - Date.now());
}


let outputsPaused = false;
// Game Troll draws its screen effects in a popup over the game, which an OBS game capture
// never shows. Relay Visual repeats them for viewers (same look as gui/game-effect.css), in
// its lowest layer (the YouTube page), so media, stickers and notifications stay on top.
const gameEffectLayer = relayMode === "youtube" && !isWidgetWindow && !isPreview;
const gameEffectElement = document.querySelector("#game-effect");
const gameEffectKinds = ["ink", "rain", "lost", "countdown", "black"];
let gameEffectId;
let gameEffectTimer;

function endGameEffect(id) {
  if (id !== undefined && id !== gameEffectId) return;
  gameEffectId = undefined;
  window.clearTimeout(gameEffectTimer);
  if (!gameEffectElement) return;
  gameEffectElement.hidden = true;
  gameEffectElement.className = "game-effect";
  gameEffectElement.replaceChildren();
}

function showGameEffect(effect) {
  if (!gameEffectLayer || !gameEffectElement || outputsPaused || !config.gameTrollEnabled
    || !gameEffectKinds.includes(effect?.kind) || !Number.isSafeInteger(effect.id)
    || !Number.isInteger(effect.seconds) || effect.seconds < 1
    || effect.seconds > 30) return;
  endGameEffect();
  gameEffectId = effect.id;
  gameEffectElement.className = "game-effect game-effect--" + effect.kind;
  const end = Date.now() + effect.seconds * 1000;
  if (effect.kind === "rain") {
    // Same Discord emoji images as the popup over the game; anything else falls back to the standard set.
    const discordEmoji = /^https:\/\/cdn\.discordapp\.com\/emojis\/\d{17,20}\.webp\?size=128&animated=(true|false)$/;
    const images = Array.isArray(effect.emojis) ? effect.emojis.filter(url => discordEmoji.test(url)).slice(0, 50) : [];
    const emojis = ["🍀", "🌧️", "🍊", "🌻"];
    // 14 drops a second keeps a long rain as dense as a short one.
    for (let i = 0; i < 14 * effect.seconds; i++) {
      const drop = document.createElement(images.length ? "img" : "span");
      const fall = 1.4 + Math.random() * 1.2;
      if (images.length) { drop.src = images[Math.floor(Math.random() * images.length)]; drop.alt = ""; }
      else drop.textContent = emojis[i % emojis.length];
      drop.style.setProperty("--x", (Math.random() * 96).toFixed(1) + "%");
      drop.style.setProperty("--size", Math.round(40 + Math.random() * 60) + "px");
      drop.style.setProperty("--fall", fall.toFixed(2) + "s");
      drop.style.setProperty("--delay", (Math.random() * Math.max(0, effect.seconds - fall)).toFixed(2) + "s");
      gameEffectElement.append(drop);
    }
  }
  let label;
  if (effect.kind === "lost" || effect.kind === "countdown") {
    label = document.createElement("p");
    gameEffectElement.append(label);
  }
  const tick = () => {
    const left = end - Date.now();
    if (left <= 0) return endGameEffect(effect.id);
    if (label) {
      const text = typeof effect.text === "string" ? effect.text : "";
      label.textContent = effect.kind === "countdown" ? text.replace("{seconds}", String(Math.ceil(left / 1000))) : text;
    }
    gameEffectTimer = window.setTimeout(tick, Math.min(left, 200));
  };
  gameEffectElement.hidden = false;
  tick();
}

// Windows widget: a sticker or small image shows at once, over the whole
// widget when nothing plays, or in a corner over the media playing (CSS).
const widgetStickerElement = isWidgetWindow && !isPreview
  ? document.querySelector("#widget-sticker")
  : null;
const widgetStickerQueue = [];
let widgetSticker;
let widgetStickerTimer;

function showNextWidgetSticker() {
  while (!widgetSticker && widgetStickerQueue.length) {
    const sticker = widgetStickerQueue.shift();
    if (sticker.endsAt != null && sticker.endsAt <= Date.now()) continue;
    widgetSticker = sticker;
    const fallback = "/overlay-assets/relay-radar.png";
    const still = sticker.format !== "lottie" && sticker.format !== "unknown";
    widgetStickerElement.onerror = () => {
      widgetStickerElement.onerror = null;
      widgetStickerElement.src = fallback;
    };
    widgetStickerElement.alt = sticker.name || "";
    widgetStickerElement.src = (still && mediaSources(sticker)[0]) || fallback;
    widgetStickerElement.hidden = false;
    const duration = Math.min(60000, Math.max(1000, Number(config.stickerDurationMs) || 8000));
    widgetStickerTimer = window.setTimeout(
      endWidgetSticker,
      sticker.endsAt == null ? duration : Math.max(0, sticker.endsAt - Date.now()),
    );
  }
}

function endWidgetSticker() {
  if (!widgetStickerElement) return;
  window.clearTimeout(widgetStickerTimer);
  widgetSticker = undefined;
  widgetStickerElement.hidden = true;
  widgetStickerElement.onerror = null;
  widgetStickerElement.removeAttribute("src");
  showNextWidgetSticker();
}

function queueWidgetSticker(sticker) {
  if (!widgetStickerElement || !sticker || widgetStickerQueue.length >= 50) return;
  widgetStickerQueue.push(sticker);
  showNextWidgetSticker();
}

function clearWidgetStickers() {
  widgetStickerQueue.length = 0;
  endWidgetSticker();
}

function expireWidgetSticker(ticket) {
  for (let index = widgetStickerQueue.length - 1; index >= 0; index--) {
    if (widgetStickerQueue[index].displayTicket === ticket) widgetStickerQueue.splice(index, 1);
  }
  if (widgetSticker?.displayTicket === ticket) endWidgetSticker();
}

function handleMessage(event) {
  let message;
  try {
    message = JSON.parse(event.data);
  } catch {
    return;
  }
  // Valid JSON that is not an object ("null", a number) is not a message.
  if (!message || typeof message !== "object") return;

  if (message.type === "reaction") {
    applyReactionDucking(message.payload);
  } else if (message.type === "config") {
    if (reloadAfterRelayRestart(message.payload?.relaySession)) return;
    config = { ...config, ...message.payload };
    applyOutputGeometry();
    positionMediaText();
    reconnect.setPort(Number(message.payload?.port));
    if (!config.gameTrollEnabled) endGameEffect();
    const volume = Math.min(1, Math.max(0, config.mediaVolume / 100));
    const widgetMuted = isWidgetWindow && !config.widgetSoundEnabled;
    videoElement.muted = widgetMuted || currentMedia?.kind === "gif";
    audioElement.muted = widgetMuted || relayMode === "youtube";
    videoElement.volume = videoElement.muted ? 0 : volume;
    audioElement.volume = audioElement.muted ? 0 : volume * reactionMusicFactor;
    applyYoutubeAudioSettings();
    updateYoutubeCreditAuthor();
    if (!config.showAuthor) {
      setIdentity(mediaIdentity, undefined);
      syncMediaCredit();
    }
    if (isPreview) showPreview();
    else {
      setAuthor(currentMedia);
      setMediaText(currentMedia);
      positionMediaText();
    }
  } else if (message.type === "media") {
    if (isPreview) return;
    if (message.payload) enqueueMedia(message.payload);
  } else if (message.type === "sticker") {
    queueWidgetSticker(message.payload);
  } else if (message.type === "mediaExpired") {
    expireMedia(message.payload);
    expireWidgetSticker(message.payload);
  } else if (message.type === "testOutput") {
    if (isPreview) return;
    const outputTest = message.payload;
    if (
      (outputTest?.target === "visual" || outputTest?.target === "audio")
      && outputTest.media
    ) {
      enqueueMedia(outputTest.media);
    } else if (outputTest?.target === "sticker") {
      queueWidgetSticker(outputTest.sticker);
    }
  } else if (message.type === "skip") {
    if (isPreview) return;
    skipCurrentMedia();
    endWidgetSticker();
  } else if (message.type === "audioControl") {
    if (isPreview) return;
    controlAudio(message.payload);
  } else if (message.type === "musicPlay") {
    if (isPreview) return;
    // Hint before stageClock arrives so /medias can queue immediately on OBS splits.
    musicBusy = true;
    startYoutubeMusic(message.payload);
  } else if (message.type === "musicStop") {
    if (isPreview) return;
    // Only stop local YouTube. Do not advance media here — musicPlay (next track)
    // or musicIdle (resume media) follows from the server. Leave musicBusy set;
    // MusicStop is often followed by the next MusicPlay while the jukebox stays busy.
    stopYoutubePlayback(message.payload?.playbackId);
  } else if (message.type === "musicIdle") {
    if (isPreview) return;
    musicBusy = false;
    deferredYoutubeQueue.length = 0;
    stopYoutubePlayback();
    playDeferredYoutubeOrNextMedia();
  } else if (message.type === "clear") {
    if (isPreview) return;
    clearOverlay();
    clearWidgetStickers();
    endGameEffect();
  } else if (message.type === "outputsPaused") {
    outputsPaused = Boolean(message.payload);
    if (outputsPaused) endGameEffect();
  } else if (message.type === "gameEffect") {
    showGameEffect(message.payload);
  } else if (message.type === "gameEffectEnd") {
    endGameEffect(message.payload);
  } else if (message.type === "stageClock") {
    if (isPreview) return;
    applyStageClock(message.payload);
  } else if (message.type === "mediaClock") {
    applyMediaClock(message.payload);
    showNextMedia();
    requestOutputLease();
  } else if (message.type === "mediaGrant") {
    outputLeasePending = false;
    if (message.payload?.clock) applyMediaClock(message.payload.clock);
    if (message.payload?.granted && waitingForOutputLease && isCoordinatedMedia(currentMedia)) {
      outputLeaseHeld = true;
      waitingForOutputLease = false;
      startCurrentMedia();
    } else if (message.payload?.granted) {
      outputLeaseHeld = true;
      releaseOutputLease();
    } else {
      requestOutputLease();
    }
  } else if (message.type === "appearance") {
    applyAppearance(message.payload);
  }
}

function applyAppearance(preferences = {}) {
  interfaceLanguage = Object.hasOwn(moveLabels, preferences.language)
    ? preferences.language
    : interfaceLanguage;
  document.documentElement.lang = interfaceLanguage;
  const audioLabel = document.querySelector("#audio-card-label");
  if (audioLabel) audioLabel.textContent = playbackLabel("nowPlaying");
  if (youtubeCreditLabelElement) youtubeCreditLabelElement.textContent = playbackLabel("nowPlaying");
  if (currentMedia?.kind === "audio" && !currentMedia.title && !currentMedia.filename) {
    audioTitleElement.textContent = playbackLabel("discordAudio");
  }
  document.documentElement.dataset.theme = preferences.theme || "dark";
  const rgb = Array.isArray(preferences.accentRgb) ? preferences.accentRgb : [88, 185, 137];
  document.documentElement.style.setProperty("--accent", `rgb(${rgb.join(" ")})`);
  document.documentElement.style.setProperty("--font-scale", String((preferences.fontScale || 100) / 100));
  globalThis.relayOutputTheme?.applyOutputTheme(document.documentElement, preferences);
  if (moveLabelElement) moveLabelElement.textContent = moveLabels[interfaceLanguage] || moveLabels.en;
  updateYoutubeCreditAuthor();
  if (isPreview) showPreview();
}

applyAppearance({ language: interfaceLanguage, fontScale: 100, accentRgb: [88, 185, 137] });
applyOutputGeometry();

const reconnect = RelayConnection.reconnect(connect, (host) => outputSocketUrl(host, "probe", "ws:"), () => !isWidgetWindow || widgetPlaybackVisible);

function connect() {
  const nextSocket = new WebSocket(outputSocketUrl(window.location.host));
  socket = nextSocket;
  nextSocket.addEventListener("open", () => {
    reconnect.opened();
    showNextMedia();
  });
  nextSocket.addEventListener("message", handleMessage);
  nextSocket.addEventListener("close", () => {
    if (socket !== nextSocket) return;
    applyReactionDucking(null);
    outputsPaused = false;
    endGameEffect();
    clearWidgetStickers();
    if (isWidgetWindow && !widgetPlaybackVisible) return;
    // Stop the current playback but keep the queue: the server does not
    // rebroadcast queued media after a transient reconnect.
    interruptPlayback();
    outputLeaseHeld = false;
    outputLeasePending = false;
    waitingForOutputLease = false;
    reportedMediaStageBusy = false;
    mediaStageClaimPending = false;
    lastStageClockPayload = {};
    reconnectHydrationPending = true;
    stageClockReady = isPreview;
    mediaBusy = false;
    musicBusy = false;
    mediaClockReady = !coordinatesSplitOutputs;
    reconnect.closed();
  });
  nextSocket.addEventListener("error", () => nextSocket.close());
}

window.setWidgetVisible = (visible) => {
  if (!isWidgetWindow || widgetPlaybackVisible === visible) return;
  widgetPlaybackVisible = visible;
  if (!visible) {
    reportAudioPlayback("idle");
    deferredYoutubeQueue.length = 0;
    reconnectHydrationPending = true;
    // Hiding ends the item on screen, as a skip would: it never replays from
    // the start when the widget comes back, and the media place is released.
    mediaStageClaimPending = false;
    interruptPlayback();
    // The server frees this page's place when it disconnects.
    reportedMediaStageBusy = false;
    playbackGeneration += 1;
    resetElements();
    stageClockReady = isPreview;
    reconnect.cancel();
    socket?.close();
    return;
  }
  if (!socket || socket.readyState >= 2) connect();
  if (stageClockReady && currentMedia) {
    setAuthor(currentMedia);
    setMediaText(currentMedia);
    startCurrentMedia();
  } else {
    showNextMedia();
  }
};

window.addEventListener("resize", positionMediaText);

// Widget windows are not web pages: no browser menu on right click.
window.addEventListener("contextmenu", (event) => event.preventDefault());
window.addEventListener("beforeunload", () => {
  reconnect.unload();
  stopYoutubePlayback();
  clearOverlay();
  socket?.close();
});

connect();
