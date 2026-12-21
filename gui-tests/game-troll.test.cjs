const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const { MAX_COOLDOWN_SECONDS, MAX_RAIN_EMOJIS, confirmedGame, cooldownUnit, emojiCodes, emojiImage, gameKeys, gameTrollSettings, initializeGameTroll, trollCatalog, trollReady } = require("../gui/game-troll.mjs");
const { runtimeMessage } = require("../gui/diagnostics.mjs");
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
    "weaponSwap", "dropItem", "exitVehicle", "shake", "look", "uTurn", "spin", "wheel", "ink", "emojiRain", "fakeAlert", "blackScreen"]);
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
  // Any full-screen game brings its standard keys, so a jump needs no listed key.
  const general = readyProfile("jump");
  assert.equal(trollReady(general, true), false);
  general.anyFullScreenGame = true;
  assert.equal(trollReady(general, true), true);
  assert.equal(trollReady(general, false), false);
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
  assert.match(html, /id="troll-binding-list"[^>]*aria-describedby="troll-layout-help"/);
  assert.match(html, /id="troll-effect-settings"[^>]*>\s*<summary>[^\n]*id="troll-effects-summary"/);
  for (const lang of Object.values(translations)) {
    assert.ok(lang.trollEffectsEnabled.includes("{count}"));
    assert.equal(runtimeMessage("trollExclusiveFullscreen", key => lang[key]), lang.trollExclusiveFullscreen);
    assert.notEqual(lang.trollExclusiveFullscreen, lang.trollForeground);
    for (const key of ["trollArmChannel", "trollArmRole", "trollArmEffect", "trollExclusiveFullscreen"]) assert.ok(lang[key]);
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
      focus() {}, reportValidity() { return true; }, querySelector() { return null; },
    };
  }
  // Autosave timers run only when a test flushes them.
  const timers = new Map();
  let nextTimer = 0;
  const clock = {
    setTimeout(fn) { timers.set(++nextTimer, fn); return nextTimer; },
    clearTimeout(id) { timers.delete(id); },
  };
  const flush = () => { const due = [...timers.values()]; timers.clear(); due.forEach(fn => fn()); };
  function $(id) { if (!nodes.has(id)) nodes.set(id, element()); return nodes.get(id); }
  const enabled = $("#troll-enabled"); enabled.type = "checkbox"; enabled.dataset.trollField = "enabled";
  const anyGame = $("#troll-any-full-screen"); anyGame.type = "checkbox"; anyGame.dataset.trollField = "anyFullScreenGame";
  const previous = global.document;
  global.document = { createElement: element };
  t.after(() => {
    if (previous === undefined) delete global.document;
    else global.document = previous;
  });
  const ui = initializeGameTroll({ $, $$: () => [enabled, anyGame], t: key => key === "trollEffectsEnabled" ? "{count} enabled" : key, getBootstrap: () => boot, visible: () => true,
    invoke, setSaveState(el, state) { el.dataset.state = state; }, onConfigChanged() {},
    queueConfigSave: job => job(), clock });
  return { $, enabled, ui, timers, flush };
}

test("arm hints report the missing requirement and count enabled effects independently of compatibility", async t => {
  const boot = { config: {} };
  const { $, ui } = simulatedPanel(t, boot, async () => ({ armed: false, busy: false, inputAvailable: false }));
  const profile = { ...readyProfile("jump"), games: [], anyFullScreenGame: true };
  for (const [changes, hint] of [
    [{ enabled: false }, "trollEnable"],
    [{ allowedChannelIds: [] }, "trollArmChannel"],
    [{ allowedRoleIds: [] }, "trollArmRole"],
    [{ anyFullScreenGame: false }, "trollNeedsGame"],
    [{}, "trollInputUnavailable"],
    [{ effects: [] }, "trollArmEffect"],
  ]) {
    ui.apply({ ...profile, ...changes });
    await ui.refresh();
    assert.equal($("#troll-arm").disabled, true);
    assert.equal($("#troll-arm-hint").textContent, hint);
    assert.equal($("#troll-effects-summary").textContent, changes.effects ? "0 enabled" : "1 enabled");
  }
  const ink = $("#troll-effect-list").children.find(row => row.dataset.trollEffect === "ink");
  const box = ink.children[0].children[1].children[0];
  box.checked = true; box.listeners.change();
  assert.equal($("#troll-effects-summary").textContent, "1 enabled");
  assert.equal($("#troll-arm-hint").hidden, true);
  box.checked = false; box.listeners.change();
  assert.equal($("#troll-effects-summary").textContent, "0 enabled");
  assert.equal($("#troll-arm-hint").textContent, "trollArmEffect");
});

