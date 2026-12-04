import { runtimeMessage } from "./diagnostics.mjs";

export function pollInput(form) {
  const question = form.elements.question.value.trim();
  const answers = [...form.querySelectorAll('[name="answer"]')].map(field => field.value.trim()).filter(Boolean);
  const durationSeconds = form.elements.duration.valueAsNumber;
  if (!question || question.length > 256 || answers.length < 2 || answers.length > 4 ||
      answers.some(answer => answer.length > 80) ||
      new Set(answers.map(answer => answer.toLowerCase())).size !== answers.length ||
      !Number.isInteger(durationSeconds) || durationSeconds < 1 || durationSeconds > 86400) return null;
  return { question, answers, durationSeconds };
}

export function mediaWordsOff(cfg) {
  const moderation = cfg?.moderation;
  return Boolean(cfg?.ai?.imageGuard) && (!moderation?.filterScopes?.media ||
    !(moderation?.wordPacks?.length || cfg.privacyConcepts?.length));
}

function visibleText(element, text) {
  element.hidden = !text;
  if (text && element.textContent !== text) element.textContent = text;
}

export function initializeScreenSettings({ $, $$, t, invoke, getLocale, getBootstrap, setSaveState, queueConfigSave, onConfigChanged }) {
  const fields = $$("[data-screen]");
  const form = $("#live-poll-form");
  const submit = form.querySelector('button[type="submit"]');
  const current = $("#screen-poll-current");
  const pollResult = $("#screen-poll-result");
  const traceList = $("#screen-trace-list");
  const pendingFields = new Map();
  let poll = null;
  let revision = 0;
  let posting = false;
  let trace = [];
  let traceSignature = "";

  function renderTrace() {
    const enabled = Boolean(getBootstrap()?.config?.screen?.traceAcceptedImages);
    $("#screen-trace").hidden = !enabled;
    const entries = enabled ? trace : [];
    const locale = getLocale();
    const signature = JSON.stringify([locale, entries]);
    if (traceSignature === signature) return;
    traceSignature = signature;
    $("#screen-trace-empty").hidden = Boolean(entries.length);
    const captions = { sexual: "aiGuardSexual", violence: "aiGuardViolence", selfHarm: "aiGuardSelfHarm" };
    const number = new Intl.NumberFormat(locale, { maximumSignificantDigits: 4 });
    traceList.replaceChildren(...entries.map(entry => {
      const row = document.createElement("li");
      const time = new Date(entry.atMs).toLocaleString(locale, { dateStyle: "short", timeStyle: "medium" });
      const scores = Object.entries(captions).flatMap(([code, label]) => {
        const value = entry.scores?.[code];
        return Number.isFinite(value) ? [t(label) + " " + number.format(value)] : [];
      });
      row.textContent = [time, t(entry.decision === "release" ? "logReleased" : "logApproved"),
        scores.join(", ") || t("screenTraceNoScore")].join(" · ");
      return row;
    }));
  }

  function render() {
    const data = getBootstrap();
    const cfg = data?.config;
    const enabled = Boolean(cfg?.screen?.pollEnabled);
    form.hidden = !enabled;
    const channelReady = Boolean(cfg?.watchedChannelId && (!cfg.formerMessageChannelId || cfg.formerMessageChannelId === cfg.watchedChannelId));
    submit.disabled = posting || !enabled || !channelReady || !data?.bot?.connected || Boolean(data.outputsPaused || data.softPause?.paused) || Boolean(poll);
    const message = enabled && (poll ? [poll.question, t(poll.finished ? "pollClosed" : "screenPollVotes"), poll.totalVotes].join(" · ")
      : !channelReady ? t("shellSetupNeeded") : !data?.bot?.connected ? t("botOffline") : data.outputsPaused ? t("pausedTitle") : data.softPause?.paused ? t("livePaused") : "");
    visibleText(current, message);
    $("#screen-media-words-off").hidden = !mediaWordsOff(cfg);
    const warnings = cfg?.screen?.legacyWarningsEnabled;
    $("#screen-legacy-channel").hidden = !(warnings && cfg.formerMessageChannelId && cfg.formerMessageChannelId !== cfg.watchedChannelId);
    $("#screen-legacy-obs").hidden = !(warnings && data?.server?.legacyObsClients > 0);
    renderTrace();
  }

  function apply(cfg) {
    for (const field of fields) {
      if (pendingFields.has(field)) continue;
      const key = field.dataset.screen;
      if (field.type === "checkbox") field.checked = Boolean(cfg?.screen?.[key]);
      else if (document.activeElement !== field) field.value = String(cfg?.screen?.[key] ?? 0);
    }
    if (!cfg?.screen?.pollEnabled) { poll = null; pollResult.textContent = ""; }
    if (!cfg?.screen?.traceAcceptedImages) trace = [];
    render();
  }

  function fail(state, error) {
    setSaveState(state, "error", runtimeMessage(String(error), t));
  }

  for (const field of fields) {
    // Image controls share the moderation disclosure but save through their own patch.
    const validateHeight = () => {
      if (field.dataset.screen === "notificationWidgetMaxHeight") {
        const height = field.valueAsNumber;
        field.setCustomValidity(height > 0 && height < 90 ? t("screenHeightInvalid") : "");
      }
    };
    field.addEventListener("input", event => { event.stopPropagation(); validateHeight(); });
    field.addEventListener("change", async event => {
      event.stopPropagation();
      validateHeight();
      if (!field.reportValidity()) return;
      const key = field.dataset.screen;
      const value = field.type === "checkbox" ? field.checked : field.valueAsNumber;
      const state = field.closest("[data-screen-section]").querySelector(".save-state");
      const edit = Symbol();
      pendingFields.set(field, edit);
      setSaveState(state, "saving");
      try {
        await queueConfigSave(async () => {
          const config = await invoke("save_screen_settings", { settings: { [key]: value } });
          getBootstrap().config = config;
          if (pendingFields.get(field) === edit) pendingFields.delete(field);
          apply(config);
          onConfigChanged();
        });
        if (!pendingFields.has(field)) setSaveState(state, "saved");
      } catch (error) {
        if (pendingFields.get(field) !== edit) return;
        pendingFields.delete(field);
        if (field.type === "checkbox") field.checked = Boolean(getBootstrap()?.config?.screen?.[key]);
        fail(state, error);
      }
    });
  }

  $("#screen-settings-form").addEventListener("submit", event => event.preventDefault());
  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (submit.disabled || !form.reportValidity()) return;
    const input = pollInput(form);
    if (!input) { fail(pollResult, "pollInvalid"); return; }
    posting = true;
    const before = revision;
    render();
    setSaveState(pollResult, "saving");
    try {
      const started = await invoke("start_live_poll", input);
      if (before === revision) poll = started;
      form.reset();
      setSaveState(pollResult, "saved", t("pollStarted"));
    } catch (error) { fail(pollResult, error); }
    finally { posting = false; render(); }
  });

  return {
    apply, render,
    setPoll(snapshot) { revision++; poll = snapshot; render(); },
    setTrace(entries) { trace = getBootstrap()?.config?.screen?.traceAcceptedImages ? entries : []; renderTrace(); },
  };
}
