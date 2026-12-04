const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const { pageMetadata, cardStates } = require("../gui/navigation-layout.mjs");
const { pollInput, mediaWordsOff, initializeScreenSettings } = require("../gui/screen-settings.mjs");
const { translations } = require("./all-translations.cjs");

function fields(question, answers, duration) {
  return {
    elements: { question: { value: question }, duration: { valueAsNumber: duration } },
    querySelectorAll: () => answers.map(value => ({ value })),
  };
}

test("a poll requires 2–4 distinct answers, valid UTF-16 lengths and whole positive seconds", () => {
  assert.deepEqual(pollInput(fields("  Pick one ", [" A ", "B", "", ""], 60)), { question: "Pick one", answers: ["A", "B"], durationSeconds: 60 });
  for (const [q, answers, seconds] of [
    ["  ", ["a", "b"], 1], ["q", ["a", " "], 1], ["q", ["A", "a"], 1],
    ["q", ["1", "2", "3", "4", "5"], 1], ["😀".repeat(129), ["a", "b"], 1],
    ["q", ["😀".repeat(41), "b"], 1], ["q", ["a", "b"], 0], ["q", ["a", "b"], 86401],
    ["q", ["a", "b"], 1.5], ["q", ["a", "b"], NaN],
  ]) assert.equal(pollInput(fields(q, answers, seconds)), null);
  assert.ok(pollInput(fields("😀".repeat(128), ["😀".repeat(40), "b", "c", "d"], 86400)));
});

test("word-filter status reflects the active image check, media scope and saved word lists", () => {
  const cfg = { ai: { imageGuard: false }, moderation: { filterScopes: { media: true }, wordPacks: [] }, privacyConcepts: [] };
  assert.equal(mediaWordsOff(cfg), false);
  cfg.ai.imageGuard = true;
  assert.equal(mediaWordsOff(cfg), true);
  cfg.moderation.wordPacks = ["scam"];
  assert.equal(mediaWordsOff(cfg), false);
  cfg.moderation.wordPacks = []; cfg.privacyConcepts.push({ canonical: "fixture" });
  assert.equal(mediaWordsOff(cfg), false);
  cfg.moderation.filterScopes.media = false;
  assert.equal(mediaWordsOff(cfg), true);
});

test("poll and screen controls are reachable from the five-destination shell in every locale", () => {
  const html = fs.readFileSync(path.join(__dirname, "../gui/panel.html"), "utf8");
  for (const [route, destination] of [["poll", "features"], ["onScreen", "overlay"]]) {
    assert.equal(pageMetadata[route].parent, destination);
    assert.ok(html.includes('id="' + pageMetadata[route].target + '" data-setting-route="' + route + '"'));
  }
  for (const field of ["upNextEnabled", "pollEnabled", "notificationWidgetMaxHeight", "obsCardMaxHeight",
    "traceAcceptedImages", "checkTrustedImages", "legacyWarningsEnabled"]) assert.ok(html.includes('data-screen="' + field + '"'));
  const cfg = { screen: {}, watchedChannelId: "1" };
  const boot = { config: cfg, credentials: { configured: true } };
  assert.equal(cardStates(boot).poll, "stateOff");
  cfg.screen.pollEnabled = true;
  assert.equal(cardStates(boot).poll, "stateOn");
  cfg.formerMessageChannelId = "2";
  assert.equal(cardStates(boot).poll, "setupTodo");
  for (const locale of Object.values(translations)) {
    assert.ok(locale.screenUpNextCount.includes("{count}"));
    for (const key of ["pollQuestion", "pollAnswer", "pollDuration", "pollStart", "screenWidgetHeight",
      "screenObsHeight", "screenMediaWordsOff", "screenTraceAccepted", "screenLegacyObs"]) assert.ok(locale[key]);
  }
});

