import { initializePresetControls } from "./output-presets.mjs";
import { initializeModules, confirmInline } from "./modules.mjs";
import { filterConceptsToLines, filterRoleIds, filterRoleIdsToInput, filterWordsToConcepts, privacyListFromInput, privacyListToInput, refusedFilterWords } from "./privacy-filters.mjs";
import { appendChangelogMarkdown, changelogBodyForLanguage, parseChangelogReleases } from "./changelog-markdown.mjs";
import { alertLines, buildDiagnosticReport, cleanupView, runtimeMessage, sanitizeDiagnosticText, translatedError } from "./diagnostics.mjs";
import { initializeCustomCommands } from "./custom-commands.mjs";
import { initializeOverview, readStorage } from "./overview.mjs";
import { initializeSettingsSearch } from "./settings-search.mjs";
import { initializeAutosave, initializeStartWithWindows } from "./autosave.mjs";
import { initializeGameTroll } from "./game-troll.mjs";
import { initializeScreenSettings } from "./screen-settings.mjs";
import { initializeLiveComfort } from "./live-comfort.mjs";
import { initializePanic } from "./panic.mjs";
import { initializeDiscordCheck } from "./discord-check.mjs";
import { initializeObsSetup, parseObsPort } from "./obs-setup.mjs";
import { describeTroubleshootAnswer, initializeModerationUi, queueReasonLabel } from "./moderation-ui.mjs";
import { initializeStreamStyle, normalizeStreamBackground, normalizeStreamStyle } from "./stream-style.mjs";
import { cardStates, clearRouteFocus, focusRoute, initialRoute, pageMetadata, routeForElement, routePath, statusMessage } from "./navigation-layout.mjs";
import { initializeHelpUi } from "./help-ui.mjs";
import { initializeAccentPicker } from "./accent-picker.mjs";
import { renderAccessMenu } from "./reaction-access.mjs";
import { initializeIdPicker, refreshIdPickers } from "./id-picker.mjs";
const { invoke } = window.__TAURI__.core;
let moduleControls;
// Created once the page is wired; applyPersonalization runs earlier at startup.
let accentPickerUi;

import { translations, regionalTranslations, loadLanguage } from "./translations.mjs";

const $ = (selector) => document.querySelector(selector);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];

const botStatusElement = $("#bot-status");
const botAvatarElement = $("#bot-avatar");
const botLabelElement = $("#bot-label");
const serverStatusElement = $("#server-status");
const serverLabelElement = $("#server-label");
const clientCountElement = $("#client-count");
const credentialForm = $("#credential-form");
const botPresenceForm = $("#bot-presence-form");
const routingForm = $("#routing-form");
const cleanupForm = $("#cleanup-form");
const systemForm = $("#system-form");
const musicForm = $("#music-form");
const mediaForm = $("#media-form");
const messagesForm = $("#messages-form");
const moderationForm = $("#moderation-form");
const commandsForm = $("#commands-form");
const dirtyForms = new Set();
const formRevisions = new WeakMap();
for (const form of [botPresenceForm, routingForm, cleanupForm, systemForm, musicForm, mediaForm, messagesForm, moderationForm, commandsForm]) {
  form.addEventListener("input", () => {
    dirtyForms.add(form);
    formRevisions.set(form, (formRevisions.get(form) || 0) + 1);
    setSaveState(formSaveState(form), "unsaved");
  });
}
const commandsSaveStateElement = $("#commands-save-state");
const channelLockStateElement = $("#channel-lock-state");
const commandInputs = {
  channel: $("#command-channel"), url: $("#command-url"), show: $("#command-show"),
  status: $("#command-status"), test: $("#command-test"), regenerate: $("#command-regenerate"), clear: $("#command-clear"), nuke: $("#command-nuke"), lock: $("#command-lock"),
  changelog: $("#command-changelog"),
};
const clientIdElement = $("#client-id");
const tokenElement = $("#discord-token");
const youtubeApiKeyElement = $("#youtube-api-key");
const youtubeKeyStatusElement = $("#youtube-key-status");
const youtubeDailyQuotaElement = $("#youtube-daily-quota");
const youtubeDailyQuotaHelpElement = $("#youtube-daily-quota-help");
const musicSaveStateElement = $("#music-save-state");
const credentialStateElement = $("#credential-state");
const botOnlineStatusElement = $("#bot-online-status");
const botActivityTypeElement = $("#bot-activity-type");
const botActivityTextElement = $("#bot-activity-text");
const botPresenceSaveStateElement = $("#bot-presence-save-state");
const inviteRowElement = $("#invite-row");
const inviteUrlElement = $("#invite-url");
const openInviteButton = $("#open-invite");
const channelElement = $("#channel");
const extraRelayChannelsElement = $("#extra-relay-channels");
const extraMusicChannelsElement = $("#extra-music-channels");
const extraHoneypotChannelsElement = $("#extra-honeypot-channels");
const refreshChannelsButton = $("#refresh-channels");
const relayChannelChoiceElement = $("#relay-channel-choice");
const keepMediaChannelButton = $("#relay-channel-keep-media");
const keepMessageChannelButton = $("#relay-channel-keep-messages");
const mediaCleanupEnabledElement = $("#media-cleanup-enabled");
const musicChannelElement = $("#music-channel");
const musicWelcomeElement = $("#music-welcome-message");
const musicCleanupEnabledElement = $("#music-cleanup-enabled");
const honeypotChannelElement = $("#honeypot-channel");
const honeypotActionElement = $("#honeypot-action");
const durationElement = $("#duration");
const gifDurationElement = $("#gif-duration");
const stickerDurationElement = $("#sticker-duration");
const portElement = $("#port");
const mediaVolumeElement = $("#media-volume");
const mediaVolumeValueElement = $("#media-volume-value");
const widgetSoundEnabledElement = $("#widget-sound-enabled");
const notificationCharacterLimitElement = $("#notification-character-limit");
const notificationQueueLimitElement = $("#notification-queue-limit");
const notificationDurationElement = $("#notification-duration");
const notificationsObsElement = $("#notifications-obs");
// Shown on the Outputs page but saved with the Messages form (form="messages-form"):
// form listeners only see events from their own subtree, so forward them.
for (const type of ["input", "change"]) {
  notificationsObsElement.addEventListener(type, () => messagesForm.dispatchEvent(new Event(type)));
}
const showAuthorElement = $("#show-author");
const showMediaTextObsElement = $("#show-media-text-obs");
const showMediaTextWidgetElement = $("#show-media-text-widget");
const clockFormatElement = $("#clock-format");
const moderationEnabledElement = $("#moderation-enabled");
const moderationAllowImagesElement = $("#moderation-allow-images");
const moderationAllowVideosElement = $("#moderation-allow-videos");
const moderationAllowAudioElement = $("#moderation-allow-audio");
const privacyScanEnabledElement = $("#privacy-scan-enabled");
const voiceScanEnabledElement = $("#voice-scan-enabled");
const voiceScanStateElement = $("#voice-scan-state");
const downloadVoiceModelButton = $("#download-voice-model");
/** FFmpeg with Whisper and the voice model, as Relay last found them. */
let voiceScanStatus;
const privacyProtectionLevelElement = $("#privacy-protection-level");
const privacyBlockThresholdElement = $("#privacy-block-threshold");
const privacyReviewIntermediateElement = $("#privacy-review-intermediate");
const privacyAutoDeleteBlockedMessagesElement = $("#privacy-auto-delete-blocked-messages");
const privacyCategoryElements = $$('input[name="privacy-category"]');
const privacyCustomPatternsElement = $("#privacy-custom-patterns");
const privacyAllowlistElement = $("#privacy-allowlist");
const privacyConceptsElement = $("#privacy-concepts");
const privacySimilarityBoostElement = $("#privacy-similarity-boost");
const privacyExemptRoleIdsElement = $("#privacy-exempt-role-ids");
const privacyConceptsRefusedElement = $("#privacy-concepts-refused");
const moderationSaveStateElement = $("#moderation-save-state");
const moderationCountElement = $("#moderation-count");
const moderationListElement = $("#moderation-list");
const moderationEmptyElement = $("#moderation-empty");
const moderationItemTemplate = $("#moderation-item-template");
const clearPendingMediaButton = $("#clear-pending-media");
const saveStateElement = $("#save-state");
const mediaSaveStateElement = $("#media-save-state");
const messagesSaveStateElement = $("#messages-save-state");
const overlayUrlElement = $("#overlay-url");
const copyUrlButton = $("#copy-url");
const audioUrlElement = $("#audio-url");
const copyAudioUrlButton = $("#copy-audio-url");
const outputReadinessCards = new Map(
  $$('[data-output-card]').map((element) => [element.dataset.outputCard, element]),
);
const outputStateElements = new Map(
  $$('[data-output-state]').map((element) => [element.dataset.outputState, element]),
);
const outputLastConnectedElements = new Map(
  $$('[data-output-last-connected]').map(
    (element) => [element.dataset.outputLastConnected, element],
  ),
);
const outputTestButtons = new Map(
  $$('[data-test-output]').map((element) => [element.dataset.testOutput, element]),
);
const regenerateSecretButton = $("#regenerate-secret");
const widgetStateElement = $("#widget-state");
const toggleWidgetButton = $("#toggle-widget");
const lockWidgetButton = $("#lock-widget");
const notificationWidgetStateElement = $("#notification-widget-state");
const notificationWidgetEnabledElement = $("#notification-widget-enabled");
const lockNotificationWidgetButton = $("#lock-notification-widget");
const notificationSoundEnabledElement = $("#notification-sound-enabled");
const notificationSoundObsElement = $("#notification-sound-obs");
const notificationSoundChoiceElement = $("#notification-sound-choice");
const previewNotificationSoundButton = $("#preview-notification-sound");
const pickNotificationSoundButton = $("#pick-notification-sound");
const clearNotificationSoundButton = $("#clear-notification-sound");
const notificationSoundStateElement = $("#notification-sound-state");
const previewElement = $("#preview");
const outputGeometryGridElement = $("#output-geometry-grid");
const interfaceLanguageElement = $("#interface-language");
const interfaceLanguageButton = $("#interface-language-button");
const interfaceLanguageOptionsElement = $("#interface-language-options");
const interfaceLanguageLabelElement = $("#interface-language-label");
const interfaceLanguageFlagElement = $("#interface-language-flag");
const sidebarLanguagePickerElement = $("#sidebar-language-picker");
const sidebarLanguageOptionsElement = $("#sidebar-language-options");
const interfaceThemeElement = $("#interface-theme");
const interfaceFontElement = $("#interface-font");
const sidebarLayoutElement = $("#sidebar-layout");
const sidebarElement = $(".sidebar");
const designPickerElement = $("#design-picker");
const designPickerSelectedElement = $("#design-picker-selected");
const designInputs = $$("input[name='interface-design']");
const accentInputs = [$("#accent-r"), $("#accent-g"), $("#accent-b")];
const accentPickerElement = $("#accent-picker");
const fontScaleElement = $("#font-scale");
const fontScaleValueElement = $("#font-scale-value");
const personalizationStateElement = $("#personalization-state");
const resetPersonalizationButton = $("#reset-personalization");
const historyListElement = $("#history-list");
const historyEmptyElement = $("#history-empty");
const changelogReleasesElement = $("#changelog-releases");
const changelogEmptyElement = $("#changelog-empty");
const historyItemTemplate = $("#history-item-template");
const clearOverlayButton = $("#clear-overlay");
const skipMediaButton = $("#skip-media");
const skipShortcutKeyElement = $("#skip-shortcut-key");
const skipShortcutCaptureButton = $("#skip-shortcut-capture");
const skipShortcutValueElement = $("#skip-shortcut-value");
const panicShortcutCaptureButton = $("#panic-shortcut-capture");
const panicShortcutValueElement = $("#panic-shortcut-value");
const languageToggleButton = $("#language-toggle");
const languageValueElement = $("#language-value");
const languageFlagElement = $("#language-flag");
const themeToggleButton = $("#theme-toggle");
const themeValueElement = $("#theme-value");
const pageTitleElement = $("#page-title");
const crumbsElement = $("#shell-crumbs");
const detailBack = $("#detail-back");
const statusPill = $("#shell-status");
const statusPopover = $("#shell-status-popover");
const navigationBackButton = $("#navigation-back");
const navigationForwardButton = $("#navigation-forward");
const nowPlayingElement = $("#now-playing");
const nowPlayingArtworkElement = $("#now-playing-artwork");
const nowPlayingTitleElement = $("#now-playing-title");
const nowPlayingArtistElement = $("#now-playing-artist");
const previousAudioButton = $("#previous-audio");
const toggleAudioButton = $("#toggle-audio");
const skipAudioButton = $("#skip-audio");
const pauseAudioIcon = $("#pause-audio-icon");
const playAudioIcon = $("#play-audio-icon");
const updateControlElement = $("#update-control");
const updateCheckButton = $("#update-check");
const updateAvailableDot = $("#update-available-dot");
const updateMenuElement = $("#update-menu");
const updateMenuCloseButton = $("#update-menu-close");
const updateStatusElement = $("#update-status");
const installUpdateButton = $("#install-update");

