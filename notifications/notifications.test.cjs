const assert = require("node:assert/strict");
const fs = require("node:fs");
const test = require("node:test");
const vm = require("node:vm");

test("notification assets no longer embed the unused YouTube player", () => {
  const html = fs.readFileSync(__dirname + "/index.html", "utf8");
  const css = fs.readFileSync(__dirname + "/notifications.css", "utf8");
  const script = fs.readFileSync(__dirname + "/notifications.js", "utf8");
  assert.doesNotMatch(html, /id="music(?:-|"\s)/);
  assert.doesNotMatch(css, /\.music-card/);
  assert.doesNotMatch(script, /new\s+window\.YT\.Player|requestMusicNowPlaying/);
});

function classList() {
  const values = new Set();
  return {
    add: (...names) => names.forEach((name) => values.add(name)),
    remove: (...names) => names.forEach((name) => values.delete(name)),
    contains: (name) => values.has(name),
    toggle(name, force) {
      if (force === undefined ? !values.has(name) : force) {
        values.add(name);
        return true;
      }
      values.delete(name);
      return false;
    },
  };
}

function createHarness(target = "obs", language = "en", preview = false, autoGrantStage = true, { withTheme = false, mediaRects = null } = {}) {
  const sockets = [];
  const timers = new Map();
  const timerDelays = [];
  const windowListeners = new Map();
  let nextTimerId = 1;
  const cssProperties = {};
  const youtubePlayers = [];
  let youtubeHostReplacementCount = 0;
  const elements = {
    "#notification-limit": {hidden:true,style:{},getBoundingClientRect:()=>({top:16,height:60,left:1500,right:1880})},
    "#notification": {
      classList: classList(),
      attributes: new Map(),
      style: { setProperty(name, value) { this[name] = value; } },
      clientHeight: 60,
      scrollHeight: 60,
      setAttribute(name, value) { this.attributes.set(name, value); },
      getBoundingClientRect: () => ({ top: 16, height: 60, left: 1500, right: 1880 }),
    },
    "#notification-avatar": { src: "", onerror: null },
    "#notification-author": { textContent: "" },
    "#notification-reply": { hidden: true },
    "#reply-avatar": { hidden: true, removeAttribute() { this.src = ""; } },
    "#reply-author": { textContent: "" },
    "#reply-text": { textContent: "" },
    "#notification-guild-tag": { hidden: true },
    "#notification-guild-tag-badge": {
      src: "",
      hidden: true,
      onerror: null,
      removeAttribute(name) {
        if (name === "src") this.src = "";
      },
    },
    "#notification-guild-tag-name": { textContent: "" },
    "#notification-time": { textContent: "", hidden: true },
    "#notification-message": {
      textContent: "",
      children: [],
      replaceChildren() { this.children = []; this.textContent = ""; },
      append(node) { this.children.push(node); },
    },
    "#music": {
      classList: classList(),
      attributes: new Map(),
      setAttribute(name, value) { this.attributes.set(name, value); },
    },
    "#music-youtube-player": {
      id: "music-youtube-player",
      className: "music-card__player",
      style: { display: "" },
      attributes: new Map([["aria-hidden", "true"]]),
      setAttribute(name, value) { this.attributes.set(name, value); },
      replaceChildren() {},
      innerHTML: "",
    },
    "#music-artwork": { src: "", alt: "", onerror: null, removeAttribute(name) {
      if (name === "src") this.src = "";
    } },
    "#music-label": { textContent: "" },
    "#music-title": { textContent: "" },
    "#music-artist": { textContent: "" },
    "#music-meta": { textContent: "", hidden: true },
    "#music-time": { textContent: "", hidden: true },
    "#music-progress": {
      hidden: true,
      attributes: {},
      setAttribute(name, value) { this.attributes[name] = value; },
      style: {},
    },
    "#music-progress-fill": { style: { width: "0%" } },
    "#notification-move-label": { textContent: "" },
    ".notification-stage": { style: {} },
  };
  for (const id of ["up-next","up-next-count","up-next-avatars","screen-poll","poll-question","poll-answers","poll-total","poll-clock","poll-result"]) {
    elements["#" + id] = { hidden: true, textContent: "", children: [], style: { setProperty() {} },
      replaceChildren() { this.children = []; }, append(...nodes) { this.children.push(...nodes); } };
  }
  const youtubeHostParent = {
    replaceChild(next) {
      youtubeHostReplacementCount += 1;
      const prepared = {
        id: next.id || "music-youtube-player",
        className: next.className || "music-card__player",
        style: next.style || { display: "" },
        attributes: next.attributes || new Map(),
        setAttribute(name, value) { this.attributes.set(name, value); },
        replaceChildren() {},
        innerHTML: "",
        parentNode: youtubeHostParent,
      };
      elements["#music-youtube-player"] = prepared;
    },
  };
  elements["#music-youtube-player"].parentNode = youtubeHostParent;

  class MockWebSocket {
    constructor(url) {
      this.url = url;
      this.readyState = 1;
      this.sent = [];
      this.listeners = new Map();
      sockets.push(this);
    }

    addEventListener(type, listener) {
      this.listeners.set(type, listener);
    }

    emit(type, data) {
      this.listeners.get(type)?.({ data });
    }

    send(data) {
      const message = JSON.parse(data);
      this.sent.push(message);
      if (
        autoGrantStage
        && message.type === "stageClock"
        && message.payload?.lane === "notification"
        && message.payload?.busy === true
      ) {
        this.emit("message", JSON.stringify({
          type: "stageClock",
          payload: { mediaBusy: false, musicBusy: false, notificationBusy: true },
        }));
      }
    }

    close() {}
  }

  const search = `?secret=private&target=${target}&locked=0&lang=${language}${preview ? "&preview=1" : ""}`;
  const location = {
    protocol: "http:",
    host: "localhost:4590",
    hostname: "localhost",
    port: "4590",
    origin: "http://localhost:4590",
    href: `http://localhost:4590/notifications${search}`,
    search,
    replace() {},
    reloads: 0,
    reload() { this.reloads += 1; },
  };

  class FakeYoutubePlayer {
    constructor(id, options) {
      this.id = id;
      this.options = options;
      this.loaded = null;
      this.volume = null;
      this.currentTime = 0;
      this.muteCalls = 0;
      this.unMuteCalls = 0;
      this.stopCalls = 0;
      this.destroyCalls = 0;
      this.unloadModuleCalls = [];
      this.setOptionCalls = [];
      this.iframeAttributes = {};
      this.iframe = {
        style: { display: "" },
        src: "https://www.youtube.com/embed/test",
        setAttribute: (name, value) => {
          this.iframeAttributes[name] = value;
        },
        getAttribute: (name) => this.iframeAttributes[name],
        removeAttribute(name) {
          delete this.iframeAttributes[name];
          if (name === "src") this.src = "";
        },
      };
      youtubePlayers.push(this);
    }

    ready() { this.options.events.onReady({ target: this }); }
    loadVideoById(options) { this.loaded = options; }
    playVideo() {}
    stopVideo() { this.stopCalls += 1; }
    destroy() { this.destroyCalls += 1; }
    mute() { this.muteCalls += 1; }
    unMute() { this.unMuteCalls += 1; }
    setVolume(value) { this.volume = value; }
    getCurrentTime() { return this.currentTime; }
    unloadModule(name) { this.unloadModuleCalls.push(name); }
    setOption(module, option, value) { this.setOptionCalls.push([module, option, value]); }
    getIframe() { return this.iframe; }
    emitState(data) { this.options.events.onStateChange({ data }); }
    emitError() { this.options.events.onError({ data: 150 }); }
  }

  const pings = [];
  class MockAudio {
    constructor() {
      this.src = "";
      this.volume = 1;
      this.playCount = 0;
      pings.push(this);
    }

    play() {
      this.playCount += 1;
      return Promise.resolve();
    }

    pause() {
      this.pauseCount = (this.pauseCount || 0) + 1;
    }
  }

  const intervals = [];
  const window = {
    location,
    innerHeight: 1080,
    addEventListener(type, listener) { windowListeners.set(type, listener); },
    clearTimeout(id) { timers.delete(id); },
    setTimeout(callback, delay) {
      const id = nextTimerId++;
      timers.set(id, { callback, delay });
      timerDelays.push(delay);
      return id;
    },
    setInterval(callback, delay) {
      intervals.push({ callback, delay });
      return intervals.length;
    },
    YT: { Player: FakeYoutubePlayer, PlayerState: { ENDED: 0, PLAYING: 1 } },
  };
  if (mediaRects) {
    // Inside the OBS Relay Visual source, beside a media layer.
    const mediaLayer = {
      contentWindow: {},
      contentDocument: {
        querySelectorAll: () => mediaRects().map((rect) => ({ getBoundingClientRect: () => rect })),
      },
    };
    window.frameElement = {};
    window.parent = { document: { querySelectorAll: () => [mediaLayer, { contentWindow: window }] } };
  }
  const context = vm.createContext({
    URL,
    URLSearchParams,
    WebSocket: MockWebSocket,
    Audio: MockAudio,
    document: {
      documentElement: {
        classList: classList(),
        dataset: {},
        lang: "en",
        style: { setProperty(name, value) { cssProperties[name] = value; } },
      },
      head: {
        appendChild() {},
      },
      querySelector: (selector) => elements[selector],
      createElement: (tagName) => ({
        tagName,
        id: "",
        className: "",
        src: "",
        alt: "",
        async: false,
        style: { display: "", setProperty() {} },
        attributes: new Map(),
        onerror: null,
        setAttribute(name, value) { this.attributes.set(name, value); },
        addEventListener() {},
        children: [],
        append(...nodes) { this.children.push(...nodes); },
        replaceWith() {},
        replaceChildren() {},
        innerHTML: "",
      }),
      createTextNode: (textContent) => ({ textContent }),
    },
    encodeURIComponent,
    window,
  });
  const source = fs.readFileSync(__dirname + "/notifications.js", "utf8");
  vm.runInContext(fs.readFileSync(__dirname + "/../outputs/layout.js", "utf8"), context);
  if (withTheme) vm.runInContext(fs.readFileSync(__dirname + "/../outputs/theme.js", "utf8"), context);
  vm.runInContext(fs.readFileSync(__dirname + "/../outputs/connection.js", "utf8"), context);
  vm.runInContext(source, context);

  return {
    context,
    cssProperties,
    elements,
    intervals,
    location,
    pings,
    sockets,
    socket: sockets[0],
    timers,
    timerDelays,
    youtubePlayers,
    youtubeHostReplacementCount: () => youtubeHostReplacementCount,
    emitWindow: (type) => windowListeners.get(type)?.({ type }),
    runNextTimer() {
      const [id] = timers.keys();
      if (id == null) return false;
      const entry = timers.get(id);
      timers.delete(id);
      entry?.callback?.();
      return true;
    },
    runTimerByDelay(delay) {
      for (const [id, entry] of timers.entries()) {
        if (entry.delay !== delay) continue;
        timers.delete(id);
        entry.callback?.();
        return true;
      }
      return false;
    },
    /** Id of the card this page last reported as visible, or null. */
    shownId() {
      const state = sockets.at(-1)?.sent.filter((message) => message.type === "notificationState").at(-1);
      return state?.payload?.visible ? state.payload.notification.id : null;
    },
    /** Callback of the pending display timer (8 s by default), left scheduled. */
    displayTimer(delay = 8000) {
      return [...timers.values()].find((entry) => entry.delay === delay)?.callback;
    },
    /** Lets the current card's display time run out. */
    endCard(delay = 8000) {
      for (const [id, entry] of timers.entries()) {
        if (entry.delay !== delay) continue;
        timers.delete(id);
        entry.callback?.();
        return true;
      }
      return false;
    },
  };
}

