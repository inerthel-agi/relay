const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const { confirmedGame, gameKeys, gameTrollSettings, initializeGameTroll, trollCatalog, trollReady } = require("../gui/game-troll.mjs");
const { pageMetadata, cardStates } = require("../gui/navigation-layout.mjs");
const { translations } = require("./all-translations.cjs");

const readyProfile = kind => gameTrollSettings({
  enabled: true, allowedChannelIds: ["345678901234567890"], allowedRoleIds: ["234567890123456789"],
  games: [{ executable: "C:/Games/Fixture.exe", bindings: {}, weaponDigits: [], turnDistance: 0, lookDistance: 0 }],
  effects: [{ kind, name: "Fixture", enabled: true, durationSeconds: 1, cooldownSeconds: 0 }],
});

test("old profiles activate no game or action and each executable keeps its own fixed bindings", () => {
  const clean = gameTrollSettings();
  assert.equal(clean.enabled, false); assert.equal(clean.rouletteEnabled, false);
  assert.deepEqual([clean.games, clean.effects, clean.allowedChannelIds, clean.allowedRoleIds], [[], [], [], []]);
  assert.deepEqual([clean.globalCooldownSeconds, clean.memberCooldownSeconds, clean.rouletteGlobalCooldownSeconds,
    clean.rouletteMemberCooldownSeconds, clean.rouletteClosePercent], [10, 30, 60, 120, 1]);
  assert.deepEqual(Object.keys(trollCatalog), ["forward", "back", "strafeLeft", "strafeRight", "jump", "dance", "surprisePause",
    "weaponSwap", "dropItem", "shake", "look", "uTurn", "spin", "wheel", "ink", "emojiRain", "fakeAlert"]);
  for (const forbidden of ["Alt", "Alt+F4", "Alt+Tab", "Win", "F4", "MouseLeft", "Control+X"]) assert.ok(!gameKeys.includes(forbidden));
  assert.equal(trollReady(readyProfile("ink"), false), true);
  assert.equal(trollReady(readyProfile("fakeAlert"), false), true);
  assert.equal(trollReady(readyProfile("roulette"), true), false);
  for (const [kind, field, value] of [["jump", "bindings", { jump: "Space" }], ["weaponSwap", "weaponDigits", [0, 9]],
    ["look", "lookDistance", -250], ["spin", "turnDistance", 350]]) {
    const profile = readyProfile(kind);
    assert.equal(trollReady(profile, true), false);
    profile.games[0][field] = value;
    assert.equal(trollReady(profile, false), false);
    assert.equal(trollReady(profile, true), true);
    profile.allowedChannelIds = [];
    assert.equal(trollReady(profile, true), false);
  }
  assert.equal(trollReady(readyProfile("shake"), true), true);
  assert.equal(trollReady(readyProfile("shake"), false), false);
});