const history = [];
let bootstrap;
let socket;
let reconnectTimer;
let reconnectDelayMs = 1000;
let statusTimer;
let mediaCaptionSaveGeneration = 0;
let isUnloading = false;
let shortcutCaptureActive = false;
let currentPage = "overview";
const navigationHistory = ["overview"];
let navigationHistoryIndex = 0;
const languageOptions = [
  { locale: "en-US", language: "en", label: "English", short: "EN", flag: "us" },
  { locale: "fr-FR", language: "fr", label: "Français", short: "FR", flag: "fr" },
  { locale: "de-DE", language: "de", label: "Deutsch", short: "DE", flag: "de" },
  { locale: "es-ES", language: "es", label: "Español", short: "ES", flag: "es" },
  { locale: "it-IT", language: "it", label: "Italiano", short: "IT", flag: "it" },
  { locale: "pt-BR", language: "pt", label: "Português (Brasil)", short: "PT", flag: "br" },
  { locale: "pl-PL", language: "pl", label: "Polski", short: "PL", flag: "pl" },
  { locale: "tr-TR", language: "tr", label: "Türkçe", short: "TR", flag: "tr" },
  { locale: "ru-RU", language: "ru", label: "Русский", short: "RU", flag: "ru" },
  { locale: "zh-CN", language: "zh", label: "简体中文", short: "ZH", flag: "cn" },
  { locale: "ko-KR", language: "ko", label: "한국어", short: "KO", flag: "kr" },
  { locale: "ja-JP", language: "ja", label: "日本語", short: "JA", flag: "jp" },
  { locale: "id-ID", language: "id", label: "Bahasa Indonesia", short: "ID", flag: "id" },
];
const languageOptionByLocale = new Map(languageOptions.map((option) => [option.locale, option]));
const defaultLocaleByLanguage = {
  en: "en-US", fr: "fr-FR", es: "es-ES", de: "de-DE", ru: "ru-RU",
  zh: "zh-CN", ko: "ko-KR", ja: "ja-JP", id: "id-ID",
  it: "it-IT", pt: "pt-BR", pl: "pl-PL", tr: "tr-TR",
};
const supportedDesigns = ["graphite", "paper", "neo-brutalism", "gridline", "lumen", "signal", "midnight", "ember", "dawn", "cloud", "titanium", "aether", "orbital", "oled", "afterglow"];
// Earlier releases stored brand-named design identifiers.
const legacyDesignNames = { openai: "graphite", anthropic: "paper" };
const supportedSidebarLayouts = ["fixed", "compact", "dynamic"];
const supportedInterfaceFonts = [
  "design", "bricolage", "dm-sans", "figtree", "inter",
  "jetbrains-mono", "manrope", "poppins", "space-grotesk",
];
const storedLanguage = localStorage.getItem("relay-language") || "en";
let locale = localStorage.getItem("relay-locale") || defaultLocaleByLanguage[storedLanguage] || "en-US";
if (!languageOptionByLocale.has(locale)) locale = defaultLocaleByLanguage[locale.split("-")[0]] || "en-US";
let language = languageOptionByLocale.get(locale).language;
await loadLanguage(language);
let design = localStorage.getItem("relay-design") || "graphite";
design = legacyDesignNames[design] || design;
if (!supportedDesigns.includes(design)) design = "graphite";
let interfaceFont = localStorage.getItem("relay-interface-font") || "design";
if (!supportedInterfaceFonts.includes(interfaceFont)) interfaceFont = "design";
let sidebarLayout = localStorage.getItem("relay-sidebar-layout") || "fixed";
if (!supportedSidebarLayouts.includes(sidebarLayout)) sidebarLayout = "fixed";
let sidebarExpanded = false;
let theme = localStorage.getItem("relay-theme")
  || (window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");
let accentRgb = parseStoredAccent();
let fontScale = clamp(Number(localStorage.getItem("relay-font-scale")) || 100, 80, 140);
let personalizationTimer;
let privacyFilterSaveTimer;
let privacyFilterSaveGeneration = 0;
let privacyFilterDraft = "";
const audioPlaybackTargets = new Map();
let currentAudioPlayback;
let nowPlayingArtworkRequest = 0;
const artworkCache = new Map();
let currentAppVersion = "1.6.2";
let bundledChangelogMarkdown = "";
let latestUpdate;
let updateUiState = { kind: "idle" };
let titlebarThemeFrame;

function t(key) {
  return regionalTranslations[locale]?.[key] || translations[language]?.[key] || translations.en[key] || key;
}

function applyTranslations(root = document) {
  for (const element of $$("[data-i18n]", root)) {
    element.textContent = t(element.dataset.i18n);
  }
  for (const element of $$("[data-i18n-placeholder]", root)) {
    element.placeholder = t(element.dataset.i18nPlaceholder);
  }
  for (const element of $$("[data-i18n-aria-label]", root)) {
    element.setAttribute("aria-label", t(element.dataset.i18nAriaLabel));
  }
  for (const element of $$("[data-i18n-title]", root)) {
    element.title = t(element.dataset.i18nTitle);
  }
  for (const element of $$("[data-i18n-label]", root)) {
    element.label = t(element.dataset.i18nLabel);
  }
  // Compact sidebars show icons only; keep each page name available on hover.
  for (const button of $$(".navigation__item", root)) {
    button.title = button.querySelector(".navigation__label")?.textContent || "";
  }
}

function formatTranslation(key, values = {}) {
  return Object.entries(values).reduce(
    (message, [name, value]) => message.replaceAll(`{${name}}`, value),
    t(key),
  );
}

function setAppVersion(version) {
  const normalized = String(version).replace(/^v/, "");
  if (!/^\d+\.\d+\.\d+$/.test(normalized)) return;
  currentAppVersion = normalized;
  for (const element of $$("[data-app-version]")) element.textContent = normalized;
  updateCheckButton.setAttribute("aria-label", `${t("checkUpdates")}. Relay v${normalized}`);
  renderChangelog();
}

function renderChangelog() {
  if (!changelogReleasesElement || !changelogEmptyElement) return;
  const releases = parseChangelogReleases(bundledChangelogMarkdown);
  changelogReleasesElement.replaceChildren();
  changelogEmptyElement.hidden = releases.length > 0;
  if (!releases.length) return;

  const currentIndex = Math.max(0, releases.findIndex((release) => release.version === currentAppVersion));
  for (const [index, release] of releases.entries()) {
    const details = document.createElement("details");
    details.className = "changelog-release";
    details.open = index === currentIndex;
    const summary = document.createElement("summary");
    const title = document.createElement("strong");
    title.className = "changelog-release__version";
    const badge = index === currentIndex ? `${t("changelogLatest")} · ` : "";
    title.textContent = `${badge}Relay ${release.version}`;
    const date = document.createElement("span");
    date.className = "changelog-release__date";
    date.textContent = release.date
      ? formatTranslation(index === currentIndex ? "changelogUpdated" : "changelogReleased", { date: release.date })
      : t("changelogPrevious");
    summary.append(title, date);
    const body = document.createElement("div");
    body.className = "changelog-release__body";
    appendChangelogMarkdown(body, changelogBodyForLanguage(release.body, language));
    details.append(summary, body);
    changelogReleasesElement.append(details);
  }
}

function renderUpdateStatus() {
  const version = updateUiState.version || currentAppVersion;
  const messages = {
    idle: () => t("checkUpdatesPrompt"),
    checking: () => t("checkingUpdates"),
    available: () => formatTranslation("updateAvailable", { version }),
    current: () => formatTranslation("upToDate", { version: currentAppVersion }),
    installing: () => formatTranslation("downloadingUpdate", { version }),
    error: () => `${t(updateUiState.errorKey)} ${translatedError(updateUiState.error, t)}`,
  };
  updateStatusElement.textContent = (messages[updateUiState.kind] || messages.idle)();
  const busy = updateUiState.kind === "checking" || updateUiState.kind === "installing";
  updateCheckButton.classList.toggle("is-checking", busy);
  updateCheckButton.disabled = busy;
  installUpdateButton.disabled = busy;
  installUpdateButton.hidden = !latestUpdate?.updateAvailable;
  updateAvailableDot.hidden = !latestUpdate?.updateAvailable;
}

function setUpdateMenuOpen(open) {
  updateMenuElement.hidden = !open;
  updateCheckButton.setAttribute("aria-expanded", String(open));
  if (open) window.requestAnimationFrame(() => updateMenuCloseButton.focus());
}

function activeLanguageOption() {
  return languageOptionByLocale.get(locale) || languageOptions[0];
}

function setLanguageMenuOpen(open) {
  interfaceLanguageOptionsElement.hidden = !open;
  interfaceLanguageButton.setAttribute("aria-expanded", String(open));
  if (open) {
    setSidebarLanguageMenuOpen(false);
    focusSelectedOption(interfaceLanguageOptionsElement);
  }
}

function setSidebarLanguageMenuOpen(open) {
  sidebarLanguageOptionsElement.hidden = !open;
  languageToggleButton.setAttribute("aria-expanded", String(open));
  if (open) {
    setLanguageMenuOpen(false);
    focusSelectedOption(sidebarLanguageOptionsElement);
  }
}

function focusSelectedOption(listbox) {
  const options = $$('[role="option"]', listbox);
  (options.find((option) => option.getAttribute("aria-selected") === "true") || options[0])?.focus();
}

// Arrow, Home and End keys move between options of an open listbox.
function handleListboxKeys(listbox, event) {
  const options = $$('[role="option"]', listbox);
  const index = options.indexOf(document.activeElement);
  const target = {
    ArrowDown: Math.min(index + 1, options.length - 1),
    ArrowUp: Math.max(index - 1, 0),
    Home: 0,
    End: options.length - 1,
  }[event.key];
  if (target === undefined || !options.length) return;
  event.preventDefault();
  options[target].focus();
}

function renderLanguagePicker() {
  const selected = activeLanguageOption();
  const flagUrl = `./assets/flags/${selected.flag}.svg`;
  interfaceLanguageLabelElement.textContent = selected.label;
  interfaceLanguageFlagElement.src = flagUrl;
  languageFlagElement.src = flagUrl;
  languageValueElement.textContent = selected.short;
  interfaceLanguageButton.setAttribute("aria-label", `${t("language")}: ${selected.label}`);
  languageToggleButton.setAttribute("aria-label", `${t("language")}: ${selected.label}`);
  languageToggleButton.title = selected.label;
  // Both pickers render the same option list from languageOptions.
  interfaceLanguageOptionsElement.replaceChildren(...languageOptionButtons(selected, "language-picker__option"));
  sidebarLanguageOptionsElement.replaceChildren(
    ...languageOptionButtons(selected, "language-picker__option sidebar-language-picker__option"),
  );
}

function languageOptionButtons(selected, className) {
  return languageOptions.map((option) => {
    const button = document.createElement("button");
    button.className = className;
    button.type = "button";
    button.dataset.locale = option.locale;
    button.setAttribute("role", "option");
    button.setAttribute("aria-selected", String(option.locale === selected.locale));
    button.innerHTML = `<img class="flag-icon" src="./assets/flags/${option.flag}.svg" alt=""><span>${option.label}</span><i aria-hidden="true">✓</i>`;
    return button;
  });
}

async function selectInterfaceLanguage(nextLocale, focusTarget) {
  const option = languageOptionByLocale.get(nextLocale);
  if (!option) return;
  locale = option.locale;
  language = option.language;
  setLanguageMenuOpen(false);
  setSidebarLanguageMenuOpen(false);
  await loadLanguage(option.language);
  if (locale !== nextLocale) return;
  applyLanguage();
  applyTheme();
  applyPersonalization();
  focusTarget.focus();
}

function applyLanguage() {
  window.dispatchEvent(new Event("relay-language-change"));
  document.documentElement.lang = locale;
  localStorage.setItem("relay-language", language);
  localStorage.setItem("relay-locale", locale);
  applyTranslations();
  refreshIdPickers();
  renderLanguagePicker();
  updateCheckButton.setAttribute("aria-label", `${t("checkUpdates")}. Relay v${currentAppVersion}`);
  updateMenuCloseButton.setAttribute("aria-label", t("closeUpdateMenu"));
  navigationBackButton.title = t("navigationBack");
  navigationBackButton.setAttribute("aria-label", t("navigationBack"));
  navigationForwardButton.title = t("navigationForward");
  navigationForwardButton.setAttribute("aria-label", t("navigationForward"));
  settingsSearch.applyLanguage();
  accentPickerUi?.render();
  renderUpdateStatus();
  updatePageHeading();
  renderNowPlaying();
  renderChangelog();
  customCommandsUi?.applyLanguage();
  panicUi?.applyLanguage();
  liveComfortUi?.render();
  screenUi?.render();
  gameTrollUi?.applyLanguage();
  updateLiveShortcutDisplay(bootstrap?.config?.liveComfort);
  discordCheck?.render();
  obsSetup?.applyLanguage();
  streamStyleUi?.applyLanguage();
  moderationUi?.applyLanguage();
  syncOutputPreviews();
  if (bootstrap) {
    setBotStatus(bootstrap.bot);
    setServerStatus(bootstrap.server);
    setCredentials(bootstrap.credentials);
    setWidgetState(bootstrap.widget);
    setNotificationWidgetState(bootstrap.notificationWidget);
    refreshChannelMenus(bootstrap.channels);
    renderHistory();
    renderModeration();
  }
}

function resolveTitlebarColor(property) {
  const probe = document.createElement("span");
  probe.style.color = `var(${property})`;
  probe.hidden = true;
  document.body.append(probe);
  const resolved = window.getComputedStyle(probe).color;
  probe.remove();

  const canvas = document.createElement("canvas");
  canvas.width = 1;
  canvas.height = 1;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  context.fillStyle = resolved;
  context.fillRect(0, 0, 1, 1);
  return [...context.getImageData(0, 0, 1, 1).data.slice(0, 3)];
}

function syncWindowTheme() {
  window.cancelAnimationFrame(titlebarThemeFrame);
  titlebarThemeFrame = window.requestAnimationFrame(() => {
    const caption = resolveTitlebarColor("--titlebar-bg");
    const text = resolveTitlebarColor("--titlebar-ink");
    const border = resolveTitlebarColor("--titlebar-border");
    invoke("set_window_theme", { theme, caption, text, border }).catch(() => {});
  });
}

function applyTheme() {
  document.documentElement.dataset.theme = theme;
  localStorage.setItem("relay-theme", theme);
  themeValueElement.textContent = t(theme);
  syncWindowTheme();
  streamStyleUi?.render();
}

function applyDesign() {
  document.documentElement.dataset.design = design;
  localStorage.setItem("relay-design", design);
  for (const input of designInputs) input.checked = input.value === design;
  const selectedDesign = designInputs.find((input) => input.value === design);
  designPickerSelectedElement.textContent = selectedDesign
    ?.closest(".design-choice")
    ?.querySelector(".design-choice__copy strong")
    ?.textContent || design;
  syncWindowTheme();
  streamStyleUi?.render();
}

function applySidebarLayout() {
  const appliedLayout = sidebarLayout === "dynamic"
    ? (sidebarExpanded ? "fixed" : "compact")
    : sidebarLayout;
  document.documentElement.dataset.sidebarLayout = appliedLayout;
  document.documentElement.dataset.sidebarBehavior = sidebarLayout;
  localStorage.setItem("relay-sidebar-layout", sidebarLayout);
  sidebarLayoutElement.value = sidebarLayout;
}

function setDynamicSidebarExpanded(expanded) {
  const nextExpanded = sidebarLayout === "dynamic" && expanded;
  if (sidebarExpanded === nextExpanded) return;
  sidebarExpanded = nextExpanded;
  applySidebarLayout();
}

function applyInterfaceFont() {
  document.documentElement.dataset.interfaceFont = interfaceFont;
  localStorage.setItem("relay-interface-font", interfaceFont);
  interfaceFontElement.value = interfaceFont;
}

function activeAudioPlayback() {
  const states = [...audioPlaybackTargets.values()];
  return states.find(({ status }) => status === "playing")
    || states.find(({ status }) => status === "paused");
}

function releaseNowPlayingArtwork() {
  nowPlayingArtworkRequest += 1;
}

function loadArtwork(artworkId) {
  if (!artworkCache.has(artworkId)) {
    const pending = invoke("get_media_artwork", { artworkId }).then((bytes) => new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result);
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(new Blob([Array.isArray(bytes) ? new Uint8Array(bytes) : bytes]));
    }));
    artworkCache.set(artworkId, pending);
    if (artworkCache.size > 50) artworkCache.delete(artworkCache.keys().next().value);
    pending.catch(() => {
      if (artworkCache.get(artworkId) === pending) artworkCache.delete(artworkId);
    });
  }
  return artworkCache.get(artworkId);
}

async function loadNowPlayingArtwork(media) {
  releaseNowPlayingArtwork();
  const request = nowPlayingArtworkRequest;
  nowPlayingArtworkElement.onerror = () => {
    nowPlayingArtworkElement.onerror = null;
    nowPlayingArtworkElement.src = "./assets/relay-radar.png";
  };
  nowPlayingArtworkElement.src = media.author?.displayAvatarUrl || "./assets/relay-radar.png";
  if (!media.artworkId) return;
  try {
    const source = await loadArtwork(media.artworkId);
    if (request !== nowPlayingArtworkRequest || currentAudioPlayback?.media.artworkId !== media.artworkId) return;
    nowPlayingArtworkElement.src = source;
  } catch {}
}

function renderNowPlaying() {
  const playback = activeAudioPlayback();
  if (!playback) {
    currentAudioPlayback = undefined;
    nowPlayingElement.hidden = true;
    releaseNowPlayingArtwork();
    return;
  }
  const mediaChanged = currentAudioPlayback?.media.url !== playback.media.url
    || currentAudioPlayback?.media.artworkId !== playback.media.artworkId;
  currentAudioPlayback = playback;
  nowPlayingElement.hidden = false;
  nowPlayingTitleElement.textContent = playback.media.title || playback.media.filename || t("nowPlayingFallbackTitle");
  nowPlayingArtistElement.textContent = playback.media.artist || playback.media.author?.username || "Discord";
  const paused = playback.status === "paused";
  pauseAudioIcon.hidden = paused;
  playAudioIcon.hidden = !paused;
  const toggleLabel = t(paused ? "resumeAudio" : "pauseAudio");
  toggleAudioButton.title = toggleLabel;
  toggleAudioButton.setAttribute("aria-label", toggleLabel);
  previousAudioButton.title = t("previousAudio");
  previousAudioButton.setAttribute("aria-label", t("previousAudio"));
  skipAudioButton.title = t("skipAudio");
  skipAudioButton.setAttribute("aria-label", t("skipAudio"));
  const audioHistory = history.filter(({ kind }) => kind === "audio");
  const historyIndex = audioHistory.findIndex(({ url }) => url === playback.media.url);
  previousAudioButton.disabled = historyIndex < 0 || historyIndex >= audioHistory.length - 1;
  if (mediaChanged) loadNowPlayingArtwork(playback.media);
}

function updateAudioPlayback(playback) {
  const existing = audioPlaybackTargets.get(playback.target);
  if (playback.status === "idle") {
    if (!existing || existing.media.url === playback.media.url) audioPlaybackTargets.delete(playback.target);
  } else {
    audioPlaybackTargets.delete(playback.target);
    audioPlaybackTargets.set(playback.target, playback);
  }
  renderNowPlaying();
}

async function controlCurrentAudio(action) {
  if (!currentAudioPlayback) return;
  for (const button of [previousAudioButton, toggleAudioButton, skipAudioButton]) button.disabled = true;
  try {
    await invoke("control_audio", { action, currentUrl: currentAudioPlayback.media.url });
  } catch (error) {
    notify("error", String(error));
  } finally {
    renderNowPlaying();
  }
}

function clamp(value, minimum, maximum) {
  return Math.min(maximum, Math.max(minimum, Number(value) || 0));
}

const outputGeometryTargets = {
  mediaObs: { configKey: "mediaObsGeometry", titleKey: "mediaObsOutput", previewKey: "overlayUrl", maxSize: true },
  mediaWidget: { configKey: "mediaWidgetGeometry", titleKey: "mediaWidgetOutput", previewKey: "overlayUrl", widget: "media", maxSize: true },
  notificationObs: { configKey: "notificationObsGeometry", titleKey: "notificationObsOutput", previewKey: "notificationUrl" },
  notificationWidget: { configKey: "notificationWidgetGeometry", titleKey: "notificationWidgetOutput", previewKey: "notificationUrl", widget: "notification" },
  // The YouTube video can shrink to a small corner player (Rust YOUTUBE_VIDEO_MIN_SCALE).
  musicVideoObs: { configKey: "musicVideoObsGeometry", titleKey: "musicVideoObsOutput", previewKey: "overlayUrl", sample: "music", minScale: 10 },
  // The card is text only: the crop belongs to the YouTube video.
  musicObs: { configKey: "musicObsGeometry", titleKey: "musicObsOutput", previewKey: "overlayUrl", sample: "music", noCrop: true },
};
const outputGeometryTimers = new Map();
// Counts the saves started for each output, to tell the latest one apart.
const outputGeometrySaves = new Map();

// Output size (Rust `OutputGeometry::validate` uses the same bounds).
const MAX_CONTENT_SCALE = 400;
const MIN_MEDIA_MAX_SIZE = 10;

/** Margins only move an anchored output; "Current layout" keeps its fixed place.
 * The notification widget ignores the vertical margin: its window is placed by hand. */
function syncGeometryMargins(card) {
  const anchored = card.querySelector("[data-output-anchor]").value !== "legacy";
  const widget = card.dataset.geometryTarget === "notificationWidget";
  for (const input of $$('[data-geometry-field="marginX"], [data-geometry-field="marginY"]', card)) {
    input.disabled = !anchored || (widget && input.dataset.geometryField === "marginY");
  }
}

function geometryControl(field, labelKey, minimum, maximum) {
  return `
    <label class="geometry-control">
      <span data-i18n="${labelKey}"></span>
      <input data-geometry-field="${field}" data-geometry-kind="range" type="range" min="${minimum}" max="${maximum}" step="1">
      <input data-geometry-field="${field}" data-geometry-kind="number" type="number" min="${minimum}" max="${maximum}" step="1">
    </label>`;
}

function initializePresets(card, target) {
  initializePresetControls(card, target, { payload: outputGeometryPayload, persist: persistOutputGeometry,
    state: (kind, message) => setSaveState(card.querySelector("[data-geometry-state]"), kind, message), storage: localStorage, t });
}

