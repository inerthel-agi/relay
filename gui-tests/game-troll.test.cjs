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
  assert.equal(pageMetadata.gameTroll.parent, "features");
  assert.ok(html.includes('data-go-to-page="gameTroll"'));
  for (const route of ["trollGames", "trollAccessSettings", "trollEffects", "trollRouletteSettings", "trollLive"]) {
    assert.ok(html.includes('id="' + pageMetadata[route].target + '"'));
    assert.ok(html.includes('data-setting-route="' + route + '"'));
  }
  for (const lang of Object.values(translations)) {
    for (const a of Object.values(trollCatalog)) assert.ok(lang[a.label]);
    for (const key of ["trollGameRisk", "trollCloseRisk", "trollSystemLimits", "trollVisualLimits", "trollNoInput"]) assert.ok(lang[key]);
    assert.ok(lang.trollCountdown.includes("{seconds}"));
    assert.ok(lang.trollDone.includes("{time}"));
    assert.deepEqual(lang.trollAnnouncement.match(/\{\w+\}/g), ["{effect}"]);
  }
});

test("local arming, stopping and Panic use volatile state and keep unsaved owner edits", async () => {
  const nodes = new Map(), calls = [];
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
  const boot = { config: { gameTroll: readyProfile("ink") }, bot: { connected: false } };
  let armed = false, delayedArm = null;
  const previous = global.document; global.document = { createElement: element };
  try {
    const ui = initializeGameTroll({ $, $$: () => [enabled], t: key => key, getBootstrap: () => boot, visible: () => true,
      invoke: async (name, args) => {
        calls.push([name, args]);
        if (name === "set_game_troll_armed") {
          armed = args.armed;
          if (armed && delayedArm) return delayedArm;
        }
        return { armed, busy: false, inputAvailable: false };
      }, setSaveState(el, state) { el.dataset.state = state; }, onConfigChanged() {} });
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
  } finally { if (previous === undefined) delete global.document; else global.document = previous; }
});