test("the anti-cheat and account-risk confirmation precedes opening the game picker", async () => {
  const actions = [];
  const choose = () => { actions.push("picker"); return "C:/Fixtures/Game.exe"; };
  assert.equal(await confirmedGame(() => { actions.push("denied"); return false; }, choose), null);
  assert.deepEqual(actions, ["denied"]);
  assert.equal(await confirmedGame(() => { actions.push("confirmed"); return true; }, choose), "C:/Fixtures/Game.exe");
  assert.deepEqual(actions, ["denied", "confirmed", "picker"]);
  assert.match(fs.readFileSync(path.join(__dirname, "../gui/game-troll.mjs"), "utf8"), /confirmInline\([^\n]+"trollGameRisk"[\s\S]{1,90}invoke\("pick_game_troll_game"\)/);
});

test("Game Troll is reachable from Live and Features; every catalogue, warning and Discord label is translated", () => {
  const html = fs.readFileSync(path.join(__dirname, "../gui/panel.html"), "utf8");
  const boot = { config: {}, credentials: { configured: true }, gameTrollStatus: { inputAvailable: false } };
  assert.equal(cardStates(boot).gameTroll, "stateOff");
  boot.config.gameTroll = readyProfile("jump");
  assert.equal(cardStates(boot).gameTroll, "setupTodo");
  boot.config.gameTroll = readyProfile("ink");
  assert.equal(cardStates(boot).gameTroll, "stateOn");
  boot.config.gameTroll = readyProfile("jump");
  boot.config.gameTroll.games[0].bindings.jump = "Space";
  boot.gameTrollStatus.inputAvailable = true;
  assert.equal(cardStates(boot).gameTroll, "stateOn");
  assert.equal(pageMetadata.gameTroll.parent, "features");
  assert.ok(html.includes('data-go-to-page="gameTroll"'));
  for (const route of ["trollGames", "trollAccessSettings", "trollEffects", "trollRouletteSettings", "trollLive"]) {
    assert.ok(html.includes('id="' + pageMetadata[route].target + '"'));
    assert.ok(html.includes('data-setting-route="' + route + '"'));
  }
  for (const key of ["trollFocusGuard", "trollLayoutHelp", "trollRouletteInputUnavailable"]) {
    assert.ok(html.includes('data-i18n="' + key + '"'));
  }
  assert.match(html, /id="troll-binding-key" aria-describedby="troll-layout-help"/);
  for (const lang of Object.values(translations)) {
    for (const a of Object.values(trollCatalog)) assert.ok(lang[a.label]);
    for (const key of ["trollGameRisk", "trollCloseRisk", "trollSystemLimits", "trollVisualLimits", "trollNoInput", "trollFocusGuard", "trollRouletteInputUnavailable"]) assert.ok(lang[key]);
    assert.match(lang.trollLayoutHelp, /QWERTY/);
    assert.match(lang.trollLayoutHelp, /AZERTY/);
    assert.ok(lang.trollCountdown.includes("{seconds}"));
    assert.ok(lang.trollDone.includes("{time}"));
    assert.deepEqual(lang.trollAnnouncement.match(/\{\w+\}/g), ["{effect}"]);
  }
});

function simulatedPanel(t, boot, invoke) {
  const nodes = new Map();
  function element() {
    return {
      dataset: {}, listeners: {}, children: [], value: "", checked: false, disabled: false,
      addEventListener(name, fn) { this.listeners[name] = fn; },
      append(...items) { this.children.push(...items); },
      replaceChildren(...items) { this.children = items; },
      querySelectorAll(selector) { return selector === "input" ? this.children.flatMap(n => n.children || []).filter(n => n.type === "checkbox") : []; },
      focus() {}, reportValidity() { return true; },
    };
  }
  function $(id) { if (!nodes.has(id)) nodes.set(id, element()); return nodes.get(id); }
  const enabled = $("#troll-enabled"); enabled.type = "checkbox"; enabled.dataset.trollField = "enabled";
  const previous = global.document;
  global.document = { createElement: element };
  t.after(() => {
    if (previous === undefined) delete global.document;
    else global.document = previous;
  });
  const ui = initializeGameTroll({ $, $$: () => [enabled], t: key => key, getBootstrap: () => boot, visible: () => true,
    invoke, setSaveState(el, state) { el.dataset.state = state; }, onConfigChanged() {} });
  return { $, enabled, ui };
}

test("local arming, stopping and Panic use volatile state and keep unsaved owner edits", async t => {
  const calls = [];
  const boot = { config: { gameTroll: readyProfile("ink") }, bot: { connected: false } };
  let armed = false, delayedArm = null;
  const { $, enabled, ui } = simulatedPanel(t, boot, async (name, args) => {
    calls.push([name, args]);
    if (name === "set_game_troll_armed") {
      armed = args.armed;
      if (armed && delayedArm) return delayedArm;
    }
    return { armed, busy: false, inputAvailable: false };
  });
  ui.apply(boot.config.gameTroll);
  await ui.refresh();
  assert.equal($("#troll-capability").textContent, "trollNoInput");
  assert.equal($("#troll-arm").disabled, false);
  $("#troll-arm").listeners.click();
  await new Promise(setImmediate);
  assert.deepEqual(calls.at(-1), ["set_game_troll_armed", { armed: true }]);
  assert.equal($("#troll-live-state").textContent, "trollArmed");
  $("#troll-stop").listeners.click();
  await new Promise(setImmediate);
  assert.deepEqual(calls.at(-1), ["set_game_troll_armed", { armed: false }]);
  assert.equal($("#troll-live-state").textContent, "trollDisarmed");
  enabled.checked = false; enabled.listeners.change();
  assert.equal(ui.dirty(), true);
  assert.equal($("#troll-arm").disabled, true);
  ui.apply({ ...boot.config.gameTroll, rouletteName: "Owned" });
  assert.equal($("#troll-save").disabled, true);
  $("#troll-revert").listeners.click();
  assert.equal(ui.dirty(), false);
  let resolveArm;
  delayedArm = new Promise(resolve => { resolveArm = resolve; });
  $("#troll-arm").listeners.click();
  ui.panic();
  resolveArm({ armed: true, busy: false, inputAvailable: false });
  await new Promise(setImmediate);
  assert.equal($("#troll-live-state").textContent, "trollDisarmed");
  assert.ok(!Object.hasOwn(boot.config.gameTroll, "armed"));
});

test("physical actions and roulette reflect the backend capability without dispatching input", async t => {
  const profile = readyProfile("jump");
  profile.games[0].bindings.jump = "Space";
  const boot = { config: { gameTroll: profile } };
  let inputAvailable = true;
  const { $, ui } = simulatedPanel(t, boot, async name => {
    assert.equal(name, "get_game_troll_status");
    return { armed: false, busy: false, inputAvailable };
  });
  ui.apply(profile);
  assert.equal($("#troll-arm").disabled, true);
  assert.equal($("#troll-capability").textContent, "trollStatusUnknown");
  assert.equal($("#troll-roulette-input-notice").hidden, true);

  const effect = $("#troll-effect");
  function checkChoices(blocked) {
    for (const item of effect.children) {
      const expected = blocked && trollCatalog[item.value].control !== "visual";
      assert.equal(item.textContent.includes("trollInputOff"), expected, item.value);
    }
  }

  await ui.refresh();
  assert.equal($("#troll-arm").disabled, false);
  assert.equal($("#troll-capability").hidden, true);
  checkChoices(false);
  for (const kind of ["forward", "shake"]) {
    effect.value = kind; effect.listeners.change();
    assert.equal($("#troll-effect-enabled").disabled, false, kind);
    assert.equal($("#troll-kind-notice").hidden, true, kind);
  }
  assert.equal($("#troll-roulette-input-notice").hidden, true);

  inputAvailable = false;
  await ui.refresh();
  assert.equal($("#troll-arm").disabled, true);
  assert.equal($("#troll-capability").hidden, false);
  assert.equal($("#troll-capability").textContent, "trollNoInput");
  assert.equal($("#troll-kind-notice").hidden, false);
  assert.equal($("#troll-effect-enabled").disabled, true);
  assert.equal($("#troll-roulette-input-notice").hidden, false);
  checkChoices(true);
  effect.value = "ink"; effect.listeners.change();
  assert.equal($("#troll-effect-enabled").disabled, false);
  assert.equal($("#troll-kind-notice").hidden, true);

  inputAvailable = true;
  await ui.refresh();
  assert.equal($("#troll-arm").disabled, false);
  assert.equal($("#troll-roulette-input-notice").hidden, true);
  checkChoices(false);
});

test("the pre-picker warning explains online-game prohibitions, account risk and a per-game decision in every locale", () => {
  const required = {
    en: ["online games", "prohibit", "account", "each game"], de: ["Online-Spiele", "verbieten", "Konto", "jedes Spiel"],
    es: ["juegos en línea", "prohíben", "cuenta", "cada juego"], fr: ["jeux en ligne", "interdisent", "compte", "chaque jeu"],
    id: ["gim daring", "melarang", "akun", "setiap gim"], it: ["giochi online", "vietano", "account", "ogni gioco"],
    ja: ["オンラインゲーム", "禁止", "アカウント", "ゲームごと"], ko: ["온라인 게임", "금지", "계정", "게임마다"],
    pl: ["gry online", "zabraniają", "konto", "każdej gry"], pt: ["jogos online", "proíbem", "conta", "cada jogo"],
    ru: ["онлайн-игры", "запрещают", "учётную запись", "каждой игры"], tr: ["çevrimiçi oyunlar", "yasaklar", "hesabına", "her oyun"],
    zh: ["在线游戏", "禁止", "账号", "每个游戏"],
  };
  assert.deepEqual(Object.keys(required).sort(), Object.keys(translations).sort());
  for (const [locale, fragments] of Object.entries(required)) {
    for (const fragment of fragments) assert.ok(translations[locale].trollGameRisk.includes(fragment), locale + ": " + fragment);
    if (locale !== "en") {
      assert.notEqual(translations[locale].trollFocusGuard, translations.en.trollFocusGuard);
      assert.notEqual(translations[locale].trollSystemLimits, translations.en.trollSystemLimits);
    }
  }
});

test("allowed games show name, publisher, icon and detected anti-cheat, and selecting a card picks its bindings", async t => {
  const profile = readyProfile("ink");
  const other = String.raw`\\?\F:\Games\Other\Other.exe`;
  profile.games.push({ executable: other, bindings: { jump: "Space" }, weaponDigits: [], turnDistance: 0, lookDistance: 0 });
  const boot = { config: { gameTroll: profile } };
  const asked = [];
  const { $, ui } = simulatedPanel(t, boot, async (name, args) => {
    if (name !== "describe_game_troll_games") return { armed: false, busy: false, inputAvailable: true };
    asked.push(args.executables);
    return [{ executable: "C:/Games/Fixture.exe", name: "Fixture Racer", publisher: "Fixture Studio", icon: "data:image/x-icon;base64,AAAB", antiCheats: ["BattlEye"], available: true },
      { executable: args.executables[1], name: "Other", publisher: "", icon: "javascript:alert(1)", antiCheats: [], available: false }];
  });
  ui.apply(profile);
  await new Promise(setImmediate);
  const all = node => [node, ...(node.children || []).flatMap(all)];
  const cards = $("#troll-game-list").children;
  const text = card => all(card).map(n => n.textContent).filter(Boolean);
  assert.deepEqual(asked, [["C:/Games/Fixture.exe", other]], "described once");
  assert.deepEqual(text(cards[0]), ["Fixture Racer", "Fixture Studio · Fixture.exe", "BattlEye"]);
  assert.deepEqual(text(cards[1]).slice(1), ["Other", "Other.exe", "trollGameMissing"]);
  assert.equal(all(cards[0]).find(n => n.className === "troll-game__icon").src, "data:image/x-icon;base64,AAAB");
  assert.ok(!all(cards[1]).some(n => n.src), "only icon data URLs from Relay are shown");
  assert.equal(cards[1].title, other.slice(4));
  assert.equal($("#troll-games-summary").textContent, "Fixture Racer, Other");
  const radio = all(cards[1]).find(n => n.type === "radio");
  radio.checked = true; radio.listeners.change();
  assert.equal($("#troll-binding-key").value, "");
  $("#troll-binding-kind").value = "jump"; $("#troll-binding-kind").listeners.change();
  assert.equal($("#troll-binding-key").value, "Space");
  assert.equal(ui.dirty(), false, "choosing a game to edit is not an edit");
});

test("a Protection card opens only its own section of the shared moderation page", () => {
  const { clearRouteFocus, focusRoute } = require("../gui/navigation-layout.mjs");
  const nodes = [];
  function el(tag, attrs = {}, ...children) {
    const node = { tagName: tag.toUpperCase(), attrs, children, open: false, classes: new Set(),
      classList: { add: (...c) => c.forEach(x => node.classes.add(x)), contains: x => node.classes.has(x),
        remove: (...c) => c.forEach(x => node.classes.delete(x)) },
      matches: sel => sel.split(", ").includes("." + attrs.class) };
    for (const child of children) child.parentElement = node;
    nodes.push(node);
    return node;
  }
  const words = el("details", { route: "words" }, el("summary"), el("div"));
  const review = el("details", { route: "review" });
  const save = el("div", { class: "settings-actions" });
  const stepOne = el("section", { focus: "images" }), toggle = el("label", { route: "images" }), advice = el("label");
  const ai = el("details", {}, el("summary"), stepOne, el("section", {}, toggle, advice));
  const intro = el("div"), form = el("form", {}, words, review, ai, save);
  const root = el("section", {}, intro, el("section", {}, el("header"), form));
  root.querySelectorAll = sel => {
    if (sel === ".is-focus-path, .is-focus-hidden") return nodes.filter(n => n.classes.has("is-focus-path") || n.classes.has("is-focus-hidden"));
    const route = sel.match(/data-setting-route="(\w+)"/)[1];
    return nodes.filter(n => n.attrs.route === route || n.attrs.focus === route);
  };
  const hidden = n => n.classes.has("is-focus-hidden");
  assert.equal(focusRoute(root, "images"), true);
  assert.deepEqual([intro, words, review, advice, ai.children[0]].map(hidden), [true, true, true, true, true]);
  assert.deepEqual([stepOne, toggle, ai, form, save].map(hidden), [false, false, false, false, false], "provider steps and the save row stay");
  assert.equal(ai.open, true);
  assert.equal(focusRoute(root, "missing"), false);

  clearRouteFocus(root);
  assert.equal(ai.open, false, "Back restores the disclosure opened by the image route");
  assert.ok(nodes.every(n => n.classes.size === 0));
  ai.open = true;
  focusRoute(root, "images");
  clearRouteFocus(root);
  assert.equal(ai.open, true, "Back preserves a disclosure the user had already opened");
  words.attrs.focus = "moderation"; review.attrs.focus = "moderation"; intro.attrs.focus = "moderation";
  assert.equal(focusRoute(root, "moderation", false), true);
  assert.deepEqual([intro, words, review, save].map(hidden), [false, false, false, false]);
  assert.equal(hidden(ai), true, "a section with its own card is left out of the level page");
  assert.equal(words.open || words.classes.has("is-focus-path"), false, "listed sections stay collapsible");
});
