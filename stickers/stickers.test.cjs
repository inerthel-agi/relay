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

function createHarness() {
  const elements = {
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
      href: "http://127.0.0.1:4590/stickers?secret=private", search: "?secret=private",
      replace() {},
    },
    addEventListener() {},
    clearTimeout() {},
    requestAnimationFrame(callback) { callback(); },
    setTimeout(_, delay) { delays.push(delay); return delays.length; },
  };
  const context = vm.createContext({
    URL,
    URLSearchParams,
    WebSocket: MockWebSocket,
    document: { listeners: {}, addEventListener(name, fn) { this.listeners[name] = fn; }, querySelector: (selector) => elements[selector] },
    encodeURIComponent,
    window,
  });
  vm.runInContext(fs.readFileSync(__dirname + "/../outputs/connection.js", "utf8"), context);
  vm.runInContext(fs.readFileSync(__dirname + "/stickers.js", "utf8"), context);
  return { elements, socket: sockets[0], sockets, delays };
}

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