test("old configurations show no poll or legacy warnings and a vote snapshot prevents a second start", async () => {
  const data = { bot: { connected: true }, credentials: { configured: true }, server: { legacyObsClients: 1 },
    config: { watchedChannelId: "1", formerMessageChannelId: "2" } };
  const nodes = new Map(), calls = [];
  function node(id) {
    if (!nodes.has(id)) nodes.set(id, { listeners: {}, textContent: "", addEventListener(type, cb) { this.listeners[type] = cb; }, replaceChildren() {} });
    return nodes.get(id);
  }
  const form = Object.assign(node("#live-poll-form"), fields("Pick", ["A", "B"], 1), { reportValidity: () => true, reset() {} });
  form.querySelector = () => node("submit");
  const env = {
    $: node, $$: () => [], t: key => key, getLocale: () => "en-US", getBootstrap: () => data,
    invoke: async (name, args) => { calls.push([name, args]); return { question: "Pick", totalVotes: 0 }; },
    setSaveState(el, state) { el.dataset = { state }; }, onConfigChanged() {},
  };
  const ui = initializeScreenSettings(env);
  ui.apply(data.config);
  assert.ok(form.hidden);
  assert.ok(node("#screen-legacy-channel").hidden && node("#screen-legacy-obs").hidden);
  data.config.screen = { legacyWarningsEnabled: true, pollEnabled: true };
  ui.apply(data.config);
  assert.equal(node("#screen-legacy-channel").hidden, false);
  assert.equal(node("#screen-legacy-obs").hidden, false);
  data.config.formerMessageChannelId = "";
  data.server.legacyObsClients = 0;
  ui.render();
  assert.ok(node("#screen-legacy-channel").hidden && node("#screen-legacy-obs").hidden);
  await form.listeners.submit({ preventDefault() {} });
  assert.deepEqual(calls, [["start_live_poll", { question: "Pick", answers: ["A", "B"], durationSeconds: 1 }]]);
  assert.equal(node("submit").disabled, true);
  ui.setPoll(null);
  assert.equal(node("submit").disabled, false);
  data.softPause = { paused: true };
  ui.render();
  assert.equal(node("submit").disabled, true);
  assert.equal(node("#screen-poll-current").textContent, "livePaused");
  data.softPause.paused = false;
  data.outputsPaused = true;
  ui.render();
  assert.equal(node("submit").disabled, true);
  assert.equal(node("#screen-poll-current").textContent, "pausedTitle");
});

test("accepted image history renders only the recorded time, decision and numeric scores", () => {
  const data = { bot: { connected: false }, config: { screen: { traceAcceptedImages: true } } };
  const nodes = new Map();
  function node(id) {
    if (!nodes.has(id)) nodes.set(id, { addEventListener() {}, replaceChildren(...rows) { this.rows = rows; } });
    return nodes.get(id);
  }
  node("#live-poll-form").querySelector = () => node("submit");
  const original = global.document;
  global.document = { createElement: () => ({}) };
  try {
    const ui = initializeScreenSettings({ $: node, $$: () => [], t: key => key, getLocale: () => "en-US", getBootstrap: () => data });
    ui.setTrace([{ atMs: 1700000000000, decision: "release", scores: { sexual: 0.25, selfHarm: null, unrelated: "private-name" }, author: "private-name" },
      { atMs: 1700000000000, decision: "clear", scores: {} }]);
    const rows = node("#screen-trace-list").rows.map(row => row.textContent);
    assert.match(rows[0], /logReleased.*aiGuardSexual 0.25/);
    assert.doesNotMatch(rows.join(" "), /private-name|aiGuardSelfHarm/);
    assert.match(rows[1], /logApproved.*screenTraceNoScore/);
    data.config.screen.traceAcceptedImages = false;
    ui.apply(data.config);
    assert.equal(node("#screen-trace").hidden, true);
    assert.deepEqual(node("#screen-trace-list").rows, []);
  } finally {
    if (original === undefined) delete global.document;
    else global.document = original;
  }
});
