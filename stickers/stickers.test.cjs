const assert = require("node:assert/strict");
const fs = require("node:fs");
const test = require("node:test");
const vm = require("node:vm");

function classList() {
  const values = new Set();
  return {
    add: (...names) => names.forEach((name) => values.add(name)),
    remove: (...names) => names.forEach((name) => values.delete(name)),
    contains: (name) => values.has(name),
  };
}

function createHarness(search = "?secret=private") {
  const elements = {
    "#sticker-stage": { style: {} },
    "#sticker": {
      alt: "",
      classList: classList(),
      onerror: null,
      onload: null,
      src: "",
      removeAttribute(name) { if (name === "src") this.src = ""; },
    },
    "#sticker-fallback": {
      classList: classList(),
      hidden: true,
    },
  };
  const sockets = [];
  const delays = [];
  class MockWebSocket {
    constructor(url) {
      this.url = url;
      this.listeners = new Map();
      this.readyState = 1;
      this.sent = [];
      sockets.push(this);
    }
    send(data) { this.sent.push(JSON.parse(data)); }
    addEventListener(type, listener) { this.listeners.set(type, listener); }
    emit(type, data) { this.listeners.get(type)?.({ data }); }
    close() {}
  }
  const window = {
    location: {
      protocol: "http:", host: "127.0.0.1:4590", port: "4590",
      href: "http://127.0.0.1:4590/stickers" + search, search,
      replace() {},
    },
    innerWidth: 1280, innerHeight: 720,
    listeners: {},
    addEventListener(name, fn) { this.listeners[name] = fn; },
    clearTimeout() {},
    requestAnimationFrame(callback) { callback(); },
    setTimeout(_, delay) { delays.push(delay); return delays.length; },
  };
  const root = { classList: classList() };
  const context = vm.createContext({
    URL,
    URLSearchParams,
    WebSocket: MockWebSocket,
    document: { documentElement: root, listeners: {}, addEventListener(name, fn) { this.listeners[name] = fn; }, querySelector: (selector) => elements[selector] },
    encodeURIComponent,
    window,
  });
  vm.runInContext(fs.readFileSync(__dirname + "/../outputs/connection.js", "utf8"), context);
  vm.runInContext(fs.readFileSync(__dirname + "/../outputs/layout.js", "utf8"), context);
  vm.runInContext(fs.readFileSync(__dirname + "/stickers.js", "utf8"), context);
  const socket = sockets[0];
  const configure = (mediaObsGeometry) => socket.emit("message", JSON.stringify({ type: "config", payload: { mediaObsGeometry } }));
  return { elements, socket, sockets, delays, window, configure, root };
}

test("stickers follow OBS geometry during playback, resize and return to legacy centering", () => {
  const html = fs.readFileSync(__dirname + "/index.html", "utf8");
  assert.match(html, /src="\/output-layout\.js"[\s\S]*src="\/sticker-assets\/stickers\.js"/);
  const { elements, socket, window, configure } = createHarness();
  const stage = elements["#sticker-stage"];
  socket.emit("message", JSON.stringify({ type: "sticker", payload: { format: "png", url: "/small.png" } }));
  socket.emit("message", JSON.stringify({ type: "stageClock", payload: { mediaBusy: true, stickerBusy: true } }));
  elements["#sticker"].onload();
  configure({ anchor: "topRight", marginX: 20, marginY: 10, contentScale: 150, maxSize: 80 });
  assert.equal(stage.style.width, "360px");
  assert.equal(stage.style.left, "900px");
  assert.equal(stage.style.top, "10px");
  window.innerWidth = 320;
  window.innerHeight = 220;
  window.listeners.resize();
  assert.equal(stage.style.width, "160px");
  assert.equal(stage.style.height, "160px");
  assert.equal(stage.style.left, "140px");
  configure({ anchor: "legacy", contentScale: 400, maxSize: 10 });
  assert.equal(stage.style.width, "19.6px");
  assert.equal(stage.style.height, "19.6px");
  assert.equal(stage.style.left, "");
  assert.equal(stage.style.top, "");
  assert.equal(stage.style.margin, "");
  assert.equal(elements["#sticker"].classList.contains("is-visible"), true);
});

