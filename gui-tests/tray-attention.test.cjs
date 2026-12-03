const assert = require("node:assert/strict");
const fs = require("node:fs");
const test = require("node:test");
const vm = require("node:vm");

const traySource = fs.readFileSync(__dirname + "/../gui/tray.js", "utf8");
const attentionSource = traySource.slice(traySource.indexOf("let attentionPage"), traySource.indexOf("async function refreshTray"));

function setup() {
  const elements = {
    "#tray-attention": { hidden: true },
    "#tray-attention-label": { textContent: "" },
    "#tray-attention-action": { textContent: "" },
  };
  const context = vm.createContext({
    document: { querySelector: (selector) => elements[selector] },
    translate: (key) => ({ pendingReview: "{count} waiting", reviewNow: "Review", discordNotReady: "Offline", openDiscordSettings: "Open Discord" })[key],
  });
  vm.runInContext(`${attentionSource}\nglobalThis.renderAttentionForTest = renderAttention;\nglobalThis.attentionPageForTest = () => attentionPage;`, context);
  return { elements, context };
}

test("pending moderation takes priority and opens the Control room, where the review queue lives", () => {
  const { elements, context } = setup();
  context.renderAttentionForTest({ pendingMedia: [{}, {}], bot: { connected: false } });
  assert.equal(elements["#tray-attention"].hidden, false);
  assert.equal(elements["#tray-attention-label"].textContent, "2 waiting");
  assert.equal(context.attentionPageForTest(), "live");
});

test("held texts count in the tray reminder like held media", () => {
  const { elements, context } = setup();
  context.renderAttentionForTest({ pendingMedia: [{}], pendingTextCount: 2, bot: { connected: true } });
  assert.equal(elements["#tray-attention"].hidden, false);
  assert.equal(elements["#tray-attention-label"].textContent, "3 waiting");
  context.renderAttentionForTest({ pendingMedia: [], pendingTextCount: 1, bot: { connected: true } });
  assert.equal(context.attentionPageForTest(), "live");
});

test("a disconnected bot points to the Discord page", () => {
  const { elements, context } = setup();
  context.renderAttentionForTest({ pendingMedia: [], bot: { connected: false } });
  assert.equal(elements["#tray-attention-action"].textContent, "Open Discord");
  assert.equal(context.attentionPageForTest(), "discord");
});

test("nothing to do hides the attention row", () => {
  const { elements, context } = setup();
  context.renderAttentionForTest({ pendingMedia: [], bot: { connected: true } });
  assert.equal(elements["#tray-attention"].hidden, true);
  assert.equal(context.attentionPageForTest(), null);
});

test("the tray passes the page to the panel command", () => {
  assert.match(traySource, /runAction\(event\.currentTarget, "tray_open_control_panel", \{ page: attentionPage \}\)/);
});

test("tray polls visible runtime status and discards a late opening snapshot", async () => {
  const pending = [];
  const rendered = [];
  let startupReads = 0;
  let tick;
  const context = vm.createContext({
    window: { clearTimeout() {}, setTimeout(fn) { tick = fn; } },
    document: { hidden: false }, applyTrayLanguage() {},
    elements: { startup: { setAttribute() {} } },
    render: (status) => rendered.push(status),
    invoke(command) {
      if (command === "get_runtime_status") return new Promise(resolve => pending.push(resolve));
      startupReads++;
      return Promise.resolve(true);
    },
  });
  vm.runInContext(traySource.slice(traySource.indexOf("let refreshGeneration"), traySource.indexOf("async function runAction")), context);
  const first = context.refreshTray();
  const second = context.refreshTray();
  pending[1]("new");
  await second;
  pending[0]("old");
  await first;
  tick();
  pending[2]("live");
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(rendered, ["new", "live"]);
  assert.equal(startupReads, 2);
  context.document.hidden = true;
  tick();
  assert.equal(pending.length, 3);
});

test("a rejected tray action displays its translated error", async () => {
  const button = { textContent: "Panique", getAttribute: () => null };
  const actionError = { hidden: true };
  const context = vm.createContext({
    elements: { actionError }, translate: () => "Échec de l’action",
    invoke: async () => { throw Error("failed"); }, refreshTray: async () => {},
  });
  vm.runInContext(traySource.slice(traySource.indexOf("async function runAction"), traySource.indexOf("elements.openPanel.addEventListener")), context);
  await context.runAction(button, "panic_stop");
  assert.equal(button.disabled, false);
  assert.equal(actionError.hidden, false);
  assert.equal(actionError.textContent, "Échec de l’action · Panique");
});

test("the session dismiss button clears its row and the tray error only when no other alert remains", async () => {
  const panel = fs.readFileSync(__dirname + "/../gui/panel.js", "utf8");
  const { alertLines } = require("../gui/diagnostics.mjs");
  const { fr } = require("../gui/translations.mjs").translations;
  const nodes = new Map();
  function element(tag) {
    const classes = new Set();
    return {
      tag, classes, children: [], dataset: {}, handlers: {},
      classList: { toggle(name, on) { if (on) classes.add(name); else classes.delete(name); } },
      setAttribute() {}, toggleAttribute() {},
      append(...children) { this.children.push(...children); },
      replaceChildren(...children) { this.children = children; },
      addEventListener(event, callback) { this.handlers[event] = callback; },
    };
  }
  function lookup(id) {
    if (!nodes.has(id)) nodes.set(id, element("div"));
    return nodes.get(id);
  }
  const session = { source: "session", message: "previousUncleanExit", atMs: 1 };
  const cleanup = { source: "cleanup", message: "cleanupReadFailed", atMs: 2 };
  const status = { bot: { connected: true, alerts: [] }, server: { connected: true, overlayClients: 0 }, widget: {}, notificationWidget: {} };
  const calls = [];
  const ui = vm.createContext({
    document: { createElement: element, querySelector: lookup }, $: lookup, alertLines,
    t: (key) => fr[key], locale: "fr", translate: (key) => key,
    invoke: async (...args) => {
      calls.push(args);
      status.bot.alerts = status.bot.alerts.filter((a) => a.source !== "session");
    },
    refreshRuntimeStatus: refresh,
  });
  vm.runInContext(panel.slice(panel.indexOf("function renderStatusAlerts("), panel.indexOf("function setBotStatus(")), ui);
  vm.runInContext(traySource.slice(traySource.indexOf("const elements ="), traySource.indexOf("let refreshGeneration")), ui);
  function refresh() {
    ui.renderStatusAlerts(status.bot.alerts, String);
    ui.render(status);
  }

  for (const otherAlerts of [[cleanup], []]) {
    status.bot.alerts = [...otherAlerts, session];
    refresh();
    const list = lookup("#runtime-alert-list");
    const tray = lookup("#relay-indicator");
    const buttons = () => list.children.flatMap((row) => row.children.filter((child) => child.tag === "button"));
    assert.equal(tray.classes.has("is-error"), true);
    assert.equal(buttons().length, 1);
    const button = buttons()[0];
    assert.equal(button.type, "button");
    assert.equal(button.textContent, fr.dismissSessionAlert);
    assert.ok(list.children.at(-1).children.includes(button));
    await button.handlers.click();
    assert.deepEqual(calls.pop(), ["dismiss_session_alert"]);
    assert.equal(buttons().length, 0);
    assert.equal(list.children.length, otherAlerts.length);
    assert.equal(lookup("#runtime-alerts").hidden, otherAlerts.length === 0);
    assert.equal(tray.classes.has("is-error"), otherAlerts.length > 0);
  }
});
