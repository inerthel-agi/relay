const stickerElement = document.querySelector("#sticker");
const fallbackElement = document.querySelector("#sticker-fallback");
const parameters = new URLSearchParams(window.location.search);
const relaySecret = RelayConnection.secret(parameters);
const queue = [];

function stickerSocketUrl(
  host,
  client = "obs",
  protocol = window.location.protocol === "https:" ? "wss:" : "ws:",
) {
  return `${protocol}//${host}/ws?role=sticker&source=sticker&client=${encodeURIComponent(client)}&secret=${encodeURIComponent(relaySecret)}&deadlines=1${RelayConnection.legacySource(client)}`;
}

let config = { stickerDurationMs: 8000 };
let currentSticker;
let displayTimer;
let loadWatchdog;
let socket;
let mediaBusy = false;
let musicActive = false;
let reportedMediaStageBusy = false;
let mediaStageClaimPending = false;
let lastStageClockPayload = {};

function queueLimit() {
  return 50;
}

function stageBlocked() {
  return (mediaBusy && !mediaStageClaimPending && !currentSticker)
    || musicActive;
}

function stickerSource(sticker) {
  if (sticker.cachedMediaId) {
    return `/media-cache/${encodeURIComponent(sticker.cachedMediaId)}?secret=${encodeURIComponent(relaySecret)}`;
  }
  return sticker.url || "";
}

function syncMediaStageBusy() {
  if (socket?.readyState !== 1) return;
  const busy = Boolean(currentSticker || mediaStageClaimPending);
  if (busy === reportedMediaStageBusy) return;
  reportedMediaStageBusy = busy;
  socket.send(JSON.stringify({
    type: "stageClock",
    payload: { lane: "media", busy },
  }));
}

function resetSticker() {
  window.clearTimeout(displayTimer);
  window.clearTimeout(loadWatchdog);
  stickerElement.onload = null;
  stickerElement.onerror = null;
  stickerElement.classList.remove("is-visible");
  fallbackElement.classList.remove("is-visible");
  stickerElement.removeAttribute("src");
  fallbackElement.hidden = true;
}

function finishCurrent() {
  if (!currentSticker) return;
  resetSticker();
  currentSticker = undefined;
  syncMediaStageBusy();
  playNext();
}

function reveal(element) {
  const sticker = currentSticker;
  window.requestAnimationFrame(() => {
    if (sticker !== currentSticker) return;
    if (sticker?.endsAt != null && sticker.endsAt <= Date.now()) { finishCurrent(); return; }
    element.classList.add("is-visible");
    if (element === stickerElement && sticker?.displayTicket != null && socket?.readyState === 1) {
      socket.send(JSON.stringify({ type: "mediaDisplayed", payload: sticker.displayTicket }));
    }
  });
  const duration = Math.min(60000, Math.max(1000, Number(config.stickerDurationMs) || 8000));
  displayTimer = window.setTimeout(() => { if (currentSticker === sticker) finishCurrent(); },
    sticker?.endsAt == null ? duration : Math.max(0, sticker.endsAt - Date.now()));
}

function showFallback() {
  stickerElement.removeAttribute("src");
  fallbackElement.hidden = false;
  reveal(fallbackElement);
}

function beginCurrentSticker() {
  if (currentSticker || queue.length === 0) {
    syncMediaStageBusy();
    return;
  }
  currentSticker = queue.shift();
  resetSticker();
  syncMediaStageBusy();
  if (currentSticker.format === "lottie" || currentSticker.format === "unknown") {
    showFallback();
    return;
  }
  stickerElement.onload = () => {
    window.clearTimeout(loadWatchdog);
    reveal(stickerElement);
  };
  stickerElement.onerror = () => {
    window.clearTimeout(loadWatchdog);
    showFallback();
  };
  stickerElement.alt = currentSticker.name || "Discord sticker";
  stickerElement.src = stickerSource(currentSticker);
  loadWatchdog = window.setTimeout(showFallback, 12000);
}

function resolveMediaStageClaim() {
  if (!mediaStageClaimPending) return;
  if (
    (lastStageClockPayload.granted === false && lastStageClockPayload.lane === "media")
    || musicActive
  ) {
    mediaStageClaimPending = false;
    reportedMediaStageBusy = false;
    return;
  }
  if (!mediaBusy) return;
  mediaStageClaimPending = false;
  beginCurrentSticker();
}

