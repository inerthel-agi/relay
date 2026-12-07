const assert = require("node:assert/strict");
const fs = require("node:fs");
const test = require("node:test");
const vm = require("node:vm");

const source = require("./test-source.cjs").panelSource();
const html = fs.readFileSync(__dirname + "/../gui/panel.html", "utf8");
const helpers = source.slice(source.indexOf("function formSaveState"), source.indexOf("function setCredentials"));
const saveSource = source.slice(source.indexOf("function readConfigDraft"), source.indexOf("async function saveMediaCaptionVisibility"));
const commandSource = source.slice(source.indexOf('commandsForm.addEventListener("submit"'), source.indexOf("\n// Page modules"));

function fixture() {
  const elements = new Map();
  const forms = new Map();
  const element = (id) => {
    if (!elements.has(id)) elements.set(id, { id, value: "", checked: false, type: "text", dataset: {}, textContent: "" });
    return elements.get(id);
  };
  let form;
  for (const match of html.matchAll(/<form\b[^>]*>|<\/form>|<(?:input|select|textarea)\b[^>]*>/g)) {
    const tag = match[0];
    const id = tag.match(/id="([^"]+)"/)?.[1];
    if (tag.startsWith("</form")) form = undefined;
    else if (tag.startsWith("<form")) {
      form = { id, controls: [], handlers: {}, dispatched: [], addEventListener(event, fn) { this.handlers[event] = fn; }, dispatchEvent(event) { this.dispatched.push(event.type); }, querySelectorAll() { return this.controls; } };
      forms.set(id, form);
    } else if (id) {
      const input = element(id);
      input.type = tag.match(/type="([^"]+)"/)?.[1] || "text";
      input.value = tag.match(/value="([^"]*)"/)?.[1] || "";
      // Like the browser, a form="…" attribute attaches a control placed elsewhere in the page.
      const owner = tag.match(/\bform="([^"]+)"/)?.[1];
      input.form = owner ? forms.get(owner) : form;
      input.form?.controls.push(input);
    }
  }
  const context = {
    document: { getElementById: element },
    dirtyForms: new Set(), formRevisions: new WeakMap(),
    t: (key) => key, language: "en", translatedError: (error) => String(error),
    filterWordsToConcepts: (value) => value ? [{ canonical: value, aliases: [], regexes: [] }] : [],
    filterConceptsToLines: (value) => (value || []).map((item) => item.canonical).join(", "),
    filterRoleIds: (value) => value ? value.split(",") : [],
    filterRoleIdsToInput: (value) => (value || []).join(","),
    privacyListFromInput: (value) => value ? value.split("\n") : [],
    privacyListToInput: (value) => (value || []).join("\n"),
    populateChannels: (input, channels, selected) => { input.value = selected || ""; },
    Event: class { constructor(type) { this.type = type; } },
    renderAccessMenu(root, options) { root.menu = options; },
    renderVoiceScanStatus() {},
    applyNotificationSoundConfig() {}, updateBotActivityAvailability() {},
    customCommandsUi: undefined, liveComfortUi: undefined, screenUi: undefined, gameTrollUi: undefined, updateLiveShortcutDisplay() {},
    applyOutputGeometryConfig() {}, updateSkipShortcutDisplay() {}, updatePanicShortcutDisplay() {}, updateYoutubeQuotaHelp() {}, moderationUi: { applyAdvancedEdits: (concepts) => concepts, readDraft: (settings) => settings, readAiDraft: (settings) => settings, fillForm() {}, pendingTextCount: () => 0, decorateQueueItem() {}, renderTexts() {} }, obsSetup: undefined,
  };
  for (const match of source.matchAll(/const (\w+) = \$\("#([^"]+)"\);/g)) {
    context[match[1]] = forms.get(match[2]) || element(match[2]);
  }
  context.privacyCategoryElements = [{ form: forms.get("moderation-form"), checked: true, value: "contact" }];
  context.commandInputs = Object.fromEntries(["channel", "url", "show", "status", "test", "regenerate", "clear", "nuke", "lock", "changelog"].map((name) => [name, element("command-" + name)]));
  const config = {
    watchedChannelId: "media", formerMessageChannelId: "", musicChannelId: "", honeypotChannelId: "",
    mediaCleanupEnabled: false, formerMessageCleanupEnabled: false, musicCleanupEnabled: false,
    mediaWelcomeMessageId: "323456789012345678", formerMessageWelcomeMessageId: "", musicWelcomeMessageId: "",
    moderationEnabled: false, privacyScanEnabled: false, voiceScanEnabled: false, showMediaTextObs: false,
    showMediaTextWidget: false, widgetSoundEnabled: false,
    port: 4590, displayDurationMs: 8000, gifDurationMs: 8000, stickerDurationMs: 8000,
    notificationDurationMs: 8000, mediaVolume: 50, notificationCharacterLimit: 0, notificationQueueLimit: 50,
    notificationsObsEnabled: false, showAuthor: true,
    botOnlineStatus: "online", botActivityType: "custom", botActivityText: "",
    privacyConcepts: [], privacyFilterExemptRoleIds: [], privacyAllowlist: [], privacyCustomPatterns: [],
    privacyProtectionLevel: "balanced", privacyEnabledCategories: ["contact"], privacyBlockThreshold: "high",
    privacyReviewIntermediate: true, privacyAutoDeleteBlockedMessages: true, privacySimilarityBoost: 4,
    moderationAllowImages: true, moderationAllowVideos: true, moderationAllowAudio: true,
    honeypotAction: "kick", customCommands: [],
  };
  let persisted = structuredClone(config);
  const calls = [];
  context.bootstrap = { config: structuredClone(config), channels: [] };
  context.invoke = async (command, args) => {
    calls.push({ command, args });
    if (command === "get_bootstrap") return { config: structuredClone(persisted), channels: [] };
    if (command === "apply_config") {
      persisted = structuredClone(args.config);
      return { config: structuredClone(persisted), channels: [] };
    }
    if (command === "save_command_settings") return structuredClone(persisted);
    throw Error(command);
  };
  vm.createContext(context);
  vm.runInContext(helpers + saveSource + commandSource + '\nfunction applyBootstrap(next) { bootstrap = next; applyConfig(next.config); }', context);
  context.applyConfig(config);
  function edit(id, value) {
    const input = element(id);
    if (typeof value === "boolean") input.checked = value;
    else input.value = value;
    context.dirtyForms.add(input.form);
    context.formRevisions.set(input.form, (context.formRevisions.get(input.form) || 0) + 1);
  }
  return { context, forms, element, edit, calls };
}

