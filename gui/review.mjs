import { translations, loadLanguage } from "./translations.mjs";

const { invoke } = window.__TAURI__.core;
const thumbnail = document.getElementById("review-thumbnail");
const approve = document.getElementById("review-approve");
const reject = document.getElementById("review-reject");
const status = document.getElementById("review-status");
let currentId = null;
let working = false;
let words = translations.en;

async function refresh() {
  if (working) return;
  working = true;
  try {
    const { item, language } = await invoke("get_review_overlay", { displayedId: currentId });
    const lang = language.split("-")[0];
    words = await loadLanguage(lang);
    document.documentElement.lang = lang;
    document.getElementById("review-title").textContent = words.pendingMedia;
    approve.textContent = words.approve;
    reject.textContent = words.reject;
    thumbnail.setAttribute("aria-label", words.liveReviewHelp);
    if ((item?.id ?? null) !== currentId) {
      thumbnail.replaceChildren();
      status.textContent = "";
      if (item?.preview) {
        const media = document.createElement(item.video ? "video" : "img");
        if (item.video) { media.preload = "metadata"; media.muted = true; }
        else media.alt = "";
        media.src = item.preview;
        thumbnail.append(media);
      }
      currentId = item?.id ?? null;
      if (currentId !== null) {
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        await invoke("get_review_overlay", { displayedId: currentId });
      }
    }
    approve.disabled = reject.disabled = currentId === null;
  } catch {
    currentId = null;
    thumbnail.replaceChildren();
    approve.disabled = reject.disabled = true;
    status.textContent = words.liveReviewUnavailable;
  } finally { working = false; }
}

async function decide(command) {
  if (working || currentId === null) return;
  working = true;
  approve.disabled = reject.disabled = true;
  try { await invoke(command, { id: currentId }); }
  catch { status.textContent = words.errNoLongerAvailable; }
  finally { working = false; await refresh(); }
}

approve.addEventListener("click", () => void decide("approve_pending_media"));
reject.addEventListener("click", () => void decide("reject_pending_media"));
await window.__TAURI__.event.listen("review-changed", refresh);
document.addEventListener("visibilitychange", () => { if (!document.hidden) void refresh(); });
window.setInterval(() => { if (!document.hidden) void refresh(); }, 750);
void refresh();
