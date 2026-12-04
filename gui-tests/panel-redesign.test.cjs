const assert = require("node:assert/strict");
const fs = require("node:fs");
const test = require("node:test");
const { pathToFileURL } = require("node:url");

const gui = `${__dirname}/../gui`;
const panelHtml = fs.readFileSync(`${gui}/panel.html`, "utf8");
const panelCss = fs.readFileSync(`${gui}/panel.css`, "utf8");
const panelSource = require("./test-source.cjs").panelSource();
const traySource = fs.readFileSync(`${gui}/tray.js`, "utf8");
const trayHtml = fs.readFileSync(`${gui}/tray.html`, "utf8");
const load = (file) => import(pathToFileURL(`${gui}/${file}`).href);
const pageOf = (page) => {
  const start = panelHtml.indexOf(`data-page="${page}"`);
  const next = panelHtml.indexOf('<section class="page', start + 1);
  return panelHtml.slice(start, next < 0 ? undefined : next);
};

test("the five rail destinations own every detail, including old bookmarks", async () => {
  const { pageMetadata, routePath, initialRoute } = await load("navigation-layout.mjs");
  const rail = panelHtml.match(/<nav class="navigation shell-rail"[\s\S]*?<\/nav>/)[0];
  const destinations = [...rail.matchAll(/data-page-target="([^"]+)"/g)].map((hit) => hit[1]);
  assert.deepEqual(destinations, ["overview", "live", "features", "protection", "settings"]);
  assert.deepEqual(routePath("history"), ["features", "media", "history"]);
  assert.deepEqual(routePath("cleanup"), ["protection", "cleanup"]);
  assert.deepEqual(routePath("changelog"), ["settings", "changelog"]);
  for (const [id, route] of Object.entries(pageMetadata)) {
    assert.ok(destinations.includes(routePath(id)[0]), id);
    assert.ok(panelHtml.includes('data-page="' + (route.page || id) + '"'), id);
    if (route.target) assert.ok(panelHtml.includes('id="' + route.target + '"'), route.target);
  }
  assert.equal(initialRoute("live", "history", true), "live");
  assert.equal(initialRoute(null, "history", true), "history");
  for (const invalid of ["unknown", "__proto__", null]) assert.equal(initialRoute(null, invalid, true), "overview");
  assert.equal(initialRoute(null, "cleanup", false), "overview");
});

test("advanced sections are native closed disclosures and search can reveal their controls", () => {
  const advanced = [...panelHtml.matchAll(/<([a-z]+)\b[^>]*\bdata-advanced\b[^>]*>/g)];
  assert.ok(advanced.length > 10);
  for (const [tag, name] of advanced) {
    assert.equal(name, "details", tag);
    assert.doesNotMatch(tag, /\sopen(?:[\s>])/, tag);
  }
  assert.doesNotMatch(panelHtml, /data-interface-mode|data-nav-group/);
  assert.match(pageOf("messages"), /<details[^>]*data-advanced[\s\S]*?notification-character-limit[\s\S]*?notification-queue-limit[\s\S]*?<\/details>/);
  assert.match(panelSource, /parent = parent\.parentElement\?\.closest\("details"\)/);
});

test("the Control room holds the live controls and the review queue", () => {
  const live = pageOf("live");
  for (const id of ["message-module", "skip-media", "queue-list", "moderation-list", "clear-pending-media", "moderation-count"]) {
    assert.match(live, new RegExp(`id="${id}"`), id);
    assert.equal(panelHtml.match(new RegExp(`id="${id}"`, "g")).length, 1, `${id} must exist once`);
  }
  assert.equal(require("../gui/navigation-layout.mjs").pageMetadata.live.title, "navGroupLive");
});

test("the Live hub opens each part of the Control room on its own page", () => {
  const { pageMetadata, routePath } = require("../gui/navigation-layout.mjs");
  const live = pageOf("live");
  const hub = live.match(/class="shell-grid live-hub" data-focus="live">[\s\S]*?<\/div>/)[0];
  const cards = [...hub.matchAll(/data-go-to-page="([A-Za-z]+)"/g)].map((hit) => hit[1]);
  assert.deepEqual(cards, ["liveReview", "liveNow", "liveComfort", "livePoll", "trollLive"]);
  for (const route of cards) {
    assert.deepEqual(routePath(route), ["live", route]);
    assert.equal(pageMetadata[route].page, "live", route);
    assert.ok(pageMetadata[route].focus, route);
    assert.match(live, new RegExp(`data-(?:focus|setting-route)="${route}"`), route);
  }
  // The hub itself is a list: only its intro, readings and cards stay visible.
  assert.equal(pageMetadata.live.focus, "list");
  assert.equal((live.match(/data-focus="live"/g) || []).length, 3);
  assert.deepEqual(routePath("softPause"), ["live", "liveComfort", "softPause"]);
});

test("the OBS message toggle lives on Outputs but still saves with the Messages form", () => {
  assert.match(pageOf("overlay"), /<input id="notifications-obs" name="notificationsObsEnabled" type="checkbox" form="messages-form">/);
  assert.doesNotMatch(pageOf("messages"), /id="notifications-obs"/);
  assert.match(panelSource, /notificationsObsElement\.addEventListener\(type, \(\) => messagesForm\.dispatchEvent\(new Event\(type\)\)\)/);
  assert.match(pageOf("overlay"), /id="stream-style"/);
  assert.match(pageOf("overlay"), /id="disclosure-music-3"/);
});