function initializeOutputGeometryControls() {
  outputGeometryGridElement.innerHTML = Object.entries(outputGeometryTargets).map(([target, metadata]) => {
    const sizeControls = metadata.widget ? `
      <div class="geometry-size-row">
        <label><span data-i18n="outputWidth"></span><input data-size-field="width" type="number" min="160" max="16384" step="1"></label>
        <label><span data-i18n="outputHeight"></span><input data-size-field="height" type="number" min="90" max="16384" step="1"></label>
      </div>` : "";
    const ratioControl = metadata.widget === "media" ? `
      <label class="inline-switch geometry-ratio">
        <span data-i18n="keepAspectRatio"></span>
        <span class="switch"><input data-keep-aspect-ratio type="checkbox"><span class="switch__track" aria-hidden="true"></span></span>
      </label>` : "";
    return `
      <details class="output-geometry-card geometry-disclosure" data-geometry-target="${target}">
        <summary><h4 data-i18n="${metadata.titleKey}"></h4><span class="save-state" data-geometry-state role="status"></span></summary>
        <div class="output-geometry-card__body">
        <div class="geometry-preview">
          <span data-i18n="geometryPreview"></span>
          <iframe data-geometry-preview title="Relay output preview"></iframe>
        </div>
        ${sizeControls}
        ${ratioControl}
<div class="preset-controls"><label class="field"><span data-i18n="presets"></span><select data-preset></select></label><label class="field"><span data-i18n="presetName"></span><input data-preset-name type="text" maxlength="64" autocomplete="off"></label><div class="section-actions"><button type="button" class="button button--quiet" data-save-preset data-i18n="savePreset"></button><button type="button" class="button button--quiet" data-apply-preset data-i18n="applyPreset"></button><button type="button" class="button button--quiet" data-delete-preset data-i18n="deletePreset"></button></div></div>
        <div class="geometry-controls">
          <label class="field"><span data-i18n="outputAnchor"></span><select data-output-anchor><option value="legacy" data-i18n="anchorLegacy"></option><option value="topLeft" data-i18n="anchorTopLeft"></option><option value="topCenter" data-i18n="anchorTopCenter"></option><option value="topRight" data-i18n="anchorTopRight"></option><option value="center" data-i18n="anchorCenter"></option><option value="bottomLeft" data-i18n="anchorBottomLeft"></option><option value="bottomCenter" data-i18n="anchorBottomCenter"></option><option value="bottomRight" data-i18n="anchorBottomRight"></option></select></label>
${geometryControl("marginX", "marginX", 0, 200)}
${geometryControl("marginY", "marginY", 0, 200)}
${geometryControl("contentScale", "contentScale", metadata.minScale ?? 50, MAX_CONTENT_SCALE)}
          ${metadata.maxSize ? geometryControl("maxSize", "mediaMaxSize", MIN_MEDIA_MAX_SIZE, 100) : ""}
          ${metadata.noCrop ? "" : `${geometryControl("cropTop", "cropTop", 0, 40)}
          ${geometryControl("cropRight", "cropRight", 0, 40)}
          ${geometryControl("cropBottom", "cropBottom", 0, 40)}
          ${geometryControl("cropLeft", "cropLeft", 0, 40)}`}
        </div>
        <button class="button button--quiet" data-reset-geometry type="button" data-i18n="resetOutput"></button>
        </div>
      </details>`;
  }).join("");

  for (const card of $$("[data-geometry-target]", outputGeometryGridElement)) {
    const target = card.dataset.geometryTarget;
    initializePresets(card, target);
    card.querySelector("[data-output-anchor]").addEventListener("change", () => {
      syncGeometryMargins(card);
      queueOutputGeometrySave(target);
    });
    for (const input of $$('[data-geometry-field]', card)) {
      input.addEventListener("input", () => {
        const peer = card.querySelector(
          `[data-geometry-field="${input.dataset.geometryField}"][data-geometry-kind="${input.dataset.geometryKind === "range" ? "number" : "range"}"]`,
        );
        peer.value = input.value;
        queueOutputGeometrySave(target);
      });
      // Leaving a typed field saves again, so it shows the value Relay kept.
      if (input.type === "number") input.addEventListener("change", () => queueOutputGeometrySave(target));
    }
    for (const input of $$('[data-size-field], [data-keep-aspect-ratio]', card)) {
      input.addEventListener("input", () => queueOutputGeometrySave(target));
      if (input.type === "number") input.addEventListener("change", () => queueOutputGeometrySave(target));
    }
    card.querySelector("[data-reset-geometry]").addEventListener("click", () => {
      setOutputGeometryDefaults(target);
      persistOutputGeometry(target);
    });
  }
}

function applyOutputGeometryTarget(config, target, force = false) {
  const card = outputGeometryGridElement.querySelector(`[data-geometry-target="${target}"]`);
  if (!card || (!force && card.contains(document.activeElement))) return;
  const geometry = config[outputGeometryTargets[target].configKey] || {};
  card.querySelector("[data-output-anchor]").value = geometry.anchor || "legacy";
  const values = {
    contentScale: geometry.contentScale ?? 100,
    maxSize: geometry.maxSize ?? 100,
    marginX: geometry.marginX ?? 12,
    marginY: geometry.marginY ?? 16,
    cropTop: geometry.cropTop ?? 0,
    cropRight: geometry.cropRight ?? 0,
    cropBottom: geometry.cropBottom ?? 0,
    cropLeft: geometry.cropLeft ?? 0,
  };
  // The field being typed in keeps its text ("5" on the way to "50"); it gets
  // the saved value once it loses focus (see the change listener).
  const typing = (input) => input === document.activeElement && input.type === "number";
  for (const input of $$('[data-geometry-field]', card)) {
    if (!typing(input)) input.value = String(values[input.dataset.geometryField]);
  }
  syncGeometryMargins(card);
  if (target === "mediaWidget") {
    const width = card.querySelector('[data-size-field="width"]');
    const height = card.querySelector('[data-size-field="height"]');
    if (!typing(width)) width.value = String(Math.round(config.widgetWidth ?? 640));
    if (!typing(height)) height.value = String(Math.round(config.widgetHeight ?? 360));
    card.querySelector("[data-keep-aspect-ratio]").checked = config.widgetKeepAspectRatio !== false;
  } else if (target === "notificationWidget") {
    const width = card.querySelector('[data-size-field="width"]');
    const height = card.querySelector('[data-size-field="height"]');
    if (!typing(width)) width.value = String(Math.round(config.notificationWidgetWidth ?? 400));
    if (!typing(height)) height.value = String(Math.round(config.notificationWidgetHeight ?? 104));
  }
}

function applyOutputGeometryConfig(config, force = false) {
  for (const target of Object.keys(outputGeometryTargets)) {
    applyOutputGeometryTarget(config, target, force);
  }
}

function outputGeometryPayload(target) {
  const card = outputGeometryGridElement.querySelector(`[data-geometry-target="${target}"]`);
  // Fields hidden for this output (crop of the text-only card) save as 0.
  // Rust reads whole numbers: "55.5" would make the whole save fail.
  const value = (field, minimum, maximum) => Math.round(clamp(
    card.querySelector(`[data-geometry-field="${field}"][data-geometry-kind="number"]`)?.value ?? minimum,
    minimum,
    maximum,
  ));
  const payload = {
    target,
    geometry: {
      contentScale: value("contentScale", outputGeometryTargets[target].minScale ?? 50, MAX_CONTENT_SCALE),
      anchor: card.querySelector("[data-output-anchor]").value,
      marginX: value("marginX", 0, 200),
      marginY: value("marginY", 0, 200),
      cropTop: value("cropTop", 0, 40),
      cropRight: value("cropRight", 0, 40),
      cropBottom: value("cropBottom", 0, 40),
      cropLeft: value("cropLeft", 0, 40),
      // Only media outputs show it; the others keep the whole source.
      maxSize: outputGeometryTargets[target].maxSize ? value("maxSize", MIN_MEDIA_MAX_SIZE, 100) : 100,
    },
  };
  if (outputGeometryTargets[target].widget) {
    payload.width = Math.round(clamp(card.querySelector('[data-size-field="width"]').value, 160, 16384));
    payload.height = Math.round(clamp(card.querySelector('[data-size-field="height"]').value, 90, 16384));
  }
  if (target === "mediaWidget") {
    payload.keepAspectRatio = card.querySelector("[data-keep-aspect-ratio]").checked;
  }
  return payload;
}

function queueOutputGeometrySave(target) {
  outputGeometryGridElement.querySelector(`[data-geometry-target="${target}"] [data-geometry-state]`).textContent = t("saving");
  if (outputGeometryTimers.has(target)) return;
  outputGeometryTimers.set(target, window.setTimeout(() => {
    outputGeometryTimers.delete(target);
    persistOutputGeometry(target);
  }, 80));
}

async function persistOutputGeometry(target) {
  if (outputGeometryTimers.has(target)) {
    window.clearTimeout(outputGeometryTimers.get(target));
    outputGeometryTimers.delete(target);
  }
  const state = outputGeometryGridElement.querySelector(`[data-geometry-target="${target}"] [data-geometry-state]`);
  state.textContent = t("saving");
  const save = (outputGeometrySaves.get(target) || 0) + 1;
  outputGeometrySaves.set(target, save);
  try {
    const config = await queueConfigSave(() => invoke("set_output_geometry", outputGeometryPayload(target)));
    bootstrap.config = config;
    // A newer edit waits or is on its way: writing this answer into the card
    // would put the slider back, and the waiting save would send the old value.
    if (outputGeometrySaves.get(target) !== save || outputGeometryTimers.has(target)) return;
    applyOutputGeometryTarget(config, target, true);
    state.textContent = t("geometrySaved");
  } catch (error) {
    state.textContent = translatedError(error, t);
  }
}

function setOutputGeometryDefaults(target) {
  const card = outputGeometryGridElement.querySelector(`[data-geometry-target="${target}"]`);
  card.querySelector("[data-output-anchor]").value = target === "mediaWidget" ? "topRight" : "legacy";
  for (const input of $$('[data-geometry-field]', card)) {
    input.value = ({ contentScale: "100", maxSize: "100", marginX: "12", marginY: "16" })[input.dataset.geometryField] || "0";
  }
  syncGeometryMargins(card);
  if (target === "mediaWidget") {
    card.querySelector('[data-size-field="width"]').value = "640";
    card.querySelector('[data-size-field="height"]').value = "360";
    card.querySelector("[data-keep-aspect-ratio]").checked = true;
  } else if (target === "notificationWidget") {
    card.querySelector('[data-size-field="width"]').value = "400";
    card.querySelector('[data-size-field="height"]').value = "104";
  }
}

function syncOutputPreviews() {
  if (!bootstrap) return;
  // Hidden previews keep output pages alive in the widgets' WebView2 processes.
  function showPreview(frame) {
    if (!document.hidden && !frame.closest("[hidden], details:not([open])")) return true;
    frame.removeAttribute("src");
    return false;
  }

  if (showPreview(previewElement)) updateSamplePreview();
  if (showPreview($("#stream-style-preview"))) streamStyleUi.setPreviewPort(bootstrap.config.port, language);
  const port = bootstrap.config.port;
  for (const [target, metadata] of Object.entries(outputGeometryTargets)) {
    const iframe = outputGeometryGridElement.querySelector(`[data-geometry-target="${target}"] [data-geometry-preview]`);
    if (!showPreview(iframe)) continue;
    // Use 127.0.0.1 short pages (not /obs/visual) so panel CSP + preview=1 work without
    // nested iframes or localhost frame-src blocks ("This content is blocked").
    const path = metadata.previewKey === "notificationUrl" ? "/notifications" : "/medias";
    const url = new URL(`http://127.0.0.1:${port}${path}`);
    url.searchParams.set("preview", "1");
    if (metadata.sample) url.searchParams.set("sample", metadata.sample);
    if (metadata.widget === "media") {
      url.searchParams.set("widget", "1");
      url.searchParams.set("locked", "1");
    } else if (metadata.widget === "notification") {
      url.searchParams.set("target", "widget");
      url.searchParams.set("locked", "1");
    }
    if (iframe.src !== url.href) iframe.src = url.href;
  }
}

function parseStoredAccent() {
  try {
    const value = JSON.parse(localStorage.getItem("relay-accent-rgb") || "null");
    if (Array.isArray(value) && value.length === 3) {
      return value.map((channel) => clamp(channel, 0, 255));
    }
  } catch {}
  return [88, 185, 137];
}

function accentInk([red, green, blue]) {
  return (red * 299 + green * 587 + blue * 114) / 1000 > 145 ? "#07110b" : "#ffffff";
}

function rgbToHex(rgb) {
  return `#${rgb.map((channel) => clamp(channel, 0, 255).toString(16).padStart(2, "0")).join("")}`;
}

function hexToRgb(hex) {
  return [1, 3, 5].map((index) => Number.parseInt(hex.slice(index, index + 2), 16));
}

// Font sizes in panel.css are multiplied by --text-scale, so content rendered
// later (history rows, module cards) follows the preference automatically.
function scaleInterfaceText() {
  document.documentElement.style.setProperty("--text-scale", String(fontScale / 100));
}

function syncInterfacePreferences() {
  window.clearTimeout(personalizationTimer);
  personalizationTimer = window.setTimeout(async () => {
    try {
      // Outputs follow the design unless a notification style is chosen.
      const streamPreferences = streamStyleUi?.preferences() ?? {
        outputStyle: normalizeStreamStyle(readStorage("relay-output-style")),
        outputBackground: normalizeStreamBackground(readStorage("relay-output-background")),
      };
      await invoke("set_interface_preferences", {
        preferences: { language, theme, accentRgb, fontScale, design, ...streamPreferences },
      });
      personalizationStateElement.textContent = t("personalizationSaved");
    } catch (error) {
      personalizationStateElement.textContent = translatedError(error, t);
    }
  }, 120);
}

function applyPersonalization(sync = true) {
  const color = `rgb(${accentRgb.join(" ")})`;
  document.documentElement.style.setProperty("--accent", color);
  document.documentElement.style.setProperty("--accent-ink", accentInk(accentRgb));
  syncWindowTheme();
  localStorage.setItem("relay-accent-rgb", JSON.stringify(accentRgb));
  localStorage.setItem("relay-font-scale", String(fontScale));
  renderLanguagePicker();
  interfaceThemeElement.value = theme;
  accentInputs.forEach((input, index) => { input.value = String(accentRgb[index]); });
  accentPickerElement.value = rgbToHex(accentRgb);
  accentPickerUi?.render();
  fontScaleElement.value = String(fontScale);
  fontScaleValueElement.textContent = `${fontScale}%`;
  applyInterfaceFont();
  scaleInterfaceText();
  if (sync) syncInterfacePreferences();
}

function homeHeading() {
  return t(bootstrap && $("#setup-next").hidden ? "shellAllClear" : "overviewTitle");
}

function updatePageHeading() {
  const path = routePath(currentPage);
  pageTitleElement.textContent = currentPage === "overview" ? homeHeading() : t(pageMetadata[currentPage].title);
  const page = pageMetadata[currentPage].page || currentPage;
  const introTitle = document.querySelector('[data-page="' + page + '"] > .page-intro h2');
  if (introTitle) introTitle.hidden = introTitle.textContent.trim() === pageTitleElement.textContent;
  const parent = pageMetadata[currentPage].parent;
  detailBack.hidden = !parent;
  if (parent) detailBack.querySelector("span").textContent = t(pageMetadata[parent].title);
  crumbsElement.replaceChildren(...path.flatMap((id, index) => {
    const current = index === path.length - 1;
    const label = document.createElement(current ? "span" : "button");
    label.textContent = t(pageMetadata[id].title);
    if (current) label.setAttribute("aria-current", "page");
    else {
      label.type = "button";
      label.addEventListener("click", () => showPage(id, { moveFocus: true }));
    }
    if (!index) return [label];
    const separator = document.createElement("span");
    separator.className = "crumb-divider";
    separator.setAttribute("aria-hidden", "true");
    separator.textContent = "›";
    return [separator, label];
  }));
}

function closeStatusPopover(restoreFocus = false) {
  statusPopover.hidden = true;
  statusPill.setAttribute("aria-expanded", "false");
  if (restoreFocus) statusPill.focus();
}

function updateNavigationControls() {
  navigationBackButton.disabled = navigationHistoryIndex <= 0;
  navigationForwardButton.disabled = navigationHistoryIndex >= navigationHistory.length - 1;
}

function showPage(page, { recordHistory = true, moveFocus = false, target = null } = {}) {
  if (!Object.hasOwn(pageMetadata, page)) return;
  const route = pageMetadata[page];
  const destinationHub = routePath(page)[0];
  closeStatusPopover();
  if (recordHistory && page !== currentPage) {
    navigationHistory.splice(navigationHistoryIndex + 1);
    navigationHistory.push(page);
    navigationHistoryIndex = navigationHistory.length - 1;
  }
  currentPage = page;
  void gameTrollUi?.refresh();
  for (const element of $$("[data-page]")) {
    const active = element.dataset.page === (route.page || page);
    element.hidden = !active;
    element.classList.toggle("is-active", active);
  }
  syncOutputPreviews();
  clearRouteFocus(document);
  if (route.focus) focusRoute($(`[data-page="${route.page || page}"]`), page, route.focus !== "list");
  for (const button of $$("[data-page-target]")) {
    const active = button.dataset.pageTarget === destinationHub;
    button.classList.toggle("is-active", active);
    if (active) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  }
  if ((route.page || page) === "media") {
    window.requestAnimationFrame(loadHistoryVideoThumbnails);
  }
  void moduleControls?.refresh();
  if ((route.page || page) === "discord") discordCheck?.runIfStale();
  updatePageHeading();
  updateNavigationControls();
  try { localStorage.setItem("relay-last-page", page); } catch { /* Storage is optional. */ }
  // Announce the new page to keyboard and screen reader users.
  if (moveFocus) pageTitleElement.focus({ preventScroll: true });
  // A focused route already is its section: open it at the top, with its title in view.
  const destination = target || (!route.focus && route.target && document.getElementById(route.target));
  if (destination) settingsSearch.reveal(destination, { moveFocus });
  else $(".pages").scrollTop = 0;
}

function navigateHistory(offset) {
  const nextIndex = navigationHistoryIndex + offset;
  if (nextIndex < 0 || nextIndex >= navigationHistory.length) return;
  navigationHistoryIndex = nextIndex;
  showPage(navigationHistory[navigationHistoryIndex], { recordHistory: false, moveFocus: true });
}

