import { parseDiscordIdList } from "./privacy-filters.mjs";
import { runtimeMessage } from "./diagnostics.mjs";

export function initializeLiveComfort({ $, $$, t, formatTranslation, invoke, setSaveState, queueConfigSave, getBootstrap, onStatusChanged }) {
  const fields = $$("[data-comfort]");
  const pause = $("#soft-pause-button");
  const state = $("#live-comfort-state");
  let changingPause = false;

  function apply(settings = {}) {
    for (const field of fields) {
      const value = settings[field.dataset.comfort];
      if (value == null || document.activeElement === field && field.type !== "checkbox") continue;
      if (field.type === "checkbox") field.checked = value;
      else field.value = Array.isArray(value) ? value.join(", ") : String(value);
    }
  }

  function render() {
    const data = getBootstrap();
    const paused = Boolean(data?.softPause?.paused);
    $("#live-transport-status").textContent = t(data?.outputsPaused ? "pausedTitle" : paused ? "livePaused" : "transportReady");
    pause.textContent = t(paused ? "resume" : "livePause");
    pause.disabled = changingPause || !data || Boolean(data.outputsPaused);
    pause.setAttribute("aria-pressed", String(paused));
    $("#soft-pause-state").textContent = paused
      ? formatTranslation("liveWaiting", { count: data.softPause.waiting }) : t("livePauseHelp");
    const unavailable = data?.unavailableShortcuts || [];
    $("#live-shortcut-state").textContent = unavailable.length
      ? unavailable.map(t).join(", ") + " — " + t("liveShortcutUnavailable") : "";
  }

  for (const field of fields) field.addEventListener("change", async () => {
    if (!field.reportValidity()) return;
    const key = field.dataset.comfort;
    let value = field.type === "checkbox" ? field.checked : field.valueAsNumber;
    if (key === "featuredRoleIds") {
      const { ids, invalid } = parseDiscordIdList(field.value, "role", Infinity);
      value = ids;
      if (invalid.length) {
        setSaveState(state, "error", t("liveInvalidRole"));
        return;
      }
    }
    setSaveState(state, "saving");
    try {
      await queueConfigSave(async () => {
        const config = await invoke("save_live_comfort", { settings: { [key]: value } });
        getBootstrap().config = config;
        onStatusChanged();
      });
      setSaveState(state, "saved");
    } catch (error) {
      setSaveState(state, "error", runtimeMessage(String(error), t));
      if (field.type === "checkbox") apply(getBootstrap().config.liveComfort);
    }
  });

  pause.addEventListener("click", async () => {
    changingPause = true;
    render();
    try {
      const data = getBootstrap();
      data.softPause = await invoke("set_soft_pause", { paused: !data.softPause?.paused });
      onStatusChanged();
    } catch (error) {
      setSaveState(state, "error", runtimeMessage(String(error), t));
    } finally { changingPause = false; render(); }
  });
  return { apply, render };
}
