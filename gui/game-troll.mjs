import { runtimeMessage } from "./diagnostics.mjs";
import { confirmInline } from "./modules.mjs";
import { parseDiscordIdList } from "./privacy-filters.mjs";

export const trollCatalog = {
  forward: { label: "trollForward", seconds: 1, control: "key", timed: true }, back: { label: "trollBack", seconds: 1, control: "key", timed: true },
  strafeLeft: { label: "trollStrafeLeft", seconds: 1, control: "key", timed: true }, strafeRight: { label: "trollStrafeRight", seconds: 1, control: "key", timed: true },
  jump: { label: "trollJump", seconds: 1, control: "key" }, dance: { label: "trollDance", seconds: 2, control: "key", timed: true },
  surprisePause: { label: "trollSurprisePause", seconds: 1, control: "key" }, weaponSwap: { label: "trollWeaponSwap", seconds: 1, control: "digits" },
  dropItem: { label: "trollDropItem", seconds: 1, control: "key" },
  exitVehicle: { label: "trollExitVehicle", seconds: 1, control: "key" }, shake: { label: "trollShake", seconds: 2, control: "mouse", timed: true },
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

// Default keyboard controls and display names of known games, by lowercase executable file name.
// Only defaults the game ships with; a game without a jump or weapon keys simply leaves them out.
const walk = { forward: "W", back: "S", strafeLeft: "A", strafeRight: "D", surprisePause: "Escape" };
const walkJump = { ...walk, jump: "Space" };
// Starting mouse distances for a mouse-aimed camera. The right value depends on the owner's sensitivity;
// 900 x 400 stays inside a centred 1920 x 1080 window without Windows pointer acceleration.
const camera = { turnDistance: 900, lookDistance: 400 };
const known = (name, bindings, weaponDigits) => ({ name, bindings, ...camera, ...(weaponDigits && { weaponDigits }) });
const noCamera = (name, bindings) => ({ name, bindings });
const gtaV = known("Grand Theft Auto V", { ...walkJump, exitVehicle: "F" }, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
const mw3 = known("Call of Duty: Modern Warfare III", walkJump);
const tlou1 = known("The Last of Us Part I", walkJump), tlou2 = known("The Last of Us Part II", walkJump);
export const gamePresets = {
  "gta5.exe": gtaV, "gta5_enhanced.exe": gtaV, "rdr2.exe": known("Red Dead Redemption 2", { ...walkJump, exitVehicle: "F" }),
  "bf6.exe": known("Battlefield 6", walkJump, [1, 2]), "bf2042.exe": known("Battlefield 2042", walkJump, [1, 2]),
  "bfv.exe": known("Battlefield V", walkJump, [1, 2]), "pioneergame.exe": known("ARC Raiders", walkJump, [1, 2]),
  // B opens Fortnite's emote wheel; Fortnite has no key to drop an item.
  "fortniteclient-win64-shipping.exe": known("Fortnite", { ...walkJump, dance: "B" }, [1, 2, 3, 4, 5, 6]),
  "cyberpunk2077.exe": known("Cyberpunk 2077", walkJump, [1, 2, 3]),
  "cod.exe": known("Call of Duty", walkJump), "cod23-cod.exe": mw3, "sp23-cod.exe": mw3,
  "blackopscoldwar.exe": known("Call of Duty: Black Ops Cold War", walkJump),
  "blackops3.exe": known("Call of Duty: Black Ops III", walkJump),
  "rainbowsix.exe": known("Rainbow Six Siege", walk),
  "tombraider.exe": known("Tomb Raider", walkJump), "rottr.exe": known("Rise of the Tomb Raider", walkJump),
  "sottr.exe": known("Shadow of the Tomb Raider", walkJump),
  "tlou-i.exe": tlou1, "tlou-i-l.exe": tlou1, "tlou-ii.exe": tlou2, "tlou-ii-l.exe": tlou2,
  "re2.exe": known("Resident Evil 2", walk), "re3.exe": known("Resident Evil 3", walk),
  "re4.exe": known("Resident Evil 4", walk), "re5dx9.exe": known("Resident Evil 5", walk),
  "bh6.exe": known("Resident Evil 6", walk), "re7.exe": known("Resident Evil 7", walk),
  "re8.exe": known("Resident Evil Village", walk), "re9.exe": known("Resident Evil Requiem", walk),
  "shproto-win64-shipping.exe": known("Silent Hill 2", walk), "shf-win64-shipping.exe": known("Silent Hill f", walk),
  "ai.exe": known("Alien: Isolation", walk), "pragmata.exe": known("PRAGMATA", walk),
  "forzahorizon5.exe": noCamera("Forza Horizon 5", walk), "forzahorizon6.exe": noCamera("Forza Horizon 6", walk),
  "among us.exe": noCamera("Among Us", walk),
};

export function presetFor(executable) {
  const file = String(executable).split(/[\\/]/).pop().toLowerCase();
  return Object.hasOwn(gamePresets, file) ? gamePresets[file] : null;
}

// Fills a known game's standard keys and keeps any key the owner set for another action.
// Mouse distances fill only when unset, so a value tuned to the owner's sensitivity stays.
export function applyPreset(game) {
  const preset = presetFor(game.executable);
  if (!preset) return false;
  game.bindings = { ...game.bindings, ...preset.bindings };
  if (preset.weaponDigits) game.weaponDigits = [...preset.weaponDigits];
  for (const field of ["turnDistance", "lookDistance"]) if (preset[field] && !game[field]) game[field] = preset[field];
  return true;
}

export function usable(kind, game, inputAvailable) {
  const control = trollCatalog[kind]?.control;
  if (!control || !game?.executable) return false;
  if (control === "visual") return true;
  if (!inputAvailable) return false;
  if (control === "key") return gameKeys.includes(game.bindings?.[kind]);
  if (control === "digits") return game.weaponDigits?.some(n => Number.isInteger(n) && n >= 0 && n <= 9) || false;
  if (control === "turnDistance" || control === "lookDistance") return Number.isInteger(game[control]) && game[control] !== 0 && Math.abs(game[control]) <= 2000;
  return true;
}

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
  return settings.effects?.some(effect => effect.enabled && effect.name?.trim()
    && settings.games?.some(game => usable(effect.kind, game, inputAvailable))) || false;
}

// The catalogue lists effects by what they need: nothing, a key or the mouse.
const effectGroups = [["trollGroupScreen", ["visual"]], ["trollGroupKeyboard", ["key", "digits"]],
  ["trollGroupMouse", ["mouse", "lookDistance", "turnDistance"]]];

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
  const effectList = $("#troll-effect-list"), tuning = $("#troll-effect-tuning"), tuningList = $("#troll-effect-tuning-list");
  const bindingList = $("#troll-binding-list"), standard = $("#troll-standard-keys");
  const digits = $("#troll-digits"), look = $("#troll-look-distance"), turn = $("#troll-turn-distance");
  let saved = null, latest = null, draft = gameTrollSettings();
  let selectedGame = 0;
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
    $("#troll-roulette-input-notice").hidden = status?.inputAvailable !== false;
  }

  function effectFor(kind) {
    let item = draft.effects.find(entry => entry.kind === kind);
    if (!item) {
      const { label, seconds } = trollCatalog[kind];
      item = { kind, enabled: false, name: t(label), durationSeconds: seconds, cooldownSeconds: 10 };
      draft.effects.push(item);
    }
    return item;
  }

  // Known games keep their real name: some report their engine or launcher (Fortnite says "Unreal Engine").
  const gameName = item => presetFor(item.executable)?.name || details.get(item.executable)?.name
    || item.executable.split(/[\\/]/).pop().replace(/\.exe$/i, "");

  function where(kind) {
    if (trollCatalog[kind].control === "visual") return t("trollWorksEverywhere");
    if (status?.inputAvailable === false) return t("trollInputOff");
    const names = draft.games.filter(item => usable(kind, item, true)).map(gameName);
    return names.length ? t("trollWorksIn").replace("{games}", names.join(", ")) : t("trollNeedsGame");
  }

  function labelled(className, text, tag, control) {
    const label = node("label", className);
    label.append(node(tag, "", text), control);
    return label;
  }

  function tuningInput(props, label, set) {
    const field = node("input", "");
    Object.assign(field, { required: true, ...props });
    field.ariaLabel = label;
    field.addEventListener("input", () => { set(field.type === "number" ? field.valueAsNumber : field.value); mark(); });
    return field;
  }

  // One table for the Discord names and timings of the enabled effects, closed by default.
  function renderTuning() {
    const enabled = Object.keys(trollCatalog).map(kind => draft.effects.find(e => e.kind === kind && e.enabled)).filter(Boolean);
    tuning.hidden = !enabled.length;
    tuningList.replaceChildren(...enabled.map(item => {
      const { label, timed } = trollCatalog[item.kind], title = t(label), row = node("div", "troll-tuning__row");
      row.dataset.trollEffect = item.kind;
      const number = (value, min, max) => ({ type: "number", min: String(min), max: String(max), step: "1", value: String(value) });
      row.append(node("strong", "", title),
        tuningInput({ type: "text", maxLength: 80, value: item.name }, title + " · " + t("trollDiscordName"), value => { item.name = value; }),
        timed ? tuningInput(number(item.durationSeconds, 1, 5), title + " · " + t("trollDuration"), value => { item.durationSeconds = value; })
          : node("span", "troll-tuning__fixed"),
        tuningInput(number(item.cooldownSeconds, 0, 86400), title + " · " + t("trollEffectCooldown"), value => { item.cooldownSeconds = value; }));
      return row;
    }));
  }

  // One switch per effect. `focusKind` keeps focus on a switch the owner just used.
  function renderEffects(focusKind) {
    let focus = null;
    const rows = effectGroups.flatMap(([title, controls]) => [node("h4", "kicker troll-effects__group", t(title)),
      ...Object.entries(trollCatalog).filter(([, entry]) => controls.includes(entry.control)).map(([kind, entry]) => {
        const item = draft.effects.find(e => e.kind === kind), row = node("div", "troll-effect");
        row.dataset.trollEffect = kind;
        const text = node("span", "troll-effect__text"), toggle = node("span", "switch"), box = node("input", "");
        const track = node("span", "switch__track");
        track.ariaHidden = "true";
        box.type = "checkbox"; box.checked = Boolean(item?.enabled);
        // An unavailable saved action can still be switched off.
        box.disabled = !box.checked && entry.control !== "visual" && status?.inputAvailable === false;
        box.addEventListener("change", () => { effectFor(kind).enabled = box.checked; mark(); renderEffects(kind); renderTuning(); });
        if (kind === focusKind) focus = box;
        text.append(node("strong", "", t(entry.label)), node("small", "troll-effect__where", where(kind)));
        toggle.append(box, track);
        const head = node("label", "setting-row troll-effect__head");
        head.append(text, toggle);
        row.append(head);
        return row;
      })]);
    effectList.replaceChildren(...rows);
    focus?.focus();
  }

  function renderBindings(item) {
    standard.hidden = !item || !presetFor(item.executable);
    bindingList.replaceChildren(...Object.entries(trollCatalog).filter(([, entry]) => entry.control === "key").map(([kind, { label }]) => {
      const select = node("select", "");
      select.append(option("", t("liveUnassigned")), ...gameKeys.map(code => option(code, code === "Space" ? t("trollSpace") : keyCaptions[code] || code)));
      select.value = item?.bindings?.[kind] || "";
      select.addEventListener("change", () => {
        const game = draft.games[selectedGame]; if (!game) return;
        if (select.value) game.bindings[kind] = select.value;
        else delete game.bindings[kind];
        mark(); renderEffects();
      });
      return labelled("setting-row", t(label), "strong", select);
    }));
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
    const file = path.split(/[\\/]/).pop(), name = gameName(item);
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
    $("#troll-games-summary").textContent = draft.games.map(gameName).join(", ");
    describeGames();
    const item = draft.games[selectedGame];
    remove.disabled = !item;
    $("#troll-bindings").disabled = !item;
    renderBindings(item);
    look.value = String(item?.lookDistance ?? 0);
    turn.value = String(item?.turnDistance ?? 0);
    for (const box of digits.querySelectorAll("input")) box.checked = item?.weaponDigits?.includes(Number(box.value)) || false;
    renderEffects();
  }

  function fillFields() {
    for (const field of fields) {
      const value = draft[field.dataset.trollField];
      if (field.type === "checkbox") field.checked = value;
      else field.value = Array.isArray(value) ? value.join(", ") : String(value);
    }
    fillGame(); renderTuning(); renderStatus();
  }

  function applyLanguage() {
    fillGame(); renderTuning(); renderStatus();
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
    if (changed) { renderEffects(); onConfigChanged(); }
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
      mark(); renderEffects();
    });
  }
  standard.addEventListener("click", () => {
    if (draft.games[selectedGame] && applyPreset(draft.games[selectedGame])) { fillGame(); mark(); }
  });
  for (const [field, prop] of [[look, "lookDistance"], [turn, "turnDistance"]]) {
    field.addEventListener("input", () => { if (draft.games[selectedGame]) { draft.games[selectedGame][prop] = field.valueAsNumber; mark(); renderEffects(); } });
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
      const item = { executable, bindings: {}, weaponDigits: [], turnDistance: 0, lookDistance: 0 };
      applyPreset(item);
      draft.games.push(item);
      selectedGame = draft.games.length - 1;
      fillGame(); mark(); focusGame();
    } catch (error) { setSaveState(saveState, "error", runtimeMessage(String(error), t)); }
    finally { add.disabled = false; }
  });
  remove.addEventListener("click", () => {
    if (!draft.games[selectedGame]) return;
    draft.games.splice(selectedGame, 1); fillGame(); mark(); focusGame();
  });

  revert.addEventListener("click", () => {
    load(latest); saveState.textContent = ""; saveState.dataset.state = "";
  });
  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (!edited || saving || stale) return;
    const invalid = form.querySelector("input:invalid, select:invalid");
    if (invalid) {
      for (let box = invalid.closest("details"); box; box = box.parentElement?.closest("details")) box.open = true;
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