test("only previews have a black background and large margins leave room for the sticker", () => {
  const { root, elements, window, configure } = createHarness("?preview=1&sample=sticker");
  assert.ok(root.classList.contains("sticker-preview"));
  assert.equal(createHarness().root.classList.contains("sticker-preview"), false);
  assert.match(fs.readFileSync(__dirname + "/stickers.css", "utf8"), /html\.sticker-preview,\s*html\.sticker-preview body\s*\{\s*background:\s*#000;/);
  const style = elements["#sticker-stage"].style;
  configure({ anchor: "legacy", contentScale: 50 });
  assert.equal(style.width, "120px");
  configure({ anchor: "legacy" });
  assert.equal(style.width, "240px");
  window.innerWidth = 240;
  window.innerHeight = 120;
  configure({ anchor: "bottomRight", marginX: 200, marginY: 200 });
  assert.equal(style.width, "40px");
  assert.equal(style.width, style.height);
  assert.equal(style.left, "120px");
  assert.equal(style.top, "40px");
});

test("sticker preview follows config and ignores live playback without claiming the stage", () => {
  const { elements, socket, delays, configure } = createHarness("?preview=1&sample=sticker");
  assert.match(socket.url, /role=sticker&source=sticker&client=preview&/);
  configure({ anchor: "bottomLeft", marginX: 10, marginY: 20, contentScale: 50 });
  for (const type of ["sticker", "stageClock", "skip", "clear"]) {
    socket.emit("message", JSON.stringify({ type, payload: { url: "/live.png", stickerBusy: true } }));
  }
  assert.equal(elements["#sticker-stage"].style.top, "580px");
  assert.equal(elements["#sticker"].src, "/overlay-assets/relay-radar.png");
  assert.equal(elements["#sticker"].classList.contains("is-visible"), true);
  assert.deepEqual(socket.sent, []);
  assert.deepEqual(delays, []);
});

test("sticker output identifies itself and accepts isolated tests", () => {
  const { elements, socket } = createHarness();
  assert.match(socket.url, /role=sticker&source=sticker&client=obs&secret=private&deadlines=1$/);

  socket.emit("message", JSON.stringify({
    type: "testOutput",
    payload: {
      target: "sticker",
      sticker: {
        name: "Relay sticker test",
        format: "png",
        url: "/overlay-assets/relay-radar.png",
      },
    },
  }));

  assert.equal(elements["#sticker"].src, "");
  socket.emit("message", JSON.stringify({
    type: "stageClock",
    payload: { mediaBusy: false, musicBusy: false, notificationBusy: false, stickerBusy: true },
  }));
  assert.equal(elements["#sticker"].src, "/overlay-assets/relay-radar.png");
  assert.equal(elements["#sticker"].alt, "Relay sticker test");
});

test("the skip shortcut ends the sticker on screen and releases its stage place", () => {
  const { elements, socket } = createHarness();
  const sticker = (name) => ({ type: "sticker", payload: { name, format: "png", url: `/stickers/${name}.png` } });
  socket.emit("message", JSON.stringify(sticker("first")));
  socket.emit("message", JSON.stringify(sticker("second")));
  socket.emit("message", JSON.stringify({ type: "stageClock", payload: { stickerBusy: true } }));
  assert.equal(elements["#sticker"].alt, "first");
  const before = socket.sent.length;

  socket.emit("message", JSON.stringify({ type: "skip" }));
  // The first sticker is gone and the stage is released.
  assert.equal(elements["#sticker"].src, "");
  assert.deepEqual(socket.sent.slice(before).map((message) => message.payload), [{ lane: "sticker", busy: false }]);
  // Once the server confirms, the page claims the stage for the next sticker.
  socket.emit("message", JSON.stringify({ type: "stageClock", payload: { stickerBusy: false } }));
  assert.deepEqual(socket.sent.at(-1).payload, { lane: "sticker", busy: true });
  socket.emit("message", JSON.stringify({ type: "stageClock", payload: { stickerBusy: true } }));
  assert.equal(elements["#sticker"].alt, "second");
});

test("the sticker and its fallback share the centred cell and a hidden fallback takes no space", () => {
  const css = fs.readFileSync(__dirname + "/stickers.css", "utf8");
  // Both in grid cell 1/1: an image without a source no longer takes a row of its own.
  assert.match(css, /(?:^|\})\s*\.sticker,\r?\n\.sticker-fallback\s*\{[^}]*grid-area:\s*1\s*\/\s*1;/);
  // `display: block` would otherwise beat the browser's [hidden] rule.
  assert.match(css, /(?:^|\})\s*\.sticker-fallback\[hidden\]\s*\{[^}]*display:\s*none;/);
});