test("saving commands preserves a media draft and its dirty state", async () => {
  const f = fixture();
  f.edit("duration", "17");
  await f.forms.get("commands-form").handlers.submit({ preventDefault() {} });
  assert.equal(f.element("duration").value, "17");
  assert.equal(f.context.dirtyForms.has(f.forms.get("media-form")), true);
});

test("saving Protection cleanup excludes unrelated channel, media and privacy drafts", async () => {
  const f = fixture();
  f.edit("duration", "17");
  f.edit("channel", "unsaved-channel");
  f.edit("media-cleanup-enabled", true);
  f.context.filterWordsToConcepts = () => { throw Error("unfinished filter"); };
  assert.equal(await f.context.saveConfig(f.element("cleanup-save-state"), f.forms.get("cleanup-form")), true);
  const saved = f.calls.find((call) => call.command === "apply_config").args.config;
  assert.equal(saved.displayDurationMs, 8000);
  assert.equal(saved.watchedChannelId, "media");
  assert.equal(f.element("channel").value, "unsaved-channel");
  assert.equal(saved.mediaCleanupEnabled, true);
  assert.equal(f.element("duration").value, "17");
});

test("saving messages excludes media and channel drafts", async () => {
  const f = fixture();
  f.edit("duration", "17");
  f.edit("channel", "messages");
  f.edit("notification-duration", "12");
  f.edit("notification-character-limit", "180");
  f.edit("notification-queue-limit", "5");
  f.edit("notifications-obs", true);

  assert.equal(
    await f.context.saveConfig(f.element("messages-save-state"), f.forms.get("messages-form")),
    true,
  );
  const saved = f.calls.find((call) => call.command === "apply_config").args.config;
  assert.equal(saved.watchedChannelId, "media");
  assert.equal(saved.notificationDurationMs, 12000);
  assert.equal(saved.notificationCharacterLimit, 180);
  assert.equal(saved.notificationQueueLimit, 5);
  assert.equal("messageNotificationsEnabled" in saved, false);
  assert.equal(saved.notificationsObsEnabled, true);
  assert.equal(saved.displayDurationMs, 8000);
  assert.equal(f.element("channel").value, "messages");
  assert.equal(f.context.dirtyForms.has(f.forms.get("media-form")), true);
});

