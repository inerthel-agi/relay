// Error categories for translated messages, and a shareable diagnostic without secrets.

// Ordered: the first matching pattern wins. Keys live in translations.mjs.
const errorCategories = [
  [/relay is paused/i, "errPaused"],
  [/obs is not reachable|obs did not answer/i, "errObsUnreachable"],
  [/obs websocket password|obs asks for a websocket password/i, "errObsPassword"],
  [/discord bot is not connected|connect the discord bot|bot offline/i, "errBotOffline"],
  [/shortcut is already in use/i, "errShortcutInUse"],
  [/file with that name already exists/i, "errFileExists"],
  [/startup setting|windows startup/i, "errStartup"],
  [/manage messages|manage roles|manage channels|missing permissions|permission/i, "errDiscordPermission"],
  [/synchroni[sz]e .*discord|discord (command )?schema/i, "errDiscordSync"],
  [/(message|channel|role|welcome)[^.]*(id|link)[^.]*(invalid|must belong)|invalid discord message id|enter a valid discord/i, "errInvalidDiscordId"],
  [/no longer (in history|pending|available|waiting|visible|exists)|is no longer|unavailable\.$/i, "errNoLongerAvailable"],
  [/youtube (is not configured|api key)|saved youtube api key/i, "errYoutubeKey"],
  [/youtube (search|duration lookup)/i, "errYoutubeSearch"],
  [/helper|ffmpeg|yt-dlp|youtube download/i, "errDownloadTool"],
  [/installer|updater signature|release (version|asset)|github (response|release)/i, "errUpdate"],
  [/timed out|timeout|error sending request|connection (refused|reset)|dns|network/i, "errNetwork"],
  [/too large|must be under|exceeds|size limit|size is outside/i, "errFileTooLarge"],
  [/unsupported|not h\.264|invalid hevc|format/i, "errUnsupportedFormat"],
  [/must be between|outside the supported bounds|must contain at most|may contain at most|within the source/i, "errOutOfRange"],
];

export function errorCategory(message) {
  const text = String(message ?? "");
  return errorCategories.find(([pattern]) => pattern.test(text))?.[1] || null;
}

export function translatedError(error, t) {
  const key = errorCategory(error);
  return key ? t(key) : runtimeMessages.has(String(error)) ? t(String(error)) : String(error);
}

const runtimeMessages = new Set([
  "trollUnavailable", "trollDisarmed", "trollAccess", "trollForeground", "trollExclusiveFullscreen", "trollInputUnavailable",
  "trollLiveRequired", "trollBusy", "trollCancelled", "trollFiltered", "trollReplyFailed",
  "trollInvalidGame", "trollInvalidKey", "trollInvalidDigits", "trollInvalidDistance",
  "trollInvalidAccess", "trollInvalidSettings", "trollInvalidEffect", "trollNameConflict",
  "trollCommandLimit", "trollSettingsChanged", "trollInvalidEmoji",
  "pollInvalid", "pollBusy", "pollBlocked", "pollUnavailable", "pollPermission", "pollClosed",
  "pollNameConflict", "pollCommandLimit", "screenHeightInvalid",
  "liveFeatureReplyFailed", "liveReactionFailed", "liveReviewUnavailable", "livePanicActive",
  "liveShortcutUnavailable", "shortcutInvalid", "errDiscordSync", "livePaused", "liveInvalidRole",
  "discordReconnecting", "previousUncleanExit", "imageCheckUnavailable", "cleanupReadFailed",
  "cleanupDeleteFailed", "cleanupSaveFirst", "botOffline",
  "settingsNewerVersion", "settingsPartReset",
]);

