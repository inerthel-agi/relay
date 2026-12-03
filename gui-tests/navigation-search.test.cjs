const assert = require("node:assert/strict");
const fs = require("node:fs");
const test = require("node:test");

const panelHtml = fs.readFileSync(__dirname + "/../gui/panel.html", "utf8");
const panelSource = require("./test-source.cjs").panelSource();

test("the top bar exposes local settings search and page history controls", () => {
  for (const id of [
    "navigation-back", "navigation-forward", "settings-search",
    "settings-search-clear", "settings-search-results",
  ]) {
    assert.match(panelHtml, new RegExp(`id="${id}"`), id);
  }

  assert.match(panelSource, /const navigationHistory = \["overview"\]/);
  assert.match(panelSource, /function navigateHistory\(offset\)/);
  assert.match(panelSource, /function buildSettingsSearchIndex\(\)/);
  assert.match(panelSource, /\[data-page\] \[data-i18n\]/);
});

test("settings search indexes labels only and never form values", () => {
  const searchSource = panelSource.slice(
    panelSource.indexOf("function buildSettingsSearchIndex"),
    panelSource.indexOf("function closeSettingsSearch"),
  );
  assert.match(searchSource, /element\.dataset\.i18n/);
  assert.doesNotMatch(searchSource, /\.value|textContent/);
});

test("cards report saved settings and the pill prioritizes independent runtime alerts", () => {
  const { cardStates, statusMessage } = require("../gui/navigation-layout.mjs");
  const boot = { credentials: { configured: true, youtubeConfigured: true }, bot: { connected: true },
    config: { watchedChannelId: "123", musicChannelId: "456", mediaCleanupEnabled: true,
      moderation: { filterScopes: { media: true }, wordPacks: ["test"] }, reactions: { enabled: false } },
    server: { connected: true, outputs: { visual: { obsClients: 1 } } } };
  const states = () => cardStates(boot, "Afterglow", "v1.5.8");
  assert.equal(states().messages, "stateOn");
  assert.equal(states().music, "stateOn");
  assert.equal(states().cleanup, "stateOn");
  assert.equal(states().words, "stateOn");
  assert.equal(states().reactions, "stateOff");
  assert.equal(states().personalization, "Afterglow");
  boot.config.commandShowEnabled = true;
  boot.config.reactions.enabled = true;
  assert.equal(states().commands, "stateOn");
  assert.equal(states().reactions, "setupTodo");
  boot.credentials.configured = false;
  assert.equal(states().commands, "setupTodo");
  assert.equal(states().messages, "setupTodo");
  boot.credentials.configured = true;
  boot.config.moderation.filterScopes.media = false;
  assert.equal(states().words, "stateOff");
  assert.equal(statusMessage(boot.bot, boot), "shellAllClear");
  assert.equal(statusMessage(boot.bot, boot, "test"), "shellSetupNeeded");
  assert.equal(statusMessage(boot.bot, boot, "invite"), "shellSetupNeeded");
  boot.server.outputs.visual.obsClients = 0;
  assert.equal(statusMessage(boot.bot, boot), "shellWaitingOutput");
  boot.bot.alerts = [{ source: "cleanup" }, { source: "session" }];
  assert.equal(statusMessage(boot.bot, boot), "shellAlertCount");
  assert.equal(statusMessage(boot.bot, boot, "test"), "shellAlertCount");
  boot.bot.alerts.pop();
  assert.equal(statusMessage(boot.bot, boot), "shellOneAlert");
  assert.equal(statusMessage(boot.bot, boot, "test"), "shellOneAlert");
  boot.bot.alerts.pop();
  boot.bot.connected = false;
  assert.equal(statusMessage(boot.bot, boot), "botOffline");
});

test("Home and the status pill become ready together when the required sample is sent", async () => {
  const { statusMessage } = require("../gui/navigation-layout.mjs");
  const boot = { credentials: { configured: true }, bot: { connected: true, alerts: [] },
    config: { watchedChannelId: "123" }, channels: [{ id: "123", name: "test" }],
    server: { connected: true, overlayClients: 1, outputs: { visual: { obsClients: 1 } } } };
  const nodes = new Map(), storage = new Map();
  const $ = (id) => {
    if (!nodes.has(id)) nodes.set(id, { addEventListener(type, fn) { this[type] = fn; },
      classList: { toggle() {} }, style: {}, setAttribute() {} });
    return nodes.get(id);
  };
  const context = {
    document: { getElementById: () => null, querySelector: () => ({ querySelector: () => ({ textContent: "Send a test" }) }) },
    localStorage: { getItem: (key) => storage.get(key), setItem: (key, value) => storage.set(key, value) },
  };
  const source = fs.readFileSync(__dirname + "/../gui/overview.mjs", "utf8").replace(/^export /gm, "");
  const initialize = require("node:vm").runInNewContext(source + "\ninitializeOverview", context);
  let pill;
  const overview = initialize({ $, $$: () => [], t: (key) => key, formatTranslation: (key) => key,
    setSaveState() {}, getBootstrap: () => boot, getHistory: () => [],
    invoke: async (name) => assert.equal(name, "preview_output_sample"),
    onSetupUpdate: (next) => { pill = statusMessage(boot.bot, boot, next); } });
  overview.update();
  assert.equal($("#setup-next").hidden, false);
  assert.equal(pill, "shellSetupNeeded");
  await $("#home-send-test").click({ currentTarget: $("#home-send-test") });
  assert.equal($("#setup-next").hidden, true);
  assert.equal(pill, "shellAllClear");
});