test("sticker reconnect keeps pending work and probes a moved server", () => {
  const source = fs.readFileSync(__dirname + "/../outputs/connection.js", "utf8") + fs.readFileSync(__dirname + "/stickers.js", "utf8");
  assert.match(
    source,
    /function interruptStickerPlayback\(\)\s*\{(?![^}]*queue\.length\s*=\s*0)[^}]*currentSticker\s*=\s*undefined/s,
  );
  assert.match(source, /socket\.addEventListener\("close"[\s\S]*interruptStickerPlayback\(\)/);
  assert.match(source, /function moveToPendingPort\(\)[\s\S]*RelayConnection\.moveToPort\(pendingPort/);
  const shared = fs.readFileSync(__dirname + "/../outputs/connection.js", "utf8");
  assert.match(shared, /moveToPort\([\s\S]*new WebSocket[\s\S]*probe\.addEventListener\("open"/);
  assert.match(shared, /probeWatchdog[\s\S]*probe\.close\(\)/);
  assert.match(
    source,
    /configuredPort[\s\S]*Number\.isInteger\(configuredPort\)[\s\S]*configuredPort <= 65535/,
  );
});

test("returning to the current sticker port cancels a pending move", () => {
  const { socket, sockets, delays } = createHarness();
  for (const port of [4600, 4590]) socket.emit("message", JSON.stringify({ type: "config", payload: { port } }));
  socket.emit("close");
  assert.equal(sockets.length, 1);
  assert.deepEqual(delays, [1000]);
});

test("only a loaded Discord sticker acknowledges display, never its fallback", () => {
  for (const loaded of [true, false]) {
    const { elements, socket } = createHarness();
    socket.emit("message", JSON.stringify({ type: "sticker", payload: {
      format: "png", name: "Sample", url: "/sample.png", displayTicket: 55,
    } }));
    socket.emit("message", JSON.stringify({ type: "stageClock", payload: { stickerBusy: true } }));
    const acks = () => socket.sent.filter(({ type }) => type === "mediaDisplayed");
    assert.deepEqual(acks(), []);
    if (loaded) elements["#sticker"].onload();
    else elements["#sticker"].onerror();
    assert.deepEqual(acks(), loaded ? [{ type: "mediaDisplayed", payload: 55 }] : []);
  }
});

test("a sticker shows at once while media or music plays", () => {
  const { elements, socket } = createHarness();
  socket.emit("message", JSON.stringify({ type: "musicPlay", payload: {} }));
  socket.emit("message", JSON.stringify({ type: "stageClock", payload: { mediaBusy: true, musicBusy: true } }));
  socket.emit("message", JSON.stringify({ type: "sticker", payload: { name: "now", format: "png", url: "/now.png" } }));
  assert.deepEqual(socket.sent.at(-1).payload, { lane: "sticker", busy: true });
  socket.emit("message", JSON.stringify({ type: "stageClock", payload: { mediaBusy: true, musicBusy: true, stickerBusy: true } }));
  assert.equal(elements["#sticker"].alt, "now");
});
