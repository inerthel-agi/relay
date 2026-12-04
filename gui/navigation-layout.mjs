import { trollReady } from "./game-troll.mjs";

// Bookmarks, the tray and setting links also use these route names.
export const pageMetadata = {
  overview: { title: "shellHome" }, live: { title: "navGroupLive", focus: "list" },
  features: { title: "shellFeatures" }, protection: { title: "shellProtection" }, settings: { title: "navSettings" },
  messages: { parent: "features", title: "moduleMessages" },
  liveReview: { parent: "live", page: "live", title: "pendingMedia", focus: true },
  liveNow: { parent: "live", page: "live", title: "liveNowTitle", focus: "list" },
  liveComfort: { parent: "live", page: "live", title: "liveComfortTitle", focus: "list" },
  // The Live hub's own way to the poll, so its back button and breadcrumb stay in Live.
  livePoll: { parent: "live", page: "live", title: "pollTitle", focus: true },
  softPause: { parent: "liveComfort", page: "live", title: "livePause", target: "soft-pause-settings", focus: "list" },
  reviewOverlay: { parent: "liveComfort", page: "live", title: "liveReviewOverlay", target: "review-overlay-settings", focus: "list" },
  memberMedia: { parent: "liveComfort", page: "live", title: "liveMediaLimits", target: "member-media-settings", focus: "list" },
  gameTroll: { parent: "features", title: "trollTitle" },
  trollLive: { parent: "live", page: "live", title: "trollTitle", target: "game-troll-live", focus: true },
  trollGames: { parent: "gameTroll", page: "gameTroll", title: "trollGames", target: "troll-game-settings" },
  trollAccessSettings: { parent: "gameTroll", page: "gameTroll", title: "trollAccessSettings", target: "troll-access-settings" },
  trollEffects: { parent: "gameTroll", page: "gameTroll", title: "trollEffects", target: "troll-effect-settings" },
  trollRouletteSettings: { parent: "gameTroll", page: "gameTroll", title: "trollRoulette", target: "troll-roulette-settings" },
  poll: { parent: "features", title: "pollTitle", page: "live", target: "live-poll", focus: true },
  onScreen: { parent: "overlay", title: "screenOutputSettings", page: "overlay", target: "screen-output-settings" },
  featured: { parent: "features", title: "liveFeatured", page: "live", target: "featured-settings", focus: true },
  media: { parent: "features", title: "navMedia" },
  history: { parent: "media", title: "navHistory", page: "media", target: "media-history" },
  music: { parent: "features", title: "navMusic" }, reactions: { parent: "features", title: "moduleReactions" },
  commands: { parent: "features", title: "navDiscordCommands" },
  moderation: { parent: "protection", title: "moderationProtectionLevel", focus: "list" },
  review: { parent: "protection", title: "modPartManual", page: "moderation", target: "moderation-manual", focus: true },
  words: { parent: "protection", title: "modPartWords", page: "moderation", target: "moderation-automod", focus: true },
  images: { parent: "protection", title: "shellImages", page: "moderation", target: "moderation-ai-image-guard", focus: true },
  privacy: { parent: "protection", title: "modPartPrivacy", page: "moderation", target: "moderation-privacy", focus: true },
  honeypot: { parent: "protection", title: "honeypotChannel", page: "discord", target: "trap-settings", focus: true },
  cleanup: { parent: "protection", title: "shellCleanup" },
  discord: { parent: "settings", title: "navDiscord" }, overlay: { parent: "settings", title: "navOutputs" },
  personalization: { parent: "settings", title: "appearance" },
  shortcuts: { parent: "settings", title: "controlsGroup", page: "media", target: "keyboard-settings" },
  help: { parent: "settings", title: "navHelp" }, changelog: { parent: "settings", title: "navChangelog" },
  about: { parent: "settings", title: "navAbout" },
};

export function routePath(route) {
  const path = [];
  while (Object.hasOwn(pageMetadata, route)) {
    path.unshift(route);
    route = pageMetadata[route].parent;
  }
  return path;
}

export function clearRouteFocus(root) {
  for (const node of root.querySelectorAll(".is-focus-path, .is-focus-hidden")) {
    if (node.classList.contains("opened-for-route")) node.open = false;
    node.classList.remove("is-focus-path", "is-focus-hidden", "opened-for-route");
  }
}

