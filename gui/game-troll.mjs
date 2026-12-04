import { runtimeMessage } from "./diagnostics.mjs";
import { confirmInline } from "./modules.mjs";
import { parseDiscordIdList } from "./privacy-filters.mjs";

export const trollCatalog = {
  forward: { label: "trollForward", seconds: 1, control: "key", timed: true }, back: { label: "trollBack", seconds: 1, control: "key", timed: true },
  strafeLeft: { label: "trollStrafeLeft", seconds: 1, control: "key", timed: true }, strafeRight: { label: "trollStrafeRight", seconds: 1, control: "key", timed: true },
  jump: { label: "trollJump", seconds: 1, control: "key" }, dance: { label: "trollDance", seconds: 2, control: "key", timed: true },
  surprisePause: { label: "trollSurprisePause", seconds: 1, control: "key" }, weaponSwap: { label: "trollWeaponSwap", seconds: 1, control: "digits" },
  dropItem: { label: "trollDropItem", seconds: 1, control: "key" }, shake: { label: "trollShake", seconds: 2, control: "mouse", timed: true },
  look: { label: "trollLook", seconds: 1, control: "lookDistance" }, uTurn: { label: "trollUTurn", seconds: 1, control: "turnDistance" },
  spin: { label: "trollSpin", seconds: 2, control: "turnDistance", timed: true }, wheel: { label: "trollWheel", seconds: 2, control: "mouse", timed: true },
  ink: { label: "trollInk", seconds: 5, control: "visual", timed: true }, emojiRain: { label: "trollEmoji", seconds: 5, control: "visual", timed: true },
  fakeAlert: { label: "trollFakeAlert", seconds: 3, control: "visual", timed: true },
};