test("Ask the AI keeps a five-minute pace and ten questions a day", async () => {
  const { aiHelpQuota, formatWait, AI_HELP_COOLDOWN_MS, AI_HELP_DAILY_LIMIT } = await load("help-ui.mjs");
  const now = 1_000_000_000;
  assert.deepEqual(aiHelpQuota([], now), { recent: [], wait: 0, left: AI_HELP_DAILY_LIMIT });
  const justAsked = aiHelpQuota([now - 60_000], now);
  assert.equal(justAsked.wait, AI_HELP_COOLDOWN_MS - 60_000);
  assert.equal(justAsked.left, AI_HELP_DAILY_LIMIT - 1);
  assert.equal(aiHelpQuota([now - AI_HELP_COOLDOWN_MS], now).wait, 0);
  const full = Array.from({ length: 10 }, (_, index) => now - (index + 1) * 3_600_000);
  assert.equal(aiHelpQuota(full, now).left, 0);
  // Questions older than a day, from the future or not numbers do not count.
  assert.equal(aiHelpQuota([now - 86_400_000, now + 5_000, "x"], now).left, AI_HELP_DAILY_LIMIT);
  assert.equal(formatWait(245_100), "4:06");
  // Relay applies the pace; the panel reads Relay's count and re-reads it after each question.
  assert.match(panelSource, /initializeHelpUi\(\{ formatTranslation, loadAsks: \(\) => invoke\("ai_help_asks"\) \}\)/);
  assert.match(panelSource, /if \(!helpUi\.canAsk\(\)\) return;/);
  assert.match(panelSource, /await helpUi\.refresh\(\);/);
  assert.doesNotMatch(fs.readFileSync(`${gui}/help-ui.mjs`, "utf8"), /localStorage|setItem/);
});

test("each Help symptom has steps and a link to an existing page", () => {
  const help = pageOf("help");
  const tabs = [...help.matchAll(/data-help-symptom="([a-z]+)"/g)].map((match) => match[1]);
  assert.deepEqual(tabs, ["media", "message", "sound", "obs", "bot"]);
  for (const tab of tabs) {
    const panel = help.slice(help.indexOf(`id="help-fix-${tab}"`), help.indexOf("</div>", help.indexOf(`id="help-fix-${tab}"`)));
    assert.match(panel, /<li data-i18n="helpFix\w+\d">/, tab);
    const page = panel.match(/data-go-to-page="([a-z]+)"/)[1];
    assert.ok(require("../gui/navigation-layout.mjs").pageMetadata[page], tab + " → " + page);
  }
  assert.doesNotMatch(help, /helpTroubleshooting|class="help-start"/);
});

test("accent colors convert without drift and the picker never uses inline styles", async () => {
  const { normalizeHex, hexToRgbArray, rgbArrayToHex, rgbToHsv, hsvToRgb, prefersDarkText } = await load("accent-picker.mjs");
  assert.equal(normalizeHex("58B989"), "#58b989");
  assert.equal(normalizeHex("#12345"), null);
  assert.equal(normalizeHex("#zzzzzz"), null);
  for (const hex of ["#58b989", "#3b82f6", "#000000", "#ffffff", "#ef4444", "#14b8a6"]) {
    assert.equal(rgbArrayToHex(hsvToRgb(rgbToHsv(hexToRgbArray(hex)))), hex, hex);
  }
  const { accentInk } = require("../outputs/theme.js");
  for (const hex of ["#58b989", "#3b82f6", "#6d5bff", "#eab308", "#ef4444"]) {
    assert.equal(prefersDarkText(hex), accentInk(hexToRgbArray(hex)) === "#07130d", hex);
  }
  // The panel CSP has no 'unsafe-inline': style attributes in the markup would be dropped.
  assert.doesNotMatch(panelHtml, /<[^>]+\sstyle="/);
  assert.match(panelHtml, /<input id="accent-picker"[^>]*type="color"[^>]*hidden/);
});

test("the tray skips media with the panel command and reads its version", () => {
  assert.match(trayHtml, /<button id="skip-media" class="quick-action" type="button">[\s\S]*data-i18n="skip"/);
  assert.match(traySource, /runAction\(event\.currentTarget, "skip_media"\)/);
  assert.match(traySource, /invoke\("get_app_version"\)/);
  assert.doesNotMatch(trayHtml, /\d+\.\d+\.\d+/);
  // Shortcuts are configurable: the tray shows the panel's labels, never a fixed one.
  assert.doesNotMatch(trayHtml, /<kbd>[^<]+<\/kbd>/);
  assert.match(panelSource, /rememberShortcutLabel\("skip", label\)/);
  assert.match(panelSource, /rememberShortcutLabel\("panic", /);
  assert.match(traySource, /localStorage\.getItem\("relay-shortcut-labels"\)/);
});

test("accent radio arrows move focus and select the next preset", async () => {
  const { initializeAccentPicker } = await load("accent-picker.mjs");
  const elements = new Map();
  const make = () => ({ dataset: {}, style: { setProperty() {} }, value: "#58b989", listeners: {},
    querySelector: () => make(), addEventListener(key, fn) { this.listeners[key] = fn; },
    setAttribute(key, value) { this[key] = value; }, toggleAttribute() {}, dispatchEvent() {}, focus() { this.focused = true; } });
  const swatches = ["#58b989", "#3b82f6"].map((hex) => Object.assign(make(), { dataset: { accentHex: hex } }));
  const doc = { querySelector(id) { if (!elements.has(id)) elements.set(id, make()); return elements.get(id); },
    querySelectorAll: () => swatches, addEventListener() {} };
  initializeAccentPicker({ doc, win: {}, t: (key) => key });
  swatches[0].listeners.keydown({ key: "ArrowLeft", preventDefault() {} });
  assert.equal(swatches[1].focused, true);
  assert.equal(swatches[1]["aria-checked"], "true");
  assert.deepEqual(swatches.map((s) => s.tabIndex), [-1, 0]);
});