test("a setting search opens the correct detail, its nested panels and keyboard focus", () => {
  const { initializeSettingsSearch } = require("../gui/settings-search.mjs");
  const { pageMetadata } = require("../gui/navigation-layout.mjs");
  const nodes = new Map();
  function node(tag = "div") {
    return { tagName: tag.toUpperCase(), dataset: {}, children: [], events: {}, value: "",
      setAttribute(key, value) { this[key] = value; }, addEventListener(key, fn) { this.events[key] = fn; },
      append(...items) { this.children.push(...items); }, replaceChildren(...items) { this.children = items; },
      click() { this.events.click(); }, focus() { global.document.activeElement = this; } };
  }
  const $ = (selector) => { if (!nodes.has(selector)) nodes.set(selector, node()); return nodes.get(selector); };
  const outer = { open: false, parentElement: null };
  const inner = { open: false, parentElement: { closest: () => outer } };
  const control = node("input");
  control.matches = () => true;
  const pages = $(".pages");
  pages.clientHeight = 500;
  let pageMoving = true;
  const entry = { animationName: "page-in", effect: { target: { contains: () => true } },
    finish() { pageMoving = false; } };
  pages.getAnimations = () => pageMoving ? [entry] : [];
  const row = { tagName: "LABEL", querySelector: () => control, matches: () => false,
    getBoundingClientRect: () => ({ height: 40 }),
    parentElement: { closest: () => inner }, scrollIntoView(args) { this.scrolled = args; }, classList: { add() {}, remove() {} } };
  const label = { tagName: "STRONG", dataset: { i18n: "limit" }, closest: (selector) =>
    selector === "[data-setting-route]" ? { dataset: { settingRoute: "privacy" } }
      : selector.startsWith("label,") ? row : null };
  const $$ = (selector, root) => root ? root.children : [label];
  const oldDoc = global.document, oldWin = global.window;
  global.document = { createElement: node };
  global.window = { matchMedia: () => ({ matches: true }), requestAnimationFrame: (fn) => fn(), setTimeout() {}, clearTimeout() {},
    getComputedStyle(element) { assert.equal(element, pages); return { scrollPaddingTop: "52px" }; } };
  try {
    let visited;
    const search = initializeSettingsSearch({ $, $$, t: (key) => key === "limit" ? "Données privées" : key,
      pageMetadata, getLocale: () => "fr", showPage(page, options) { visited = page; search.reveal(options.target, options); } });
    const input = $("#settings-search");
    input.events.focus();
    input.value = "donnees privees";
    input.events.input();
    input.events.keydown({ key: "Enter", preventDefault() {} });
    assert.equal(visited, "privacy");
    assert.ok(inner.open && outer.open);
    assert.equal(global.document.activeElement, control);
    assert.equal(pageMoving, false);
    assert.equal(row.scrolled.behavior, "instant");
    assert.equal(row.scrolled.block, "center");
    assert.equal($("#settings-search-results").hidden, true);

    // The open section fits the scroll container, but not the space below Back.
    const section = { ...row, tagName: "DETAILS", open: false,
      getBoundingClientRect() { return { height: this.open ? 460 : 30 }; } };
    search.reveal(section);
    assert.ok(section.open);
    assert.equal(section.scrolled.block, "start");
    pages.clientHeight = 600;
    search.reveal(section);
    assert.equal(section.scrolled.block, "center");
  } finally { global.document = oldDoc; global.window = oldWin; }
});

test("the protection hub keeps the full moderation page and the live review queue reachable", () => {
  assert.match(panelHtml, /data-go-to-page="moderation" data-go-to-target="moderation-preset-bar"/);
  assert.match(panelHtml, /id="moderation-manual"[\s\S]*?data-go-to-page="live" data-go-to-target="moderation-list"/);
  assert.equal((panelHtml.match(/id="moderation-list"/g) || []).length, 1);
});
