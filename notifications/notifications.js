(function notificationOverlayApp() {
const cardElement = document.querySelector("#notification");
const cardLimit = document.querySelector("#notification-limit");
const avatarElement = document.querySelector("#notification-avatar");
const authorElement = document.querySelector("#notification-author");
const guildTagElement = document.querySelector("#notification-guild-tag");
const guildTagBadgeElement = document.querySelector("#notification-guild-tag-badge");
const guildTagNameElement = document.querySelector("#notification-guild-tag-name");
const messageElement = document.querySelector("#notification-message");
const timeElement = document.querySelector("#notification-time");
const parameters = new URLSearchParams(window.location.search);
const relaySecret = RelayConnection.secret(parameters);
const target = parameters.get("target") === "widget" ? "widget" : "obs";
const isPreview = parameters.get("preview") === "1";
const outputClient = isPreview ? "preview" : target === "widget" ? "widget" : "obs";
let interfaceLanguage = parameters.get("lang") || "en";
const moveLabelElement = document.querySelector("#notification-move-label");
const moveLabels = {
  en: "Move notification", fr: "Déplacer la notification", es: "Mover notificación", de: "Benachrichtigung verschieben",
  it: "Sposta notifica", pt: "Mover notificação", pl: "Przesuń powiadomienie", tr: "Bildirimi taşı",
};
const previewCopy = {
  en: { author: "Live preview", message: "Your notification will appear here." },
  fr: { author: "Aperçu en direct", message: "Votre notification apparaîtra ici." },
  es: { author: "Vista previa", message: "Tu notificación aparecerá aquí." },
  de: { author: "Live-Vorschau", message: "Deine Benachrichtigung erscheint hier." },
  it: { author: "Anteprima dal vivo", message: "La tua notifica apparirà qui." },
  pt: { author: "Prévia ao vivo", message: "Sua notificação aparecerá aqui." },
  pl: { author: "Podgląd na żywo", message: "Tutaj pojawi się Twoje powiadomienie." },
  tr: { author: "Canlı önizleme", message: "Bildirimin burada görünecek." },
};
const fallbackAvatar = "/overlay-assets/relay-radar.png";
const anonymousNames = {
  en: "Anonymous", fr: "Anonyme", es: "Anónimo", de: "Anonym", ru: "Аноним",
  zh: "匿名", ko: "익명", ja: "匿名", id: "Anonim",
  it: "Anonimo", pt: "Anônimo", pl: "Anonim", tr: "Anonim",
};
const queue = [];

let config = {
  showAuthor: true,
  notificationsObsEnabled: false,
  notificationQueueLimit: 50,
  notificationDurationMs: 8000,
  notificationSoundEnabled: false,
  notificationSoundObsEnabled: false,
  mediaVolume: 50,
  notificationObsGeometry: {},
  notificationWidgetGeometry: {},
  clock12h: false,
};
let pingElement;
let currentNotification;
let socket;
let playbackGeneration = 0;
let visualTimer;
let pinnedNotification;
let reportedNotificationId;
// A reconnect waits for the server's pin snapshot before draining the local
// queue, so an already pinned message cannot be replaced by a queued item.
let messagePinStateReady = true;
/** True while this notification client (or a peer notification client) holds the stage. */
let notificationBusy = false;
let reportedNotificationStageBusy = false;
let notificationStageClaimPending = false;
let lastStageClockPayload = {};

function notificationSocketUrl(
  host,
  client = outputClient,
  protocol = window.location.protocol === "https:" ? "wss:" : "ws:",
) {
  return `${protocol}//${host}/ws?role=notification&source=notification&client=${encodeURIComponent(client)}&secret=${encodeURIComponent(relaySecret)}${RelayConnection.legacySource(client)}`;
}

document.documentElement.classList.toggle("notification-widget", target === "widget");

const upNextElement = document.querySelector("#up-next");
const pollElement = document.querySelector("#screen-poll");
let upNext;
let poll;
let screenLabels = {};
let screenPaused = false;
let pollTimer;
let widgetSizing = false;
let resizeUnavailable = false;
let desiredWidgetHeight = 0;
let sentWidgetMeasure;
let widgetRequestPending = false;
let widgetRetry;

function renderUpNext() {
  const count = Number(upNext?.count) || 0;
  upNextElement.hidden = target !== "obs" || isPreview || screenPaused || !config.upNextEnabled || count < 1;
  const avatars = document.querySelector("#up-next-avatars");
  avatars.replaceChildren();
  if (!upNextElement.hidden) {
    document.querySelector("#up-next-count").textContent = (screenLabels.screenUpNextCount || "{count}").replace("{count}", String(count));
    if (config.showAuthor) for (const url of (upNext.avatars || []).slice(0, 3)) {
      const avatar = document.createElement("img");
      avatar.alt = "";
      avatar.src = url;
      avatars.append(avatar);
    }
  }
  syncScreenStack();
}

function syncScreenStack() {
  // The widget poll takes the card's own place, so it ignores the OBS stack anchor.
  document.documentElement.classList.toggle("screen-extras", target !== "widget" && (!upNextElement.hidden || !pollElement.hidden));
}

function tickPoll() {
  window.clearTimeout(pollTimer);
  if (!poll || pollElement.hidden) return;
  const remaining = poll.endsAt - Date.now();
  if (remaining <= -10000) {
    poll = null;
    renderPoll();
    return;
  }
  const clock = document.querySelector("#poll-clock");
  const seconds = Math.max(0, Math.ceil(remaining / 1000));
  const formatted = Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
  clock.textContent = poll.finished ? "" : screenLabels.screenPollTimeLeft + " · " + formatted;
  pollTimer = window.setTimeout(tickPoll, Math.min(1000, remaining + 10000));
}

function renderPoll() {
  window.clearTimeout(pollTimer);
  // The owner's widget shows the poll too, but a message takes the short window while it plays.
  pollElement.hidden = (target !== "obs" && target !== "widget") || isPreview || screenPaused || !config.pollEnabled || !poll
    || !screenLabels.screenPollVotes || poll.endsAt + 10000 <= Date.now()
    || (target === "widget" && cardElement.classList.contains("is-visible"));
  syncScreenStack();
  if (pollElement.hidden) return;
  document.querySelector("#poll-question").textContent = poll.question;
  const answers = document.querySelector("#poll-answers");
  answers.replaceChildren();
  const best = Math.max(0, ...poll.answers.map(answer => answer.votes));
  const winners = [];
  for (const answer of poll.answers) {
    const row = document.createElement("li");
    const label = document.createElement("span");
    const count = document.createElement("span");
    const bar = document.createElement("progress");
    label.textContent = answer.text;
    count.textContent = String(answer.votes);
    bar.max = Math.max(1, poll.totalVotes);
    bar.value = answer.votes;
    bar.setAttribute("aria-hidden", "true");
    if (poll.finished && best && best === answer.votes) {
      row.className = "poll-winner";
      winners.push(answer.text);
    }
    row.append(label, count, bar);
    answers.append(row);
  }
  document.querySelector("#poll-total").textContent = screenLabels.screenPollVotes + " · " + poll.totalVotes;
  const result = document.querySelector("#poll-result");
  result.hidden = !poll.finished;
  if (poll.finished) {
    const outcome = winners.length > 1 ? screenLabels.pollTie : screenLabels.pollWinner;
    result.textContent = winners.length ? outcome + " · " + winners.join(", ") : screenLabels.pollNoVotes;
  }
  tickPoll();
  fitWidgetPoll();
}

/** The widget window is short: shrinks the poll until it fits, as for a long message. */
function fitWidgetPoll() {
  if (target !== "widget" || pollElement.hidden) return;
  let fit = 1;
  pollElement.style.setProperty("--poll-fit", "1");
  while (fit > 0.5 && pollElement.scrollHeight > pollElement.clientHeight + 1) {
    fit = Math.round((fit - 0.05) * 100) / 100;
    pollElement.style.setProperty("--poll-fit", String(fit));
  }
}

function isEnabled(notification) {
  if (notification?.gameTrollReceipt === true) return Boolean(config.gameTrollEnabled);
  return target === "widget"
    || Boolean(config.notificationsObsEnabled)
    || Boolean(notification?.relayTest);
}

function queueLimit() {
  return Math.min(50, Math.max(1, Number(config.notificationQueueLimit) || 50));
}

function displayDuration() {
  return Math.min(60000, Math.max(1000, Number(config.notificationDurationMs) || 8000));
}

function applyOutputGeometry() {
  const placement = target === "widget" ? config.notificationWidgetGeometry : config.notificationObsGeometry;
  const stage = document.querySelector(".notification-stage");
  if (stage) {
    const anchor = placement?.anchor || "legacy";
    stage.style.justifyContent = anchor === "legacy" ? "" : anchor.endsWith("Left") ? "flex-start" : anchor.endsWith("Right") ? "flex-end" : "center";
    stage.style.alignItems = anchor === "legacy" ? "" : anchor.startsWith("bottom") ? "flex-end" : anchor === "center" ? "center" : "flex-start";
    // The user places the widget window itself: a vertical margin there only
    // took room from a short window, and the text shrank to fit what was left.
    const marginY = target === "widget" ? Math.min(4, placement.marginY || 0) : placement.marginY || 0;
    stage.style.padding = anchor === "legacy" ? "" : marginY + "px " + (placement.marginX || 0) + "px";
    cardElement.style.alignSelf = anchor === "legacy" ? "" : "auto";
    document.documentElement.style.setProperty("--screen-direction", anchor.startsWith("bottom") ? "column-reverse" : "column");
    document.documentElement.style.setProperty("--screen-align", anchor.endsWith("Left") ? "flex-start" : anchor.endsWith("Right") || anchor === "legacy" ? "flex-end" : "center");
  }
  const geometry = target === "widget"
    ? config.notificationWidgetGeometry
    : config.notificationObsGeometry;
  const crop = (value) => Math.min(40, Math.max(0, Number(value) || 0));
  const rootStyle = document.documentElement.style;
  rootStyle.setProperty("--crop-top", `${crop(geometry?.cropTop)}%`);
  rootStyle.setProperty("--crop-right", `${crop(geometry?.cropRight)}%`);
  rootStyle.setProperty("--crop-bottom", `${crop(geometry?.cropBottom)}%`);
  rootStyle.setProperty("--crop-left", `${crop(geometry?.cropLeft)}%`);
  rootStyle.setProperty("--content-scale", String(contentScale()));
}

function contentScale() {
  const geometry = target === "widget"
    ? config.notificationWidgetGeometry
    : config.notificationObsGeometry;
  return Math.min(400, Math.max(50, Number(geometry?.contentScale) || 100)) / 100;
}

function setGuildTag(guildTag) {
  const name = typeof guildTag?.name === "string" ? guildTag.name.trim() : "";
  if (!name) {
    guildTagElement.hidden = true;
    guildTagNameElement.textContent = "";
    guildTagBadgeElement.hidden = true;
    guildTagBadgeElement.onerror = null;
    guildTagBadgeElement.removeAttribute("src");
    return;
  }

  guildTagNameElement.textContent = name;
  const badgeUrl = typeof guildTag.badgeUrl === "string" ? guildTag.badgeUrl : "";
  if (badgeUrl) {
    guildTagBadgeElement.onerror = () => {
      guildTagBadgeElement.onerror = null;
      guildTagBadgeElement.hidden = true;
    };
    guildTagBadgeElement.src = badgeUrl;
    guildTagBadgeElement.hidden = false;
  } else {
    guildTagBadgeElement.hidden = true;
    guildTagBadgeElement.onerror = null;
    guildTagBadgeElement.removeAttribute("src");
  }
  guildTagElement.hidden = false;
}

function setCardIdentity(notification) {
  authorElement.textContent = config.showAuthor
    ? notification.author?.username || "Discord"
    : anonymousNames[interfaceLanguage] || anonymousNames.en;
  setGuildTag(config.showAuthor ? notification.guildTag : undefined);
  const sentAt = Number(notification.timestamp);
  timeElement.textContent = sentAt > 0 ? sentTime(sentAt) : "";
  timeElement.hidden = !timeElement.textContent;
  avatarElement.onerror = () => {
    avatarElement.onerror = null;
    avatarElement.src = fallbackAvatar;
  };
  avatarElement.src = config.showAuthor
    ? notification.author?.displayAvatarUrl || fallbackAvatar
    : fallbackAvatar;
  // Config (geometry, author) and appearance (text size, style) changes both
  // re-render the identity of the card on screen.
  fitWidgetCard();
}

/** Hour and minute the message was sent, 24-hour (14:30) or 12-hour (2:30 PM). */
function sentTime(timestamp) {
  const hour12 = Boolean(config.clock12h);
  const options = { hour: hour12 ? "numeric" : "2-digit", minute: "2-digit", hour12 };
  try {
    return new Date(timestamp).toLocaleTimeString(interfaceLanguage, options);
  } catch {
    return new Date(timestamp).toLocaleTimeString([], options);
  }
}

function setCardContent(notification) {
  const segments = Array.isArray(notification.segments) ? notification.segments : [];
  cardElement.classList.toggle("is-sticker-only", segments.some((segment) => segment.kind === "sticker" && segment.url)
    && segments.every((segment) => segment.kind === "sticker" || !String(segment.value || "").trim()));
  setCardIdentity(notification);
  messageElement.replaceChildren();
  if (Array.isArray(notification.segments)) {
    for (const segment of notification.segments) {
      if ((segment.kind === "emoji" || segment.kind === "sticker") && segment.url) {
        const image = document.createElement("img");
        image.className = segment.kind === "sticker"
          ? "notification-card__sticker"
          : "notification-card__emoji";
        image.src = segment.url;
        image.alt = segment.value || segment.kind;
        image.onerror = () => image.replaceWith(document.createTextNode(segment.value || ""));
        messageElement.append(image);
      } else {
        messageElement.append(document.createTextNode(segment.value || ""));
      }
    }
  } else {
    messageElement.textContent = notification.text || "";
  }
}

function showCard() {

  cardLimit.hidden = false;
  cardElement.classList.add("is-visible");
  cardElement.setAttribute("aria-hidden", "false");
  fitWidgetCard();
  if (target === "widget") renderPoll();
}

/** Shrinks the widget card's content until the window holds it: with a short
 * window or a large content scale, the name and the message spilled over the
 * card's edges. Runs again when a setting changes the card on screen. */
function fitWidgetCard() {
  if (target !== "widget" || !cardElement.classList.contains("is-visible")) return;
  if (widgetSizing && !resizeUnavailable) {
    cardElement.classList.add("measure-height");
    const stage = document.querySelector(".notification-stage");
    const style = stage ? window.getComputedStyle(stage) : {};
    const padding = (parseFloat(style.paddingTop) || 0) + (parseFloat(style.paddingBottom) || 0);
    const natural = Math.ceil(cardElement.getBoundingClientRect().height + padding);
    cardElement.classList.remove("measure-height");
    requestWidgetHeight(Math.min(config.notificationWidgetMaxHeight, natural));
    return;
  }
  // Down to half the normal size (content scale 100%): at 400% a 90 px
  // window needs the content below half of its scaled size.
  const floor = 0.5 / Math.max(1, contentScale());
  let fit = 1;
  cardElement.style.setProperty("--notification-fit", "1");
  while (fit > floor && cardElement.scrollHeight > cardElement.clientHeight + 1) {
    fit = Math.max(floor, Math.round((fit - 0.05) * 100) / 100);
    cardElement.style.setProperty("--notification-fit", String(fit));
  }
}

function requestWidgetHeight(height) {
  const invoke = window.__TAURI__?.core?.invoke;
  if (target !== "widget" || isPreview || !invoke) return;
  desiredWidgetHeight = height;
  const key = [height, window.innerWidth, window.innerHeight, config.notificationWidgetMaxHeight, config.notificationWidgetBaseHeight].join("/");
  if (widgetRequestPending || sentWidgetMeasure === key) return;
  sentWidgetMeasure = key;
  widgetRequestPending = true;
  window.clearTimeout(widgetRetry);
  invoke("fit_notification_widget", { height }).then(accepted => {
    widgetRequestPending = false;
    if (accepted === false) {
      // The user dragged a resize handle. Refit after their saved base size settles.
      widgetRetry = window.setTimeout(() => { sentWidgetMeasure = undefined; requestWidgetHeight(desiredWidgetHeight); }, 450);
    } else requestWidgetHeight(desiredWidgetHeight);
  }).catch(() => {
    widgetRequestPending = false;
    sentWidgetMeasure = undefined;
    resizeUnavailable = true;
    document.documentElement.classList.remove("widget-auto-grow");
    fitWidgetCard();
  });
}

function normalizeInterfaceLanguage(value) {
  const primary = String(value || "en").split(/[-_]/)[0].toLowerCase();
  return ["en", "fr", "es", "de", "it", "pt", "pl", "tr", "ru", "zh", "ko", "ja", "id"].includes(primary) ? primary : "en";
}

function showPreview() {
  const copy = previewCopy[interfaceLanguage] || previewCopy.en;
  setCardContent(parameters.get("sample") === "sticker"
    ? { author: { username: copy.author }, segments: [{ kind: "sticker", url: "/overlay-assets/relay-radar.png", value: "Relay" }] }
    : { author: { username: copy.author }, text: copy.message });
  showCard();
}

function playNotificationPing() {
  if (isPreview) {
    return;
  }
  const enabled = target === "widget"
    ? Boolean(config.notificationSoundEnabled)
    : Boolean(config.notificationSoundObsEnabled);
  if (!enabled) {
    return;
  }
  if (!pingElement) {
    if (typeof Audio !== "function") {
      return;
    }
    pingElement = new Audio();
  }
  pingElement.volume = Math.min(1, Math.max(0, (Number(config.mediaVolume) || 50) / 100));
  pingElement.src = `/notification-sound?secret=${encodeURIComponent(relaySecret)}`;
  pingElement.play().catch(() => {});
}

function hideCard() {
  cardLimit.hidden = true;
  cardElement.classList.remove("is-visible");
  cardElement.setAttribute("aria-hidden", "true");
  if (widgetSizing) requestWidgetHeight(0);
  if (target === "widget") renderPoll();
}

/** Ends the current card's timer; a newer generation ignores stale callbacks. */
function resetPlayback() {
  playbackGeneration += 1;
  window.clearTimeout(visualTimer);
}

function syncNotificationStageBusy(busy, force = false) {
  if (isPreview || socket?.readyState !== 1) return;
  if (!force && busy === reportedNotificationStageBusy) return;
  reportedNotificationStageBusy = busy;
  if (!busy) notificationBusy = false;
  socket.send(JSON.stringify({
    type: "stageClock",
    payload: { lane: "notification", busy },
  }));
}

function sameNotification(left, right) {
  if (!left || !right) return false;
  if (left.id && right.id) return left.id === right.id;
  return left === right;
}

function syncNotificationVisibility(visible, notification = currentNotification) {
  if (isPreview || socket?.readyState !== 1) return;
  if (visible) {
    const id = typeof notification?.id === "string" ? notification.id : "";
    if (!id || reportedNotificationId === id) return;
    reportedNotificationId = id;
    socket.send(JSON.stringify({
      type: "notificationState",
      payload: { visible: true, notification },
    }));
    return;
  }
  if (!reportedNotificationId) return;
  const id = reportedNotificationId;
  reportedNotificationId = undefined;
  socket.send(JSON.stringify({
    type: "notificationState",
    payload: { visible: false, id },
  }));
}

function currentNotificationIsPinned() {
  return sameNotification(currentNotification, pinnedNotification);
}

function holdCurrentNotification() {
  if (!currentNotificationIsPinned()) return;
  // A pinned card stays visible without holding the text place.
  window.clearTimeout(visualTimer);
  syncNotificationStageBusy(false);
}

function applyMessagePin(payload = {}) {
  messagePinStateReady = true;
  cardElement.classList.toggle("is-featured", Boolean(payload.pinned && payload.featuredUntilMs));
  const pinned = Boolean(payload.pinned) && payload.message;
  if (!pinned) {
    const wasPinned = Boolean(pinnedNotification);
    pinnedNotification = undefined;
    if (!wasPinned) {
      if (!currentNotification) playNext();
      return;
    }
    if (!currentNotification) {
      playNext();
      return;
    }
    finishCurrent(playbackGeneration);
    return;
  }

  pinnedNotification = payload.message;
  if (currentNotificationIsPinned()) {
    if (payload.featuredUntilMs) {
      currentNotification = pinnedNotification;
      setCardContent(currentNotification);
    }
    holdCurrentNotification();
    return;
  }

  if (currentNotification) {
    syncNotificationVisibility(false);
    resetPlayback();
    currentNotification = undefined;
    hideCard();
    syncNotificationStageBusy(false);
  }
  if (!isEnabled(pinnedNotification)) return;
  currentNotification = pinnedNotification;
  setCardContent(currentNotification);
  showCard();
  syncNotificationVisibility(true, currentNotification);
  syncNotificationStageBusy(false);
}

function applyStageClock(payload = {}) {
  lastStageClockPayload = payload && typeof payload === "object" ? payload : {};
  // Text cards have their own place: media and YouTube never hold them back.
  notificationBusy = Boolean(payload.notificationBusy);
  resolveNotificationStageClaim();
  playNext();

}

function resolveNotificationStageClaim() {
  if (!notificationStageClaimPending) return;
  if (lastStageClockPayload.granted === false && lastStageClockPayload.lane === "notification") {
    notificationStageClaimPending = false;
    reportedNotificationStageBusy = false;
    return;
  }
  if (!notificationBusy) return;
  notificationStageClaimPending = false;
  beginCurrentNotification();
}

function beginCurrentNotification() {
  if (currentNotification || queue.length === 0 || !isEnabled(queue[0])) {
    syncNotificationStageBusy(false);
    return;
  }
  currentNotification = queue.shift();
  const generation = playbackGeneration;
  setCardContent(currentNotification);
  showCard();
  if (dodgesMedia) keepClearOfMedia();
  playNotificationPing();
  syncNotificationVisibility(true, currentNotification);
  // The claim that caused this begin was sent before the server grant. Echo
  // the held state after the visibility report so clients observe both in a
  // deterministic order; the server treats an existing claim as idempotent.
  syncNotificationStageBusy(true, true);
  visualTimer = window.setTimeout(() => completeCurrentPlayback(generation), displayDuration());
}

function completeCurrentPlayback(expectedGeneration = playbackGeneration) {
  if (!currentNotification || expectedGeneration !== playbackGeneration) {
    return;
  }
  if (currentNotificationIsPinned()) {
    resetPlayback();
    holdCurrentNotification();
    return;
  }
  finishCurrent(expectedGeneration);
}

function finishCurrent(expectedGeneration = playbackGeneration) {
  if (!currentNotification || expectedGeneration !== playbackGeneration) {
    return;
  }
  syncNotificationVisibility(false, currentNotification);
  resetPlayback();
  currentNotification = undefined;
  hideCard();
  syncNotificationStageBusy(false);
  playNext();

}

function playNext() {
  if (
    currentNotification
    || queue.length === 0
    || !isEnabled(queue[0])
    || notificationStageClaimPending
    || !messagePinStateReady
  ) {
    return;
  }
  notificationStageClaimPending = true;
  syncNotificationStageBusy(true);
}

function enqueue(notification) {
  if (!isEnabled(notification)) {
    return;
  }
  if (currentNotificationIsPinned() && sameNotification(notification, pinnedNotification)) {
    return;
  }
  if (queue.length >= queueLimit()) {
    return;
  }
  queue.push(notification);
  playNext();
}

function clearNotifications() {
  queue.length = 0;
  if (currentNotification) {
    syncNotificationVisibility(false, currentNotification);
    resetPlayback();
    currentNotification = undefined;
  }
  pinnedNotification = undefined;
  cardElement.classList.remove("is-featured");
  notificationStageClaimPending = false;
  syncNotificationStageBusy(false);

  hideCard();

}

// Game Troll draws its screen effects in a popup over the game, which an OBS game capture
// never shows. Relay Visual repeats them for viewers (same look as gui/game-effect.css).
const gameEffectElement = document.querySelector("#game-effect");
const gameEffectKinds = ["ink", "rain", "lost", "countdown", "black"];
let gameEffectId;
let gameEffectTimer;

function endGameEffect(id) {
  if (id !== undefined && id !== gameEffectId) return;
  gameEffectId = undefined;
  window.clearTimeout(gameEffectTimer);
  gameEffectElement.hidden = true;
  gameEffectElement.className = "game-effect";
  gameEffectElement.replaceChildren();
}

function showGameEffect(effect) {
  if (target === "widget" || isPreview || screenPaused || !config.gameTrollEnabled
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
    applyOutputGeometry();
    resizeUnavailable = false;
    widgetSizing = target === "widget" && !isPreview && Boolean(window.__TAURI__?.core?.invoke) && config.notificationWidgetMaxHeight > 0;
    document.documentElement.classList.toggle("widget-auto-grow", widgetSizing);
    const capped = target === "obs" && config.obsCardMaxHeight > 0;
    document.documentElement.classList.toggle("obs-card-limit", capped);
    document.documentElement.style.setProperty("--obs-card-max-height", capped ? config.obsCardMaxHeight + "px" : "none");
    if ((!currentNotification && widgetSizing) || (!widgetSizing && sentWidgetMeasure !== undefined)) requestWidgetHeight(0);
    if (!config.pollEnabled) poll = null;
    if (!config.upNextEnabled) upNext = null;
    if (!config.gameTrollEnabled) endGameEffect();
    renderPoll();
    renderUpNext();

    reconnect.setPort(Number(message.payload?.port));
    queue.length = Math.min(queue.length, queueLimit());
    if (!isEnabled() && !config.gameTrollEnabled) {
      clearNotifications();
    } else {
      for (let i = queue.length - 1; i >= 0; i--) {
        if (!isEnabled(queue[i])) queue.splice(i, 1);
      }
      if (pinnedNotification && !isEnabled(pinnedNotification)) pinnedNotification = undefined;
      if (currentNotification && !isEnabled(currentNotification)) finishCurrent();
    }
    if (isPreview) showPreview();
    else if (currentNotification) setCardIdentity(currentNotification);
  } else if (message.type === "upNext") {
    upNext = screenPaused || !config.upNextEnabled ? null : message.payload;
    renderUpNext();
  } else if (message.type === "poll") {
    const next = message.payload;
    poll = !screenPaused && config.pollEnabled && Array.isArray(next?.answers) && next.answers.length >= 2 && next.answers.length <= 4
      && Number.isFinite(next.endsAt) && next.answers.every(answer => typeof answer?.text === "string" && Number.isInteger(answer.votes) && answer.votes >= 0)
      ? next : null;
    renderPoll();
  } else if (message.type === "outputsPaused") {
    screenPaused = Boolean(message.payload);
    if (screenPaused) { upNext = null; poll = null; endGameEffect(); }
    renderUpNext();
    renderPoll();
  } else if (message.type === "gameEffect") {
    showGameEffect(message.payload);
  } else if (message.type === "gameEffectEnd") {
    endGameEffect(message.payload);
  } else if (message.type === "notification") {
    if (isPreview) return;
    if (message.payload) enqueue(message.payload);
  } else if (message.type === "messagePin") {
    if (isPreview) return;
    applyMessagePin(message.payload);
  } else if (message.type === "stageClock") {
    if (isPreview) return;
    applyStageClock(message.payload);
  } else if (message.type === "testOutput") {
    if (isPreview) return;
    const outputTest = message.payload;
    if (outputTest?.target === "notification" && outputTest.notification) {
      enqueue({ ...outputTest.notification, relayTest: true });
    }
  } else if (message.type === "skip") {
    if (isPreview || currentNotificationIsPinned()) return;
    finishCurrent();
  } else if (message.type === "clear") {
    if (isPreview) return;
    clearNotifications();
    endGameEffect();
    upNext = null;
    poll = null;
    renderUpNext();
    renderPoll();
  } else if (message.type === "appearance") {
    applyAppearance(message.payload);
  }
}

function applyAppearance(preferences = {}) {
  interfaceLanguage = normalizeInterfaceLanguage(preferences.language || interfaceLanguage);
  if (preferences.screenLabels) screenLabels = preferences.screenLabels;
  renderUpNext();
  renderPoll();
  document.documentElement.lang = interfaceLanguage;
  document.documentElement.dataset.theme = preferences.theme || "dark";
  const rgb = Array.isArray(preferences.accentRgb) ? preferences.accentRgb : [88, 185, 137];
  document.documentElement.style.setProperty("--accent", `rgb(${rgb.join(" ")})`);
  document.documentElement.style.setProperty("--font-scale", String((preferences.fontScale || 100) / 100));
  globalThis.relayOutputTheme?.applyOutputTheme(document.documentElement, preferences);
  if (moveLabelElement) moveLabelElement.textContent = moveLabels[interfaceLanguage] || moveLabels.en;
  if (isPreview) showPreview();
  else if (currentNotification) setCardIdentity(currentNotification);
}

applyAppearance({ language: interfaceLanguage, fontScale: 100, accentRgb: [88, 185, 137] });
applyOutputGeometry();

/** Media cards shown by the other layers of the OBS Relay Visual source. */
function mediaCardRects() {
  try {
    return [...window.parent.document.querySelectorAll("iframe")]
      .filter((frame) => frame.contentWindow !== window)
      .flatMap((frame) => [...(frame.contentDocument?.querySelectorAll("main .is-visible") || [])])
      .map((element) => element.getBoundingClientRect())
      .filter((rect) => rect.width > 0 && rect.height > 0);
  } catch {
    return [];
  }
}

function keepClearOfMedia() {
  // The text card stays on its anchor; active companion cards dodge as one stack.
  const extras = !upNextElement.hidden || !pollElement.hidden;
  const stack = document.querySelector(".notification-stack");
  const element = extras && stack ? stack : config.obsCardMaxHeight > 0 ? cardLimit : cardElement;
  cardElement.style.translate = "";
  cardLimit.style.translate = "";
  if (stack) stack.style.translate = "";
  if (!extras && !currentNotification) return;
  const offset = RelayLayout.dodge(element.getBoundingClientRect(), mediaCardRects(), window.innerHeight);
  if (offset) element.style.translate = "0 " + offset + "px";

}

// In OBS the text card shares the Relay Visual source with the media layers,
// which can be on screen at the same time. The Windows widget windows are
// moved apart by Relay instead (notification_widget.rs).
const dodgesMedia = Boolean(window.frameElement) && target !== "widget" && !isPreview;
if (dodgesMedia) window.setInterval(keepClearOfMedia, 250);

const reconnect = RelayConnection.reconnect(connect, (host) => notificationSocketUrl(host, "probe", "ws:"));

function connect() {
  socket = new WebSocket(notificationSocketUrl(window.location.host));
  socket.addEventListener("open", () => {
    reconnect.opened();
    playNext();
  });
  socket.addEventListener("message", handleMessage);
  socket.addEventListener("close", () => {
    upNext = null;
    poll = null;
    screenPaused = false;
    endGameEffect();
    renderUpNext();
    renderPoll();
    // Stop the current notification but keep the queue for after the reconnect.
    if (currentNotification) {
      resetPlayback();
      currentNotification = undefined;
    }
    reportedNotificationId = undefined;
    messagePinStateReady = false;
    reportedNotificationStageBusy = false;
    notificationStageClaimPending = false;
    notificationBusy = false;
    if (!isPreview) {
      hideCard();
    }
    reconnect.closed();
  });
  socket.addEventListener("error", () => socket.close());
}

window.setWidgetLocked = (locked) => {
  document.documentElement.classList.toggle("widget-edit", !locked);
};

if (target === "widget") {
  const locked = parameters.get("locked") === "1";
  window.setWidgetLocked(locked);
  const moveLayer = document.querySelector("#notification-move-layer");
  moveLayer?.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) {
      return;
    }
    const tauri = window.__TAURI__;
    const current =
      tauri?.webviewWindow?.getCurrentWebviewWindow?.() ||
      tauri?.window?.getCurrentWindow?.();
    current?.startDragging?.().catch(() => {});
  });
}

// Widget windows are not web pages: no browser menu on right click.
window.addEventListener("contextmenu", (event) => event.preventDefault());
cardElement.addEventListener?.("load", fitWidgetCard, true);
window.addEventListener("resize", fitWidgetCard);
window.addEventListener("beforeunload", () => {
  reconnect.unload();
  window.clearTimeout(widgetRetry);
  window.clearTimeout(pollTimer);

  socket?.close();
});

connect();
}());