function renderStatusAlerts(alerts, date) {
  const messages = alertLines(alerts, t, date);
  const sessionIndex = alerts.findIndex((alert) => alert.source === "session");
  const list = $("#runtime-alert-list");
  const signature = JSON.stringify([locale, messages, sessionIndex]);
  if (list.dataset.signature === signature) return;
  list.dataset.signature = signature;
  list.replaceChildren(...messages.map((text, index) => {
    const row = document.createElement("li");
    row.textContent = text;
    if (index === sessionIndex) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "button button--quiet";
      button.textContent = t("dismissSessionAlert");
      button.addEventListener("click", async () => {
        button.disabled = true;
        try {
          await invoke("dismiss_session_alert");
          await refreshRuntimeStatus();
        } catch (error) {
          notify("error", String(error));
        } finally {
          button.disabled = false;
        }
      });
      row.append(" ", button);
    }
    return row;
  }));
  $("#runtime-alerts").hidden = !messages.length;
}

let botWasConnected;
function setBotStatus(status) {
  if (Boolean(status.connected) !== botWasConnected) {
    botWasConnected = Boolean(status.connected);
    refreshIdPickers({ connected: botWasConnected });
  }
  botStatusElement.classList.toggle("is-online", status.connected);
  const gateway = status.alerts?.find((alert) => alert.source === "discord");
  botLabelElement.textContent = status.connected ? status.username || t("statusOnline")
    : gateway ? runtimeMessage(gateway.message, t) : t("botOffline");
  const date = (ms) => new Date(ms).toLocaleString(locale);
  renderStatusAlerts(status.alerts || [], date);
  const view = cleanupView(status, bootstrap?.config, channelElement.value, mediaCleanupEnabledElement.checked, t, date);
  const summary = $("#channel-cleanup-status");
  if (summary.textContent !== view.text) summary.textContent = view.text;
  $("#channel-cleanup-now").disabled = !view.canRun;
  botAvatarElement.hidden = !status.displayAvatarUrl;
  if (status.displayAvatarUrl) {
    botAvatarElement.src = status.displayAvatarUrl;
  } else {
    botAvatarElement.removeAttribute("src");
  }
}

function setStatusPill(status, nextRequiredStep) {
  const message = statusMessage(status, bootstrap, nextRequiredStep);
  statusPill.dataset.state = message === "shellAllClear" ? "ready" : "attention";
  $("#shell-status-label").textContent = formatTranslation(message, { count: status.alerts?.length || 0 });
}

function outputClientCount(value) {
  return Math.max(0, Number(value) || 0);
}

function formatOutputLastConnected(timestamp) {
  const value = Number(timestamp);
  if (!Number.isFinite(value) || value <= 0) {
    return t("outputNeverConnected");
  }
  const formattingLocale = typeof locale === "string" ? locale : language;
  return `${t("outputLastConnected")} ${new Date(value).toLocaleTimeString(formattingLocale, {
    hour: "2-digit", minute: "2-digit", second: "2-digit",
  })}`;
}

let queueSignature;
function renderQueue(items = []) {
  const signature = JSON.stringify([language, items]);
  if (signature === queueSignature) return;
  queueSignature = signature;
  const list = document.querySelector("#queue-list");
  const state = document.querySelector("#queue-state");
  state.textContent = items.length ? String(items.length) : t("queueEmpty");
  const previous = [...list.children];
  const focused = document.activeElement;
  const focusIndex = previous.findIndex((row) => row.lastElementChild === focused);
  const rows = new Map(previous.map((row) => [row.dataset.id, row]));
  for (const [index, item] of items.entries()) {
    let row = rows.get(item.id);
    if (!row) {
      row = document.createElement("li");
      row.dataset.id = item.id;
      const button = document.createElement("button");
      button.type = "button";
      button.className = "button button--quiet";
      button.addEventListener("click", async () => {
        if (button.ariaBusy === "true") return;
        button.ariaBusy = "true";
        try {
          await invoke("remove_queued_media", { id: item.id });
          await refreshRuntimeStatus();
        } catch (error) {
          notify("error", String(error));
        } finally {
          button.ariaBusy = null;
        }
      });
      row.append(document.createElement("span"), button);
    }
    rows.delete(item.id);
    row.firstElementChild.textContent = [item.ready ? item.title : t("queuePreparing"), item.author, item.kind].filter(Boolean).join(" · ");
    row.lastElementChild.textContent = t("removeQueue");
    row.lastElementChild.disabled = !item.ready;
    if (list.children[index] !== row) list.insertBefore(row, list.children[index] || null);
  }
  for (const row of rows.values()) row.remove();
  if (focusIndex >= 0 && (document.activeElement !== focused || focused.disabled)) {
    const buttons = [...list.children].map((row) => row.lastElementChild);
    const enabled = buttons.filter((button) => !button.disabled);
    const oldButtons = previous.map((row) => row.lastElementChild);
    const target = oldButtons.slice(focusIndex).find((button) => enabled.includes(button))
      || oldButtons.slice(0, focusIndex).reverse().find((button) => enabled.includes(button))
      || enabled[0] || state;
    target.focus();
  }
}

function renderOutputReadiness(status = {}) {
  const outputs = status.outputs || {};
  for (const target of ["visual", "audio", "notification", "sticker", "reaction"]) {
    const output = outputs[target] || {};
    const obsClients = outputClientCount(output.obsClients);
    const previewClients = outputClientCount(output.previewClients);
    const widgetClients = outputClientCount(output.widgetClients);
    const clients = [
      [t("outputObs"), obsClients],
      [t("outputPreview"), previewClients],
      [t("outputWidget"), widgetClients],
    ].filter(([, count]) => count > 0);
    const liveOutputConnected = obsClients + widgetClients > 0;
    const stateElement = outputStateElements.get(target);
    const lastConnectedElement = outputLastConnectedElements.get(target);
    const card = outputReadinessCards.get(target);
    const testButton = outputTestButtons.get(target);

    if (stateElement) {
      stateElement.textContent = clients.length > 0
        ? clients.map(([name, count]) => `${name} ${count}`).join(" · ")
        : t("outputDisconnected");
    }
    if (lastConnectedElement) {
      lastConnectedElement.textContent = formatOutputLastConnected(output.lastConnectedAt);
    }
    if (card) {
      let diagnostic = card.querySelector(".output-diagnostic");
      if (!diagnostic) { diagnostic = document.createElement("p"); diagnostic.className = "output-diagnostic"; card.append(diagnostic); }
      const disabled = target === "notification" && !bootstrap?.config?.notificationsObsEnabled && widgetClients === 0;
      diagnostic.textContent = !status.connected ? t("serverOffline") : disabled ? t("diagnosticDisabled")
        : !liveOutputConnected ? t("diagnosticWaiting") : t("diagnosticReady");
      card.classList.toggle("is-live", liveOutputConnected);
      card.classList.toggle("is-preview-only", !liveOutputConnected && previewClients > 0);
    }
    if (testButton) {
      testButton.disabled = !liveOutputConnected;
      testButton.title = liveOutputConnected ? "" : t("outputTestNeedsLiveOutput");
    }
  }
}

function setServerStatus(status) {
  serverStatusElement.classList.toggle("is-online", status.connected);
  serverLabelElement.textContent = status.connected ? t("serverOnline") : status.error ? translatedError(status.error, t) : t("serverOffline");
  clientCountElement.textContent = String(status.overlayClients || 0);
  renderOutputReadiness(status);
  updateSampleTestButton();
  if (!status.connected) {
    audioPlaybackTargets.clear();
    renderNowPlaying();
  }
}

function formSaveState(form) {
  const ids = {
    "bot-presence-form": "bot-presence-save-state", "routing-form": "save-state", "cleanup-form": "cleanup-save-state", "system-form": "system-save-state",
    "music-form": "music-save-state", "media-form": "media-save-state",
    "messages-form": "messages-save-state",
    "moderation-form": "moderation-save-state", "commands-form": "commands-save-state",
  };
  return document.getElementById(ids[form.id]);
}

// Shows the outcome of an action in a toast visible from any page.
function notify(state, message = t(state)) {
  const toast = document.getElementById("toast");
  if (!toast) return;
  window.clearTimeout(notify.timer);
  setSaveState(toast, state, message);
  toast.hidden = !message;
  if (state !== "saving") notify.timer = window.setTimeout(() => { toast.hidden = true; }, 5000);
}

// Last errors shown in the panel, kept for the diagnostic report.
const recentErrors = [];

function setSaveState(element, state, message = t(state)) {
  if (!element) return;
  element.dataset.state = state;
  if (state === "error") {
    const original = String(message ?? "");
    recentErrors.push({ at: Date.now(), message: original });
    if (recentErrors.length > 10) recentErrors.shift();
    element.textContent = translatedError(original, t);
    element.title = original;
    return;
  }
  element.title = "";
  element.textContent = message;
}

function captureFormDraft(form) {
  return [...form.querySelectorAll("input, select, textarea")]
    .filter((element) => element.type !== "password" && element.type !== "file")
    .map((element) => ({
      element, value: element.value, checked: element.checked,
      option: element.selectedOptions?.[0]?.cloneNode(true),
    }));
}

function restoreFormDraft(draft) {
  for (const { element: original, value, checked, option } of draft) {
    const element = original.id ? document.getElementById(original.id) : original;
    if (!element) continue;
    if (option && ![...element.options].some((item) => item.value === value)) {
      element.append(option);
    }
    element.value = value;
    if (typeof checked === "boolean") element.checked = checked;
  }
}

let configSaveQueue = Promise.resolve();
function queueConfigSave(save) {
  const pending = configSaveQueue.then(save);
  configSaveQueue = pending.catch(() => {});
  return pending;
}

function finishFormSave(form, revision, stateElement) {
  if ((formRevisions.get(form) || 0) === revision) {
    dirtyForms.delete(form);
    setSaveState(stateElement, "saved");
  } else {
    setSaveState(stateElement, "unsaved");
  }
}

function applyConfig(config) {
  const drafts = [...dirtyForms].map(captureFormDraft);
  mediaCleanupEnabledElement.checked = Boolean(config.mediaCleanupEnabled);
  durationElement.value = String(config.displayDurationMs / 1000);
  gifDurationElement.value = String((config.gifDurationMs ?? config.displayDurationMs) / 1000);
  stickerDurationElement.value = String((config.stickerDurationMs ?? 8000) / 1000);
  portElement.value = String(config.port);
  youtubeDailyQuotaElement.value = String(config.youtubeDailyQuota ?? 10000);
  mediaVolumeElement.value = String(config.mediaVolume ?? 50);
  mediaVolumeValueElement.value = `${mediaVolumeElement.value}%`;
  mediaVolumeValueElement.textContent = `${mediaVolumeElement.value}%`;
  notificationCharacterLimitElement.value = String(config.notificationCharacterLimit ?? 0);
  notificationQueueLimitElement.value = String(config.notificationQueueLimit ?? 50);
  notificationDurationElement.value = String((config.notificationDurationMs ?? 8000) / 1000);
  widgetSoundEnabledElement.checked = Boolean(config.widgetSoundEnabled);
  applyNotificationSoundConfig(config);
  notificationsObsElement.checked = Boolean(config.notificationsObsEnabled);
  botOnlineStatusElement.value = config.botOnlineStatus || "online";
  botActivityTypeElement.value = config.botActivityType || "custom";
  botActivityTextElement.value = config.botActivityText || "";
  updateBotActivityAvailability();
  showAuthorElement.checked = config.showAuthor;
  showMediaTextObsElement.checked = Boolean(config.showMediaTextObs);
  showMediaTextWidgetElement.checked = Boolean(config.showMediaTextWidget);
  clockFormatElement.value = config.clock12h ? "12" : "24";
  moderationEnabledElement.checked = Boolean(config.moderationEnabled);
  moderationAllowImagesElement.checked = config.moderationAllowImages !== false;
  moderationAllowVideosElement.checked = config.moderationAllowVideos !== false;
  moderationAllowAudioElement.checked = config.moderationAllowAudio !== false;
  honeypotActionElement.value = config.honeypotAction || "kick";
  privacyScanEnabledElement.checked = Boolean(config.privacyScanEnabled);
  voiceScanEnabledElement.checked = Boolean(config.voiceScanEnabled);
  renderVoiceScanStatus();
  privacyProtectionLevelElement.value = config.privacyProtectionLevel || "balanced";
  privacyBlockThresholdElement.value = config.privacyBlockThreshold || "high";
  privacySimilarityBoostElement.value = String(config.privacySimilarityBoost ?? 4);
  privacyReviewIntermediateElement.checked = config.privacyReviewIntermediate !== false;
  privacyAutoDeleteBlockedMessagesElement.checked = config.privacyAutoDeleteBlockedMessages !== false;
  const enabledCategories = new Set(
    config.privacyEnabledCategories || privacyCategoryElements.map((input) => input.value),
  );
  for (const input of privacyCategoryElements) {
    input.checked = enabledCategories.has(input.value);
  }
  privacyCustomPatternsElement.value = privacyListToInput(config.privacyCustomPatterns);
  privacyAllowlistElement.value = privacyListToInput(config.privacyAllowlist);
  privacyConceptsElement.value = filterConceptsToLines(config.privacyConcepts);
  privacyExemptRoleIdsElement.value = filterRoleIdsToInput(config.privacyFilterExemptRoleIds);
  moderationUi?.fillForm(config);
  populateChannels(channelElement, bootstrap?.channels || [], config.watchedChannelId, t("selectChannel"));
  applyExtraChannels(config);
  updateRelayChannelChoice(config);
  musicWelcomeElement.value = config.musicWelcomeMessageId || "";
  musicCleanupEnabledElement.checked = Boolean(config.musicCleanupEnabled);
  populateChannels(musicChannelElement, bootstrap?.channels || [], config.musicChannelId, t("musicDisabled"));
  populateChannels(honeypotChannelElement, bootstrap?.channels || [], config.honeypotChannelId, t("honeypotDisabled"));
  commandInputs.channel.checked = config.commandChannelEnabled !== false;
  commandInputs.url.checked = config.commandUrlEnabled !== false;
  commandInputs.show.checked = config.commandShowEnabled !== false;
  commandInputs.status.checked = config.commandStatusEnabled !== false;
  commandInputs.test.checked = config.commandTestEnabled !== false;
  commandInputs.regenerate.checked = config.commandRegenerateEnabled !== false;
  commandInputs.clear.checked = config.commandClearEnabled !== false;
  commandInputs.nuke.checked = config.commandNukeEnabled !== false;
  commandInputs.lock.checked = config.commandLockEnabled !== false;
  commandInputs.changelog.checked = config.commandChangelogEnabled !== false;
  commandInputs.lock.disabled = Boolean(config.channelLock);
  channelLockStateElement.dataset.i18n = config.channelLock ? "commandLockActive" : "commandLockInactive";
  channelLockStateElement.textContent = t(channelLockStateElement.dataset.i18n);
  customCommandsUi?.syncFromConfig(config);
  applyOutputGeometryConfig(config);
  updateSkipShortcutDisplay(config.skipShortcut);
  updatePanicShortcutDisplay(config.panicShortcut);
  liveComfortUi?.apply(config.liveComfort);
  screenUi?.apply(config);
  gameTrollUi?.apply(config.gameTroll);
  updateLiveShortcutDisplay(config.liveComfort);
  drafts.forEach(restoreFormDraft);
  mediaVolumeValueElement.value = `${mediaVolumeElement.value}%`;
  mediaVolumeValueElement.textContent = `${mediaVolumeElement.value}%`;
  updateBotActivityAvailability();
  updateYoutubeQuotaHelp();
}

/** Two different former channels (media, messages) wait for the user's choice.
 * Until then the Relay channel selector stays locked and each channel keeps its former role. */
function updateRelayChannelChoice(config) {
  const media = config?.watchedChannelId || "";
  const messages = config?.formerMessageChannelId || "";
  const pending = Boolean(media && messages && media !== messages);
  relayChannelChoiceElement.hidden = !pending;
  channelElement.disabled = pending;
  if (!pending) return;
  const label = (id) => {
    const channel = (bootstrap?.channels || []).find((item) => item.id === id);
    return channel ? `# ${channel.name}` : id;
  };
  keepMediaChannelButton.dataset.channelId = media;
  keepMediaChannelButton.textContent = t("relayChannelKeepMedia").replace("{channel}", label(media));
  keepMessageChannelButton.dataset.channelId = messages;
  keepMessageChannelButton.textContent = t("relayChannelKeepMessages").replace("{channel}", label(messages));
}

/** Extra Relay, music and trap channels, usually in other servers of the same
 * bot. Kept in a variable because removing a row fires no form event: onChange fires them. */
const extraChannelMenus = [
  { key: "extraRelayChannelIds", element: extraRelayChannelsElement, heading: "extraRelayChannels" },
  { key: "extraMusicChannelIds", element: extraMusicChannelsElement, heading: "extraMusicChannels" },
  { key: "extraHoneypotChannelIds", element: extraHoneypotChannelsElement, heading: "extraHoneypotChannels" },
];
const extraChannelIds = {};
function renderExtraChannels(lists) {
  // The menu groups by guildId; the panel's channel list only names the server.
  const choices = (bootstrap?.channels || []).map((channel) => ({ ...channel, guildId: channel.guildName }));
  for (const { key, element, heading } of extraChannelMenus) {
    extraChannelIds[key] = [...(lists[key] || [])];
    renderAccessMenu(element, {
      choices, selectedIds: extraChannelIds[key], kind: "channel", t, heading, max: 10,
      onChange(next) {
        if (next.join() === extraChannelIds[key].join()) return;
        extraChannelIds[key] = next;
        routingForm.dispatchEvent(new Event("input"));
        routingForm.dispatchEvent(new Event("change"));
      },
    });
  }
}

/** A config reload keeps the extra channels changed here and not saved yet:
 * they live in a variable, which the form draft does not restore. */
function applyExtraChannels(config) {
  renderExtraChannels(dirtyForms.has(routingForm) ? extraChannelIds : config);
}

/** Refills every channel menu from a newer channel list (the bot connected,
 * joined a server, or the list was refreshed), keeping each selection. */
