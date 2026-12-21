const stage = document.querySelector("#sticker-stage");
const stickerElement = document.querySelector("#sticker");
const fallbackElement = document.querySelector("#sticker-fallback");
const parameters = new URLSearchParams(window.location.search);
const isPreview = parameters.get("preview") === "1";
if (isPreview) document.documentElement.classList.add("sticker-preview");
const relaySecret = RelayConnection.secret(parameters);
const queue = [];

function stickerSocketUrl(
  host,
  client = isPreview ? "preview" : "obs",
  protocol = window.location.protocol === "https:" ? "wss:" : "ws:",
) {
  return `${protocol}//${host}/ws?role=sticker&source=sticker&client=${encodeURIComponent(client)}&secret=${encodeURIComponent(relaySecret)}&deadlines=1${RelayConnection.legacySource(client)}`;
}

let config = { stickerDurationMs: 8000 };
let currentSticker;
let displayTimer;
let loadWatchdog;
let socket;
let stickerBusy = false;
let reportedMediaStageBusy = false;
let mediaStageClaimPending = false;
let lastStageClockPayload = {};

function placeSticker() {
  const geometry = config.mediaObsGeometry || {};
  const { innerWidth: width, innerHeight: height } = window;
  const scale = Math.min(400, Math.max(50, Number(geometry.contentScale) || 100)) / 100;
  const share = Math.min(100, Math.max(10, Number(geometry.maxSize) || 100)) / 100;
  const legacy = !geometry.anchor || geometry.anchor === "legacy";
  const margin = (value, extent) => Math.min(200, Math.floor(extent / 3), legacy ? 12 : Math.max(0, Number(value) || 0));
  const marginX = margin(geometry.marginX, width);
  const marginY = margin(geometry.marginY, height);
  const available = Math.min(width - 2 * marginX, height - 2 * marginY);
  const size = Math.max(1, Math.min(240 * scale, available * share));
  const placement = RelayLayout.position(size, size, width, height, { anchor: geometry.anchor, marginX, marginY });
  Object.assign(stage.style, {
    width: size + "px", height: size + "px",
    margin: placement ? "0" : "",
    left: placement ? placement.left + "px" : "",
    top: placement ? placement.top + "px" : "",
  });
}

function queueLimit() {
  return 50;
}

// Stickers have their own place on screen: they never wait for media or music.
function stageBlocked() {
  return stickerBusy && !mediaStageClaimPending && !currentSticker;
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
    payload: { lane: "sticker", busy },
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
  if (lastStageClockPayload.granted === false && lastStageClockPayload.lane === "sticker") {
    mediaStageClaimPending = false;
    reportedMediaStageBusy = false;
    return;
  }
  if (!stickerBusy) return;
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
  stickerBusy = Boolean(payload.stickerBusy);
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
    placeSticker();
  } else if (isPreview) {
    return;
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
  } else if (message.type === "skip") {
    // The skip shortcut also ends a sticker, which releases its stage place.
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
    if (!isPreview) interruptStickerPlayback();
    stickerBusy = false;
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

window.addEventListener("resize", placeSticker);
if (isPreview) {
  stickerElement.src = "/overlay-assets/relay-radar.png";
  stickerElement.classList.add("is-visible");
}
connect();