const alertAreas = {
  pollResponse: "pollTitle", pollVote: "pollTitle", pollResult: "pollTitle",
  reviewOverlay: "liveReviewOverlay", mediaLimitReaction: "liveMediaLimits", featuredMessage: "liveFeatured",
  discord: "navDiscord", channelAccess: "navDiscord", discordResponse: "navDiscordCommands",
  commandSchema: "navDiscordCommands", customAck: "customCommands", customEdit: "customCommands",
  customResponse: "customCommands", cleanup: "relayChannel", formerCleanup: "legacyCleanup",
  imageCheck: "aiImageGuard", imageDelete: "aiImageGuard", privacyDelete: "navModeration",
  moderationTimeout: "navModeration", honeypot: "honeypotChannel", honeypotNotice: "honeypotChannel",
  youtubeKey: "navMusic", musicSearch: "navMusic", musicResults: "navMusic", clipModal: "navMusic",
  loopButton: "navMusic", musicInteraction: "navMusic", musicModal: "navMusic",
  musicAutoCleanup: "navMusic", musicPurge: "navMusic",
};

export function runtimeMessage(message, t) {
  return runtimeMessages.has(message) ? t(message) : translatedError(message, t);
}

export function alertLines(alerts, t, date) {
  return alerts.map(({ atMs, source, message }) => [
    date(atMs), alertAreas[source] && t(alertAreas[source]), runtimeMessage(message, t),
  ].filter(Boolean).join(" · "));
}

export function cleanupView(bot, config, channel, enabled, t, date) {
  const cleanup = bot.cleanup || {};
  const saved = Boolean(config?.mediaCleanupEnabled && channel && channel === config.watchedChannelId && enabled);
  const busy = cleanup.running || cleanup.queued;
  const lines = [];
  if (cleanup.lastAtMs && (!cleanup.channelId || cleanup.channelId === channel)) {
    lines.push(t("cleanupLastSweep").replace("{time}", date(cleanup.lastAtMs))
      .replace("{deleted}", cleanup.deleted).replace("{gone}", cleanup.alreadyGone).replace("{refused}", cleanup.refused));
  }
  if (!saved) {
    lines.push(t(enabled ? "cleanupSaveFirst" : "cleanupOff"));
  } else if (!bot.connected) {
    lines.push(t("botOffline"));
  } else {
    if (busy) lines.push(t("cleanupRunning"));
    const error = bot.alerts?.find((alert) => alert.source === "cleanup");
    if (error) lines.push(runtimeMessage(error.message, t));
    if (cleanup.nextAtMs && !busy) lines.push(t("cleanupNextSweep").replace("{time}", date(cleanup.nextAtMs)));
  }
  return { text: lines.join(" "), canRun: saved && bot.connected && !busy };
}

// Removes anything that could identify or unlock the user's setup.
export function sanitizeDiagnosticText(value) {
  return String(value ?? "")
    .replace(/[\w-]{23,28}\.[\w-]{6,7}\.[\w-]{27,}/g, "[discord-token]")
    .replace(/([?&](?:secret|token|key|client_id)=)[^&\s]+/gi, "$1[redacted]")
    .replace(/(?<![?&])\b(?:secret|token|api[_ -]?key)\s*[:=]\s*(?!\[redacted\])\S+/gi, "[redacted]")
    .replace(/\b[A-Za-z0-9+/_-]{32,}={0,2}/g, "[redacted]")
    .replace(/\b\d{17,20}\b/g, "[discord-id]")
    .replace(/([A-Za-z]:\\Users\\)[^\\\s]+/gi, "$1[user]")
    .replace(/(\/(?:home|Users)\/)[^/\s]+/g, "$1[user]");
}

const yesNo = (value) => (value ? "yes" : "no");

function outputLine(name, output = {}) {
  const count = (value) => Math.max(0, Number(value) || 0);
  const last = Number(output.lastConnectedAt) > 0 ? new Date(Number(output.lastConnectedAt)).toISOString() : "never";
  return `  ${name}: obs ${count(output.obsClients)}, widget ${count(output.widgetClients)}, preview ${count(output.previewClients)}, last connected ${last}`;
}