function refreshChannelMenus(channels) {
  populateChannels(channelElement, channels, channelElement.value, t("selectChannel"));
  renderExtraChannels(extraChannelIds);
  updateRelayChannelChoice(bootstrap?.config);
  populateChannels(musicChannelElement, channels, musicChannelElement.value, t("musicDisabled"));
  populateChannels(honeypotChannelElement, channels, honeypotChannelElement.value, t("honeypotDisabled"));
}

function setCredentials(status) {
  if (!status.configured) $("#disclosure-discord-connection").open = true;
  setSaveState(credentialStateElement, "idle", status.configured
    ? `${t("savedVia")} ${status.source}`
    : t("notConfigured"));
  if (!clientIdElement.value) clientIdElement.value = status.clientId || "";
  updateYoutubeKeyStatus(status);
  obsSetup?.updateCredentials(status);
}

function updateYoutubeKeyStatus(status = bootstrap?.credentials) {
  if (!youtubeKeyStatusElement) return;
  youtubeKeyStatusElement.textContent = status?.youtubeConfigured
    ? t("youtubeKeyConfigured")
    : t("youtubeKeyMissing");
}

function formatShortcutLabel(shortcut) {
  return String(shortcut || "control+alt+KeyS")
    .split("+")
    .map((token) => {
      const normalized = token.trim();
      const lower = normalized.toLowerCase();
      if (lower === "control" || lower === "ctrl") return "Ctrl";
      if (lower === "alt" || lower === "option") return "Alt";
      if (lower === "shift") return "Shift";
      if (lower === "super" || lower === "command" || lower === "cmd") return "Win";
      if (/^key[a-z]$/i.test(normalized)) return normalized.slice(-1).toUpperCase();
      if (/^digit\d$/i.test(normalized)) return normalized.slice(-1);
      return normalized
        .replace(/^Arrow/, "")
        .replace(/^Numpad/, "Num ");
    })
    .join(" ");
}

// The tray shows the same shortcuts; it reads them like the language, from local storage.
function rememberShortcutLabel(name, label) {
  try {
    const labels = JSON.parse(localStorage.getItem("relay-shortcut-labels") || "{}");
    localStorage.setItem("relay-shortcut-labels", JSON.stringify({ ...labels, [name]: label }));
  } catch { /* Storage is optional. */ }
}

function updateSkipShortcutDisplay(shortcut) {
  const label = formatShortcutLabel(shortcut);
  skipShortcutKeyElement.textContent = label;
  skipShortcutValueElement.textContent = label;
  rememberShortcutLabel("skip", label);
}

function shortcutTokenFromEvent(event) {
  const modifierCodes = new Set(["ControlLeft", "ControlRight", "AltLeft", "AltRight", "ShiftLeft", "ShiftRight", "MetaLeft", "MetaRight"]);
  if (modifierCodes.has(event.code)) return "";
  const supportedCode = /^(Key[A-Z]|Digit\d|F(?:[1-9]|1\d|2[0-4])|Arrow(?:Up|Down|Left|Right)|Numpad(?:\d|Add|Subtract|Multiply|Divide|Decimal|Enter|Equal)|(?:Backquote|Backslash|BracketLeft|BracketRight|Comma|Equal|Minus|Period|Quote|Semicolon|Slash|Backspace|CapsLock|Delete|End|Enter|Escape|Home|Insert|PageDown|PageUp|Pause|PrintScreen|ScrollLock|Space))$/;
  return supportedCode.test(event.code) ? event.code : "";
}

// Global keys share capture, validation feedback and cancellation.
const shortcutTargets = {
  skip: {
    button: skipShortcutCaptureButton,
    value: skipShortcutValueElement,
    configKey: "skipShortcut",
    save: (shortcut) => invoke("set_skip_shortcut", { shortcut }),
  },
  panic: {
    button: panicShortcutCaptureButton,
    value: panicShortcutValueElement,
    configKey: "panicShortcut",
    save: (shortcut) => invoke("set_panic_shortcut", { shortcut }),
  },
};
let shortcutCaptureTarget = "skip";

function updateLiveShortcutDisplay(settings) {
  for (const [action, target] of Object.entries(shortcutTargets)) {
    if (!target.live || (shortcutCaptureActive && shortcutCaptureTarget === action)) continue;
    const value = settings?.[target.configKey];
    target.value.textContent = value ? formatShortcutLabel(value) : t("liveUnassigned");
  }
}

function updatePanicShortcutDisplay(shortcut) {
  panicShortcutValueElement.textContent = formatShortcutLabel(shortcut || "control+alt+KeyP");
  rememberShortcutLabel("panic", panicShortcutValueElement.textContent);
  panicUi?.applyLanguage();
}

function beginShortcutCapture(target = "skip") {
  shortcutCaptureTarget = target;
  shortcutCaptureActive = true;
  const { button, value } = shortcutTargets[target];
  button.setAttribute("aria-pressed", "true");
  value.textContent = t("pressShortcut");
  button.focus();
}

function cancelShortcutCapture() {
  shortcutCaptureActive = false;
  for (const { button } of Object.values(shortcutTargets)) button.setAttribute("aria-pressed", "false");
  updateSkipShortcutDisplay(bootstrap?.config?.skipShortcut);
  updatePanicShortcutDisplay(bootstrap?.config?.panicShortcut);
  updateLiveShortcutDisplay(bootstrap?.config?.liveComfort);
}

async function saveCapturedShortcut(shortcut) {
  const target = shortcutTargets[shortcutCaptureTarget];
  const previous = (target.live ? bootstrap?.config?.liveComfort : bootstrap?.config)?.[target.configKey];
  shortcutCaptureActive = false;
  target.button.setAttribute("aria-pressed", "false");
  target.value.textContent = shortcut ? formatShortcutLabel(shortcut) : t("liveUnassigned");
  setSaveState(mediaSaveStateElement, "saving");
  try {
    const config = await target.save(shortcut);
    bootstrap.config = config;
    updateSkipShortcutDisplay(config.skipShortcut);
    updatePanicShortcutDisplay(config.panicShortcut);
    updateLiveShortcutDisplay(config.liveComfort);
    setSaveState(mediaSaveStateElement, "saved", t("shortcutSaved"));
  } catch (error) {
    target.value.textContent = previous ? formatShortcutLabel(previous) : t("liveUnassigned");
    setSaveState(mediaSaveStateElement, "error", runtimeMessage(String(error), t) || t("shortcutInvalid"));
  }
}

function updateBotActivityAvailability() {
  botActivityTextElement.disabled = botActivityTypeElement.value === "none";
}

function setWidgetState(state) {
  if (bootstrap) {
    bootstrap.widget = state;
  }
  widgetStateElement.textContent = state.visible
    ? state.locked ? t("widgetVisibleLocked") : t("widgetVisibleMovable")
    : t("widgetHidden");
  toggleWidgetButton.textContent = state.visible ? t("hideWidget") : t("showWidget");
  lockWidgetButton.textContent = state.locked ? t("unlockMove") : t("lockDisplay");
}

function setNotificationWidgetState(state) {
  if (bootstrap) {
    bootstrap.notificationWidget = state;
  }
  notificationWidgetEnabledElement.checked = state.visible;
  notificationWidgetStateElement.textContent = state.visible
    ? state.locked ? t("widgetVisibleLocked") : t("widgetVisibleMovable")
    : t("widgetHidden");
  lockNotificationWidgetButton.textContent = state.locked ? t("unlockMove") : t("lockDisplay");
  lockNotificationWidgetButton.disabled = !state.visible;
}

function renderHistory() {
  historyListElement.replaceChildren();
  const query = (document.querySelector("#history-search")?.value || "").trim().toLocaleLowerCase();
  const kindFilter = document.querySelector("#history-kind")?.value || "";
  const visibleHistory = history.filter((item) => (!kindFilter || item.kind === kindFilter)
    && [item.filename, item.title, item.artist, item.author?.username].some((value) => String(value || "").toLocaleLowerCase().includes(query)));
  historyEmptyElement.hidden = visibleHistory.length > 0;
  historyEmptyElement.textContent = t(history.length ? "noHistoryResults" : "historyEmpty");
  for (const mediaEvent of visibleHistory) {
    const item = historyItemTemplate.content.cloneNode(true);
    const kind = mediaEvent.kind || "image";
    setMediaThumbnail(item, mediaEvent, kind);
    item.querySelector(".history-item__type").textContent = kind.toUpperCase();
    item.querySelector(".history-item__filename").textContent = mediaEvent.filename || kind;
    item.querySelector(".history-item__author").textContent = mediaEvent.author?.username || t("unknownAuthor");
    const time = item.querySelector(".history-item__time");
    time.dateTime = new Date(mediaEvent.timestamp).toISOString();
    time.textContent = new Date(mediaEvent.timestamp).toLocaleTimeString(locale, {
      hour: "2-digit", minute: "2-digit", second: "2-digit",
    });
    const replayButton = item.querySelector(".history-item__replay");
    replayButton.textContent = t("replay");
    replayButton.addEventListener("click", async () => {
      try {
        await invoke("replay_media", { messageId: mediaEvent.messageId });
      } catch (error) {
        notify("error", String(error));
      }
    });
    const downloadButton = item.querySelector(".history-item__download");
    if (["image", "gif", "video"].includes(kind)) {
      const saveLibrary = document.createElement("button");
      saveLibrary.type = "button";
      saveLibrary.className = "button button--quiet";
      saveLibrary.textContent = t("modSaveLibrary");
      downloadButton.parentElement.append(saveLibrary);
      saveLibrary.addEventListener("click", async () => {
        saveLibrary.disabled = true;
        try {
          await invoke("save_history_to_library", { messageId: mediaEvent.messageId, mediaUrl: mediaEvent.url });
          await moduleControls?.loadLibrary();
          notify("saved", t("modSaved"));
        } catch (error) { notify("error", String(error)); }
        finally { saveLibrary.disabled = false; }
      });
    }
    downloadButton.textContent = t("download");
    const download = async (format) => {
      downloadButton.disabled = true;
      notify("saving", t("downloading"));
      try {
        const saved = await invoke("download_history_media", {
          messageId: mediaEvent.messageId,
          mediaUrl: mediaEvent.url,
          format,
        });
        notify(saved ? "saved" : "idle", saved ? t("downloaded") : t("downloadCanceled"));
      } catch (error) {
        notify("error", String(error));
      } finally {
        downloadButton.disabled = false;
      }
    };
    if (kind === "youtube") {
      attachDownloadFormatMenu(downloadButton, download);
    } else {
      downloadButton.addEventListener("click", () => download(null));
    }
    historyListElement.append(item);
  }
  loadHistoryVideoThumbnails();
  updateOverview();
}

// YouTube downloads pick MP3 or MP4 in the panel before any native dialog opens.
function attachDownloadFormatMenu(button, download) {
  const menu = document.createElement("div");
  menu.className = "download-menu";
  menu.setAttribute("role", "menu");
  menu.hidden = true;
  const close = () => {
    menu.hidden = true;
    button.setAttribute("aria-expanded", "false");
  };
  for (const [format, key] of [["mp3", "downloadAudioMp3"], ["mp4", "downloadVideoMp4"]]) {
    const choice = document.createElement("button");
    choice.type = "button";
    choice.className = "download-menu__item";
    choice.setAttribute("role", "menuitem");
    choice.textContent = t(key);
    choice.addEventListener("click", () => {
      close();
      download(format);
    });
    menu.append(choice);
  }
  menu.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    close();
    button.focus();
  });
  menu.addEventListener("focusout", (event) => {
    if (!menu.contains(event.relatedTarget) && event.relatedTarget !== button) close();
  });
  button.setAttribute("aria-haspopup", "menu");
  button.setAttribute("aria-expanded", "false");
  button.addEventListener("click", () => {
    const opening = menu.hidden;
    menu.hidden = !opening;
    button.setAttribute("aria-expanded", String(opening));
    if (opening) menu.querySelector("button")?.focus();
  });
  button.parentElement.classList.add("history-item__actions--menu");
  button.after(menu);
}

function isVideoThumbnail(kind, contentType) {
  return kind === "video" || (kind === "gif" && contentType?.startsWith("video/"));
}

function loadHistoryVideoThumbnails(list = historyListElement) {
  for (const video of list.querySelectorAll("video[data-thumbnail-source]")) {
    if (!video.src) {
      video.src = video.dataset.thumbnailSource;
      video.load();
    }
  }
}

function setMediaThumbnail(item, mediaEvent, kind) {
  const thumbnail = item.querySelector(".history-item__thumb");
  if (kind === "youtube") {
    thumbnail.alt = mediaEvent.filename;
    thumbnail.onerror = () => {
      thumbnail.onerror = null;
      thumbnail.src = "./assets/relay-radar.png";
    };
    thumbnail.src = youtubeThumbnail(mediaEvent) || "./assets/relay-radar.png";
    return;
  }
  const panelToken = bootstrap?.wsUrl
    ? new URL(bootstrap.wsUrl).searchParams.get("token")
    : "";
  const source = mediaEvent.cachedMediaId
    ? `http://127.0.0.1:${bootstrap.config.port}/media-cache/${encodeURIComponent(mediaEvent.cachedMediaId)}?token=${encodeURIComponent(panelToken)}`
    : mediaEvent.url || mediaEvent.proxyUrl;
  if (isVideoThumbnail(kind, mediaEvent.contentType) && source) {
    const video = document.createElement("video");
    video.className = thumbnail.className;
    video.poster = "./assets/relay-radar.png";
    video.preload = "none";
    video.muted = true;
    video.playsInline = true;
    video.dataset.thumbnailSource = source;
    video.addEventListener("loadeddata", () => {
      const time = Number.isFinite(video.duration) ? Math.min(0.1, video.duration / 2) : 0;
      if (time > 0) {
        video.addEventListener("seeked", () => video.pause(), { once: true });
        video.currentTime = time;
      } else {
        video.pause();
      }
    }, { once: true });
    video.addEventListener("error", () => {
      video.removeAttribute("src");
      video.poster = "./assets/relay-radar.png";
    }, { once: true });
    thumbnail.replaceWith(video);
    return;
  }
  thumbnail.src = kind === "image" || kind === "gif"
    ? source
    : "./assets/relay-radar.png";
  thumbnail.alt = mediaEvent.filename || kind;
  if (kind === "audio" && mediaEvent.artworkId) {
    thumbnail.onerror = () => {
      thumbnail.onerror = null;
      thumbnail.src = "./assets/relay-radar.png";
    };
    loadArtwork(mediaEvent.artworkId).then((source) => { thumbnail.src = source; }).catch(() => {});
  }
}

// Only YouTube's image host is allowed by the panel CSP.
function youtubeThumbnail(mediaEvent) {
  try {
    const url = new URL(mediaEvent.thumbnail);
    if (url.protocol === "https:" && url.hostname === "i.ytimg.com") return url.href;
  } catch {}
  return /^[\w-]{11}$/.test(mediaEvent.videoId || "")
    ? `https://i.ytimg.com/vi/${mediaEvent.videoId}/mqdefault.jpg`
    : "";
}

function replaceHistory(mediaEvents) {
  history.splice(0, history.length, ...mediaEvents.slice(0, 50).map(historyMedia));
  renderHistory();
}

function sameHistoryMedia(left, right) {
  return left?.messageId === right?.messageId && left?.url === right?.url;
}

function historyMedia(entry) {
  if (!entry.music) return entry;
  const music = entry.music;
  return {
    ...entry,
    kind: "youtube",
    messageId: `youtube-${music.playbackId}`,
    url: `https://www.youtube.com/watch?v=${music.videoId}`,
    filename: music.title,
    title: music.title,
    thumbnail: music.thumbnail,
    videoId: music.videoId,
    artist: music.channelTitle,
    author: { username: music.requestedBy },
  };
}

function rememberMedia(mediaEvent) {
  mediaEvent = historyMedia(mediaEvent);
  // Replay rebroadcasts the same media over WS without updating server history.
  // Skip local duplicates so Replay does not create a second row.
  if (history.some((item) => sameHistoryMedia(item, mediaEvent))) {
    return;
  }
  history.unshift(mediaEvent);
  history.length = Math.min(history.length, 50);
  renderHistory();
}

// The queue lives on the Live page: a failed action shows in the toast, then the
// queue is reloaded so a row Relay no longer holds disappears.
function reportQueueError(error) {
  notify("error", String(error));
  void refreshRuntimeStatus();
  void moderationUi?.refresh();
}

function renderModeration() {
  const pending = bootstrap?.pendingMedia || [];
  const pendingTexts = moderationUi?.pendingTextCount() || 0;
  moderationListElement.replaceChildren();
  moderationCountElement.textContent = `${pending.length + pendingTexts} / 50`;
  moderationEmptyElement.hidden = pending.length + pendingTexts > 0;
  const config = bootstrap?.config;
  const filterWordsActive = Array.isArray(config?.privacyConcepts)
    && config.privacyConcepts.length > 0;
  const privacyReviewQueue = config?.privacyScanEnabled || filterWordsActive;
  moderationEmptyElement.textContent = t(
    config?.moderationEnabled
      ? "moderationEmpty"
      : privacyReviewQueue
        ? "privacyReviewQueueEmpty"
        : "moderationDisabled",
  );
  clearPendingMediaButton.disabled = clearPendingMediaButton.ariaBusy === "true" || pending.length + pendingTexts === 0;

  for (const pendingItem of pending) {
    const mediaEvent = pendingItem.media;
    const item = moderationItemTemplate.content.cloneNode(true);
    const kind = mediaEvent.kind || "image";
    setMediaThumbnail(item, mediaEvent, kind);
    item.querySelector(".history-item__type").textContent = kind.toUpperCase();
    item.querySelector(".history-item__filename").textContent = mediaEvent.filename || kind;
    item.querySelector(".history-item__author").textContent = mediaEvent.author?.username || t("unknownAuthor");
    item.querySelector(".moderation-item__privacy").textContent = queueReasonLabel(pendingItem, t);
    const time = item.querySelector(".history-item__time");
    time.dateTime = new Date(mediaEvent.timestamp).toISOString();
    time.textContent = new Date(mediaEvent.timestamp).toLocaleTimeString(locale, {
      hour: "2-digit", minute: "2-digit", second: "2-digit",
    });
    const approveButton = item.querySelector(".moderation-item__approve");
    const rejectButton = item.querySelector(".moderation-item__reject");
    approveButton.textContent = t("approve");
    rejectButton.textContent = t("reject");
    const decide = async (command) => {
      approveButton.disabled = true;
      rejectButton.disabled = true;
      try {
        await invoke(command, { id: pendingItem.id });
        bootstrap.pendingMedia = bootstrap.pendingMedia.filter(({ id }) => id !== pendingItem.id);
        renderModeration();
      } catch (error) {
        reportQueueError(error);
        approveButton.disabled = false;
        rejectButton.disabled = false;
      }
    };
    approveButton.addEventListener("click", () => decide("approve_pending_media"));
    rejectButton.addEventListener("click", () => decide("reject_pending_media"));
    moderationUi?.decorateQueueItem(item, pendingItem);
    moderationListElement.append(item);
  }
  moderationUi?.renderTexts(moderationListElement, moderationItemTemplate);
  loadHistoryVideoThumbnails(moderationListElement);
}