export const gameKeys = [
  ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight",
  "Space", "Shift", "Control", "Tab", "Escape",
];
const keyCaptions = { ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→", Control: "Ctrl", Escape: "Esc" };

export function gameTrollSettings(saved) {
  return structuredClone({
    enabled: false, liveOnly: false, allowedChannelIds: [], allowedRoleIds: [],
    globalCooldownSeconds: 10, memberCooldownSeconds: 30, rouletteEnabled: false, rouletteName: "",
    rouletteGlobalCooldownSeconds: 60, rouletteMemberCooldownSeconds: 120, rouletteClosePercent: 1,
    games: [], effects: [], ...saved,
  });
}

export function trollReady(settings, inputAvailable) {
  if (!settings?.enabled || !settings.allowedChannelIds?.length || !settings.allowedRoleIds?.length) return false;
  return settings.effects?.some(effect => {
    const control = trollCatalog[effect.kind]?.control;
    if (!effect.enabled || !effect.name?.trim() || !control) return false;
    return settings.games?.some(game => {
      if (!game.executable) return false;
      if (control === "visual") return true;
      if (!inputAvailable) return false;
      if (control === "key") return gameKeys.includes(game.bindings?.[effect.kind]);
      if (control === "digits") return game.weaponDigits?.some(n => Number.isInteger(n) && n >= 0 && n <= 9);
      if (control === "turnDistance" || control === "lookDistance") return Number.isInteger(game[control]) && game[control] !== 0 && Math.abs(game[control]) <= 2000;
      return true;
    });
  }) || false;
}

function identity(settings) {
  return JSON.stringify(settings, (_, value) => value && typeof value === "object" && !Array.isArray(value)
    ? Object.fromEntries(Object.keys(value).sort().map(key => [key, value[key]])) : value);
}

function option(value, text, key) {
  const node = document.createElement("option"); node.value = value; node.textContent = text;
  if (key) node.dataset.i18n = key;
  return node;
}

export async function confirmedGame(confirm, pick) {
  return await confirm() ? await pick() : null;
}

export function initializeGameTroll({ $, $$, t, invoke, setSaveState, queueConfigSave, getBootstrap, onConfigChanged, visible }) {
  const form = $("#troll-form"), save = $("#troll-save"), revert = $("#troll-revert"), saveState = $("#troll-save-state");
  const fields = $$("[data-troll-field]"), arm = $("#troll-arm"), stop = $("#troll-stop");
  const game = $("#troll-game-list"), add = $("#troll-add-game"), remove = $("#troll-remove-game");
  const effect = $("#troll-effect"), active = $("#troll-effect-enabled"), effectName = $("#troll-effect-name");
  const duration = $("#troll-effect-duration"), cooldown = $("#troll-effect-cooldown");
  const binding = $("#troll-binding-kind"), key = $("#troll-binding-key"), digits = $("#troll-digits");
  const look = $("#troll-look-distance"), turn = $("#troll-turn-distance");
  let saved = null, latest = null, draft = gameTrollSettings();
  let selectedGame = 0, selectedEffect = "forward", selectedBinding = "forward";
  const details = new Map();
  let describing = false;
  const focusGame = () => (game.querySelector?.("input:checked") || add).focus();
  let edited = false, saving = false, stale = false, editVersion = 0;
  let status = null, refreshing = false, commanding = false, statusVersion = 0;

  function mark() {
    edited = true; editVersion++;
    setSaveState(saveState, "unsaved");
    renderStatus();
  }

  function renderStatus() {
    const data = getBootstrap(), available = status?.inputAvailable === true;
    const ready = trollReady(saved, available);
    const state = !status ? "trollStatusUnknown" : status.busy ? "trollBusy" :
      status.armed ? "trollArmed" : "trollDisarmed";
    $("#troll-live-state").textContent = t(state);
    const capability = $("#troll-capability");
    capability.hidden = available;
    if (!available) capability.textContent = t(status ? "trollNoInput" : "trollStatusUnknown");
    arm.disabled = !status || commanding || saving || edited || !ready ||
      Boolean(data?.outputsPaused) || status.armed || status.busy;
    stop.disabled = commanding || Boolean(status && !status.armed && !status.busy);
    save.disabled = !edited || saving || stale;
    revert.disabled = !edited || saving;
    const unavailable = !available && trollCatalog[selectedEffect].control !== "visual";
    $("#troll-kind-notice").hidden = !status || !unavailable;
    $("#troll-roulette-input-notice").hidden = status?.inputAvailable !== false;
    // An unavailable saved action can still be switched off.
    active.disabled = unavailable && !active.checked;
  }

  function newEffect() {
    const { label, seconds } = trollCatalog[selectedEffect];
    return { kind: selectedEffect, enabled: false, name: t(label), durationSeconds: seconds, cooldownSeconds: 10 };
  }

  function fillEffect() {
    const item = draft.effects.find(e => e.kind === selectedEffect) || newEffect();
    active.checked = item.enabled;
    effectName.value = item.name;
    duration.value = String(item.durationSeconds);
    cooldown.value = String(item.cooldownSeconds);
    const timed = Boolean(trollCatalog[selectedEffect].timed);
    $("#troll-effect-duration-row").hidden = !timed; duration.disabled = !timed;
    renderStatus();
  }

  function describeGames() {
    const missing = draft.games.map(g => g.executable).filter(path => !details.has(path));
    if (!missing.length || describing) return;
    describing = true;
    Promise.resolve(invoke("describe_game_troll_games", { executables: missing }))
      .then(list => { for (const path of missing) details.set(path, (Array.isArray(list) && list.find(info => info?.executable === path)) || null); })
      .catch(() => { for (const path of missing) details.set(path, null); })
      .finally(() => { describing = false; fillGame(); });
  }

  function node(tag, className, text) {
    const item = document.createElement(tag); item.className = className;
    if (text) item.textContent = text;
    return item;
  }

  function gameCard(item, index) {
    const info = details.get(item.executable), path = item.executable.replace(/^\\\\\?\\/, "");
    const file = path.split(/[\\/]/).pop(), name = info?.name || file.replace(/\.exe$/i, "");
    const card = node("label", "troll-game"), radio = node("input", "troll-game__radio");
    radio.type = "radio"; radio.name = "troll-game"; radio.value = String(index); radio.checked = index === selectedGame;
    radio.addEventListener("change", () => { if (radio.checked) { selectedGame = index; fillGame(); } });
    let icon;
    if (info?.icon?.startsWith("data:image/x-icon;base64,")) { icon = node("img", "troll-game__icon"); icon.src = info.icon; icon.alt = ""; }
    else icon = node("span", "troll-game__icon troll-game__icon--empty", name.slice(0, 1).toUpperCase());
    const text = node("span", "troll-game__text");
    text.append(node("strong", "troll-game__name", name), node("small", "troll-game__meta", [info?.publisher, file].filter(Boolean).join(" · ")));
    const checks = node("span", "troll-game__checks");
    if (info?.antiCheats?.length) checks.append(...info.antiCheats.map(label => node("span", "troll-game__ac", label)));
    else if (info) checks.append(node("span", "troll-game__ac troll-game__ac--none", t(info.available ? "trollNoAntiCheat" : "trollGameMissing")));
    card.title = path;
    card.append(radio, icon, text, checks);
    return card;
  }

  function fillGame() {
    const focused = typeof game.contains === "function" && game.contains(document.activeElement);
    selectedGame = Math.max(0, Math.min(selectedGame, draft.games.length - 1));
    game.replaceChildren(...draft.games.map(gameCard));
    if (!draft.games.length) game.append(node("p", "troll-games__empty", t("trollNoGames")));
    if (focused) focusGame();
    $("#troll-games-summary").textContent = draft.games.map(g => details.get(g.executable)?.name || g.executable.split(/[\\/]/).pop()).join(", ");
    describeGames();
    const item = draft.games[selectedGame];
    remove.disabled = !item;
    $("#troll-bindings").disabled = !item;
    key.value = item?.bindings?.[selectedBinding] || "";
    look.value = String(item?.lookDistance ?? 0);
    turn.value = String(item?.turnDistance ?? 0);
    for (const box of digits.querySelectorAll("input")) box.checked = item?.weaponDigits?.includes(Number(box.value)) || false;
  }

  function fillFields() {
    for (const field of fields) {
      const value = draft[field.dataset.trollField];
      if (field.type === "checkbox") field.checked = value;
      else field.value = Array.isArray(value) ? value.join(", ") : String(value);
    }
    fillGame(); fillEffect();
  }

  function fillEffectChoices() {
    effect.replaceChildren(...Object.entries(trollCatalog).map(([id, item]) => {
      const unavailable = item.control !== "visual" && status?.inputAvailable === false;
      return option(id, t(item.label) + (unavailable ? " · " + t("trollInputOff") : ""), item.label);
    }));
    effect.value = selectedEffect;
  }

  function applyLanguage() {
    const choices = Object.entries(trollCatalog);
    fillEffectChoices();
    binding.replaceChildren(...choices.filter(([, entry]) => entry.control === "key").map(([id, { label }]) => option(id, t(label), label)));
    binding.value = selectedBinding;
    key.replaceChildren(option("", t("liveUnassigned")), ...gameKeys.map(code => option(code, code === "Space" ? t("trollSpace") : keyCaptions[code] || code)));
    fillGame(); fillEffect();
  }

  function load(value) {
    saved = gameTrollSettings(value);
    latest = saved;
    draft = gameTrollSettings(saved);
    edited = stale = false;
    fillFields();
  }

  function apply(value) {
    const incoming = gameTrollSettings(value);
    latest = incoming;
    if (saved && identity(incoming) === identity(saved)) return;
    if (saved && status) {
      statusVersion++;
      useStatus({ ...status, armed: false, busy: false });
    }
    if (edited) {
      if (!saving) {
        stale = true;
        setSaveState(saveState, "error", t("trollSettingsChanged"));
        renderStatus();
      }
    } else load(incoming);
  }

  function useStatus(value) {
    const previousInput = status?.inputAvailable;
    status = typeof value?.armed === "boolean" && typeof value?.busy === "boolean" && typeof value?.inputAvailable === "boolean" ? value : null;
    const data = getBootstrap();
    const changed = previousInput !== status?.inputAvailable;
    if (data) data.gameTrollStatus = status;
    renderStatus();
    if (changed) { fillEffectChoices(); onConfigChanged(); }
  }

  async function refresh(force = false) {
    if (!getBootstrap() || (!force && !visible()) || refreshing || commanding) return;
    refreshing = true;
    const before = statusVersion;
    try {
      const value = await invoke("get_game_troll_status");
      if (before === statusVersion) useStatus(value);
    } catch { if (before === statusVersion) useStatus(null); }
    finally { refreshing = false; }
  }

  async function setArmed(armed) {
    if (commanding || (armed && arm.disabled)) return;
    commanding = true;
    const before = ++statusVersion;
    renderStatus();
    try {
      const value = await invoke("set_game_troll_armed", { armed });
      if (before === statusVersion) useStatus(value);
    } catch (error) {
      if (before === statusVersion) {
        setSaveState($("#troll-live-error"), "error", runtimeMessage(String(error), t));
        useStatus(null);
      }
    } finally { commanding = false; renderStatus(); }
  }

  arm.addEventListener("click", () => { $("#troll-live-error").textContent = ""; void setArmed(true); });
  stop.addEventListener("click", () => { $("#troll-live-error").textContent = ""; void setArmed(false); });

  for (const field of fields) {
    const update = () => {
      const name = field.dataset.trollField;
      if (name !== "allowedChannelIds" && name !== "allowedRoleIds") {
        draft[name] = field.type === "checkbox" ? field.checked : field.type === "number" ? field.valueAsNumber : field.value;
      }
      mark();
    };
    field.addEventListener(field.type === "checkbox" ? "change" : "input", update);
  }

  for (let n = 0; n <= 9; n++) {
    const label = document.createElement("label"), box = document.createElement("input");
    box.type = "checkbox"; box.value = String(n); label.append(box, " " + n); digits.append(label);
    box.addEventListener("change", () => {
      const item = draft.games[selectedGame]; if (!item) return;
      item.weaponDigits = [...digits.querySelectorAll("input:checked")].map(node => Number(node.value));
      mark();
    });
  }
  binding.addEventListener("change", () => { selectedBinding = binding.value; fillGame(); });
  key.addEventListener("change", () => {
    const item = draft.games[selectedGame]; if (!item) return;
    if (key.value) item.bindings[selectedBinding] = key.value;
    else delete item.bindings[selectedBinding];
    mark();
  });
  for (const [field, prop] of [[look, "lookDistance"], [turn, "turnDistance"]]) {
    field.addEventListener("input", () => { if (draft.games[selectedGame]) { draft.games[selectedGame][prop] = field.valueAsNumber; mark(); } });
  }
  add.addEventListener("click", async () => {
    if (add.disabled) return;
    add.disabled = true;
    try {
      const executable = await confirmedGame(
        () => confirmInline($("#troll-game-confirmation"), t, "trollGameRisk", "trollChooseExe", add),
        () => invoke("pick_game_troll_game"));
      if (!executable) return;
      const normalize = path => path.replace(/^\\\\\?\\/, "").replaceAll("/", "\\").toLowerCase();
      if (draft.games.some(item => normalize(item.executable) === normalize(executable))) {
        setSaveState(saveState, "error", t("trollInvalidGame")); return;
      }
      draft.games.push({ executable, bindings: {}, weaponDigits: [], turnDistance: 0, lookDistance: 0 });
      selectedGame = draft.games.length - 1;
      fillGame(); mark(); focusGame();
    } catch (error) { setSaveState(saveState, "error", runtimeMessage(String(error), t)); }
    finally { add.disabled = false; }
  });
  remove.addEventListener("click", () => {
    if (!draft.games[selectedGame]) return;
    draft.games.splice(selectedGame, 1); fillGame(); mark(); focusGame();
  });
  effect.addEventListener("change", () => { selectedEffect = effect.value; fillEffect(); });
  for (const field of [active, effectName, duration, cooldown]) {
    field.addEventListener(field === active ? "change" : "input", () => {
      let item = draft.effects.find(entry => entry.kind === selectedEffect);
      if (!item) { item = newEffect(); draft.effects.push(item); }
      item.enabled = active.checked; item.name = effectName.value;
      item.durationSeconds = duration.valueAsNumber; item.cooldownSeconds = cooldown.valueAsNumber;
      mark();
    });
  }

  revert.addEventListener("click", () => {
    load(latest); saveState.textContent = ""; saveState.dataset.state = "";
  });
  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (!edited || saving || stale) return;
    const invalid = form.querySelector("input:invalid, select:invalid");
    if (invalid) {
      const details = invalid.closest("details");
      if (details) details.open = true;
      invalid.focus(); invalid.reportValidity(); return;
    }
    const channels = parseDiscordIdList($("#troll-channels").value, "channel", 100);
    const roles = parseDiscordIdList($("#troll-roles").value, "role", 100);
    if (channels.invalid.length || roles.invalid.length || channels.tooMany || roles.tooMany) {
      setSaveState(saveState, "error", t("trollInvalidAccess")); return;
    }
    draft.allowedChannelIds = channels.ids; draft.allowedRoleIds = roles.ids;
    const previous = gameTrollSettings(saved), settings = gameTrollSettings(draft);
    if (settings.games.some(g => !Number.isInteger(g.lookDistance) || !Number.isInteger(g.turnDistance)) ||
      settings.effects.some(e => !Number.isInteger(e.durationSeconds) || !Number.isInteger(e.cooldownSeconds))) {
      setSaveState(saveState, "error", t("trollInvalidSettings")); return;
    }
    const before = editVersion;
    saving = true; renderStatus(); setSaveState(saveState, "saving");
    try {
      await queueConfigSave(async () => {
        const config = await invoke("save_game_troll_settings", { settings, previous });
        getBootstrap().config = config;
        if (before === editVersion) load(config.gameTroll);
        else { saved = gameTrollSettings(config.gameTroll); latest = saved; }
        onConfigChanged();
      });
      setSaveState(saveState, edited ? "unsaved" : "saved");
      await refresh();
    } catch (error) { setSaveState(saveState, "error", runtimeMessage(String(error), t)); }
    finally { saving = false; renderStatus(); }
  });

  applyLanguage();
  return { apply, applyLanguage, refresh, dirty: () => edited,
    panic() { statusVersion++; useStatus(status ? { ...status, armed: false, busy: false } : null); },
  };
}
