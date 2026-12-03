// Keeps the interface free of dead code: translation keys nothing uses,
// modules nothing imports, and element lookups whose id exists nowhere.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const { translations } = require("../gui/translations.mjs");

const root = path.join(__dirname, "..");
const read = (file) => fs.readFileSync(path.join(root, file), "utf8");
const list = (folder, extension) => fs.readdirSync(path.join(root, folder))
  .filter((name) => name.endsWith(extension))
  .map((name) => `${folder}/${name}`);

const pages = ["gui", "overlay", "notifications", "stickers", "reactions"].flatMap((folder) => list(folder, ".html"));
const scripts = [
  ...list("gui", ".js"), ...list("gui", ".mjs"),
  ...["overlay", "notifications", "stickers", "reactions", "outputs"].flatMap((folder) => list(folder, ".js")),
];
const appSource = [...pages, ...scripts, "src-tauri/build.rs"].map(read).join("\n");

test("every interface translation key is used by a page or a script", () => {
  // Keys built from a prefix at run time (`t(`change${key}`)`, `t(`pack${id}`)`),
  // and keys read from a variable: the theme name in `t(theme)`.
  const dynamicPrefixes = ["change", "pack"];
  const dynamicKeys = ["system"];
  const unused = Object.keys(translations.en).filter((key) =>
    !dynamicKeys.includes(key)
    && !appSource.includes(`"${key}"`)
    && !appSource.includes(`'${key}'`)
    && !appSource.includes(`\`${key}\``)
    && !dynamicPrefixes.some((prefix) => key.startsWith(prefix)));
  assert.deepEqual(unused, [], "remove these keys from every file in gui/locales/");
});

test("every interface module is imported", () => {
  const modules = list("gui", ".mjs").map((file) => path.basename(file));
  const importers = [...list("gui", ".js"), ...list("gui", ".mjs"), ...list("gui", ".html")].map(read).join("\n");
  const orphans = modules.filter((name) => !new RegExp(`["'./]${name.replace(".", "\\.")}["']`).test(importers));
  assert.deepEqual(orphans, [], "these modules are loaded by nothing");
});

test("every element a script looks up by id exists in a page or a template", () => {
  const ids = new Set([...appSource.matchAll(/\bid="([^"$]+)"/g)].map((match) => match[1]));
  const lookups = new Set([
    ...[...appSource.matchAll(/(?:querySelector|\$)\(\s*["']#([\w-]+)["']\s*\)/g)].map((match) => match[1]),
    ...[...appSource.matchAll(/getElementById\(\s*["']([\w-]+)["']\s*\)/g)].map((match) => match[1]),
  ]);
  const missing = [...lookups].filter((id) => !ids.has(id));
  assert.deepEqual(missing, [], "these lookups return null");
});
