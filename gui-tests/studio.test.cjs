const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
test("presets validate stored data and preserve safe geometry", async () => {
  const { normalizePreset, readPresets } = await import("../gui/output-presets.mjs");
  assert.equal(normalizePreset({ name: "" }), null);
  const preset = normalizePreset({ name: "OBS", geometry: { contentScale: 500, marginX: -5, anchor: "invalid" } });
  assert.equal(preset.geometry.contentScale, 400);
  assert.equal(preset.geometry.marginX, 0);
  assert.equal(preset.geometry.anchor, "legacy");
  // Older presets have no maximum media size: the whole source.
  assert.equal(preset.geometry.maxSize, 100);
  assert.equal(normalizePreset({ name: "Small", geometry: { maxSize: 5 } }).geometry.maxSize, 10);
  assert.equal(normalizePreset({ name: "Half", geometry: { maxSize: 50 } }).geometry.maxSize, 50);
  assert.deepEqual(readPresets({ getItem: () => "invalid json" }, "presets"), []);
  assert.equal(readPresets({ getItem: () => JSON.stringify(Array.from({length: 20}, () => preset)) }, "presets").length, 12);
});
test("shared output placement supports every edge without clipping", () => {
  const context = vm.createContext({});
  vm.runInContext(fs.readFileSync(__dirname + "/../outputs/layout.js", "utf8") + ";globalThis.layout=RelayLayout", context);
  for (const anchor of context.layout.anchors) {
    const position = context.layout.position(300, 160, 640, 360, { anchor, marginX: 20, marginY: 16 });
    if (anchor === "legacy") { assert.equal(position, null); continue; }
    assert.ok(position.left >= 0 && position.left + 300 <= 640);
    assert.ok(position.top >= 0 && position.top + 160 <= 360);
  }
  assert.equal(context.layout.position(300,160,640,360,{anchor:"topRight",marginX:20,marginY:16}).left,320);
});
test("Relay presets move an output without touching its size or saved presets", async () => {
  const { builtInPresets, initializePresetControls } = await import("../gui/output-presets.mjs");
  const { translations } = require("./all-translations.cjs");
  const anchors = ["topLeft", "topCenter", "topRight", "center", "bottomLeft", "bottomCenter", "bottomRight"];
  for (const lang of Object.values(translations)) {
    for (const key of ["presetBuiltIn", "presetSaved", "presetLimit", ...builtInPresets.map((preset) => preset.label)]) assert.ok(lang[key], key);
  }
  for (const preset of builtInPresets) if (preset.geometry.anchor) assert.ok(anchors.includes(preset.geometry.anchor));
  const node = () => ({ dataset: {}, children: [], listeners: {}, append(...c) { this.children.push(...c); }, addEventListener(type, fn) { this.listeners[type] = fn; } });
  globalThis.document = { createElement: () => node() };
  const field = (name, value) => Object.assign(node(), { value, dataset: { geometryField: name } });
  const geometry = [field("marginX", "5"), field("marginY", "5"), field("contentScale", "100")];
  const width = Object.assign(node(), { value: "900", dataset: { sizeField: "width" } });
  const select = Object.assign(node(), { value: "", replaceChildren(...c) { this.children = c; this.value = c[0].children[0].value; } });
  const parts = { "[data-preset]": select, "[data-preset-name]": node(), "[data-delete-preset]": node(), "[data-save-preset]": node(), "[data-apply-preset]": node(), "[data-output-anchor]": node() };
  const card = { querySelector: (s) => parts[s], querySelectorAll: (s) => s === "[data-geometry-field]" ? geometry : s === "[data-size-field]" ? [width] : [] };
  const persisted = [];
  initializePresetControls(card, "notificationObs", { payload: () => ({}), persist: async (target) => persisted.push(target), state() {}, storage: { getItem: () => null, setItem() {} }, t: (key) => key });
  try {
    // The list is never empty: Relay's placements show before any saved preset.
    assert.equal(select.children.length, 1);
    assert.equal(parts["[data-delete-preset]"].disabled, true);
    select.value = "relay:bottomLeft";
    await parts["[data-apply-preset]"].listeners.click();
    assert.equal(parts["[data-output-anchor]"].value, "bottomLeft");
    assert.deepEqual(geometry.map((input) => input.value), ["24", "24", "100"]);
    assert.equal(width.value, "900");
    assert.deepEqual(persisted, ["notificationObs"]);
  } finally { delete globalThis.document; }
});