function populateChannels(element, channels, selectedChannelId, placeholderText) {
  element.replaceChildren();
  const placeholder = document.createElement("option");
  placeholder.value = "";
  placeholder.textContent = placeholderText;
  element.append(placeholder);
  const groups = new Map();
  for (const channel of channels) {
    if (!groups.has(channel.guildName)) {
      groups.set(channel.guildName, []);
    }
    groups.get(channel.guildName).push(channel);
  }
  for (const [guildName, guildChannels] of groups) {
    const group = document.createElement("optgroup");
    group.label = guildName;
    for (const channel of guildChannels) {
      const option = document.createElement("option");
      option.value = channel.id;
      option.textContent = `# ${channel.name}`;
      group.append(option);
    }
    element.append(group);
  }
  if (selectedChannelId && !channels.some((channel) => channel.id === selectedChannelId)) {
    const option = document.createElement("option");
    option.value = selectedChannelId;
    option.textContent = `${t("unavailableChannel")} (${selectedChannelId})`;
    element.append(option);
  }
  element.value = selectedChannelId;
}

function handleServerMessage(event) {
  let message;
  try {
    message = JSON.parse(event.data);
  } catch {
    return;
  }
  if (message.type === "config") {
    bootstrap.config = message.payload;
    applyConfig(message.payload);
    updateOverview();
  } else if (message.type === "history") {
    replaceHistory(message.payload);
  } else if (message.type === "media") {
    if (message.payload) rememberMedia(message.payload);
  } else if (message.type === "musicHistory") {
    if (message.payload) rememberMedia(message.payload);
  } else if (message.type === "audioPlayback") {
    if (message.payload?.media?.kind === "audio") updateAudioPlayback(message.payload);
  } else if (message.type === "poll") {
    screenUi.setPoll(message.payload);
  } else if (message.type === "outputsPaused") {
    bootstrap.outputsPaused = message.payload;
    if (message.payload) gameTrollUi.panic();
    if (message.payload) bootstrap.softPause = { paused: false, waiting: 0 };
    liveComfortUi.render();
    screenUi.render();
    panicUi?.setPaused(message.payload);
  } else if (message.type === "clear") {
    if (panicUi?.isPaused()) return;
    history.length = 0;
    renderHistory();
  }
}

function scheduleReconnect() {
  if (isUnloading || reconnectTimer) {
    return;
  }
  reconnectTimer = window.setTimeout(() => {
    reconnectTimer = undefined;
    connectPanelSocket();
  }, reconnectDelayMs);
  reconnectDelayMs = Math.min(reconnectDelayMs * 2, 10000);
}

function connectPanelSocket() {
  window.clearTimeout(reconnectTimer);
  reconnectTimer = undefined;
  const previousSocket = socket;
  const nextSocket = new WebSocket(bootstrap.wsUrl);
  socket = nextSocket;
  previousSocket?.close();
  nextSocket.addEventListener("open", () => {
    if (socket === nextSocket) reconnectDelayMs = 1000;
  });
  nextSocket.addEventListener("message", (event) => {
    if (socket === nextSocket) handleServerMessage(event);
  });
  nextSocket.addEventListener("close", () => {
    if (socket === nextSocket) {
      scheduleReconnect();
    }
  });
  nextSocket.addEventListener("error", () => nextSocket.close());
}

function applyBootstrap(nextBootstrap, reconnect = false) {
  bootstrap = nextBootstrap;
  setServerStatus(bootstrap.server);
  setCredentials(bootstrap.credentials);
  setWidgetState(bootstrap.widget);
  setNotificationWidgetState(bootstrap.notificationWidget);
  applyConfig(bootstrap.config);
  setBotStatus(bootstrap.bot);
  if (bootstrap.config?.gameTroll?.enabled) void gameTrollUi.refresh(true);
  liveComfortUi.render();
  if (bootstrap.unavailableShortcuts?.length) {
    const names = bootstrap.unavailableShortcuts.map((key) => t(key)).join(", ");
    setSaveState(mediaSaveStateElement, "error", names + " — " + t("liveShortcutUnavailable"));
  }
  replaceHistory(bootstrap.history);
  renderModeration();
  overlayUrlElement.value = bootstrap.overlayUrl;
  audioUrlElement.value = bootstrap.audioUrl;
  $("#reactions-url").value = `http://127.0.0.1:${bootstrap.config.port}/reactions`;
  inviteRowElement.hidden = !bootstrap.inviteUrl;
  inviteUrlElement.value = bootstrap.inviteUrl || "";
  syncOutputPreviews();
  if (reconnect) {
    connectPanelSocket();
  }
  updateOverview();
}

// The Overview module is created before startup; these wrappers keep call sites simple.
function updateOverview() {
  overviewUi?.update();
  if (!bootstrap) return;
  const states = cardStates(bootstrap, designPickerSelectedElement.textContent + " · " + t(theme), "v" + currentAppVersion);
  for (const chip of $$("[data-card-state]")) {
    const key = states[chip.dataset.cardState];
    chip.hidden = !key || key === "setupOpen";
    chip.dataset.state = key === "stateOn" || key === "checkOk" ? "on" : key === "setupTodo" ? "todo" : "";
    chip.textContent = t(key);
  }
  const countLabels = { live: "shellPendingCount", features: "shellFeaturesCount", protection: "shellProtectionCount" };
  for (const chip of $$("[data-card-count]")) {
    const group = chip.dataset.cardCount;
    const count = group === "live" ? (bootstrap.pendingMedia?.length || 0) + (bootstrap.pendingTextCount || 0)
      : $$('[data-page="' + group + '"] [data-card-state]').filter((item) => states[item.dataset.cardState] === "stateOn").length;
    chip.hidden = false;
    chip.dataset.state = count ? (group === "live" ? "todo" : "on") : "";
    chip.textContent = formatTranslation(countLabels[group], { count });
  }
}
function markSetupTested() { overviewUi?.markTested(); }
function setupStatus() { return overviewUi.setupStatus(); }

function readConfigDraft(form, filterOnly = false) {
  if (filterOnly) {
    return { privacyConcepts: moderationUi.applyAdvancedEdits(filterWordsToConcepts(privacyConceptsElement.value, bootstrap.config.privacyConcepts)) };
  }
  if (form === messagesForm) {
    return {
      notificationDurationMs: Number(notificationDurationElement.value) * 1000,
      notificationCharacterLimit: Number(notificationCharacterLimitElement.value),
      notificationQueueLimit: Number(notificationQueueLimitElement.value),
      notificationsObsEnabled: notificationsObsElement.checked,
    };
  }
  if (form === cleanupForm) return { mediaCleanupEnabled: mediaCleanupEnabledElement.checked };
  if (form === routingForm) {
    const draft = {
      ...extraChannelIds,
      musicChannelId: musicChannelElement.value,
      musicWelcomeMessageId: musicWelcomeElement.value.trim(),
      musicCleanupEnabled: musicCleanupEnabledElement.checked,
      honeypotChannelId: honeypotChannelElement.value,
      honeypotAction: honeypotActionElement.value,
    };
    // A locked selector waits for the choice buttons, which save the channel themselves.
    if (!channelElement.disabled) draft.watchedChannelId = channelElement.value;
    return draft;
  }
  if (form === systemForm) {
    return { port: Number(portElement.value) };
  }
  if (form === musicForm) {
    // The YouTube key goes to Windows Credential Manager; the channel lives on the Discord page.
    return { youtubeDailyQuota: Number(youtubeDailyQuotaElement.value) };
  }
  if (form === moderationForm) {
    return {
      moderationEnabled: moderationEnabledElement.checked,
      moderationAllowImages: moderationAllowImagesElement.checked,
      moderationAllowVideos: moderationAllowVideosElement.checked,
      moderationAllowAudio: moderationAllowAudioElement.checked,
      privacyScanEnabled: privacyScanEnabledElement.checked,
      voiceScanEnabled: voiceScanEnabledElement.checked,
      privacyConcepts: moderationUi.applyAdvancedEdits(filterWordsToConcepts(privacyConceptsElement.value, bootstrap.config.privacyConcepts)),
      privacyFilterExemptRoleIds: filterRoleIds(privacyExemptRoleIdsElement.value, bootstrap.config.privacyFilterExemptRoleIds),
      privacyProtectionLevel: privacyProtectionLevelElement.value,
      privacyEnabledCategories: privacyCategoryElements.filter((input) => input.checked).map((input) => input.value),
      privacyBlockThreshold: privacyBlockThresholdElement.value,
      privacySimilarityBoost: Math.min(100, Math.max(1, Math.round(Number(privacySimilarityBoostElement.value) || 4))),
      privacyReviewIntermediate: privacyReviewIntermediateElement.checked,
      privacyAutoDeleteBlockedMessages: privacyAutoDeleteBlockedMessagesElement.checked,
      privacyAllowlist: privacyListFromInput(privacyAllowlistElement.value),
      privacyCustomPatterns: privacyListFromInput(privacyCustomPatternsElement.value),
      moderation: moderationUi.readDraft(bootstrap.config.moderation),
      ai: moderationUi.readAiDraft(bootstrap.config.ai),
    };
  }
  if (form === mediaForm) {
    return {
      displayDurationMs: Number(durationElement.value) * 1000,
      gifDurationMs: Number(gifDurationElement.value) * 1000,
      stickerDurationMs: Number(stickerDurationElement.value) * 1000,
      mediaVolume: Number(mediaVolumeElement.value),
      showAuthor: showAuthorElement.checked,
      showMediaTextObs: showMediaTextObsElement.checked,
      showMediaTextWidget: showMediaTextWidgetElement.checked,
      clock12h: clockFormatElement.value === "12",
      widgetSoundEnabled: widgetSoundEnabledElement.checked,
    };
  }
  if (form === botPresenceForm) {
    return {
      botOnlineStatus: botOnlineStatusElement.value,
      botActivityType: botActivityTypeElement.value,
      botActivityText: botActivityTextElement.value,
    };
  }
  throw new Error("Unknown settings form");
}

/** JSON with sorted object keys, so field order never makes two settings differ. */
function stableJson(value) {
  return JSON.stringify(value, (_, item) => (item && typeof item === "object" && !Array.isArray(item)
    ? Object.fromEntries(Object.keys(item).sort().map((key) => [key, item[key]]))
    : item));
}

async function saveConfig(stateElement, form, filterOnly = false) {
  const revision = formRevisions.get(form) || 0;
  setSaveState(stateElement, "saving");
  try {
    const draft = readConfigDraft(form, filterOnly);
    await queueConfigSave(async () => {
      // The backend accepts a full config. Merge only this form's captured fields.
      const current = await invoke("get_bootstrap");
      const config = { ...current.config, ...draft };
      delete config.mediaWelcomeMessageId;
      const nextBootstrap = await invoke("apply_config", { config });
      let complete = !filterOnly;
      if (filterOnly) {
        try {
          complete = Object.entries(readConfigDraft(form)).every(([key, value]) =>
            stableJson(value) === stableJson(nextBootstrap.config[key]));
        } catch { /* An unfinished field remains a draft. */ }
      }
      if (complete) finishFormSave(form, revision, stateElement);
      else setSaveState(stateElement, "unsaved");
      applyBootstrap(nextBootstrap, current.config.port !== nextBootstrap.config.port);
    });
    return true;
  } catch (error) {
    setSaveState(stateElement, "error", String(error));
    return false;
  }
}

async function saveMediaCaptionVisibility() {
  const generation = ++mediaCaptionSaveGeneration;
  setSaveState(mediaSaveStateElement, "saving");
  try {
    const config = await invoke("set_media_caption_visibility", {
      showMediaTextObs: showMediaTextObsElement.checked,
      showMediaTextWidget: showMediaTextWidgetElement.checked,
    });
    if (generation !== mediaCaptionSaveGeneration) return;
    bootstrap.config = config;
    setSaveState(mediaSaveStateElement, "saved");
  } catch (error) {
    if (generation === mediaCaptionSaveGeneration) {
      setSaveState(mediaSaveStateElement, "error", String(error));
    }
  }
}

function schedulePrivacyFilterSave() {
  privacyFilterDraft = privacyConceptsElement.value;
  const generation = ++privacyFilterSaveGeneration;
  window.clearTimeout(privacyFilterSaveTimer);
  privacyFilterSaveTimer = window.setTimeout(() => {
    privacyFilterSaveTimer = undefined;
    void savePrivacyFiltersAutomatically(generation);
  }, 750);
}

/** Says, under the filter words, which ones Relay refuses; nothing is saved until they are fixed. */
function renderRefusedFilterWords(value) {
  const refused = refusedFilterWords(value);
  privacyConceptsRefusedElement.textContent = refused.length
    ? formatTranslation("filterWordsRefused", { words: refused.slice(0, 5).join(", ") })
    : "";
  privacyConceptsRefusedElement.hidden = !refused.length;
  return refused.length === 0;
}

async function savePrivacyFiltersAutomatically(generation) {
  if (generation !== privacyFilterSaveGeneration
    || !bootstrap?.config
    || !renderRefusedFilterWords(privacyFilterDraft)) {
    return;
  }

  const saved = await saveConfig(moderationSaveStateElement, moderationForm, true);
  if (!saved || generation === privacyFilterSaveGeneration) {
    return;
  }

  privacyConceptsElement.value = privacyFilterDraft;
  schedulePrivacyFilterSave();
}

let statusRefreshInFlight = false;
let lastChannelsSignature;
let lastPendingSignature;

function applyNotificationSoundConfig(config) {
  notificationSoundEnabledElement.checked = Boolean(config.notificationSoundEnabled);
  notificationSoundObsElement.checked = Boolean(config.notificationSoundObsEnabled);
  const soundPath = config.notificationSoundPath || "";
  // Before 1.5.1 only a file could be chosen: a file without a choice stays the sound.
  const choice = config.notificationSoundChoice || (soundPath ? "custom" : "soft");
  const custom = choice === "custom";
  notificationSoundChoiceElement.value = choice;
  pickNotificationSoundButton.hidden = !custom;
  clearNotificationSoundButton.hidden = !custom || !soundPath;
  notificationSoundStateElement.textContent = !custom
    ? ""
    : soundPath ? soundPath.split(/[\\/]/).pop() : t("noNotificationSound");
}

async function refreshRuntimeStatus() {
  if (document.hidden || statusRefreshInFlight) {
    return;
  }
  statusRefreshInFlight = true;
  try {
    const status = await invoke("get_runtime_status").catch(() => null);
    // Only an unreachable backend means offline: a rendering error below must
    // not show a connected bot and server as disconnected.
    if (!status) {
      setServerStatus({ connected: false, overlayClients: 0 });
      setBotStatus({ connected: false });
      setStatusPill({ connected: false });
      return;
    }
    bootstrap.bot = status.bot;
    void moduleControls?.refresh();
    bootstrap.server = status.server;
    bootstrap.widget = status.widget;
    bootstrap.notificationWidget = status.notificationWidget;
    bootstrap.channels = status.channels;
    bootstrap.pendingMedia = status.pendingMedia;
    bootstrap.pendingTextCount = status.pendingTextCount;
    bootstrap.softPause = status.softPause;
    bootstrap.outputsPaused = status.outputsPaused;
    bootstrap.unavailableShortcuts = status.unavailableShortcuts;
    void gameTrollUi.refresh();
    screenUi.render();
    liveComfortUi.render();
    panicUi?.setPaused(status.outputsPaused);
    renderQueue(status.queue || []);
    setBotStatus(status.bot);
    setServerStatus(status.server);
    setWidgetState(status.widget);
    setNotificationWidgetState(status.notificationWidget);
    setLastLoggedError(status.lastLoggedError);
    syncReviewQueue(status);
    const channelsSignature = JSON.stringify(status.channels);
    const selectingChannel = document.activeElement === channelElement
      || document.activeElement === musicChannelElement
      || document.activeElement === honeypotChannelElement
      || extraChannelMenus.some(({ element }) => element.contains(document.activeElement));
    if (channelsSignature !== lastChannelsSignature && !selectingChannel) {
      lastChannelsSignature = channelsSignature;
      refreshChannelMenus(status.channels);
    }
    updateOverview();
  } catch (error) {
    console.error("Status refresh failed", error);
  } finally {
    statusRefreshInFlight = false;
  }
}

/** Re-renders the review queue when its media or its held texts change. */
function syncReviewQueue(status) {
  const pendingTexts = status.pendingTextCount || 0;
  const signature = JSON.stringify([(status.pendingMedia || []).map((item) => item.id), pendingTexts]);
  if (signature !== lastPendingSignature) {
    lastPendingSignature = signature;
    renderModeration();
  }
  // Held texts come from the moderation overview, which polls only on the Moderation page.
  if (pendingTexts !== (moderationUi?.pendingTextCount() || 0)) void moderationUi?.refresh();
}

for (const button of $$("[data-page-target]")) {
  button.addEventListener("click", () => showPage(button.dataset.pageTarget, { moveFocus: true }));
}