test("the Discord channels form saves every channel together", async () => {
  const f = fixture();
  f.edit("channel", "media-2");
  f.edit("media-cleanup-enabled", true);
  f.edit("music-welcome-message", "welcome");
  f.edit("music-channel", "music");
  f.edit("music-cleanup-enabled", true);
  f.edit("honeypot-channel", "trap");
  f.edit("honeypot-action", "ban");
  f.edit("duration", "17");

  assert.equal(await f.context.saveConfig(f.element("save-state"), f.forms.get("routing-form")), true);
  const saved = f.calls.find((call) => call.command === "apply_config").args.config;
  assert.equal(saved.watchedChannelId, "media-2");
  assert.equal(saved.mediaCleanupEnabled, false);
  assert.equal(f.element("media-cleanup-enabled").checked, true);
  assert.equal(f.context.dirtyForms.has(f.forms.get("cleanup-form")), true);
  assert.equal(saved.musicWelcomeMessageId, "welcome");
  assert.equal("mediaWelcomeMessageId" in saved, false);
  // The former message channel is never edited by the panel forms.
  assert.equal(saved.formerMessageChannelId, "");
  assert.equal(saved.musicChannelId, "music");
  assert.equal(saved.musicCleanupEnabled, true);
  assert.equal(saved.honeypotChannelId, "trap");
  assert.equal(saved.honeypotAction, "ban");
  assert.equal(saved.displayDurationMs, 8000);
});

test("extra Relay channels save with the channels form, removals included", async () => {
  const f = fixture();
  const routing = f.forms.get("routing-form");
  f.context.bootstrap.channels = [{ id: "123456789012345678", name: "general", guildName: "Second server" }];
  f.context.applyConfig({ ...f.context.bootstrap.config, extraRelayChannelIds: ["123456789012345678"] });
  const menu = () => f.element("extra-relay-channels").menu;
  assert.deepEqual([...menu().selectedIds], ["123456789012345678"]);
  assert.equal(menu().max, 10);
  // Choices keep their server, used to group them.
  assert.equal(menu().choices[0].guildId, "Second server");

  // Re-emitting the same list (a row added but not chosen yet) saves nothing.
  menu().onChange(["123456789012345678"]);
  assert.deepEqual(routing.dispatched, []);
  // Removing a row fires no form event of its own: the menu fires them.
  menu().onChange([]);
  assert.deepEqual(routing.dispatched, ["input", "change"]);
  assert.equal(await f.context.saveConfig(f.element("save-state"), routing), true);
  const saved = f.calls.find((call) => call.command === "apply_config").args.config;
  assert.deepEqual([...saved.extraRelayChannelIds], []);
});

test("extra music and trap channels save with the channels form", async () => {
  const f = fixture();
  f.context.applyConfig({ ...f.context.bootstrap.config, extraHoneypotChannelIds: ["223456789012345678"] });
  assert.deepEqual([...f.element("extra-honeypot-channels").menu.selectedIds], ["223456789012345678"]);
  assert.equal(f.element("extra-music-channels").menu.heading, "extraMusicChannels");
  f.element("extra-music-channels").menu.onChange(["123456789012345678"]);
  assert.equal(await f.context.saveConfig(f.element("save-state"), f.forms.get("routing-form")), true);
  const saved = f.calls.find((call) => call.command === "apply_config").args.config;
  assert.deepEqual([...saved.extraMusicChannelIds], ["123456789012345678"]);
  assert.deepEqual([...saved.extraHoneypotChannelIds], ["223456789012345678"]);
});