test("notification geometry previews stay visible without consuming live notifications or playing sound", () => {
  const preview = createHarness("widget", "fr", true);
  const card = preview.elements["#notification"];

  assert.match(preview.socket.url, /role=notification&source=notification&client=preview&secret=private$/);

  assert.equal(card.classList.contains("is-visible"), true);
  assert.equal(preview.elements["#notification-author"].textContent, "Aperçu en direct");
  assert.equal(preview.elements["#notification-message"].textContent, "Votre notification apparaîtra ici.");

  preview.socket.emit("message", JSON.stringify({
    type: "config",
    payload: {
      notificationSoundEnabled: true,
      notificationWidgetGeometry: { cropLeft: 15, contentScale: 125 },
    },
  }));
  preview.socket.emit("message", JSON.stringify({ type: "notification", payload: notification("ignored") }));
  preview.socket.emit("message", JSON.stringify({ type: "clear" }));

  assert.equal(preview.cssProperties["--crop-left"], "15%");
  assert.equal(preview.cssProperties["--content-scale"], "1.25");
  assert.equal(preview.elements["#notification-author"].textContent, "Aperçu en direct");
  assert.equal(card.classList.contains("is-visible"), true);
  assert.equal(preview.pings.length, 0);

  const panelSource = fs.readFileSync(__dirname + "/../gui/panel.js", "utf8");
  assert.match(panelSource, /path = metadata\.previewKey === "notificationUrl" \? "\/notifications" : "\/medias"/);
  assert.match(panelSource, /url\.searchParams\.set\("preview", "1"\)/);
});

test("a notification page reloads only after a Relay restart", () => {
  const { socket, location } = createHarness();
  const config = (relaySession) => socket.emit("message", JSON.stringify({ type: "config", payload: { relaySession } }));
  config("first");
  config("first");
  assert.equal(location.reloads, 0);
  config("second");
  assert.equal(location.reloads, 1);
});