// A focused route shows only its own sections of a shared page: the marked elements, their
// ancestors and the form's save row or status. Everything else on the way is hidden until the next route.
// `solo` (one section) also opens and flattens its disclosures; a list keeps them collapsible.
export function focusRoute(root, route, solo = true) {
  const marks = [...root.querySelectorAll(`[data-setting-route="${route}"], [data-focus~="${route}"]`)];
  const path = new Set();
  for (const mark of marks) for (let node = mark; node && node !== root; node = node.parentElement) path.add(node);
  for (const node of path) {
    if (solo) {
      node.classList.add("is-focus-path");
      if (node.tagName === "DETAILS" && !node.open) {
        node.classList.add("opened-for-route");
        node.open = true;
      }
    }
    for (const sibling of node.parentElement.children) {
      if (!path.has(sibling) && !sibling.matches(".settings-actions, .save-state")) sibling.classList.add("is-focus-hidden");
    }
  }
  return marks.length > 0;
}

// A target within a shared detail page belongs to its most specific destination.
export function routeForElement(element) {
  return element?.closest("[data-setting-route]")?.dataset.settingRoute
    || element?.closest("[data-page]")?.dataset.page;
}

export function initialRoute(trayPage, lastPage, restore) {
  if (Object.hasOwn(pageMetadata, trayPage)) return trayPage;
  return restore && Object.hasOwn(pageMetadata, lastPage) ? lastPage : "overview";
}

export function statusMessage(bot, bootstrap, nextRequiredStep) {
  const count = bot.alerts?.length || 0;
  if (count) return count === 1 ? "shellOneAlert" : "shellAlertCount";
  if (bootstrap?.outputsPaused) return "pausedTitle";
  if (bootstrap?.softPause?.paused) return "livePaused";
  if (nextRequiredStep || !bootstrap?.credentials?.configured || !bootstrap.config?.watchedChannelId) return "shellSetupNeeded";
  if (!bot.connected) return "botOffline";
  if (!bootstrap.server?.connected) return "serverOffline";
  const outputs = bootstrap.server?.outputs || {};
  if (!Object.values(outputs).some((output) => output?.obsClients || output?.widgetClients)) return "shellWaitingOutput";
  return "shellAllClear";
}

export function cardStates(bootstrap, appearance, version) {
  const config = bootstrap.config || {};
  const moderation = config.moderation || {};
  const scopes = moderation.filterScopes || {};
  const filtersEnabled = Object.values(scopes).some(Boolean)
    && (moderation.wordPacks?.length || config.privacyConcepts?.length);
  const creds = bootstrap.credentials || {};
  const bot = bootstrap.bot || {};
  const outputs = Object.values(bootstrap.server?.outputs || {});
  const mediaChannel = config.watchedChannelId || config.extraRelayChannelIds?.length;
  const reactions = config.reactions;
  const on = (value) => value ? "stateOn" : "stateOff";
  const ready = (value) => value ? "checkOk" : "setupTodo";
  const enabled = (value) => value ? "stateOn" : "setupTodo";
  const commands = ["Channel", "Url", "Show", "Status", "Test", "Regenerate", "Clear", "Nuke", "Lock", "Changelog"];
  const anyCommands = commands.some((key) => config["command" + key + "Enabled"])
    || config.customCommands?.some((cmd) => cmd.enabled);
  return {
    messages: enabled(creds.configured && (config.formerMessageChannelId || mediaChannel)),
    gameTroll: config.gameTroll?.enabled ? enabled(creds.configured && trollReady(config.gameTroll, Boolean(bootstrap.gameTrollStatus?.inputAvailable))) : "stateOff",
    poll: config.screen?.pollEnabled ? enabled(creds.configured && config.watchedChannelId && (!config.formerMessageChannelId || config.formerMessageChannelId === config.watchedChannelId)) : "stateOff",
    featured: config.liveComfort?.featuredMessageEnabled ? enabled(creds.configured && config.watchedChannelId) : "stateOff",
    media: enabled(creds.configured && mediaChannel),
    music: enabled(creds.configured && creds.youtubeConfigured && (config.musicChannelId || config.extraMusicChannelIds?.length)),
    reactions: reactions?.enabled ? enabled(creds.configured && reactions.allowedRoleIds?.length
      && reactions.allowedChannelIds?.length && reactions.definitions?.some((item) => item.enabled)) : "stateOff",
    commands: anyCommands ? enabled(creds.configured && config.watchedChannelId) : "stateOff",
    review: on(config.moderationEnabled), words: on(filtersEnabled),
    images: config.ai?.imageGuard ? enabled(creds[config.ai.provider + "Configured"]) : "stateOff",
    privacy: on(config.privacyScanEnabled),
    honeypot: on(config.honeypotChannelId), cleanup: on(config.mediaCleanupEnabled),
    discord: creds.configured && !bot.connected ? "botOffline" : ready(bot.connected),
    overlay: ready(outputs.some((output) => output?.obsClients || output?.widgetClients)), personalization: appearance,
    shortcuts: ready(config.skipShortcut && config.panicShortcut && !bootstrap.unavailableShortcuts?.length), help: "setupOpen", changelog: version,
  };
}