test("extra Relay channels list the servers that arrive after the panel opened", () => {
  const f = fixture();
  // The bot was still connecting: the menu was drawn without any channel.
  assert.equal(f.element("extra-relay-channels").menu.choices.length, 0);
  f.context.bootstrap.channels = [{ id: "123456789012345678", name: "general", guildName: "Zone" }];
  f.context.refreshChannelMenus(f.context.bootstrap.channels);
  assert.deepEqual(f.element("extra-relay-channels").menu.choices.map((choice) => choice.id), ["123456789012345678"]);
});

test("two former channels lock the Relay channel until the user chooses one", async () => {
  const f = fixture();
  f.context.bootstrap.channels = [{ id: "messages", name: "chat", guildName: "Server" }];
  f.context.applyConfig({ ...f.context.bootstrap.config, watchedChannelId: "media", formerMessageChannelId: "messages" });
  assert.equal(f.element("relay-channel-choice").hidden, false);
  assert.equal(f.element("channel").disabled, true);
  assert.equal(f.element("relay-channel-keep-media").dataset.channelId, "media");
  assert.equal(f.element("relay-channel-keep-media").textContent, "relayChannelKeepMedia");
  assert.equal(f.element("relay-channel-keep-messages").dataset.channelId, "messages");

  // Other routing settings still save, without touching either channel.
  f.edit("channel", "other");
  f.edit("music-channel", "music");
  assert.equal(await f.context.saveConfig(f.element("save-state"), f.forms.get("routing-form")), true);
  const saved = f.calls.find((call) => call.command === "apply_config").args.config;
  assert.equal(saved.watchedChannelId, "media");
  assert.equal(saved.musicChannelId, "music");

  f.context.applyConfig({ ...f.context.bootstrap.config, watchedChannelId: "messages", formerMessageChannelId: "" });
  assert.equal(f.element("relay-channel-choice").hidden, true);
  assert.equal(f.element("channel").disabled, false);
});

test("automatic filters never save a cleanup or moderation draft", async () => {
  const f = fixture();
  f.edit("media-cleanup-enabled", true);
  f.edit("privacy-scan-enabled", true);
  f.edit("privacy-concepts", "example");
  await f.context.saveConfig(f.element("moderation-save-state"), f.forms.get("moderation-form"), true);
  const saved = f.calls.find((call) => call.command === "apply_config").args.config;
  assert.equal(saved.mediaCleanupEnabled, false);
  assert.equal(saved.privacyScanEnabled, false);
  assert.equal(saved.privacyConcepts[0].canonical, "example");
  assert.equal(f.element("privacy-scan-enabled").checked, true);
  assert.equal(f.element("moderation-save-state").dataset.state, "unsaved");
});

test("typing while a save is pending retains the newer value", async () => {
  const f = fixture();
  f.edit("duration", "17");
  let release;
  const original = f.context.invoke;
  f.context.invoke = async (command, args) => {
    if (command === "apply_config") await new Promise((resolve) => { release = resolve; });
    return original(command, args);
  };
  const pending = f.context.saveConfig(f.element("media-save-state"), f.forms.get("media-form"));
  while (!release) await new Promise(setImmediate);
  f.edit("duration", "23");
  release();
  await pending;
  assert.equal(f.element("duration").value, "23");
  assert.equal(f.element("media-save-state").dataset.state, "unsaved");
});

test("queued form saves merge the latest persisted values", async () => {
  const f = fixture();
  f.edit("duration", "17");
  f.edit("port", "4591");
  await Promise.all([
    f.context.saveConfig(f.element("media-save-state"), f.forms.get("media-form")),
    f.context.saveConfig(f.element("system-save-state"), f.forms.get("system-form")),
  ]);
  const writes = f.calls.filter((call) => call.command === "apply_config");
  assert.equal(writes[1].args.config.displayDurationMs, 17000);
  assert.equal(writes[1].args.config.port, 4591);
});

test("failed saves retain drafts and do not poison subsequent saves", async () => {
  const f = fixture();
  f.edit("duration", "17");
  const original = f.context.invoke;
  f.context.invoke = async () => { throw Error("unavailable"); };
  assert.equal(await f.context.saveConfig(f.element("media-save-state"), f.forms.get("media-form")), false);
  assert.equal(f.element("media-save-state").dataset.state, "error");
  assert.equal(f.element("duration").value, "17");
  assert.equal(f.context.dirtyForms.has(f.forms.get("media-form")), true);
  f.context.invoke = original;
  assert.equal(await f.context.saveConfig(f.element("media-save-state"), f.forms.get("media-form")), true);
  assert.equal(f.context.dirtyForms.has(f.forms.get("media-form")), false);
});

