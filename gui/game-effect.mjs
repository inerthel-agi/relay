import { loadLanguage } from "./translations.mjs";

const data = window.__RELAY_GAME_EFFECT__;
const invoke = window.__TAURI__?.core?.invoke;
const surface = document.getElementById("effect");
if (invoke && ["ink", "rain", "lost", "countdown"].includes(data?.kind)
    && Number.isInteger(data.seconds) && data.seconds >= 1 && data.seconds <= 5) {
  const language = String(data.language || "en").split("-")[0];
  const words = await loadLanguage(language);
  document.documentElement.lang = language;
  surface.className = data.kind;
  let label;
  if (data.kind === "lost" || data.kind === "countdown") {
    label = document.createElement("p");
    surface.append(label);
    if (data.kind === "lost") label.textContent = words["trollConnectionLost"];
  } else if (data.kind === "rain") {
    for (const emoji of ["🍀", "🌧️", "🍊", "🌻", "🍀", "🌧️", "🍊", "🌻"]) {
      const drop = document.createElement("span");
      drop.textContent = emoji;
      surface.append(drop);
    }
  }

  let began = false;
  let prepared = false;
  function acknowledgeFrame(payload, current = () => true) {
    requestAnimationFrame(() => requestAnimationFrame(() => {
      if (!surface.hidden && !document.hidden && current()) {
        void invoke("game_effect_ack", payload).catch(() => { surface.hidden = true; });
      }
    }));
  }
  // The native countdown window is still masked here. Paint the initial number
  // without starting its clock, so a slow first frame cannot shorten the warning.
  if (data.kind === "countdown") window.prepareRelayCountdown = () => {
    if (prepared || began) return;
    prepared = true;
    surface.hidden = false;
    const rect = surface.getBoundingClientRect();
    if (!(rect.width > 0 && rect.height > 0)) return;
    const bounds = [1, 1, 0, 0];
    // Measure the whole warning for every digit while the popup is still masked.
    for (let second = 1; second <= data.seconds; second++) {
      label.textContent = words["trollCountdown"].replace("{seconds}", String(second));
      const box = label.getBoundingClientRect();
      bounds[0] = Math.min(bounds[0], (box.left - rect.left) / rect.width);
      bounds[1] = Math.min(bounds[1], (box.top - rect.top) / rect.height);
      bounds[2] = Math.max(bounds[2], (box.right - rect.left) / rect.width);
      bounds[3] = Math.max(bounds[3], (box.bottom - rect.top) / rect.height);
    }
    acknowledgeFrame({ phase: "painted", bounds });
  };
  window.beginRelayGameEffect = () => {
    if (began) return;
    began = true;
    const end = performance.now() + data.seconds * 1000;
    let lastDigit = prepared ? data.seconds : 0;
    function frame() {
      const left = end - performance.now();
      if (left <= 0) { surface.hidden = true; return; }
      if (data.kind === "countdown") {
        const digit = Math.ceil(left / 1000);
        if (digit !== lastDigit) {
          lastDigit = digit;
          label.textContent = words["trollCountdown"].replace("{seconds}", String(digit));
          if (prepared) acknowledgeFrame({ phase: "tick", second: digit }, () => lastDigit === digit);
        }
      }
      requestAnimationFrame(frame);
    }
    surface.hidden = false;
    frame();
    if (!prepared) acknowledgeFrame({ phase: "painted" });
  };
  await invoke("game_effect_ack", { phase: "ready" }).catch(() => { surface.hidden = true; });
}