test("notification output applies live crop and scale for OBS and widgets", () => {
  const obs = createHarness("obs");
  assert.match(obs.socket.url, /role=notification&source=notification&client=obs&secret=private$/);
  obs.socket.emit("message", JSON.stringify({
    type: "config",
    payload: {
      notificationObsGeometry: {
        cropTop: 3, cropRight: 6, cropBottom: 9, cropLeft: 12, contentScale: 150,
      },
    },
  }));
  assert.equal(obs.cssProperties["--crop-left"], "12%");
  assert.equal(obs.cssProperties["--content-scale"], "1.5");

  const widget = createHarness("widget");
  assert.match(widget.socket.url, /role=notification&source=notification&client=widget&secret=private$/);
  widget.socket.emit("message", JSON.stringify({
    type: "config",
    payload: {
      notificationObsGeometry: { contentScale: 60 },
      notificationWidgetGeometry: { cropBottom: 20, contentScale: 90 },
    },
  }));
  assert.equal(widget.cssProperties["--crop-bottom"], "20%");
  assert.equal(widget.cssProperties["--content-scale"], "0.9");

  const css = fs.readFileSync(__dirname + "/notifications.css", "utf8");
  assert.match(css, /clip-path: inset\(var\(--crop-top\)/);
  assert.match(css, /\.notification-card[\s\S]*var\(--notification-scale\)/);
  assert.match(css, /grid-template-columns: calc\(32px \* var\(--notification-scale\)\)/);
  assert.doesNotMatch(css, /\.notification-card\.is-visible\s*\{[^}]*scale\(/);
  // Idle cards must not paint — opacity:0 + inset:4px left a large black WebView2 hole.
  assert.match(css, /\.notification-card\[aria-hidden="true"\]\s*\{[^}]*display:\s*none/s);
  // Notifications fit the widget width and use only the height their content needs.
  assert.match(
    css,
    /html\.notification-widget \.notification-card\s*\{[^}]*width:\s*100%[^}]*max-width:\s*360px[^}]*height:\s*auto[^}]*max-height:\s*100%[^}]*min-height:\s*0/s,
  );
  // Notification toast geometry fits the native widget, including the rounded bottom.
  assert.match(
    css,
    /html\.notification-widget \.notification-card\s*\{[^}]*--notification-scale:\s*calc\([\s\S]*1\.15/s,
  );
  assert.doesNotMatch(css, /100cqh\s*\/\s*84px/);
  // The always-on presence dot was removed; the redundant side signal stays hidden.
  assert.doesNotMatch(css, /notification-card__presence/);
  assert.match(css, /\.notification-card__signal\s*\{[^}]*display:\s*none/s);
  assert.doesNotMatch(css, /#9fc9ff/);
  assert.doesNotMatch(css, /159 201 255/);
  const source = fs.readFileSync(__dirname + "/../outputs/connection.js", "utf8");
  assert.match(source, /probeWatchdog[\s\S]*probe\.close\(\)/);
  // No outer glow on transparent OBS / widget chrome (opaque cards, no blur halo).
  assert.match(css, /\.notification-card\s*\{[^}]*box-shadow:\s*var\(--out-shadow\)[^}]*filter:\s*none/s);
  assert.match(css, /\.notification-card\s*\{[^}]*border:\s*var\(--out-border\)\s+solid\s+var\(--out-line\)/s);
  // Shared styles may only use hard, opaque offset shadows (no blur radius).
  const theme = fs.readFileSync(__dirname + "/../outputs/theme.css", "utf8");
  for (const [, value] of theme.matchAll(/--out-shadow:\s*([^;]+);/g)) {
    assert.match(value.trim(), /^(none|-?\d+px -?\d+px 0 #[0-9a-f]{6})$/i, value);
  }
  assert.doesNotMatch(theme, /backdrop-filter|drop-shadow|blur\(/);
  assert.doesNotMatch(css, /color-scheme:\s*(dark|only\s+light)/);
  assert.doesNotMatch(css, /backdrop-filter/);
  assert.doesNotMatch(css, /drop-shadow/);
  assert.doesNotMatch(css, /box-shadow:\s*0\s/);
  assert.doesNotMatch(css, /border:\s*1px\s+solid\s+rgb\(255\s+255\s+255\s*\/\s*18%\)/);

  assert.doesNotMatch(css, /min-height:\s*calc\(160px/);
});

test("musicPlay never renders music nor holds back notifications", async () => {
  for (const target of ["widget", "obs"]) {
    const harness = createHarness(target);
    if (target === "obs") {
      harness.socket.emit("message", JSON.stringify({
        type: "config",
        payload: { notificationsObsEnabled: true },
      }));
    }
    harness.socket.emit("message", JSON.stringify({
      type: "musicPlay",
      payload: {
        playbackId: `${target}-music`,
        videoId: "dQw4w9WgXcQ",
        title: "Stage-owned track",
      },
    }));
    await Promise.resolve();

    harness.socket.emit("message", JSON.stringify({
      type: "notification",
      payload: notification(`${target}-beside-music`),
    }));
    assert.equal(harness.shownId(), `${target}-beside-music`);
    assert.equal(harness.elements["#music"].classList.contains("is-visible"), false);
    assert.notEqual(harness.elements["#music"].attributes.get("aria-hidden"), "false");
    assert.equal(harness.youtubePlayers.length, 0);
    for (const name of [
      "requestMusicNowPlaying",
      "showMusicNowPlaying",
      "beginMusicYoutube",
      "createMusicYoutubePlayer",
    ]) {
      assert.equal(vm.runInContext(`globalThis.${name}`, harness.context), undefined);
      assert.equal(vm.runInContext(`window.${name}`, harness.context), undefined);
    }
    assert.equal(
      harness.socket.sent.some((message) => (
        message.type === "stageClock" && message.payload?.lane === "media"
      )),
      false,
    );
  }
});

test("ordinary notification cleanup leaves the legacy YouTube host untouched", () => {
  const harness = createHarness("widget");
  harness.socket.emit("message", JSON.stringify({
    type: "notification",
    payload: notification("host-stable"),
  }));

  assert.equal(harness.youtubeHostReplacementCount(), 0);
  assert.equal(harness.youtubePlayers.length, 0);
  assert.equal(harness.elements["#music"].classList.contains("is-visible"), false);
});

test("beforeunload leaves an inactive legacy YouTube host untouched", () => {
  const harness = createHarness("widget");
  harness.emitWindow("beforeunload");

  assert.equal(harness.youtubeHostReplacementCount(), 0);
  assert.equal(harness.youtubePlayers.length, 0);
});

test("music neither replaces a notification nor holds back the next one", async () => {
  const { elements, socket, youtubePlayers, shownId, endCard } = createHarness("widget");

  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("live-notification") }));
  socket.emit("message", JSON.stringify({
    type: "musicPlay",
    payload: { playbackId: "wait-1", videoId: "dQw4w9WgXcQ", title: "Track" },
  }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("queued-notification", "Next") }));

  assert.equal(shownId(), "live-notification");
  assert.equal(elements["#music"].classList.contains("is-visible"), false);
  assert.equal(youtubePlayers.length, 0);

  endCard();
  await nextMicrotask();
  assert.equal(shownId(), "queued-notification");
  assert.equal(elements["#notification-author"].textContent, "Next");
});

test("transient WebSocket close plays no music and waits for the server", async () => {
  const widget = createHarness("widget");
  widget.socket.emit("message", JSON.stringify({
    type: "musicPlay",
    payload: { playbackId: "ws-1", videoId: "dQw4w9WgXcQ", title: "Stay" },
  }));
  await Promise.resolve();
  assert.equal(widget.elements["#music"].classList.contains("is-visible"), false);
  assert.equal(widget.youtubePlayers.length, 0);

  widget.socket.emit("close");
  assert.equal(widget.elements["#music"].classList.contains("is-visible"), false);
  assert.equal(widget.youtubePlayers.length, 0);
  widget.socket.emit("message", JSON.stringify({
    type: "notification",
    payload: notification("blocked-after-close"),
  }));
  assert.equal(widget.shownId(), null);
});

test("Windows widget plays the configured notification sound per message", () => {
  const { pings, socket } = createHarness("widget");

  socket.emit("message", JSON.stringify({
    type: "config",
    payload: { notificationSoundEnabled: true, mediaVolume: 80 },
  }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("1") }));

  assert.equal(pings.length, 1);
  assert.equal(pings[0].playCount, 1);
  assert.equal(pings[0].volume, 0.8);
  assert.match(pings[0].src, /^\/notification-sound\?secret=private$/);

  const disabled = createHarness("widget");
  disabled.socket.emit("message", JSON.stringify({ type: "notification", payload: notification("1") }));
  assert.equal(disabled.pings.length, 0);
});

test("media volume 0 mutes the notification sound and Skip, Clear and Panic stop it", () => {
  const { pings, socket } = createHarness("widget");
  socket.emit("message", JSON.stringify({
    type: "config",
    payload: { notificationSoundEnabled: true, mediaVolume: 0 },
  }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("1") }));
  assert.equal(pings[0].volume, 0);

  for (const message of [{ type: "skip" }, { type: "clear" }, { type: "outputsPaused", payload: true }]) {
    const before = pings[0].pauseCount || 0;
    socket.emit("message", JSON.stringify(message));
    assert.equal(pings[0].pauseCount, before + 1, message.type);
  }
});

test("OBS notification page plays the sound only with its own toggle", () => {
  const widgetOnly = createHarness("obs");
  widgetOnly.socket.emit("message", JSON.stringify({
    type: "config",
    payload: { notificationsObsEnabled: true, notificationSoundEnabled: true },
  }));
  widgetOnly.socket.emit("message", JSON.stringify({ type: "notification", payload: notification("1") }));
  assert.equal(widgetOnly.pings.length, 0);

  const obsEnabled = createHarness("obs");
  obsEnabled.socket.emit("message", JSON.stringify({
    type: "config",
    payload: { notificationsObsEnabled: true, notificationSoundObsEnabled: true },
  }));
  obsEnabled.socket.emit("message", JSON.stringify({ type: "notification", payload: notification("1") }));
  assert.equal(obsEnabled.pings.length, 1);
  assert.equal(obsEnabled.pings[0].playCount, 1);
});

test("notification widget move label follows the Relay language", () => {
  const english = createHarness("widget", "en");
  const french = createHarness("widget", "fr");
  assert.equal(english.elements["#notification-move-label"].textContent, "Move notification");
  assert.equal(french.elements["#notification-move-label"].textContent, "Déplacer la notification");
});

test("notifications show enabled Discord guild tags without a timestamp", () => {
  const { elements, socket } = createHarness("obs");
  socket.emit("message", JSON.stringify({
    type: "testOutput",
    payload: {
      target: "notification",
      notification: {
        text: "Tagged notification",
        author: { username: "inerthel" },
        guildTag: {
          name: "RE",
          badgeUrl: "https://cdn.discordapp.com/guild-tag-badges/1/badge.png",
        },
        segments: [{ kind: "text", value: "Tagged notification" }],
      },
    },
  }));

  assert.equal(elements["#notification-author"].textContent, "inerthel");
  assert.equal(elements["#notification-guild-tag"].hidden, false);
  assert.equal(elements["#notification-guild-tag-name"].textContent, "RE");
  assert.equal(elements["#notification-guild-tag-badge"].hidden, false);
  assert.match(elements["#notification-guild-tag-badge"].src, /guild-tag-badges/);

  elements["#notification-guild-tag-badge"].onerror();
  assert.equal(elements["#notification-guild-tag-badge"].hidden, true);
});

