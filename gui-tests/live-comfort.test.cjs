const assert = require("node:assert/strict");
const test = require("node:test");
const { pageMetadata, statusMessage, cardStates } = require("../gui/navigation-layout.mjs");
const { initializeLiveComfort } = require("../gui/live-comfort.mjs");
const { translations } = require("./all-translations.cjs");
const fs = require("node:fs");
const path = require("node:path");
const gui = name => fs.readFileSync(path.join(__dirname, "../gui", name), "utf8");

test("paused status survives a panel rebuild, yields to Panic and alerts, and resumes the same queue", async () => {
  const data = { bot: { connected: true }, softPause: { paused: true, waiting: 2 } };
  const nodes = new Map();
  function $(id) {
    if (!nodes.has(id)) nodes.set(id, { setAttribute(key, value) { this[key] = value; }, addEventListener(key, fn) { this[key] = fn; } });
    return nodes.get(id);
  }
  const calls = [];
  const ui = initializeLiveComfort({ $, $$: () => [], t: key => key, formatTranslation: (key, vars) => key + vars.count,
    getBootstrap: () => data, setSaveState() {}, onStatusChanged() {},
    invoke: async (name, payload) => { calls.push([name, payload]); return { paused: false, waiting: 0 }; },
  });
  ui.render();
  assert.equal($("#soft-pause-button")["aria-pressed"], "true");
  assert.equal($("#soft-pause-state").textContent, "liveWaiting2");
  assert.equal(statusMessage(data.bot, data), "livePaused");
  assert.equal(statusMessage({ alerts: [{}] }, data), "shellOneAlert");
  data.outputsPaused = true;
  ui.render();
  assert.equal(statusMessage(data.bot, data), "pausedTitle");
  assert.equal($("#soft-pause-button").disabled, true);
  data.outputsPaused = false;
  ui.render();
  await $("#soft-pause-button").click();
  assert.deepEqual(calls, [["set_soft_pause", { paused: false }]]);
  assert.equal($("#soft-pause-button")["aria-pressed"], "false");
});

test("featured settings have a deep link, three card states and localized searchable controls", () => {
  const panel = gui("panel.html");
  assert.deepEqual(pageMetadata.featured, { parent: "features", title: "liveFeatured", page: "live", target: "featured-settings", focus: true });
  assert.match(panel, /data-go-to-page="featured"/);
  assert.match(panel, /id="featured-settings" data-setting-route="featured"/);
  const data = { config: { liveComfort: { featuredMessageEnabled: false } }, credentials: { configured: true } };
  assert.equal(cardStates(data).featured, "stateOff");
  data.config.liveComfort.featuredMessageEnabled = true;
  assert.equal(cardStates(data).featured, "setupTodo");
  data.config.watchedChannelId = "1";
  assert.equal(cardStates(data).featured, "stateOn");
  for (const route of ["softPause", "reviewOverlay", "memberMedia", "featured"]) {
    assert.ok(panel.includes('id="' + pageMetadata[route].target + '" data-setting-route="' + route + '"'));
  }
  for (const id of ["member-media-delay", "member-media-max", "featured-enabled", "featured-duration", "featured-roles"]) {
    assert.ok(panel.includes('id="' + id + '" data-comfort='));
  }
  const keys = ["liveReviewOverlay", "livePause", "liveMediaDelay", "liveMediaMax", "liveFeaturedDuration",
    "liveFeaturedRoles", "approveShortcut", "rejectShortcut", "pauseShortcut"];
  for (const key of keys) {
    assert.ok(panel.includes('data-i18n="' + key + '"'));
    for (const locale of Object.values(translations)) assert.ok(locale[key]?.trim());
  }
  for (const action of ["approve", "reject", "pause"]) assert.ok(panel.includes('id="' + action + '-shortcut-capture"'));
});