detailBack.addEventListener("click", () => showPage(pageMetadata[currentPage].parent, { moveFocus: true }));
statusPill.addEventListener("click", () => {
  statusPopover.hidden = !statusPopover.hidden;
  statusPill.setAttribute("aria-expanded", String(!statusPopover.hidden));
});
document.addEventListener("focusin", (event) => {
  if (!statusPopover.hidden && !event.target.closest(".shell-status-wrap")) closeStatusPopover();
});
document.addEventListener("pointerdown", (event) => {
  if (!statusPopover.hidden && !event.target.closest(".shell-status-wrap")) closeStatusPopover();
});
statusPill.parentElement.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !statusPopover.hidden) {
    event.stopPropagation();
    closeStatusPopover(true);
  }
});

navigationBackButton.addEventListener("click", () => navigateHistory(-1));
navigationForwardButton.addEventListener("click", () => navigateHistory(1));

for (const button of $$("[data-help-link]")) {
  button.addEventListener("click", () => invoke("open_help_link", { link: button.dataset.helpLink }));
}

updateCheckButton.addEventListener("click", async () => {
  setUpdateMenuOpen(true);
  updateUiState = { kind: "checking" };
  renderUpdateStatus();
  try {
    latestUpdate = await invoke("check_for_updates");
    setAppVersion(latestUpdate.currentVersion);
    updateUiState = {
      kind: latestUpdate.updateAvailable ? "available" : "current",
      version: latestUpdate.latestVersion,
    };
  } catch (error) {
    latestUpdate = undefined;
    updateUiState = { kind: "error", errorKey: "updateCheckFailed", error: String(error) };
  }
  renderUpdateStatus();
});

installUpdateButton.addEventListener("click", async () => {
  updateUiState = { kind: "installing", version: latestUpdate.latestVersion };
  renderUpdateStatus();
  try {
    await invoke("download_and_install_update");
  } catch (error) {
    updateUiState = { kind: "error", errorKey: "updateInstallFailed", error: String(error) };
    renderUpdateStatus();
  }
});

updateMenuCloseButton.addEventListener("click", () => {
  setUpdateMenuOpen(false);
  updateCheckButton.focus();
});

document.addEventListener("pointerdown", (event) => {
  if (!updateMenuElement.hidden && !updateControlElement.contains(event.target)) {
    setUpdateMenuOpen(false);
  }
  settingsSearch.closeIfOutside(event.target);
  if (!interfaceLanguageOptionsElement.hidden && !interfaceLanguageElement.contains(event.target)) {
    setLanguageMenuOpen(false);
  }
  if (!sidebarLanguageOptionsElement.hidden && !sidebarLanguagePickerElement.contains(event.target)) {
    setSidebarLanguageMenuOpen(false);
  }
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    if (!updateMenuElement.hidden) {
      setUpdateMenuOpen(false);
      updateCheckButton.focus();
    }
    settingsSearch.closeAndFocus();
    if (!interfaceLanguageOptionsElement.hidden) {
      setLanguageMenuOpen(false);
      interfaceLanguageButton.focus();
    }
    if (!sidebarLanguageOptionsElement.hidden) {
      setSidebarLanguageMenuOpen(false);
      languageToggleButton.focus();
    }
  }
  if ((event.ctrlKey || event.metaKey) && event.key.toLocaleLowerCase() === "k") {
    event.preventDefault();
    settingsSearch.focus();
  }
  if (event.altKey && !event.ctrlKey && !event.metaKey && ["ArrowLeft", "ArrowRight"].includes(event.key)) {
    event.preventDefault();
    navigateHistory(event.key === "ArrowLeft" ? -1 : 1);
  }
});

$("#privacy-reference").addEventListener("click", () => {
  showPage("help");
  const privacyDetails = $("#privacy-details");
  privacyDetails.open = true;
  window.requestAnimationFrame(() => privacyDetails.scrollIntoView({ behavior: "smooth", block: "start" }));
});

languageToggleButton.addEventListener("click", () => {
  setSidebarLanguageMenuOpen(sidebarLanguageOptionsElement.hidden);
});

themeToggleButton.addEventListener("click", () => {
  theme = theme === "light" ? "dark" : "light";
  applyTheme();
  applyPersonalization();
});

interfaceLanguageButton.addEventListener("click", () => {
  setLanguageMenuOpen(interfaceLanguageOptionsElement.hidden);
});

interfaceLanguageOptionsElement.addEventListener("click", (event) => {
  const option = event.target.closest("[data-locale]");
  if (option) selectInterfaceLanguage(option.dataset.locale, interfaceLanguageButton);
});

interfaceLanguageOptionsElement.addEventListener("keydown", (event) => handleListboxKeys(interfaceLanguageOptionsElement, event));
sidebarLanguageOptionsElement.addEventListener("keydown", (event) => handleListboxKeys(sidebarLanguageOptionsElement, event));

sidebarLanguageOptionsElement.addEventListener("click", (event) => {
  const option = event.target.closest("[data-locale]");
  if (option) selectInterfaceLanguage(option.dataset.locale, languageToggleButton);
});

interfaceThemeElement.addEventListener("change", () => {
  theme = interfaceThemeElement.value;
  applyTheme();
  applyPersonalization();
});

interfaceFontElement.addEventListener("change", () => {
  interfaceFont = interfaceFontElement.value;
  applyPersonalization();
});

sidebarLayoutElement.addEventListener("change", () => {
  sidebarLayout = sidebarLayoutElement.value;
  sidebarExpanded = false;
  applySidebarLayout();
});

sidebarElement.addEventListener("pointerenter", () => setDynamicSidebarExpanded(true));
sidebarElement.addEventListener("pointerleave", () => setDynamicSidebarExpanded(false));
sidebarElement.addEventListener("focusin", () => setDynamicSidebarExpanded(true));
sidebarElement.addEventListener("focusout", () => {
  window.requestAnimationFrame(() => {
    if (!sidebarElement.contains(document.activeElement)) setDynamicSidebarExpanded(false);
  });
});

for (const input of designInputs) {
  input.addEventListener("change", () => {
    design = input.value;
    applyDesign();
    applyPersonalization();
    designPickerElement.open = false;
  });
}

for (const [index, input] of accentInputs.entries()) {
  input.addEventListener("input", () => {
    accentRgb[index] = clamp(input.value, 0, 255);
    applyPersonalization();
  });
}

accentPickerElement.addEventListener("input", () => {
  accentRgb = hexToRgb(accentPickerElement.value);
  applyPersonalization();
});

fontScaleElement.addEventListener("input", () => {
  fontScale = clamp(fontScaleElement.value, 80, 140);
  applyPersonalization();
});

resetPersonalizationButton.addEventListener("click", () => {
  locale = "en-US";
  language = "en";
  theme = window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  design = "graphite";
  interfaceFont = "design";
  sidebarLayout = "fixed";
  sidebarExpanded = false;
  accentRgb = [88, 185, 137];
  fontScale = 100;
  streamStyleUi?.reset();
  applyLanguage();
  applyTheme();
  applyDesign();
  applySidebarLayout();
  applyPersonalization();
});

mediaVolumeElement.addEventListener("input", () => {
  mediaVolumeValueElement.value = `${mediaVolumeElement.value}%`;
  mediaVolumeValueElement.textContent = `${mediaVolumeElement.value}%`;
});

credentialForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  setSaveState(credentialStateElement, "saving", t("encrypting"));
  try {
    applyBootstrap(await invoke("save_credentials", {
      clientId: clientIdElement.value.trim(),
      token: tokenElement.value.trim(),
    }));
    setSaveState(credentialStateElement, "saved", t("encryptedStarting"));
  } catch (error) {
    setSaveState(credentialStateElement, "error", String(error));
  } finally {
    tokenElement.value = "";
  }
});

botActivityTypeElement.addEventListener("change", updateBotActivityAvailability);

botPresenceForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await saveConfig(botPresenceSaveStateElement, botPresenceForm);
});

cleanupForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await saveConfig(formSaveState(cleanupForm), cleanupForm);
});
routingForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await saveConfig(saveStateElement, routingForm);
});

systemForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await saveConfig(formSaveState(systemForm), systemForm);
});

messagesForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await saveConfig(messagesSaveStateElement, messagesForm);
});

musicForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  setSaveState(musicSaveStateElement, "saving");
  try {
    const youtubeApiKey = youtubeApiKeyElement.value.trim();
    if (youtubeApiKey) {
      const credentials = await invoke("store_youtube_api_key", { youtubeApiKey });
      if (bootstrap) bootstrap.credentials = credentials;
      updateYoutubeKeyStatus(credentials);
    }
    await saveConfig(musicSaveStateElement, musicForm);
  } catch (error) {
    setSaveState(musicSaveStateElement, "error", String(error));
  } finally {
    youtubeApiKeyElement.value = "";
  }
});

// Same budget as `searches_per_day` in music.rs: nine tenths of the quota, 101 units a search.
function updateYoutubeQuotaHelp() {
  const quota = Math.trunc(Number(youtubeDailyQuotaElement.value)) || 10000;
  const searches = Math.max(0, Math.floor((quota - Math.floor(quota / 10)) / 101));
  youtubeDailyQuotaHelpElement.textContent = formatTranslation("youtubeDailyQuotaHelp", { searches });
}
youtubeDailyQuotaElement.addEventListener("input", updateYoutubeQuotaHelp);
window.addEventListener("relay-language-change", updateYoutubeQuotaHelp);

for (const control of [channelElement, mediaCleanupEnabledElement]) {
  control.addEventListener("change", () => { if (bootstrap?.bot) setBotStatus(bootstrap.bot); });
}
$("#channel-cleanup-now").addEventListener("click", async () => {
  const button = $("#channel-cleanup-now");
  button.disabled = true;
  try {
    await invoke("clean_channel_now", { channelId: channelElement.value });
    $("#channel-cleanup-status").textContent = t("cleanupRunning");
  } catch (error) {
    $("#channel-cleanup-status").textContent = runtimeMessage(String(error), t);
  }
  // The next status poll re-enables the button when the pass finishes.
});

let musicCleanupToken;
const musicCleanupStatus = $("#music-cleanup-status");
const musicCleanupConfirmation = $("#music-cleanup-confirmation");
const cleanupPreviewButton = $("#music-cleanup-preview");
const cleanupConfirmButton = $("#music-cleanup-confirm");
function clearMusicCleanupPreview() {
  musicCleanupToken = undefined;
  musicCleanupConfirmation.hidden = true;
}
routingForm.addEventListener("input", clearMusicCleanupPreview);
$("#music-cleanup-cancel").addEventListener("click", () => {
  clearMusicCleanupPreview();
  musicCleanupStatus.textContent = "";
});
cleanupPreviewButton.addEventListener("click", async () => {
  clearMusicCleanupPreview();
  if (dirtyForms.has(routingForm)) {
    musicCleanupStatus.textContent = t("musicCleanupSaveFirst");
    return;
  }
  cleanupPreviewButton.disabled = true;
  try {
    const preview = await invoke("preview_music_cleanup");
    musicCleanupToken = preview.token;
    musicCleanupStatus.textContent = t("musicCleanupCount").replace("{count}", preview.count)
      + (preview.limitReached ? " " + t("musicCleanupLimit") : "");
    musicCleanupConfirmation.hidden = preview.count === 0;
  } catch (error) {
    musicCleanupStatus.textContent = translatedError(error, t);
  } finally { cleanupPreviewButton.disabled = false; }
});
cleanupConfirmButton.addEventListener("click", async () => {
  if (!musicCleanupToken) return;
  const token = musicCleanupToken;
  clearMusicCleanupPreview();
  cleanupPreviewButton.disabled = true;
  cleanupConfirmButton.disabled = true;
  try {
    const result = await invoke("confirm_music_cleanup", { token });
    musicCleanupStatus.textContent = t("musicCleanupDone")
      .replace("{deleted}", result.deleted).replace("{failed}", result.failed).replace("{skipped}", result.skipped);
  } catch (error) {
    musicCleanupStatus.textContent = translatedError(error, t);
  } finally {
    cleanupPreviewButton.disabled = false;
    cleanupConfirmButton.disabled = false;
  }
});

refreshChannelsButton.addEventListener("click", async () => {
  refreshChannelsButton.disabled = true;
  setSaveState(saveStateElement, "idle", "");
  try {
    const channels = await invoke("refresh_channels");
    bootstrap.channels = channels;
    refreshChannelMenus(channels);
    setSaveState(saveStateElement, "saved", t("channelsRefreshed"));
  } catch (error) {
    setSaveState(saveStateElement, "error", String(error));
  } finally {
    refreshChannelsButton.disabled = false;
  }
});

for (const button of [keepMediaChannelButton, keepMessageChannelButton]) {
  button.addEventListener("click", async () => {
    const channelId = button.dataset.channelId;
    if (!channelId) return;
    keepMediaChannelButton.disabled = true;
    keepMessageChannelButton.disabled = true;
    setSaveState(saveStateElement, "saving");
    try {
      // Queued behind pending form saves so an older draft cannot undo the choice.
      await queueConfigSave(async () => applyBootstrap(await invoke("choose_relay_channel", { channelId })));
      setSaveState(saveStateElement, "saved", t("relayChannelChosen"));
    } catch (error) {
      setSaveState(saveStateElement, "error", String(error));
    } finally {
      keepMediaChannelButton.disabled = false;
      keepMessageChannelButton.disabled = false;
    }
  });
}

mediaForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await saveConfig(mediaSaveStateElement, mediaForm);
});

for (const input of [showMediaTextObsElement, showMediaTextWidgetElement]) {
  input.addEventListener("change", () => void saveMediaCaptionVisibility());
}

moderationForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await saveConfig(moderationSaveStateElement, moderationForm);
});

privacyConceptsElement.addEventListener("input", schedulePrivacyFilterSave);
window.addEventListener("relay-language-change", () => {
  if (!privacyConceptsRefusedElement.hidden) renderRefusedFilterWords(privacyConceptsElement.value);
});

initializeAutosave({
  forms: [botPresenceForm, routingForm, cleanupForm, systemForm, mediaForm, messagesForm, moderationForm, commandsForm],
  dirtyForms, formSaveState, setSaveState, t, skipTarget: privacyConceptsElement,
});
initializeStartWithWindows({ $, invoke, t, setSaveState });

commandsForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  const revision = formRevisions.get(commandsForm) || 0;
  const settings = Object.fromEntries(Object.entries(commandInputs).map(([name, input]) => [name, input.checked]));
  setSaveState(commandsSaveStateElement, "saving");
  try {
    await queueConfigSave(async () => {
      const config = await invoke("save_command_settings", { settings });
      bootstrap.config = config;
      finishFormSave(commandsForm, revision, commandsSaveStateElement);
      applyConfig(config);
    });
  } catch (error) {
    setSaveState(commandsSaveStateElement, "error", String(error));
  }
});

// Page modules: each owns its DOM and receives the shared panel helpers it needs.
const gameTrollUi = initializeGameTroll({
  $, $$, t, invoke, setSaveState, queueConfigSave, getBootstrap: () => bootstrap, onConfigChanged: updateOverview,
  visible: () => ["gameTroll", "live", "features"].includes(pageMetadata[currentPage]?.page || currentPage),
});
const screenUi = initializeScreenSettings({
  $, $$, t, invoke, getLocale: () => locale, getBootstrap: () => bootstrap,
  setSaveState, queueConfigSave, onConfigChanged: updateOverview,
});
const liveComfortUi = initializeLiveComfort({
  $, $$, t, formatTranslation, invoke, setSaveState, queueConfigSave, getBootstrap: () => bootstrap,
  onStatusChanged: () => { screenUi.render(); updateOverview(); },
});
for (const action of ["approve", "reject", "pause"]) {
  const button = $('#' + action + '-shortcut-capture');
  shortcutTargets[action] = {
    button, value: $('#' + action + '-shortcut-value'), configKey: action + "Shortcut", live: true,
    save: (shortcut) => invoke("set_live_shortcut", { action, shortcut }),
  };
  button.addEventListener("click", () => beginShortcutCapture(action));
  $('[data-clear-shortcut="' + action + '"]').addEventListener("click", () => {
    shortcutCaptureTarget = action;
    void saveCapturedShortcut("");
  });
}
const panicUi = initializePanic({
  $, t, invoke, notify,
  getShortcutLabel: () => formatShortcutLabel(bootstrap?.config?.panicShortcut || "control+alt+KeyP"),
});
const discordCheck = initializeDiscordCheck({
  $, t, formatTranslation, invoke, setSaveState, getBootstrap: () => bootstrap,
});
/** A preset, an AI proposal or Undo is an explicit choice: it replaces the
 * unsaved edits of the form, which a config reload would otherwise put back. */
function applyModerationChoice(config) {
  dirtyForms.delete(moderationForm);
  applyConfig(config);
}
const moderationUi = initializeModerationUi({
  $, $$, t, formatTranslation, invoke, setSaveState, readStorage,
  getBootstrap: () => bootstrap,
  getLocale: () => locale,
  applyConfig: applyModerationChoice,
  saveModeration: () => saveConfig(moderationSaveStateElement, moderationForm),
  onQueueChanged: () => renderModeration(),
  onImageTrace: entries => screenUi.setTrace(entries),
  onActionFailed: reportQueueError,
});
for (const [id, kind, max] of [
  ["moderation-trusted-roles", "role", 200], ["moderation-trusted-users", "member", 200],
  ["moderation-blocked-users", "member", 200], ["featured-roles", "role", 100],
  ["moderation-honeypot-exempt", "role", 200], ["privacy-exempt-role-ids", "role", 100],
  ["troll-roles", "role", 100], ["custom-command-users", "member", 100], ["custom-command-roles", "role", 100],
]) {
  const labelKey = $(`#${id}-label`).dataset.i18n;
  initializeIdPicker($(`#${id}`), { kind, max, t, formatTranslation, invoke, label: () => t(labelKey) });
}
const streamStyleUi = initializeStreamStyle({
  $, $$, t, formatTranslation, readStorage,
  getDesign: () => design, getTheme: () => theme,
  onChange: () => syncInterfacePreferences(),
});
const obsSetup = initializeObsSetup({
  $, t, formatTranslation, invoke, setSaveState, readStorage,
  onInstalled: () => void refreshRuntimeStatus(),
});