function notification(id, username = `User ${id}`) {
  return {
    id,
    text: `Message ${id}`,
    author: {
      username,
      displayAvatarUrl: `https://cdn.discordapp.com/avatars/${id}.png`,
    },
  };
}

function nextMicrotask() {
  return new Promise((resolve) => setImmediate(resolve));
}

test("author privacy anonymizes current, pinned and queued notifications on OBS and Windows", () => {
  for (const target of ["obs", "widget"]) {
    const { elements, socket } = createHarness(target, "fr");
    const send = (type, payload) => socket.emit("message", JSON.stringify({ type, payload }));
    const first = {
      ...visualNotification("private"),
      guildTag: { name: "TEAM", badgeUrl: "https://cdn.discordapp.com/badge.png" },
    };
    send("config", { notificationsObsEnabled: true });
    send("notification", first);
    send("messagePin", { pinned: true, message: first });
    const body = elements["#notification-message"].children.map(node => node.textContent).join("");
    const reports = socket.sent.length;
    send("config", { showAuthor: false });
    assert.equal(elements["#notification-author"].textContent, "Anonyme");
    assert.equal(elements["#notification-avatar"].src, "/overlay-assets/relay-radar.png");
    assert.equal(elements["#notification-guild-tag"].hidden, true);
    assert.equal(elements["#notification-guild-tag-name"].textContent, "");
    assert.equal(elements["#notification-guild-tag-badge"].src, "");
    assert.equal(elements["#notification-message"].children.map(node => node.textContent).join(""), body);
    assert.equal(socket.sent.length, reports);
    send("appearance", { language: "de" });
    assert.equal(elements["#notification-author"].textContent, "Anonym");
    send("config", { showAuthor: true });
    assert.equal(elements["#notification-author"].textContent, first.author.username);
    assert.equal(elements["#notification-avatar"].src, first.author.displayAvatarUrl);
    assert.equal(elements["#notification-guild-tag-name"].textContent, "TEAM");
    assert.equal(elements["#notification-guild-tag"].hidden, false);
    send("config", { showAuthor: false });
    send("notification", visualNotification("queued"));
    send("messagePin", { pinned: false });
    assert.equal(elements["#notification-author"].textContent, "Anonym");
    assert.equal(elements["#notification-avatar"].src, "/overlay-assets/relay-radar.png");
    assert.equal(elements["#notification"].classList.contains("is-visible"), true);
    const reconnect = createHarness(target, "fr");
    reconnect.socket.emit("message", JSON.stringify({
      type: "config", payload: { showAuthor: false, notificationsObsEnabled: true },
    }));
    reconnect.socket.emit("message", JSON.stringify({ type: "messagePin", payload: { pinned: true, message: first } }));
    assert.equal(reconnect.elements["#notification-author"].textContent, "Anonyme");
    assert.equal(reconnect.elements["#notification-guild-tag"].hidden, true);
  }
});

test("OBS notifications follow FIFO order, skip, clear, and the configured queue limit", async () => {
  const { elements, socket, shownId, displayTimer } = createHarness();
  const card = elements["#notification"];

  assert.match(socket.url, /role=notification&source=notification&client=obs&secret=private$/);

  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: notification("ignored"),
  }));
  assert.equal(shownId(), null);

  socket.emit("message", JSON.stringify({
    type: "config",
    payload: { notificationsObsEnabled: true, notificationQueueLimit: 1 },
  }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("1", "Alice") }));
  await nextMicrotask();

  assert.equal(shownId(), "1");
  assert.equal(elements["#notification-author"].textContent, "Alice");
  assert.equal(elements["#notification-message"].textContent, "Message 1");
  assert.match(elements["#notification-avatar"].src, /avatars\/1\.png$/);
  assert.equal(card.classList.contains("is-visible"), true);

  const firstEnded = displayTimer();
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("2") }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("dropped") }));
  firstEnded();
  await nextMicrotask();

  assert.equal(shownId(), "2");
  // A stale timer from the previous card never ends the new one.
  firstEnded();
  assert.equal(shownId(), "2");

  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("3") }));
  socket.emit("message", JSON.stringify({ type: "skip" }));
  await nextMicrotask();
  assert.equal(shownId(), "3");

  socket.emit("message", JSON.stringify({ type: "clear" }));
  assert.equal(shownId(), null);
  assert.equal(card.classList.contains("is-visible"), false);
});

test("local notification tests bypass the OBS delivery toggle", () => {
  const { elements, socket } = createHarness("obs");
  socket.emit("message", JSON.stringify({
    type: "testOutput",
    payload: {
      target: "notification",
      notification: {
        text: "Relay notification test",
        author: { username: "Relay test" },
        segments: [{ kind: "text", value: "Relay notification test" }],
      },
    },
  }));

  assert.equal(elements["#notification"].classList.contains("is-visible"), true);
  assert.equal(elements["#notification-author"].textContent, "Relay test");
  assert.equal(elements["#notification-message"].children[0].textContent, "Relay notification test");
});

test("Windows notification widget remains independent from the OBS toggle", async () => {
  const { elements, socket, shownId } = createHarness("widget");

  socket.emit("message", JSON.stringify({
    type: "config",
    payload: { notificationsObsEnabled: false, notificationQueueLimit: 50 },
  }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("widget") }));
  await nextMicrotask();

  assert.equal(shownId(), "widget");
  assert.equal(elements["#notification"].classList.contains("is-visible"), true);
});

test("OBS and Windows outputs keep separate queues while displaying the same notification", async () => {
  const obs = createHarness("obs");
  const windows = createHarness("widget");
  const config = JSON.stringify({
    type: "config",
    payload: { notificationsObsEnabled: true, notificationQueueLimit: 50 },
  });
  obs.socket.emit("message", config);
  windows.socket.emit("message", config);

  const event = JSON.stringify({ type: "notification", payload: notification("shared") });
  obs.socket.emit("message", event);
  windows.socket.emit("message", event);
  await nextMicrotask();

  assert.equal(obs.shownId(), "shared");
  assert.equal(windows.shownId(), "shared");
  assert.equal(obs.elements["#notification"].classList.contains("is-visible"), true);
  assert.equal(windows.elements["#notification"].classList.contains("is-visible"), true);

  obs.socket.emit("message", JSON.stringify({ type: "clear" }));
  assert.equal(obs.elements["#notification"].classList.contains("is-visible"), false);
  assert.equal(obs.shownId(), null);
  assert.equal(windows.elements["#notification"].classList.contains("is-visible"), true);
  assert.equal(windows.shownId(), "shared");
});

test("notification playback clears when Relay disconnects", async () => {
  const { elements, socket } = createHarness("widget");
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("disconnect") }));
  await nextMicrotask();
  socket.emit("close");
  assert.equal(elements["#notification"].attributes.get("aria-hidden"), "true");
});

test("emoji messages render visually", () => {
  const { elements, socket } = createHarness("widget");
  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: {
      ...notification("emoji", "Emoji user"),
      segments: [
        { kind: "text", value: "Hello " },
        { kind: "emoji", value: "👋", url: null },
        { kind: "emoji", value: ":relay:", url: "https://cdn.discordapp.com/emojis/1.webp" },
      ],
    },
  }));

  assert.equal(elements["#notification"].classList.contains("is-visible"), true);
  assert.equal(elements["#notification-message"].children.length, 3);
  assert.equal(elements["#notification-message"].children[2].tagName, "img");
});

test("Discord stickers render visually in notifications", () => {
  const { elements, socket } = createHarness("widget");
  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: {
      ...notification("sticker", "Sticker user"),
      segments: [{ kind: "sticker", value: "Relay dance", url: "https://media.discordapp.net/stickers/1.gif" }],
    },
  }));

  const message = elements["#notification-message"];
  assert.equal(message.children.length, 1);
  assert.equal(message.children[0].tagName, "img");
  assert.equal(message.children[0].className, "notification-card__sticker");
  assert.equal(message.children[0].alt, "Relay dance");
});

