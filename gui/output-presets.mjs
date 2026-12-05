const anchors = new Set(["legacy", "topLeft", "topCenter", "topRight", "center", "bottomLeft", "bottomCenter", "bottomRight"]);
export function normalizePreset(value) {
  if (!value || typeof value.name !== "string" || !value.name.trim() || value.name.length > 64) return null;
  const source = value.geometry || {};
  const range = (key, fallback, min, max) => Number.isFinite(Number(source[key])) ? Math.round(Math.min(max, Math.max(min, Number(source[key])))) : fallback;
  return {
    name: value.name.trim(),
    geometry: {
      // Lowest floor of any output (YouTube video); saving clamps per output.
      contentScale: range("contentScale", 100, 10, 400),
      cropTop: range("cropTop", 0, 0, 40), cropRight: range("cropRight", 0, 0, 40),
      cropBottom: range("cropBottom", 0, 0, 40), cropLeft: range("cropLeft", 0, 0, 40),
      anchor: anchors.has(source.anchor) ? source.anchor : "legacy",
      marginX: range("marginX", 12, 0, 200), marginY: range("marginY", 16, 0, 200),
      maxSize: range("maxSize", 100, 10, 100),
    },
    width: Math.round(Math.min(16384, Math.max(160, Number(value.width) || 640))),
    height: Math.round(Math.min(16384, Math.max(90, Number(value.height) || 360))),
    keepAspectRatio: value.keepAspectRatio !== false,
  };
}
export function readPresets(storage, key) {
  try {
    const list = JSON.parse(storage.getItem(key) || "[]");
    return Array.isArray(list) ? list.slice(0, 12).map(normalizePreset).filter(Boolean) : [];
  } catch { return []; }
}
// Placements Relay offers on every output. Each one changes only the fields it lists.
const edge = 24;
export const builtInPresets = [
  { id: "topRight", label: "anchorTopRight", geometry: { anchor: "topRight", marginX: edge, marginY: edge } },
  { id: "topLeft", label: "anchorTopLeft", geometry: { anchor: "topLeft", marginX: edge, marginY: edge } },
  { id: "topCenter", label: "anchorTopCenter", geometry: { anchor: "topCenter", marginY: edge } },
  { id: "center", label: "anchorCenter", geometry: { anchor: "center" } },
  { id: "bottomLeft", label: "anchorBottomLeft", geometry: { anchor: "bottomLeft", marginX: edge, marginY: edge } },
  { id: "bottomCenter", label: "anchorBottomCenter", geometry: { anchor: "bottomCenter", marginY: edge } },
  { id: "bottomRight", label: "anchorBottomRight", geometry: { anchor: "bottomRight", marginX: edge, marginY: edge } },
  { id: "compact", label: "presetCompact", geometry: { contentScale: 80 } },
  { id: "large", label: "presetLarge", geometry: { contentScale: 130 } },
];
const builtInValue = "relay:", savedValue = "saved:";

export function initializePresetControls(card, target, { payload, persist, state, storage, t }) {
  const key = "relay-output-presets-" + target;
  const select = card.querySelector("[data-preset]");
  const name = card.querySelector("[data-preset-name]");
  const deleteButton = card.querySelector("[data-delete-preset]");
  const option = (value, text, i18n) => {
    const item = document.createElement("option");
    item.value = value;
    item.textContent = i18n ? t(i18n) : text;
    if (i18n) item.dataset.i18n = i18n;
    return item;
  };
  const group = (i18n, options) => {
    const item = document.createElement("optgroup");
    item.label = t(i18n);
    item.dataset.i18nLabel = i18n;
    item.append(...options);
    return item;
  };
  const syncDelete = () => { deleteButton.disabled = !select.value.startsWith(savedValue); };
  const refresh = () => {
    const saved = readPresets(storage, key);
    select.replaceChildren(
      group("presetBuiltIn", builtInPresets.map((preset) => option(builtInValue + preset.id, "", preset.label))),
      ...(saved.length ? [group("presetSaved", saved.map((preset) => option(savedValue + preset.name, preset.name)))] : []),
    );
    syncDelete();
  };
  select.addEventListener("change", syncDelete);
  card.querySelector("[data-save-preset]").addEventListener("click", () => {
    try {
      const preset = normalizePreset({ ...payload(target), name: name.value });
      if (!preset) throw new Error(t("presetNameRequired"));
      const list = readPresets(storage, key).filter((item) => item.name !== preset.name);
      if (list.length >= 12) throw new Error(t("presetLimit"));
      storage.setItem(key, JSON.stringify([...list, preset]));
      refresh();
      select.value = savedValue + preset.name;
      syncDelete();
      state("saved");
    } catch (error) { state("error", error.message); }
  });
  card.querySelector("[data-apply-preset]").addEventListener("click", async () => {
    const builtIn = builtInPresets.find((item) => builtInValue + item.id === select.value);
    const preset = builtIn || readPresets(storage, key).find((item) => savedValue + item.name === select.value);
    if (!preset) return;
    for (const input of card.querySelectorAll("[data-geometry-field]")) {
      if (input.dataset.geometryField in preset.geometry) input.value = String(preset.geometry[input.dataset.geometryField]);
    }
    if (preset.geometry.anchor) card.querySelector("[data-output-anchor]").value = preset.geometry.anchor;
    // A Relay placement keeps the size the streamer set.
    if (!builtIn) {
      for (const input of card.querySelectorAll("[data-size-field]")) input.value = String(preset[input.dataset.sizeField]);
      const ratio = card.querySelector("[data-keep-aspect-ratio]");
      if (ratio) ratio.checked = preset.keepAspectRatio;
    }
    await persist(target);
  });
  deleteButton.addEventListener("click", () => {
    if (!select.value.startsWith(savedValue)) return;
    const chosen = select.value.slice(savedValue.length);
    try {
      storage.setItem(key, JSON.stringify(readPresets(storage, key).filter((item) => item.name !== chosen)));
      refresh();
    } catch (error) { state("error", error.message); }
  });
  refresh();
}