test("visual effects require a listed game or any full-screen game even without input", async t => {
  const { $, ui } = simulatedPanel(t, { config: {} }, async () => ({ armed: false, busy: false, inputAvailable: false }));
  ui.apply({ ...readyProfile("ink"), games: [] });
  await ui.refresh();
  const anyGame = $("#troll-any-full-screen");
  for (const anyFullScreenGame of [false, true, false]) {
    anyGame.checked = anyFullScreenGame;
    anyGame.listeners.change();
    const row = $("#troll-effect-list").children.find(item => item.dataset.trollEffect === "ink");
    const hint = row.children[0].children[0].children.find(item => item.className === "troll-effect__where");
    assert.equal(hint.textContent, anyFullScreenGame ? "trollWorksEverywhere" : "trollNeedsGame");
    assert.equal($("#troll-arm-hint").hidden, anyFullScreenGame);
  }
});

test("stay armed follows Relay after a save and after Windows input recovers", async t => {
  const profile = { ...readyProfile("shake"), games: [], anyFullScreenGame: true, stayArmed: true };
  const boot = { config: { gameTroll: profile } };
  let available = false;
  const { $, ui } = simulatedPanel(t, boot, async name => {
    assert.equal(name, "get_game_troll_status");
    return { armed: available, busy: false, inputAvailable: available };
  });
  ui.apply(profile);
  await ui.refresh();
  assert.equal($("#troll-arm-hint").textContent, "trollInputUnavailable");
  available = true;
  await ui.refresh();
  assert.equal($("#troll-live-state").textContent, "trollArmed");
  available = false;
  ui.apply({ ...profile, effects: [] });
  await new Promise(setImmediate);
  assert.equal($("#troll-arm-hint").textContent, "trollArmEffect");
  available = true;
  ui.apply(profile);
  await new Promise(setImmediate);
  assert.equal($("#troll-live-state").textContent, "trollArmed");
  assert.equal($("#troll-stop").disabled, false);
});