test("emoji then plain text messages both notify and keep the queue moving", async () => {
  const { elements, socket, shownId, endCard } = createHarness("widget");
  const card = elements["#notification"];

  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: {
      ...notification("emoji-first"),
      segments: [{ kind: "emoji", value: "\u{1F44B}", url: null }],
    },
  }));
  assert.equal(card.classList.contains("is-visible"), true);
  assert.equal(shownId(), "emoji-first");

  // The next message waits its turn instead of cutting the current card.
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("test", "Tester") }));
  assert.equal(shownId(), "emoji-first");
  endCard();
  await nextMicrotask();
  assert.equal(elements["#notification-author"].textContent, "Tester");
  assert.equal(shownId(), "test");

  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("second", "Second user") }));
  endCard();
  await nextMicrotask();
  assert.equal(elements["#notification-author"].textContent, "Second user");
  assert.equal(shownId(), "second");
  assert.equal(card.classList.contains("is-visible"), true);
});

test("visual notifications stay visible for the configured duration", () => {
  const { elements, socket, timerDelays } = createHarness("widget");
  socket.emit("message", JSON.stringify({
    type: "config",
    payload: { notificationDurationMs: 12000 },
  }));
  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: {
      ...notification("timed"),
      segments: [{ kind: "emoji", value: "👋", url: null }],
    },
  }));

  assert.equal(elements["#notification"].classList.contains("is-visible"), true);
  assert.equal(timerDelays.at(-1), 12000);
});

test("visual notifications fall back to eight seconds without a configured duration", () => {
  const { socket, timerDelays } = createHarness("widget");
  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: {
      ...notification("default-timed"),
      segments: [{ kind: "emoji", value: "👋", url: null }],
    },
  }));

  assert.equal(timerDelays.at(-1), 8000);
});

test("notifications show while media or YouTube plays", () => {
  const { elements, socket, shownId } = createHarness("widget");

  socket.emit("message", JSON.stringify({
    type: "stageClock",
    payload: { mediaBusy: true, musicBusy: true, notificationBusy: false },
  }));
  socket.emit("message", JSON.stringify({ type: "musicPlay", payload: { playbackId: "yt-1" } }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("beside-media") }));
  assert.equal(shownId(), "beside-media");
  assert.equal(elements["#notification"].classList.contains("is-visible"), true);
});

test("a card moves just off the media cards it would cover", () => {
  const { dodge } = vm.runInContext("RelayLayout", createHarness("obs").context);
  const card = { top: 16, height: 60, left: 1500, right: 1880 };
  // An audio card in the same corner: the text goes just below it.
  assert.equal(dodge(card, [{ top: 16, bottom: 176, left: 1480, right: 1900 }], 1080), 172);
  // A media elsewhere on screen does not move it.
  assert.equal(dodge(card, [{ top: 400, bottom: 700, left: 700, right: 1200 }], 1080), 0);
  // No room below the media: just above it.
  const low = { top: 1000, height: 60, left: 1500, right: 1880 };
  assert.equal(dodge(low, [{ top: 900, bottom: 1080, left: 1480, right: 1900 }], 1080), -172);
  // A media that fills the screen leaves no place: the card stays.
  assert.equal(dodge(card, [{ top: 0, bottom: 1080, left: 0, right: 1920 }], 1080), 0);
});

test("the OBS text card keeps clear of media while it shows", () => {
  let media = [{ top: 16, bottom: 176, left: 1480, right: 1900, width: 420, height: 160 }];
  const { elements, intervals, socket, shownId } = createHarness("obs", "en", false, true, {
    mediaRects: () => media,
  });
  socket.emit("message", JSON.stringify({ type: "config", payload: { notificationsObsEnabled: true } }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("beside-audio") }));
  assert.equal(shownId(), "beside-audio");
  const card = elements["#notification"];
  assert.equal(card.style.translate, "0 172px");
  // The media left the screen: the card goes back to its place.
  media = [];
  assert.equal(intervals.length, 1);
  intervals[0].callback();
  assert.equal(card.style.translate, "");

  // Widget windows are moved apart by Relay, not by the page.
  const widget = createHarness("widget", "en", false, true, { mediaRects: () => media });
  assert.equal(widget.intervals.length, 0);
});

test("the widget card shrinks its content until the window holds it", () => {
  const widget = createHarness("widget", "en", false, true);
  const card = widget.elements["#notification"];
  // Content 80 px tall at full size in a 60 px card: the name spilled over the edge.
  Object.defineProperty(card, "scrollHeight", {
    get() { return 80 * Number(card.style["--notification-fit"] ?? 1); },
  });
  widget.socket.emit("message", JSON.stringify({ type: "notification", payload: notification("long") }));
  assert.equal(widget.shownId(), "long");
  assert.equal(card.style["--notification-fit"], "0.75");
  // It fits again after the window grew.
  card.clientHeight = 100;
  widget.emitWindow("resize");
  assert.equal(card.style["--notification-fit"], "1");

  // OBS cards grow with their text and are never shrunk.
  const obs = createHarness("obs", "en", false, true);
  obs.socket.emit("message", JSON.stringify({ type: "config", payload: { notificationsObsEnabled: true } }));
  obs.socket.emit("message", JSON.stringify({ type: "notification", payload: notification("obs") }));
  assert.equal(obs.shownId(), "obs");
  assert.equal(obs.elements["#notification"].style["--notification-fit"], undefined);
});

test("a widget card on screen fits again when a setting changes it", () => {
  const widget = createHarness("widget", "en", false, true);
  const card = widget.elements["#notification"];
  let contentHeight = 60;
  Object.defineProperty(card, "scrollHeight", {
    get() { return contentHeight * Number(card.style["--notification-fit"] ?? 1); },
  });
  const send = (type, payload) => widget.socket.emit("message", JSON.stringify({ type, payload }));
  send("notification", notification("pinned"));
  assert.equal(card.style["--notification-fit"], "1");
  // Larger content scale: the card on screen shrinks its content at once.
  contentHeight = 80;
  send("config", { notificationWidgetGeometry: { contentScale: 150 } });
  assert.equal(card.style["--notification-fit"], "0.75");
  // Smaller text size: it grows back.
  contentHeight = 60;
  send("appearance", { language: "en", fontScale: 80 });
  assert.equal(card.style["--notification-fit"], "1");
  // At 400% in the smallest window it may go below half its scaled size.
  contentHeight = 400;
  send("config", { notificationWidgetGeometry: { contentScale: 400 } });
  assert.equal(card.style["--notification-fit"], "0.15");
});

test("the widget window keeps its height for the text, not for a vertical margin", () => {
  const placement = { anchor: "topLeft", marginX: 12, marginY: 16 };
  const widget = createHarness("widget", "en", false, true);
  widget.socket.emit("message", JSON.stringify({ type: "config", payload: { notificationWidgetGeometry: placement } }));
  assert.equal(widget.elements[".notification-stage"].style.padding, "4px 12px");
  // In OBS the margin still moves the card inside the source.
  const obs = createHarness("obs", "en", false, true);
  obs.socket.emit("message", JSON.stringify({ type: "config", payload: { notificationObsGeometry: placement } }));
  assert.equal(obs.elements[".notification-stage"].style.padding, "16px 12px");
});

test("a sticker-only text card grows with the content scale", () => {
  const css = fs.readFileSync(__dirname + "/notifications.css", "utf8");
  assert.match(css, /(?:^|\})\s*\.notification-card\.is-sticker-only\s*\{[^}]*max-width:\s*min\(calc\(360px \* var\(--notification-scale\)\)/);
  assert.match(css, /html\.notification-widget \.notification-card\.is-sticker-only\s*\{[^}]*max-width:\s*min\(calc\(360px \* var\(--notification-scale\)\), 100%\)/);
  // The whole message shows, in OBS and in the widget: no line limit.
  assert.doesNotMatch(css, /-webkit-line-clamp:\s*\d/);
  // The move label follows the text size (a later fixed size used to win).
  const badge = [...css.matchAll(/(?:^|\})\s*\.notification-move-badge\s*\{([^}]*)\}/g)].at(-1)[1];
  assert.match(badge, /font-size:\s*calc\(10px \* var\(--font-scale\)\)/);
});