test("draft snapshots exclude credentials", () => {
  const f = fixture();
  f.element("youtube-api-key").value = "test-only-value";
  assert.equal(f.context.captureFormDraft(f.forms.get("music-form")).some(({ element }) => element.type === "password"), false);
});

test("a filter-only save clears the dirty state when no other setting changed", async () => {
  const f = fixture();
  f.edit("privacy-concepts", "example");
  await f.context.saveConfig(f.element("moderation-save-state"), f.forms.get("moderation-form"), true);
  assert.equal(f.context.dirtyForms.has(f.forms.get("moderation-form")), false);
  assert.equal(f.element("moderation-save-state").dataset.state, "saved");
});

test("live configuration updates refresh clean forms without replacing drafts", () => {
  const f = fixture();
  f.edit("duration", "17");
  f.context.applyConfig({ ...f.context.bootstrap.config, port: 4591, displayDurationMs: 9000 });
  assert.equal(f.element("port").value, "4591");
  assert.equal(f.element("duration").value, "17");
});

test("clipboard rejection is reported and the copy action becomes available again", async () => {
  let reset;
  const button = { textContent: "Copy", dataset: {}, disabled: false };
  const context = vm.createContext({
    navigator: { clipboard: { writeText: async () => { throw Error("denied"); } } },
    window: { setTimeout: (fn) => { reset = fn; } }, t: (key) => key,
  });
  const copySource = source.slice(source.indexOf("async function copyValue"), source.indexOf('copyUrlButton.addEventListener'));
  vm.runInContext(copySource, context);
  await context.copyValue(button, "demo");
  assert.equal(button.dataset.state, "error");
  assert.equal(button.textContent, "copyFailed");
  reset();
  assert.equal(button.disabled, false);
  assert.equal(button.textContent, "copy");
});

test("credential status refreshes do not erase unsubmitted input", () => {
  const token = { value: "test-only-draft" };
  const key = { value: "test-only-draft" };
  const client = { value: "draft-client" };
  const context = vm.createContext({
    tokenElement: token, youtubeApiKeyElement: key, clientIdElement: client,
    credentialStateElement: {}, setSaveState() {}, updateYoutubeKeyStatus() {}, t: (value) => value,
    moderationUi: { applyAdvancedEdits: (concepts) => concepts, readDraft: (settings) => settings, readAiDraft: (settings) => settings, fillForm() {}, pendingTextCount: () => 0, decorateQueueItem() {}, renderTexts() {} }, obsSetup: undefined, $: () => ({}),
  });
  vm.runInContext(source.slice(source.indexOf("function setCredentials"), source.indexOf("function updateYoutubeKeyStatus")), context);
  context.setCredentials({ configured: true, source: "Windows", clientId: "saved-client" });
  assert.equal(token.value, "test-only-draft");
  assert.equal(key.value, "test-only-draft");
  assert.equal(client.value, "draft-client");
});

test("the near-match weight is saved with the moderation settings and kept between 1 and 100", async () => {
  const f = fixture();
  assert.equal(f.element("privacy-similarity-boost").value, "4");
  f.edit("privacy-similarity-boost", "12");
  await f.context.saveConfig(f.element("moderation-save-state"), f.forms.get("moderation-form"));
  const saved = () => f.calls.filter(({ command }) => command === "apply_config").at(-1).args.config;
  assert.equal(saved().privacySimilarityBoost, 12);
  f.edit("privacy-similarity-boost", "500");
  await f.context.saveConfig(f.element("moderation-save-state"), f.forms.get("moderation-form"));
  assert.equal(saved().privacySimilarityBoost, 100);
});