const settingsSearch = initializeSettingsSearch({
  $, $$, t, pageMetadata, showPage, getLocale: () => locale,
});
const helpUi = initializeHelpUi({ formatTranslation, loadAsks: () => invoke("ai_help_asks") });
accentPickerUi = initializeAccentPicker({ t });

const overviewUi = initializeOverview({
  $, $$, t, invoke, formatTranslation, setSaveState, setWidgetState,
  getBootstrap: () => bootstrap, getHistory: () => history,
  onSetupUpdate(nextRequiredStep) {
    setStatusPill(bootstrap.bot, nextRequiredStep);
    if (currentPage === "overview") pageTitleElement.textContent = homeHeading();
  },
});

const customCommandsUi = initializeCustomCommands({
  $, $$, t, invoke, formatTranslation, setSaveState,
  getBootstrap: () => bootstrap, applyConfig, applyBootstrap,
});

clearPendingMediaButton.addEventListener("click", async () => {
  clearPendingMediaButton.ariaBusy = "true";
  clearPendingMediaButton.disabled = true;
  try {
    if (!await confirmInline(clearPendingMediaButton.parentElement, t, "clearPendingConfirm", "clearPending", clearPendingMediaButton)) return;
    await invoke("clear_pending_media");
    bootstrap.pendingMedia = [];
  } catch (error) {
    reportQueueError(error);
  } finally {
    clearPendingMediaButton.ariaBusy = null;
    renderModeration();
  }
});

async function copyValue(button, value) {
  button.disabled = true;
  try {
    await navigator.clipboard.writeText(value);
    button.textContent = t("copied");
    button.dataset.state = "saved";
  } catch {
    button.textContent = t("copyFailed");
    button.dataset.state = "error";
  } finally {
    window.setTimeout(() => {
      button.textContent = t("copy");
      delete button.dataset.state;
      button.disabled = false;
    }, 1200);
  }
}

copyUrlButton.addEventListener("click", () => copyValue(copyUrlButton, overlayUrlElement.value));
copyAudioUrlButton.addEventListener("click", () => copyValue(copyAudioUrlButton, audioUrlElement.value));
openInviteButton.addEventListener("click", () => invoke("open_help_link", { link: inviteUrlElement.value }));

for (const button of $$("[data-go-to-page]")) {
  button.addEventListener("click", () => {
    const target = button.dataset.goToTarget && document.getElementById(button.dataset.goToTarget);
    showPage(routeForElement(target) || button.dataset.goToPage, { moveFocus: true, target });
  });
}

// The tray can ask the panel to open a specific page (for example Moderation).
window.__TAURI__.event?.listen("relay-open-page", ({ payload }) => {
  if (pageMetadata[payload]) showPage(payload, { moveFocus: true });
});

// Relay frees the closed panel's memory, but not while something typed here
// is unsaved: an invalid value, a draft, or a key or password not yet stored.
window.__TAURI__.event?.listen("relay-panel-release", () => {
  const unsaved = dirtyForms.size > 0 || gameTrollUi.dirty()
    || document.querySelector('[data-state="unsaved"]') !== null
    || [...document.querySelectorAll('input[type="password"]')].some((input) => input.value !== "");
  if (!unsaved) void invoke("release_main_window");
});

$("#setup-invite-button")?.addEventListener("click", () => {
  if (bootstrap?.inviteUrl) void invoke("open_help_link", { link: bootstrap.inviteUrl });
});

const copyReactionsUrlButton = $("#copy-reactions-url");
copyReactionsUrlButton.addEventListener("click", () => copyValue(copyReactionsUrlButton, $("#reactions-url").value));

for (const [target, button] of outputTestButtons) {
  button.addEventListener("click", async () => {
    if (button.disabled) return;
    button.disabled = true;
    try {
      await invoke("test_output", { target });
      button.textContent = t("outputTestSent");
      markSetupTested();
    } catch (error) {
      button.textContent = t("outputTestFailed");
      button.title = String(error);
    }
    window.setTimeout(() => {
      button.textContent = t("testOutput");
      renderOutputReadiness(bootstrap?.server);
    }, 1600);
  });
}

regenerateSecretButton.addEventListener("click", async () => {
  notify("saving", t("regenerating"));
  try {
    applyBootstrap(await invoke("regenerate_secret"), true);
    notify("saved", t("secretRegenerated"));
  } catch (error) {
    notify("error", String(error));
  }
});

/** Last error line of relay.log, on the Help page. */
function setLastLoggedError(line) {
  const element = $("#last-logged-error");
  element.textContent = line ? `${t("lastLoggedError")} ${sanitizeDiagnosticText(line)}` : "";
  element.hidden = !line;
}

$("#open-log-folder").addEventListener("click", () => {
  invoke("open_log_folder").catch((error) => notify("error", translatedError(error, t)));
});

$("#copy-diagnostic").addEventListener("click", async (event) => {
  const button = event.currentTarget;
  const state = $("#diagnostic-state");
  button.disabled = true;
  try {
    const status = await invoke("get_runtime_status").catch(() => null);
    const report = buildDiagnosticReport({
      version: currentAppVersion,
      bootstrap: { ...bootstrap, ...(status || {}), history },
      interfaceState: { locale, design, theme, fontScale },
      setup: bootstrap ? setupStatus() : {},
      recentErrors,
    });
    await navigator.clipboard.writeText(report);
    setSaveState(state, "saved", t("diagnosticCopied"));
  } catch {
    setSaveState(state, "error", t("copyFailed"));
  } finally {
    button.disabled = false;
  }
});

// The AI only sees the report Relay builds (states, counters, rule codes), shown back below the answer.
$("#ai-help-ask").addEventListener("click", async (event) => {
  const button = event.currentTarget;
  const list = $("#ai-help-answer");
  const report = $("#ai-help-report");
  const question = $("#ai-help-question").value;
  const show = (lines) => {
    list.replaceChildren(...lines.map((line) => {
      const item = document.createElement("li");
      item.textContent = line;
      return item;
    }));
    list.hidden = !lines.length;
  };
  report.hidden = true;
  if (!question.trim()) {
    show([t("aiHelpEmpty")]);
    return;
  }
  // One question every few minutes and a daily cap keep the AI bill predictable.
  if (!helpUi.canAsk()) return;
  button.disabled = true;
  show([`${t("aiHelpLabel")} · ${t("aiAdvicePending")}`]);
  try {
    const answer = await invoke("ai_troubleshoot", { question });
    show(describeTroubleshootAnswer(answer, t));
    if (answer?.state === "done") {
      $("#ai-help-report-text").textContent = (answer.report || []).join("\n");
      report.hidden = false;
    }
  } catch (error) {
    show([translatedError(error, t)]);
  } finally {
    await helpUi.refresh();
  }
});

toggleWidgetButton.addEventListener("click", async () => {
  try {
    setWidgetState(await invoke("toggle_widget"));
  } catch (error) {
    notify("error", String(error));
  }
});

lockWidgetButton.addEventListener("click", async () => {
  try {
    setWidgetState(await invoke("set_widget_locked", { locked: !bootstrap.widget.locked }));
  } catch (error) {
    notify("error", String(error));
  }
});

notificationWidgetEnabledElement.addEventListener("change", async () => {
  try {
    setNotificationWidgetState(await invoke("set_notification_widget_visible", {
      visible: notificationWidgetEnabledElement.checked,
    }));
  } catch (error) {
    notificationWidgetEnabledElement.checked = !notificationWidgetEnabledElement.checked;
    notify("error", String(error));
  }
});

lockNotificationWidgetButton.addEventListener("click", async () => {
  try {
    setNotificationWidgetState(await invoke("set_notification_widget_locked", {
      locked: !bootstrap.notificationWidget.locked,
    }));
  } catch (error) {
    notify("error", String(error));
  }
});

notificationSoundEnabledElement.addEventListener("change", async () => {
  try {
    const config = await invoke("set_notification_sound_enabled", {
      enabled: notificationSoundEnabledElement.checked,
    });
    bootstrap.config = config;
    applyNotificationSoundConfig(config);
  } catch (error) {
    notificationSoundEnabledElement.checked = !notificationSoundEnabledElement.checked;
    notificationSoundStateElement.textContent = translatedError(error, t);
  }
});

notificationSoundObsElement.addEventListener("change", async () => {
  try {
    const config = await invoke("set_notification_sound_obs_enabled", {
      enabled: notificationSoundObsElement.checked,
    });
    bootstrap.config = config;
    applyNotificationSoundConfig(config);
  } catch (error) {
    notificationSoundObsElement.checked = !notificationSoundObsElement.checked;
    notificationSoundStateElement.textContent = translatedError(error, t);
  }
});

/** Says what the voice check still needs: FFmpeg with Whisper, then the model. */
function renderVoiceScanStatus() {
  const status = voiceScanEnabledElement.checked ? voiceScanStatus : undefined;
  downloadVoiceModelButton.hidden = !status || status.modelReady;
  voiceScanStateElement.textContent = !status ? ""
    : !status.ffmpegReady ? t("voiceScanNoFfmpeg")
      : !status.modelReady ? t("voiceScanNoModel")
        : t("voiceScanReady");
}

async function refreshVoiceScanStatus() {
  try {
    voiceScanStatus = await invoke("voice_scan_status");
  } catch {
    voiceScanStatus = undefined;
  }
  renderVoiceScanStatus();
}

voiceScanEnabledElement.addEventListener("change", () => void refreshVoiceScanStatus());
window.addEventListener("relay-language-change", renderVoiceScanStatus);
downloadVoiceModelButton.addEventListener("click", async () => {
  downloadVoiceModelButton.disabled = true;
  voiceScanStateElement.textContent = t("voiceModelDownloading");
  try {
    voiceScanStatus = await invoke("download_voice_model");
    renderVoiceScanStatus();
  } catch (error) {
    voiceScanStateElement.textContent = translatedError(error, t);
  } finally {
    downloadVoiceModelButton.disabled = false;
  }
});
void refreshVoiceScanStatus();

notificationSoundChoiceElement.addEventListener("change", async () => {
  try {
    const config = await invoke("set_notification_sound", { sound: notificationSoundChoiceElement.value });
    bootstrap.config = config;
    applyNotificationSoundConfig(config);
  } catch (error) {
    applyNotificationSoundConfig(bootstrap.config);
    notificationSoundStateElement.textContent = translatedError(error, t);
  }
});

let notificationSoundPreview;
previewNotificationSoundButton.addEventListener("click", async () => {
  previewNotificationSoundButton.disabled = true;
  try {
    const bytes = await invoke("preview_notification_sound");
    notificationSoundPreview ??= new AudioContext();
    await notificationSoundPreview.resume();
    const source = notificationSoundPreview.createBufferSource();
    source.buffer = await notificationSoundPreview.decodeAudioData(new Uint8Array(bytes).buffer);
    const gain = notificationSoundPreview.createGain();
    const volume = Number(bootstrap?.config?.mediaVolume ?? 50);
    gain.gain.value = Math.min(1, Math.max(0, (Number.isFinite(volume) ? volume : 50) / 100));
    source.connect(gain).connect(notificationSoundPreview.destination);
    source.start();
  } catch (error) {
    notificationSoundStateElement.textContent = translatedError(error, t);
  } finally {
    previewNotificationSoundButton.disabled = false;
  }
});

pickNotificationSoundButton.addEventListener("click", async () => {
  pickNotificationSoundButton.disabled = true;
  try {
    const config = await invoke("pick_notification_sound");
    if (config) {
      bootstrap.config = config;
      applyNotificationSoundConfig(config);
    }
  } catch (error) {
    notificationSoundStateElement.textContent = translatedError(error, t);
  } finally {
    pickNotificationSoundButton.disabled = false;
  }
});

clearNotificationSoundButton.addEventListener("click", async () => {
  try {
    const config = await invoke("clear_notification_sound");
    bootstrap.config = config;
    applyNotificationSoundConfig(config);
  } catch (error) {
    notificationSoundStateElement.textContent = translatedError(error, t);
  }
});

skipMediaButton.addEventListener("click", async () => {
  try {
    await invoke("skip_media");
    setSaveState(mediaSaveStateElement, "saved", t("skipped"));
  } catch (error) {
    setSaveState(mediaSaveStateElement, "error", String(error));
  }
});

skipShortcutCaptureButton.addEventListener("click", () => beginShortcutCapture("skip"));
panicShortcutCaptureButton.addEventListener("click", () => beginShortcutCapture("panic"));
for (const { button } of Object.values(shortcutTargets)) {
  button.addEventListener("blur", () => {
    if (shortcutCaptureActive) cancelShortcutCapture();
  });
}
window.addEventListener("pointerdown", (event) => {
  if (shortcutCaptureActive && !shortcutTargets[shortcutCaptureTarget].button.contains(event.target)) cancelShortcutCapture();
}, true);
// No browser menu (Back, Refresh, Print…) on right click; text fields keep Copy and Paste.
window.addEventListener("contextmenu", (event) => {
  if (!event.target?.closest?.("input, textarea, [contenteditable='true']")) event.preventDefault();
});
window.addEventListener("keydown", (event) => {
  if (!shortcutCaptureActive) return;
  if (event.key === "Tab") {
    cancelShortcutCapture();
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  if (event.key === "Escape") {
    cancelShortcutCapture();
    setSaveState(mediaSaveStateElement, "saved", t("shortcutCanceled"));
    return;
  }
  const token = shortcutTokenFromEvent(event);
  if (!token) return;
  const modifiers = [];
  if (event.ctrlKey) modifiers.push("control");
  if (event.altKey) modifiers.push("alt");
  if (event.shiftKey) modifiers.push("shift");
  if (event.metaKey) modifiers.push("super");
  if (!modifiers.length && !/^F\d+$/.test(token)) {
    setSaveState(mediaSaveStateElement, "error", t("shortcutInvalid"));
    return;
  }
  void saveCapturedShortcut([...modifiers, token].join("+"));
});

previousAudioButton.addEventListener("click", () => controlCurrentAudio("previous"));
toggleAudioButton.addEventListener("click", () => controlCurrentAudio(
  currentAudioPlayback?.status === "paused" ? "resume" : "pause",
));
skipAudioButton.addEventListener("click", () => controlCurrentAudio("skip"));

clearOverlayButton.addEventListener("click", async () => {
  try {
    await invoke("clear_overlay");
  } catch (error) {
    notify("error", String(error));
  }
});

window.addEventListener("beforeunload", () => {
  isUnloading = true;
  window.clearTimeout(reconnectTimer);
  window.clearInterval(statusTimer);
  const pendingGeometry = [...outputGeometryTimers.keys()];
  for (const target of pendingGeometry) {
    window.clearTimeout(outputGeometryTimers.get(target));
    outputGeometryTimers.delete(target);
    void persistOutputGeometry(target);
  }
  socket?.close();
  releaseNowPlayingArtwork();
});

function updateSampleTestButton() {
  const sample = document.querySelector("#preview-sample").value;
  const target = ["portrait", "landscape", "gif", "video"].includes(sample) ? "visual" : sample;
  const output = bootstrap?.server?.outputs?.[target] || {};
  const connected = Number(output.obsClients || 0) + Number(output.widgetClients || 0) > 0;
  const button = document.querySelector("#send-preview-sample");
  button.disabled = !connected;
  button.title = connected ? "" : t("outputTestNeedsLiveOutput");
}

function updateSamplePreview() {
  if (!bootstrap) return;
  const sample = document.querySelector("#preview-sample").value;
  const path = sample === "sticker" ? "/stickers" : sample === "notification" ? "/notifications" : "/medias";
  const previewUrl = new URL("http://127.0.0.1:" + bootstrap.config.port + path);
  previewUrl.searchParams.set("preview", "1");
  previewUrl.searchParams.set("sample", sample);
  if (previewElement.src !== previewUrl.href) previewElement.src = previewUrl.href;
}
$('[data-page="overlay"]').addEventListener("toggle", syncOutputPreviews, true);
document.querySelector("#preview-sample").addEventListener("change", () => {
  updateSampleTestButton();
  updateSamplePreview();
});
document.querySelector("#send-preview-sample").addEventListener("click", async (event) => {
  const button = event.currentTarget; button.disabled = true;
  const state = document.querySelector("#preview-sample-state");
  try { await invoke("preview_output_sample", { sample: document.querySelector("#preview-sample").value }); state.textContent = t("outputTestSent"); markSetupTested(); }
  catch (error) { state.textContent = translatedError(error, t); }
  finally { updateSampleTestButton(); }
});
document.querySelector("#history-search").addEventListener("input", renderHistory);
document.querySelector("#history-kind").addEventListener("change", renderHistory);
initializeOutputGeometryControls();
applyLanguage();
applyTheme();
applyDesign();
applySidebarLayout();
applyPersonalization();
// Read before the first page is shown: showing it stores it as the last page.
const lastPage = readStorage("relay-last-page");
showPage(currentPage);

try {
  invoke("get_app_version").then(setAppVersion).catch(() => {});
  invoke("get_changelog_markdown").then((markdown) => {
    bundledChangelogMarkdown = String(markdown || "");
    renderChangelog();
  }).catch(() => renderChangelog());
  applyBootstrap(await invoke("get_bootstrap", { obsPort: parseObsPort(readStorage("relay-obs-port")) || 0 }));
  const setup = setupStatus();
  const setupComplete = ["bot", "channel"].every((step) => setup[step]);
  // A panel rebuilt after a close opens the page a tray shortcut asked for,
  // or returns to its last page even while the setup is unfinished.
  const trayPage = window.__RELAY_OPEN_PAGE__;
  const restored = initialRoute(trayPage, lastPage, setupComplete || window.__RELAY_PANEL_REBUILT__);
  if (restored !== currentPage) showPage(restored, { moveFocus: Boolean(trayPage) });
  moduleControls = initializeModules({ invoke, t, getBootstrap: () => bootstrap });
  connectPanelSocket();
  document.addEventListener("visibilitychange", () => {
    syncOutputPreviews();
    if (!document.hidden) void refreshRuntimeStatus();
  });
  statusTimer = window.setInterval(refreshRuntimeStatus, 1500);
} catch (error) {
  setSaveState(saveStateElement, "error", String(error));
  setSaveState(credentialStateElement, "error", String(error));
}