test("notifications wait for the server stage grant before becoming visible", () => {
  const { elements, socket, shownId } = createHarness("widget", "en", false, false);
  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: notification("race"),
  }));

  assert.equal(elements["#notification"].classList.contains("is-visible"), false);
  assert.equal(shownId(), null);
  assert.deepEqual(socket.sent.at(-1), {
    type: "stageClock",
    payload: { lane: "notification", busy: true },
  });

  socket.emit("message", JSON.stringify({
    type: "stageClock",
    payload: { mediaBusy: false, musicBusy: false, notificationBusy: true },
  }));
  assert.equal(elements["#notification"].classList.contains("is-visible"), true);
  assert.equal(shownId(), "race");
});

test("OBS hides the completed card until the next claim is granted", () => {
  const { elements, socket, shownId, endCard } = createHarness("obs", "en", false, false);
  socket.emit("message", JSON.stringify({
    type: "config",
    payload: { notificationsObsEnabled: true },
  }));
  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: notification("first"),
  }));
  socket.emit("message", JSON.stringify({
    type: "stageClock",
    payload: { mediaBusy: false, musicBusy: false, notificationBusy: true },
  }));
  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: notification("second"),
  }));
  assert.equal(elements["#notification"].classList.contains("is-visible"), true);

  endCard();

  assert.equal(elements["#notification"].classList.contains("is-visible"), false);
  assert.equal(shownId(), null);
  assert.deepEqual(socket.sent.at(-1), {
    type: "stageClock",
    payload: { lane: "notification", busy: true },
  });

  socket.emit("message", JSON.stringify({
    type: "stageClock",
    payload: {
      mediaBusy: true,
      musicBusy: false,
      notificationBusy: false,
      granted: false,
      lane: "notification",
    },
  }));
  assert.equal(elements["#notification"].classList.contains("is-visible"), false);
});

test("skip and clear release the notification stage without leaving it stuck", () => {
  const { elements, socket } = createHarness("widget");
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("live") }));
  assert.deepEqual(socket.sent.at(-1), {
    type: "stageClock",
    payload: { lane: "notification", busy: true },
  });

  socket.emit("message", JSON.stringify({ type: "skip" }));
  assert.deepEqual(socket.sent.at(-1), {
    type: "stageClock",
    payload: { lane: "notification", busy: false },
  });

  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("again") }));
  socket.emit("message", JSON.stringify({ type: "clear" }));
  assert.deepEqual(socket.sent.at(-1), {
    type: "stageClock",
    payload: { lane: "notification", busy: false },
  });
  assert.equal(elements["#notification"].classList.contains("is-visible"), false);
});

test("sticker-only notifications use a compact layout and plain text resets it", () => {
  const { socket, elements } = createHarness("widget");
  socket.emit("message", JSON.stringify({ type: "testOutput", payload: { target: "notification", notification: { segments: [{ kind: "sticker", url: "demo.png" }] } } }));
  assert.equal(elements["#notification"].classList.contains("is-sticker-only"), true);
  socket.emit("message", JSON.stringify({ type: "clear" }));
  socket.emit("message", JSON.stringify({ type: "testOutput", payload: { target: "notification", notification: { text: "Next message" } } }));
  assert.equal(elements["#notification"].classList.contains("is-sticker-only"), false);
});

test("the compact card follows its text, shows three lines and animates its exit", () => {
  const css = fs.readFileSync(__dirname + "/notifications.css", "utf8");
  const card = css.slice(css.indexOf(".notification-card {"), css.indexOf("\n}", css.indexOf(".notification-card {")));
  assert.match(card, /width: fit-content/);
  assert.match(card, /min-height: calc\(56px \* var\(--notification-scale\)\)/);
  assert.match(card, /max-width: min\(calc\(340px/);
  // Colors, borders and motion come from the shared stream style.
  assert.match(card, /background-color: var\(--out-surface\)/);
  assert.match(card, /border: var\(--out-border\) solid var\(--out-line\)/);
  assert.match(card, /display var\(--out-exit-duration\) allow-discrete/);
  assert.match(css, /@starting-style\s*\{\s*\.notification-card\.is-visible/);
  // No overshooting curve: the entrance no longer bounces.
  assert.doesNotMatch(css, /cubic-bezier\([^)]*1\.12\)/);
  const html = fs.readFileSync(__dirname + "/index.html", "utf8");
  assert.ok(html.indexOf("/output-theme.css") < html.indexOf("notifications.css"));
  assert.ok(html.indexOf("/output-theme.js") < html.indexOf("notifications.js"));
});

test("appearance messages set the stream style on the notification page", () => {
  const harness = createHarness("obs", "en", false, true, { withTheme: true });
  const root = harness.context.document.documentElement;
  assert.equal(root.dataset.outputStyle, "graphite");
  assert.equal(root.dataset.outputBackground, "dark");
  harness.socket.emit("message", JSON.stringify({
    type: "appearance",
    payload: { language: "en", theme: "light", accentRgb: [20, 20, 120], fontScale: 100, design: "paper", outputStyle: "auto", outputBackground: "auto" },
  }));
  assert.equal(root.dataset.outputStyle, "paper");
  assert.equal(root.dataset.outputBackground, "light");
  assert.equal(harness.cssProperties["--accent-ink"], "#ffffff");
  harness.socket.emit("message", JSON.stringify({
    type: "appearance",
    payload: { language: "en", theme: "light", accentRgb: [88, 185, 137], fontScale: 100, design: "paper", outputStyle: "subtitle", outputBackground: "dark" },
  }));
  assert.equal(root.dataset.outputStyle, "subtitle");
  assert.equal(root.dataset.outputBackground, "dark");
});

function visualNotification(id, username = `User ${id}`) {
  return {
    ...notification(id, username),
    segments: [{ kind: "text", value: `Message ${id}` }],
  };
}

test("a pinned visual notification stays visible while later messages queue", () => {
  const { elements, socket, timers } = createHarness("widget");
  const first = visualNotification("pinned");

  socket.emit("message", JSON.stringify({ type: "notification", payload: first }));
  socket.emit("message", JSON.stringify({
    type: "messagePin",
    payload: { pinned: true, message: first },
  }));
  assert.equal(elements["#notification-author"].textContent, "User pinned");
  assert.equal(elements["#notification"].classList.contains("is-visible"), true);
  assert.equal([...timers.values()].some(({ delay }) => delay === 8000), false);

  socket.emit("message", JSON.stringify({ type: "notification", payload: visualNotification("queued") }));
  assert.equal(elements["#notification-author"].textContent, "User pinned");

  socket.emit("message", JSON.stringify({ type: "messagePin", payload: { pinned: false } }));
  assert.equal(elements["#notification-author"].textContent, "User queued");
  assert.equal(elements["#notification"].classList.contains("is-visible"), true);
});

test("a pinned plain-text notification keeps its card and the queue resumes on removal", async () => {
  const { elements, socket, timers } = createHarness("widget");
  const first = notification("spoken-pin");
  socket.emit("message", JSON.stringify({ type: "notification", payload: first }));
  socket.emit("message", JSON.stringify({
    type: "messagePin",
    payload: { pinned: true, message: first },
  }));
  assert.equal(elements["#notification"].classList.contains("is-visible"), true);

  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("after-pin") }));
  assert.equal(elements["#notification-author"].textContent, "User spoken-pin");
  socket.emit("message", JSON.stringify({ type: "messagePin", payload: { pinned: false } }));
  await nextMicrotask();
  assert.equal(elements["#notification-author"].textContent, "User after-pin");
});

test("reconnected notifications wait for the pin snapshot before draining queued messages", () => {
  const { elements, socket, sockets, runNextTimer } = createHarness("widget");
  const first = visualNotification("reconnect-pin");
  socket.emit("message", JSON.stringify({ type: "notification", payload: first }));
  socket.emit("message", JSON.stringify({ type: "messagePin", payload: { pinned: true, message: first } }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: visualNotification("reconnect-queued") }));

  socket.emit("close");
  assert.equal(elements["#notification"].classList.contains("is-visible"), false);
  runNextTimer();
  const reconnected = sockets.at(-1);
  reconnected.emit("open");
  assert.equal(elements["#notification"].classList.contains("is-visible"), false);
  reconnected.emit("message", JSON.stringify({
    type: "messagePin",
    payload: { pinned: true, message: first },
  }));
  assert.equal(elements["#notification-author"].textContent, "User reconnect-pin");
});

