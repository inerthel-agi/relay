import { loadLanguage } from "./translations.mjs";

const data = window.__RELAY_GAME_EFFECT__;
const invoke = window.__TAURI__?.core?.invoke;
const surface = document.getElementById("effect");
const discordEmoji = /^https:\/\/cdn\.discordapp\.com\/emojis\/\d{17,20}\.webp\?size=128&animated=(true|false)$/;
if (invoke && ["ink", "rain", "lost", "countdown", "black"].includes(data?.kind)
    && Number.isInteger(data.seconds) && data.seconds >= 1 && data.seconds <= 30) {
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
    // Drops start in waves until the last second, so the screen stays full for the whole effect.
    // Discord emojis come as image addresses from Relay; anything else falls back to the standard set.
    const images = Array.isArray(data.emojis) ? data.emojis.filter(url => discordEmoji.test(url)).slice(0, 50) : [];
    const emojis = ["🍀", "🌧️", "🍊", "🌻"];
    // 14 drops a second keeps a long rain as dense as a short one.
    for (let i = 0; i < 14 * data.seconds; i++) {
      const drop = document.createElement(images.length ? "img" : "span");
      const fall = 1.4 + Math.random() * 1.2;
      if (images.length) { drop.src = images[Math.floor(Math.random() * images.length)]; drop.alt = ""; }
      else drop.textContent = emojis[i % emojis.length];
      drop.style.setProperty("--x", `${(Math.random() * 96).toFixed(1)}%`);
      drop.style.setProperty("--size", `${Math.round(40 + Math.random() * 60)}px`);
      drop.style.setProperty("--fall", `${fall.toFixed(2)}s`);
      drop.style.setProperty("--delay", `${(Math.random() * Math.max(0, data.seconds - fall)).toFixed(2)}s`);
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