function playNext() {
  if (currentSticker || queue.length === 0 || stageBlocked() || mediaStageClaimPending) return;
  mediaStageClaimPending = true;
  syncMediaStageBusy();
}

function enqueue(sticker) {
  if (!sticker || (sticker.endsAt != null && sticker.endsAt <= Date.now()) || queue.length >= queueLimit()) return;
  queue.push(sticker);
  playNext();
}

document.addEventListener("visibilitychange", () => {
  if (!document.hidden && currentSticker?.endsAt != null && currentSticker.endsAt <= Date.now()) finishCurrent();
});

function clearStickers() {
  queue.length = 0;
  resetSticker();
  currentSticker = undefined;
  mediaStageClaimPending = false;
  syncMediaStageBusy();
}

function interruptStickerPlayback() {
  resetSticker();
  currentSticker = undefined;
  mediaStageClaimPending = false;
}

function applyStageClock(payload = {}) {
  lastStageClockPayload = payload && typeof payload === "object" ? payload : {};
  mediaBusy = Boolean(payload.mediaBusy);
  if (Object.prototype.hasOwnProperty.call(payload, "musicBusy")) {
    musicActive = Boolean(payload.musicBusy);
  }
  resolveMediaStageClaim();
  if (!stageBlocked() && !currentSticker && !mediaStageClaimPending) playNext();
}

// Reloads a page kept open across a Relay restart (often an update).
const reloadAfterRelayRestart = RelayConnection.reloadOnRestart();
RelayConnection.reportErrors((message) => {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message));
});

function handleMessage(event) {
  let message;
  try {
    message = JSON.parse(event.data);
  } catch {
    return;
  }
  // Valid JSON that is not an object ("null", a number) is not a message.
  if (!message || typeof message !== "object") return;
  if (message.type === "config") {
    if (reloadAfterRelayRestart(message.payload?.relaySession)) return;
    config = { ...config, ...message.payload };
    reconnect.setPort(Number(message.payload?.port));
  } else if (message.type === "sticker") {
    enqueue(message.payload);
  } else if (message.type === "mediaExpired") {
    for (let i = queue.length - 1; i >= 0; i--) {
      if (queue[i].displayTicket === message.payload) queue.splice(i, 1);
    }
    if (currentSticker?.displayTicket === message.payload) finishCurrent();
    if (!currentSticker && !queue.length && mediaStageClaimPending) {
      mediaStageClaimPending = false;
      syncMediaStageBusy();
    }
  } else if (message.type === "testOutput") {
    const outputTest = message.payload;
    if (outputTest?.target === "sticker" && outputTest.sticker) {
      enqueue(outputTest.sticker);
    }
  } else if (message.type === "stageClock") {
    applyStageClock(message.payload);
  } else if (message.type === "musicPlay") {
    musicActive = true;
  } else if (message.type === "musicIdle") {
    musicActive = false;
    if (!stageBlocked()) playNext();
  } else if (message.type === "skip") {
    // The skip shortcut also ends a sticker, which releases the media stage.
    finishCurrent();
  } else if (message.type === "clear") {
    clearStickers();
  }
}

const reconnect = RelayConnection.reconnect(connect, (host) => stickerSocketUrl(host, "probe", "ws:"));

function connect() {
  socket = new WebSocket(stickerSocketUrl(window.location.host));
  socket.addEventListener("open", () => {
    reconnect.opened();
    playNext();
  });
  socket.addEventListener("message", handleMessage);
  socket.addEventListener("close", () => {
    interruptStickerPlayback();
    mediaBusy = false;
    musicActive = false;
    mediaStageClaimPending = false;
    reportedMediaStageBusy = false;
    reconnect.closed();
  });
  socket.addEventListener("error", () => socket.close());
}

// Widget windows are not web pages: no browser menu on right click.
window.addEventListener("contextmenu", (event) => event.preventDefault());
window.addEventListener("beforeunload", () => {
  reconnect.unload();
  clearStickers();
  socket?.close();
});

connect();