test("text notifications show the time sent, in the 24-hour or 12-hour format chosen", async () => {
  const { elements, socket, shownId } = createHarness();
  socket.emit("message", JSON.stringify({ type: "config", payload: { notificationsObsEnabled: true } }));
  const sentAt = new Date(2026, 11, 2, 14, 30).getTime();
  socket.emit("message", JSON.stringify({
    type: "notification",
    payload: { ...notification("1", "inertialie"), timestamp: sentAt },
  }));
  await nextMicrotask();
  assert.equal(shownId(), "1");
  const time = elements["#notification-time"];
  assert.equal(time.hidden, false);
  assert.equal(time.textContent, "14:30");
  // The setting applies live to the card on screen.
  socket.emit("message", JSON.stringify({ type: "config", payload: { clock12h: true } }));
  assert.match(time.textContent, /^2:30\sPM$/);
});

test("a notification without a time shows none", async () => {
  const { elements, socket } = createHarness();
  socket.emit("message", JSON.stringify({ type: "config", payload: { notificationsObsEnabled: true } }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("2") }));
  await nextMicrotask();
  assert.equal(elements["#notification-time"].hidden, true);
});

test("a featured message replaces the current card and unpin restores normal size", () => {
  const { elements, socket } = createHarness("obs");
  const send = (type, payload) => socket.emit("message", JSON.stringify({ type, payload }));
  send("config", { notificationsObsEnabled: true });
  send("messagePin", { pinned: true, message: visualNotification("first"), featuredUntilMs: 20000 });
  const card = elements["#notification"];
  assert.ok(card.classList.contains("is-featured"));
  send("messagePin", { pinned: true, message: visualNotification("first", "Updated author"), featuredUntilMs: 24000 });
  assert.equal(elements["#notification-author"].textContent, "Updated author");
  send("messagePin", { pinned: true, message: visualNotification("second"), featuredUntilMs: 25000 });
  assert.equal(elements["#notification-author"].textContent, "User second");
  send("messagePin", { pinned: false });
  assert.equal(card.classList.contains("is-featured"), false);
  assert.match(fs.readFileSync(__dirname + "/notifications.css", "utf8"), /\.notification-card\.is-featured \.notification-card__message\s*\{[^}]*font-size/);
});

const screenLabels = { screenUpNextCount: "À suivre · {count}", screenPollVotes: "Votes", screenPollTimeLeft: "Restant",
  pollWinner: "Gagnant", pollTie: "Égalité", pollNoVotes: "Aucun vote" };

test("up-next is an opt-in OBS-only count and stops displaying avatar requests when names are hidden", () => {
  const page = createHarness("obs","fr");
  const send = (type,payload) => page.socket.emit("message",JSON.stringify({type,payload}));
  const next = {count:2, avatars:["https://cdn.discordapp.com/avatars/one","https://cdn.discordapp.com/avatars/two"]};
  send("appearance",{language:"fr",screenLabels});
  send("upNext",next);
  assert.equal(page.elements["#up-next"].hidden,true);
  send("config",{upNextEnabled:true,showAuthor:true});
  send("upNext",next);
  assert.equal(page.elements["#up-next-count"].textContent,"À suivre · 2");
  assert.deepEqual(page.elements["#up-next-avatars"].children.map(node => node.src),next.avatars);
  send("config",{showAuthor:false});
  assert.equal(page.elements["#up-next-avatars"].children.length,0);
  send("upNext",{count:0,avatars:[]});
  assert.equal(page.elements["#up-next"].hidden,true);
  const widget=createHarness("widget","fr");
  for (const [type,payload] of [["appearance",{screenLabels}],["config",{upNextEnabled:true}],["upNext",next]]) {
    widget.socket.emit("message",JSON.stringify({type,payload}));
  }
  assert.equal(widget.elements["#up-next"].hidden,true);
});

test("OBS poll shows text and aggregate counts, handles ties and zero votes, and expires ten seconds after closing", () => {
  const page=createHarness("obs","fr"); let now=100000;
  page.context.Date=class extends Date {static now(){return now;}};
  const send=(type,payload)=>page.socket.emit("message",JSON.stringify({type,payload}));
  const endsAt=now+65000;
  const poll={question:"Choose <boss>",answers:[{text:"A",votes:2},{text:"B",votes:1}],totalVotes:3,endsAt,finished:false};
  send("appearance",{screenLabels,language:"fr"});
  send("poll",poll); assert.equal(page.elements["#screen-poll"].hidden,true);
  send("config",{pollEnabled:true});send("poll",poll);
  assert.equal(page.elements["#screen-poll"].hidden,false);
  assert.equal(page.elements["#poll-question"].textContent,"Choose <boss>");
  assert.equal(page.elements["#poll-total"].textContent,"Votes · 3");
  assert.equal(page.elements["#poll-clock"].textContent,"Restant · 1:05");
  const bar=page.elements["#poll-answers"].children[0].children[2];
  assert.equal(bar.value,2);assert.equal(bar.max,3);
  now=endsAt;send("poll",{...poll,finished:true});
  assert.equal(page.elements["#poll-result"].textContent,"Gagnant · A");
  const tie={...poll,finished:true,answers:[{text:"A",votes:2},{text:"B",votes:2}],totalVotes:4};
  send("poll",tie); assert.equal(page.elements["#poll-result"].textContent,"Égalité · A, B");
  send("poll",{...tie,answers:[{text:"A",votes:0},{text:"B",votes:0}],totalVotes:0});
  assert.equal(page.elements["#poll-result"].textContent,"Aucun vote");
  now=endsAt+9999; assert.ok(page.runTimerByDelay(1000));assert.equal(page.elements["#screen-poll"].hidden,false);
  now++; assert.ok(page.runTimerByDelay(1));assert.equal(page.elements["#screen-poll"].hidden,true);
  now=100000;send("poll",poll);send("outputsPaused",true);send("poll",poll);assert.equal(page.elements["#screen-poll"].hidden,true);
  send("outputsPaused",false);send("poll",poll);send("clear",null);
  assert.equal(page.elements["#screen-poll"].hidden,true);
  send("poll",poll);send("config",{pollEnabled:false});assert.equal(page.elements["#screen-poll"].hidden,true);
});

test("owner widget shows the live poll between notification cards", async () => {
  const page=createHarness("widget","fr");
  const send=(type,payload)=>page.socket.emit("message",JSON.stringify({type,payload}));
  const poll={question:"Boss?",answers:[{text:"A",votes:1},{text:"B",votes:0}],totalVotes:1,endsAt:Date.now()+60000,finished:false};
  send("appearance",{screenLabels,language:"fr"});send("config",{pollEnabled:true});send("poll",poll);
  assert.equal(page.elements["#screen-poll"].hidden,false);
  send("notification",notification("over-poll"));
  assert.equal(page.elements["#screen-poll"].hidden,true,"a message card takes the window");
  page.endCard();await nextMicrotask();
  assert.equal(page.elements["#screen-poll"].hidden,false);
});

test("widget requests bounded natural content height, restores on hide and never resizes an OBS or preview window", async () => {
  for (const [target,preview] of [["widget",false],["obs",false],["widget",true]]) {
    const page=createHarness(target,"en",preview), calls=[];
    page.context.window.getComputedStyle=()=>({paddingTop:"4px",paddingBottom:"4px"});
    page.context.window.__TAURI__={core:{invoke:async (name,args)=>{calls.push([name,args.height]);return true;}}};
    page.elements["#notification"].getBoundingClientRect=()=>({height:470});
    const send=(type,payload)=>page.socket.emit("message",JSON.stringify({type,payload}));
    send("config",{notificationsObsEnabled:true,notificationWidgetMaxHeight:300,obsCardMaxHeight:180});
    send("messagePin",{pinned:true,message:visualNotification("tall")});
    await Promise.resolve();
    assert.equal(page.context.document.documentElement.classList.contains("obs-card-limit"),target==="obs");
    if (target==="widget" && !preview) {
      await new Promise(resolve=>setImmediate(resolve));
      assert.deepEqual(calls,[["fit_notification_widget",0],["fit_notification_widget",300]]);
      page.emitWindow("resize");await Promise.resolve();
      assert.equal(calls.length,2);
      send("messagePin",{pinned:false});
      await new Promise(resolve=>setImmediate(resolve));
      assert.deepEqual(calls.at(-1),["fit_notification_widget",0]);
    } else assert.deepEqual(calls,[]);
  }
});