test("a moderation alias edited during a save survives the rebuilt list", async () => {
  const f = fixture();
  const form = f.forms.get("moderation-form");
  const fixed = [...form.controls];
  const { document } = f.context;
  const getStatic = document.getElementById;
  document.createElement = (tag) => ({
    tag, dataset: {}, setAttribute() {}, append(...children) { this.children = children; },
  });
  const list = {
    replaceChildren(...rows) {
      form.controls = [...fixed, ...rows.flatMap((row) => row.children.filter((child) => child.tag === "textarea"))];
    },
  };
  document.getElementById = (id) => form.controls.find((control) => control.id === id) || getStatic(id);
  const moderation = fs.readFileSync(__dirname + "/../gui/moderation-ui.mjs", "utf8");
  f.context.advancedList = list;
  vm.runInContext(moderation.slice(moderation.indexOf("  function renderAdvanced"), moderation.indexOf("  function advancedEdits")), f.context);
  const concept = { canonical: "example", aliases: ["saved"], regexes: [] };
  f.context.moderationUi.fillForm = () => f.context.renderAdvanced([concept]);
  f.context.moderationUi.fillForm();
  const alias = () => form.controls.find((control) => control.dataset.advanced === "aliases");
  let release;
  const invoke = f.context.invoke;
  f.context.invoke = async (command, args) => {
    if (command === "apply_config") await new Promise((resolve) => { release = resolve; });
    return invoke(command, args);
  };
  const pending = f.context.saveConfig(f.element("media-save-state"), f.forms.get("media-form"));
  while (!release) await new Promise(setImmediate);
  const original = alias();
  original.value = "new draft";
  f.context.dirtyForms.add(form);
  release();
  assert.equal(await pending, true);
  assert.notEqual(alias(), original);
  assert.equal(alias().value, "new draft");
});

test("the quota hint counts the same daily searches as the bot", () => {
  const help = { textContent: "" };
  const quota = { value: "" };
  const context = vm.createContext({
    youtubeDailyQuotaElement: quota, youtubeDailyQuotaHelpElement: help,
    formatTranslation: (key, values) => `${key}:${values.searches}`,
  });
  vm.runInContext(source.slice(source.indexOf("function updateYoutubeQuotaHelp"), source.indexOf('youtubeDailyQuotaElement.addEventListener("input"')), context);
  // Same figures as `the_daily_search_budget_follows_the_project_quota` in music/tests.rs.
  for (const [value, searches] of [["10000", 89], ["1000", 8], ["50000", 445], ["", 89]]) {
    quota.value = value;
    context.updateYoutubeQuotaHelp();
    assert.equal(help.textContent, `youtubeDailyQuotaHelp:${searches}`);
  }
});

test("a preset replaces the unsaved moderation edits and a reload keeps unsaved extra channels", () => {
  const channels = source.slice(source.indexOf("const extraChannelIds = {};"), source.indexOf("/** Refills every channel menu"));
  const choice = source.slice(source.indexOf("function applyModerationChoice"), source.indexOf("const moderationUi = initializeModerationUi"));
  assert.match(source, /applyConfig: applyModerationChoice,/);
  assert.match(source, /\n  applyExtraChannels\(config\);/);
  const routingForm = { dispatchEvent() {} }, moderationForm = {};
  const menus = {};
  const context = vm.createContext({
    routingForm, moderationForm, dirtyForms: new Set([routingForm, moderationForm]), bootstrap: { channels: [] }, t: key => key, Event: class {},
    extraChannelMenus: [{ key: "extraRelayChannelIds", element: {}, heading: "" }],
    renderAccessMenu: (element, options) => { menus.relay = options; },
    applyConfig: () => { context.dirtyDuringApply = context.dirtyForms.has(moderationForm); },
  });
  vm.runInContext(channels + choice + ";this.api = { renderExtraChannels, applyExtraChannels, applyModerationChoice };", context);

  context.api.renderExtraChannels({ extraRelayChannelIds: ["1"] });
  menus.relay.onChange(["1", "2"]);
  context.api.applyExtraChannels({ extraRelayChannelIds: ["1"] });
  assert.deepEqual([...menus.relay.selectedIds], ["1", "2"]);
  context.dirtyForms.delete(routingForm);
  context.api.applyExtraChannels({ extraRelayChannelIds: ["1"] });
  assert.deepEqual([...menus.relay.selectedIds], ["1"]);

  context.api.applyModerationChoice({});
  assert.equal(context.dirtyDuringApply, false);
});