// Plain English on purpose: the report is meant to be pasted into a support request.
export function buildDiagnosticReport({ version, bootstrap = {}, interfaceState = {}, setup = {}, recentErrors = [], now = new Date() }) {
  const config = bootstrap.config || {};
  const outputs = bootstrap.server?.outputs || {};
  const lines = [
    "Relay diagnostic",
    `Generated: ${now.toISOString()}`,
    `Version: ${version || "unknown"} (Windows)`,
    `Interface: language ${interfaceState.locale || "?"}, design ${interfaceState.design || "?"}, theme ${interfaceState.theme || "?"}, text ${interfaceState.fontScale || 100}%`,
    "",
    "Discord",
    `  credentials saved: ${yesNo(bootstrap.credentials?.configured)}`,
    `  bot connected: ${yesNo(bootstrap.bot?.connected)}`,
    ...(bootstrap.bot?.alerts || []).map(({ atMs, source, message }) =>
      `  [${new Date(atMs).toISOString()}] ${source}: ${sanitizeDiagnosticText(message)}`),
    `  visible channels: ${(bootstrap.channels || []).length}`,
    `  Relay channel set: ${yesNo(config.watchedChannelId)}`,
    `  Relay channel choice pending: ${yesNo(config.watchedChannelId && config.formerMessageChannelId && config.watchedChannelId !== config.formerMessageChannelId)}`,
    `  music channel set: ${yesNo(config.musicChannelId)}`,
    `  security trap set: ${yesNo(config.honeypotChannelId)}`,
    `  YouTube key saved: ${yesNo(bootstrap.credentials?.youtubeConfigured)}`,
    `  AI provider: ${["openai", "anthropic"].includes(config.ai?.provider) ? config.ai.provider : "none"}`,
    `  AI keys saved: OpenAI ${yesNo(bootstrap.credentials?.openaiConfigured)}, Anthropic ${yesNo(bootstrap.credentials?.anthropicConfigured)}`,
    "",
    "Local server",
    `  online: ${yesNo(bootstrap.server?.connected)}`,
    `  port: ${config.port ?? "?"}`,
    `  error: ${sanitizeDiagnosticText(bootstrap.server?.error) || "none"}`,
    `  connected outputs: ${Math.max(0, Number(bootstrap.server?.overlayClients) || 0)}`,
    outputLine("visual", outputs.visual),
    outputLine("audio", outputs.audio),
    outputLine("notification", outputs.notification),
    outputLine("sticker", outputs.sticker),
    outputLine("reaction", outputs.reaction),
    "",
    "Widgets",
    `  media: visible ${yesNo(bootstrap.widget?.visible)}, locked ${yesNo(bootstrap.widget?.locked)}`,
    `  notifications: visible ${yesNo(bootstrap.notificationWidget?.visible)}, locked ${yesNo(bootstrap.notificationWidget?.locked)}`,
    "",
    "Features",
    `  manual moderation: ${yesNo(config.moderationEnabled)}`,
    `  privacy scan: ${yesNo(config.privacyScanEnabled)}`,
    `  OBS message notifications: ${yesNo(config.notificationsObsEnabled)}`,
    `  show author: ${yesNo(config.showAuthor)}`,
    `  queued media: ${(bootstrap.queue || []).length}`,
    `  awaiting moderation: ${(bootstrap.pendingMedia || []).length}`,
    `  history items: ${(bootstrap.history || []).length}`,
    "",
    "Setup checklist",
    ...Object.entries(setup).filter(([, value]) => value !== null).map(([step, value]) => `  ${step}: ${value ? "done" : "to do"}`),
    "",
    "Log file (relay.log)",
    `  last error: ${sanitizeDiagnosticText(bootstrap.lastLoggedError) || "none"}`,
    "",
    "Recent panel errors",
    ...(recentErrors.length
      ? recentErrors.map(({ at, message }) => `  ${new Date(at).toISOString()} ${sanitizeDiagnosticText(message)}`)
      : ["  none"]),
  ];
  return lines.join("\n");
}