test("zero screen heights keep previous card and widget behavior and growth is restricted to the native notification capability", () => {
  const widget=createHarness("widget");
  let calls=0; widget.context.window.__TAURI__={core:{invoke(){calls++;return Promise.resolve(true);}}};
  widget.socket.emit("message",JSON.stringify({type:"config",payload:{obsCardMaxHeight:0,notificationWidgetMaxHeight:0}}));
  widget.socket.emit("message",JSON.stringify({type:"messagePin",payload:{pinned:true,message:visualNotification("original")}}));
  assert.equal(calls,0);
  assert.equal(widget.context.document.documentElement.classList.contains("widget-auto-grow"),false);
  const capability=JSON.parse(fs.readFileSync(__dirname+"/../src-tauri/capabilities/notification-fit.json","utf8"));
  assert.deepEqual(capability.windows,["notification-widget"]);
  assert.deepEqual(capability.permissions,["allow-fit-notification-widget"]);
  assert.deepEqual(capability.remote.urls,["http://localhost:*/notifications"]);
});

test("small OBS caps clip outside the scaled padding and borders; default cards keep their own layout", () => {
  const page=createHarness("obs");
  const send=(type,payload)=>page.socket.emit("message",JSON.stringify({type,payload}));
  for (const [height,scale] of [[10,100],[50,400],[1,400]]) {
    send("config",{notificationsObsEnabled:true,obsCardMaxHeight:height,notificationObsGeometry:{contentScale:scale}});
    send("messagePin",{pinned:true,featuredUntilMs:Date.now()+10000,message:visualNotification("tall")});
    assert.equal(page.cssProperties["--obs-card-max-height"],height+"px");
    assert.equal(page.elements["#notification-limit"].hidden,false);
    assert.ok(page.context.document.documentElement.classList.contains("obs-card-limit"));
  }
  send("clear",null);
  assert.equal(page.elements["#notification-limit"].hidden,true);
  send("config",{obsCardMaxHeight:0});
  assert.equal(page.context.document.documentElement.classList.contains("obs-card-limit"),false);
  const html=fs.readFileSync(__dirname+"/index.html","utf8");
  const css=fs.readFileSync(__dirname+"/notifications.css","utf8");
  assert.match(html,/<div id="notification-limit" hidden>\s*<article id="notification"/);
  assert.match(css,/#notification-limit\s*\{ display: contents; \}/);
  const clip=css.match(/\.obs-card-limit #notification-limit\s*\{([^}]+)\}/)[1];
  for (const rule of ["max-height: min(100vh, var(--obs-card-max-height))","overflow: hidden","min-height: 0","padding: 0","border: 0"]) assert.ok(clip.includes(rule),rule);
});

test("an opted-in Game Troll receipt works independently of ordinary OBS notifications", () => {
  const { elements,socket }=createHarness("obs");
  const send=(type,payload)=>socket.emit("message",JSON.stringify({type,payload}));
  send("config",{notificationsObsEnabled:false,gameTrollEnabled:true});
  send("messagePin",{pinned:false});
  send("notification",visualNotification("ordinary"));
  assert.notEqual(elements["#notification-author"].textContent,"User ordinary");
  send("notification",{...visualNotification("receipt"),gameTrollReceipt:true});
  send("stageClock",{mediaBusy:false,musicBusy:false,notificationBusy:true});
  assert.equal(elements["#notification-author"].textContent,"User receipt");
  send("config",{notificationsObsEnabled:false,gameTrollEnabled:true});
  assert.ok(elements["#notification"].classList.contains("is-visible"));
  send("config",{notificationsObsEnabled:true,gameTrollEnabled:false});
  assert.equal(elements["#notification"].classList.contains("is-visible"),false);
});

test("a pin that arrives while a card waits for its grant does not stop later cards", async () => {
  const { socket } = createHarness("obs", "en", false, false);
  const claims = () => socket.sent.filter((message) => message.type === "stageClock").map((message) => message.payload.busy);
  socket.emit("message", JSON.stringify({ type: "config", payload: { notificationsObsEnabled: true } }));
  socket.emit("message", JSON.stringify({ type: "messagePin", payload: { pinned: false } }));
  socket.emit("message", JSON.stringify({ type: "notification", payload: notification("1") }));
  await nextMicrotask();
  assert.deepEqual(claims(), [true]);

  socket.emit("message", JSON.stringify({ type: "messagePin", payload: { pinned: true, message: notification("pin") } }));
  socket.emit("message", JSON.stringify({ type: "messagePin", payload: { pinned: false } }));
  await nextMicrotask();
  // The waiting card asks for the place again once the pin is gone.
  assert.equal(claims().at(-1), true);
  assert.equal(claims().filter(Boolean).length, 2);
});

test("replies show one safe context line, hide it on ordinary messages and redact it in anonymous mode", () => {
  for (const target of ["obs", "widget"]) {
    const { elements, socket } = createHarness(target, "fr");
    const send = (type, payload) => socket.emit("message", JSON.stringify({ type, payload }));
    const pin = (message) => send("messagePin", { pinned: true, message });
    const first = { ...notification("1"), reply: { author: notification("2", "Alex").author, text: "<b>hello</b>" } };
    send("config", { notificationsObsEnabled: true });
    pin(first);
    assert.equal(elements["#notification-reply"].hidden, false);
    assert.equal(elements["#reply-author"].textContent, "Alex");
    assert.equal(elements["#reply-text"].textContent, "<b>hello</b>");
    assert.equal(elements["#reply-avatar"].src, first.reply.author.displayAvatarUrl);
    assert.equal(elements["#notification-message"].textContent, "Message 1");
    send("config", { showAuthor: false });
    assert.equal(elements["#reply-author"].textContent, "Réponse");
    assert.equal(elements["#reply-text"].textContent, "");
    assert.equal(elements["#reply-avatar"].src, "");
    assert.equal(elements["#reply-avatar"].hidden, true);
    send("config", { showAuthor: true });
    assert.equal(elements["#reply-author"].textContent, "Alex");
    pin({ ...notification("3"), reply: { text: "" } });
    assert.equal(elements["#reply-author"].textContent, "Réponse");
    assert.equal(elements["#reply-text"].textContent, "");
    pin(notification("4"));
    assert.equal(elements["#notification-reply"].hidden, true);
    assert.equal(elements["#reply-author"].textContent, "");
  }
});

test("a cached sticker stays in the message on both outputs without forwarding credentials", () => {
  for (const target of ["obs", "widget"]) {
    const { elements, socket } = createHarness(target);
    const send = (type, payload) => socket.emit("message", JSON.stringify({ type, payload }));
    send("config", { notificationsObsEnabled: true });
    const path = "/media-cache/sticker-411";
    const remote = "https://relay.invalid/media-cache/sticker-412";
    const segments = [{ kind: "text", value: "Hello" },
      { kind: "sticker", value: "wave", url: path },
      { kind: "sticker", value: "cheer", url: remote }];
    send("notification", { ...notification("1"), segments });
    const children = elements["#notification-message"].children;
    assert.equal(children.length, 3);
    assert.equal(children[0].textContent, "Hello");
    assert.equal(children[1].src, path + "?secret=private");
    assert.equal(children[2].src, remote);
    assert.ok(!JSON.stringify(socket.sent).includes("?secret="));
  }
});

test("sticker-only cards use the sticker duration while captions use the message duration", () => {
  const { socket, timerDelays } = createHarness("widget");
  const send = (type, payload) => socket.emit("message", JSON.stringify({ type, payload }));
  send("config", { stickerDurationMs: 5000, notificationDurationMs: 9000 });
  const sticker = { kind: "sticker", value: "wave", url: "wave.png" };
  send("notification", { ...notification("1"), segments: [sticker] });
  assert.equal(timerDelays.at(-1), 5000);
  send("clear", {});
  send("notification", { ...notification("2"), segments: [{ kind: "text", value: "Hi" }, sticker] });
  assert.equal(timerDelays.at(-1), 9000);
});