test("local arming, stopping and Panic use volatile state and keep unsaved owner edits", async t => {
  const calls = [];
  const boot = { config: { gameTroll: readyProfile("ink") }, bot: { connected: false } };
  let armed = false, delayedArm = null;
  const { $, enabled, ui, timers, flush } = simulatedPanel(t, boot, async (name, args) => {
    calls.push([name, args]);
    if (name === "save_game_troll_settings") return { gameTroll: args.settings };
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
  assert.equal($("#troll-arm-hint").hidden, true);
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
  assert.equal(ui.dirty(), false, "a change made elsewhere replaces the pending edit");
  assert.equal(timers.size, 0);
  enabled.checked = false; enabled.listeners.change();
  assert.equal(calls.some(([name]) => name === "save_game_troll_settings"), false, "the save waits for a pause");
  flush();
  await new Promise(setImmediate);
  const [, saved] = calls.find(([name]) => name === "save_game_troll_settings");
  assert.equal(saved.settings.enabled, false);
  assert.equal(ui.dirty(), false);
  assert.equal($("#troll-arm").disabled, true);
  assert.equal($("#troll-arm-hint").hidden, false, "a blocked Arm button says why");
  assert.equal($("#troll-arm-hint").textContent, "trollEnable");
  boot.outputsPaused = true; await ui.refresh(true);
  assert.equal($("#troll-arm-hint").textContent, "livePanicActive");
  delete boot.outputsPaused;
  // This simulated panel has no access fields; fill them so the save keeps a ready profile.
  $("#troll-channels").value = "345678901234567890"; $("#troll-roles").value = "234567890123456789";
  enabled.checked = true; enabled.listeners.change(); flush();
  for (let tick = 0; tick < 3; tick++) await new Promise(setImmediate);
  assert.equal($("#troll-arm-hint").hidden, true);
  assert.equal($("#troll-arm").disabled, false);
  let resolveArm;
  delayedArm = new Promise(resolve => { resolveArm = resolve; });
  $("#troll-arm").listeners.click();
  ui.panic();
  resolveArm({ armed: true, busy: false, inputAvailable: false });
  await new Promise(setImmediate);
  assert.equal($("#troll-live-state").textContent, "trollDisarmed");
  assert.ok(!Object.hasOwn(boot.config.gameTroll, "armed"));
});

test("the emoji rain takes Discord emojis picked from the server or pasted from any server", async t => {
  const pog = "<:pog:123456789012345678>", dance = "<a:dance_2:12345678901234567>";
  assert.equal(emojiImage(pog), "https://cdn.discordapp.com/emojis/123456789012345678.webp?size=128&animated=false");
  assert.equal(emojiImage(dance), "https://cdn.discordapp.com/emojis/12345678901234567.webp?size=128&animated=true");
  for (const bad of ["🍀", "<:x:123456789012345678>", "<:pog:123>", "<:po-g:123456789012345678>"]) assert.equal(emojiImage(bad), null);
  assert.deepEqual(emojiCodes(`hi ${pog} ${pog} ${dance} <:bad:1>`), [pog, dance]);
  assert.equal(emojiCodes(Array.from({ length: MAX_RAIN_EMOJIS + 10 }, (_, n) => `<:e${n}:1234567890123456${String(n).padStart(2, "0")}>`).join("")).length, MAX_RAIN_EMOJIS);
  assert.equal(MAX_RAIN_EMOJIS, 50);

  const profile = readyProfile("emojiRain");
  profile.rainStyle = "discord";
  const boot = { config: { gameTroll: profile } }, calls = [];
  const { $, ui, flush } = simulatedPanel(t, boot, async (name, args) => {
    calls.push([name, args]);
    if (name === "get_game_troll_emojis") return [pog, "not an emoji"];
    if (name === "save_game_troll_settings") return { gameTroll: args.settings };
    return { armed: false, busy: false, inputAvailable: true };
  });
  ui.apply(profile);
  assert.equal($("#troll-rain").hidden, false);
  assert.equal($("#troll-rain-discord").hidden, false);
  $("#troll-rain-load").listeners.click();
  await new Promise(setImmediate);
  const [button] = $("#troll-rain-server").children;
  assert.equal($("#troll-rain-server").children.length, 1, "only valid emoji codes are offered");
  assert.equal(button.children[0].src, emojiImage(pog));
  button.listeners.click();
  assert.equal(button.ariaPressed, "true");
  $("#troll-rain-emojis").value = `${pog} ${dance}`; $("#troll-rain-emojis").listeners.input();
  flush();
  await new Promise(setImmediate);
  const [, saved] = calls.find(([name]) => name === "save_game_troll_settings");
  assert.deepEqual(saved.settings.rainEmojis, [pog, dance]);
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

  const all = node => [node, ...(node.children || []).flatMap(all)];
  const rows = () => $("#troll-effect-list").children.filter(node => node.className === "troll-effect");
  const row = kind => rows().find(node => node.dataset.trollEffect === kind);
  const where = kind => all(row(kind)).find(node => node.className === "troll-effect__where").textContent;
  const toggle = kind => all(row(kind)).find(node => node.type === "checkbox");
  function checkRows(blocked) {
    assert.deepEqual(rows().map(node => node.dataset.trollEffect).sort(), Object.keys(trollCatalog).sort());
    for (const node of rows()) {
      const kind = node.dataset.trollEffect;
      assert.equal(where(kind) === "trollInputOff", blocked && trollCatalog[kind].control !== "visual", kind);
    }
  }

  await ui.refresh();
  assert.equal($("#troll-arm").disabled, false);
  assert.equal($("#troll-capability").hidden, true);
  checkRows(false);
  assert.deepEqual(["jump", "forward", "shake", "ink"].map(where), ["trollWorksIn", "trollNeedsGame", "trollWorksIn", "trollWorksEverywhere"]);
  assert.deepEqual(["jump", "forward", "ink"].map(kind => toggle(kind).checked), [true, false, false]);
  const tuned = () => $("#troll-effect-tuning-list").children;
  assert.deepEqual(tuned().map(node => node.dataset.trollEffect), ["jump"], "one names-and-timings row per enabled effect");
  assert.equal($("#troll-effect-tuning").hidden, false);
  assert.notEqual(tuned()[0].children[2].className, "troll-tuning__fixed", "a jump repeats for a set time");
  assert.ok(rows().every(node => node.children.length === 1), "the catalogue itself is one line per effect");
  for (const kind of ["forward", "shake"]) assert.equal(toggle(kind).disabled, false, kind);
  assert.equal($("#troll-roulette-input-notice").hidden, true);

  inputAvailable = false;
  await ui.refresh();
  assert.equal($("#troll-arm").disabled, true);
  assert.equal($("#troll-capability").hidden, false);
  assert.equal($("#troll-capability").textContent, "trollNoInput");
  assert.equal($("#troll-roulette-input-notice").hidden, false);
  checkRows(true);
  assert.equal(toggle("forward").disabled, true);
  assert.equal(toggle("jump").disabled, false, "an unavailable saved action can still be switched off");
  assert.equal(toggle("ink").disabled, false);

  inputAvailable = true;
  await ui.refresh();
  assert.equal($("#troll-arm").disabled, false);
  assert.equal($("#troll-roulette-input-notice").hidden, true);
  checkRows(false);

  toggle("ink").checked = true; toggle("ink").listeners.change();
  assert.equal(ui.dirty(), true);
  assert.deepEqual(tuned().map(node => node.dataset.trollEffect), ["jump", "ink"]);
  const name = tuned()[1].children.find(node => node.type === "text");
  assert.equal(name.value, "trollInk", "a new effect starts with its catalogue name");
  assert.equal(name.required, true);
  assert.equal(name.ariaLabel, "trollInk · trollDiscordName");
  toggle("jump").checked = false; toggle("jump").listeners.change();
  toggle("ink").checked = false; toggle("ink").listeners.change();
  assert.equal($("#troll-effect-tuning").hidden, true, "no table without an enabled effect");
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
  const binding = kind => $("#troll-binding-list").children.find(row => row.children[0].textContent === trollCatalog[kind].label).children[1];
  assert.equal(binding("jump").value, "");
  const radio = all(cards[1]).find(n => n.type === "radio");
  radio.checked = true; radio.listeners.change();
  assert.deepEqual(["forward", "jump"].map(kind => binding(kind).value), ["", "Space"]);
  assert.equal($("#troll-standard-keys").hidden, true, "no standard keys for an unknown game");
  assert.equal(ui.dirty(), false, "choosing a game to edit is not an edit");
  binding("forward").value = "W"; binding("forward").listeners.change();
  assert.equal(ui.dirty(), true);
});

test("a known game shows its real name, not the engine or launcher its file reports", async t => {
  const profile = readyProfile("ink");
  profile.games[0].executable = "C:/Epic/FortniteClient-Win64-Shipping.exe";
  const { $, ui } = simulatedPanel(t, { config: { gameTroll: profile } }, async (name, args) => name === "describe_game_troll_games"
    ? [{ executable: args.executables[0], name: "Unreal Engine", publisher: "Epic Games, Inc.", icon: "", antiCheats: [], available: true }]
    : { armed: false, busy: false, inputAvailable: true });
  ui.apply(profile);
  await new Promise(setImmediate);
  const name = $("#troll-game-list").children[0].children[2].children[0];
  assert.equal(name.textContent, "Fortnite");
  assert.equal($("#troll-games-summary").textContent, "Fortnite");
  assert.equal($("#troll-standard-keys").hidden, false);
});

test("known games get their standard keys and an owner key for another action stays", () => {
  const { applyPreset, gamePresets, presetFor, usable } = require("../gui/game-troll.mjs");
  for (const exe of [String.raw`C:\Games\GTA5_Enhanced.exe`, "D:/Rockstar/GTA5.exe", String.raw`\\?\E:\RDR2\RDR2.exe`]) assert.ok(presetFor(exe), exe);
  for (const exe of ["C:/Games/notepad.exe", "C:/Games/constructor", "C:/Games/__proto__", ""]) assert.equal(presetFor(exe), null, exe);
  for (const [file, preset] of Object.entries(gamePresets)) {
    assert.equal(file, file.toLowerCase(), "lookups are lowercase");
    assert.ok(preset.name, file);
    for (const [kind, key] of Object.entries(preset.bindings)) {
      assert.equal(trollCatalog[kind].control, "key", kind);
      assert.ok(gameKeys.includes(key), key);
    }
    for (const digit of preset.weaponDigits || []) assert.ok(Number.isInteger(digit) && digit >= 0 && digit <= 9, file);
  }
  assert.equal(presetFor("C:/Epic/Fortnite/FortniteClient-Win64-Shipping.exe").name, "Fortnite", "not the engine name");
  assert.equal(presetFor("C:/Epic/Fortnite/FortniteClient-Win64-Shipping.exe").bindings.dance, "B", "Fortnite's emote key");
  assert.equal(presetFor("D:/Steam/Arc Raiders/PioneerGame.exe").name, "ARC Raiders", "not the launcher name");
  assert.deepEqual(presetFor("F:/Steam/Battlefield 6/bf6.exe").weaponDigits, [1, 2]);
  assert.equal(presetFor("E:/RE4/re4.exe").bindings.jump, undefined, "a game without a jump gets none");
  assert.equal(presetFor("E:/FH5/ForzaHorizon5.exe").turnDistance, undefined, "no mouse camera, no turn distance");
  const fortnite = { executable: "C:/Epic/FortniteClient-Win64-Shipping.exe", bindings: {}, weaponDigits: [], turnDistance: -420, lookDistance: 0 };
  applyPreset(fortnite);
  assert.deepEqual([fortnite.turnDistance, fortnite.lookDistance], [-420, 400], "a tuned distance stays, an unset one is filled");
  for (const kind of ["look", "uTurn", "spin"]) assert.equal(usable(kind, fortnite, true), true, kind);
  const rdr2 = { executable: "C:/Games/RDR2.exe", bindings: { dance: "G", jump: "Shift" }, weaponDigits: [], turnDistance: 0, lookDistance: 0 };
  assert.equal(applyPreset(rdr2), true);
  assert.deepEqual(rdr2.bindings, { dance: "G", jump: "Space", forward: "W", back: "S", strafeLeft: "A", strafeRight: "D", surprisePause: "Escape", exitVehicle: "F" });
  assert.deepEqual(rdr2.weaponDigits, []);
  const gta = { executable: "C:/Games/GTA5_Enhanced.exe", bindings: {}, weaponDigits: [], turnDistance: 0, lookDistance: 0 };
  applyPreset(gta);
  assert.deepEqual(gta.weaponDigits, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
  gta.bindings.forward = "Z"; gta.weaponDigits.pop();
  assert.equal(presetFor(gta.executable).bindings.forward, "W", "editing a game never changes the preset");
  assert.equal(presetFor(gta.executable).weaponDigits.length, 9);
  for (const kind of ["forward", "jump", "surprisePause", "weaponSwap"]) assert.equal(usable(kind, gta, true), true, kind);
  assert.equal(usable("forward", gta, false), false);
  assert.equal(applyPreset({ executable: "C:/Games/notepad.exe", bindings: {} }), false);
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

test("cooldowns show in a whole unit up to days and save in seconds", async t => {
  assert.deepEqual([0, 45, 90, 120, 7200, 5400, 86400, 7 * 86400].map(seconds => cooldownUnit(seconds)), [1, 1, 1, 60, 3600, 60, 86400, 86400]);
  assert.equal(cooldownUnit(7200, 60), 60, "the unit the owner picked stays while the number is whole");
  assert.equal(cooldownUnit(90, 60), 1);
  assert.equal(MAX_COOLDOWN_SECONDS, 365 * 86400);
  const profile = readyProfile("ink");
  profile.memberCooldownSeconds = 7 * 86400;
  profile.effects[0].cooldownSeconds = 120;
  const boot = { config: { gameTroll: profile }, bot: { connected: false } };
  const saved = [];
  const { $, ui, flush } = simulatedPanel(t, boot, async (name, args) => {
    if (name === "save_game_troll_settings") { saved.push(args.settings); return { gameTroll: args.settings }; }
    return { armed: false, busy: false, inputAvailable: true };
  });
  ui.apply(profile);
  const member = $("#troll-member"), unit = $("#troll-member-unit");
  assert.deepEqual([member.value, unit.value, member.max], ["7", "86400", "365"]);
  assert.deepEqual(unit.children.map(option => [option.value, option.textContent]),
    [["1", "trollUnitSeconds"], ["60", "trollUnitMinutes"], ["3600", "trollUnitHours"], ["86400", "trollUnitDays"]]);
  assert.equal(unit.ariaLabel, "trollMemberCooldown · trollCooldownUnit");
  const cell = $("#troll-effect-tuning-list").children[0].children[3];
  assert.equal(cell.className, "troll-cooldown");
  assert.deepEqual(cell.children.map(node => node.value), ["2", "60"]);
  member.valueAsNumber = 2; unit.value = "3600"; unit.listeners.change();
  assert.equal(member.max, "8760");
  await flush();
  assert.equal(saved.at(-1).memberCooldownSeconds, 7200);
  assert.deepEqual([member.value, unit.value], ["2", "3600"], "saving keeps the picked unit");
});

test("an emptied number keeps its last valid value, so later saves still go out", async t => {
  const profile = readyProfile("ink");
  const duration = profile.effects[0].durationSeconds;
  const boot = { config: { gameTroll: profile }, bot: { connected: false } };
  const saved = [];
  const { $, ui, flush } = simulatedPanel(t, boot, async (name, args) => {
    if (name === "save_game_troll_settings") { saved.push(args.settings); return { gameTroll: args.settings }; }
    return { armed: false, busy: false, inputAvailable: true };
  });
  ui.apply(profile);
  const field = $("#troll-effect-tuning-list").children[0].children[2];
  field.valueAsNumber = NaN; field.listeners.input();
  await flush();
  assert.equal(saved.at(-1).effects[0].durationSeconds, duration);
});

test("duration advice matches the 30 second limit in every language", () => {
  for (const lang of Object.values(translations)) {
    assert.equal(lang.trollInvalidEffect.match(/30/g)?.length, 2);
  }
});
