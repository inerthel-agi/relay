const fs = require("node:fs");
// Modules split out of panel.js. Tests slice functions by name, so every panel
// module is concatenated ahead of panel.js to keep those slices resolvable.
const panelModules = ["navigation-layout.mjs", "privacy-filters.mjs", "changelog-markdown.mjs", "diagnostics.mjs", "custom-commands.mjs", "overview.mjs", "settings-search.mjs", "autosave.mjs", "panic.mjs", "discord-check.mjs", "obs-setup.mjs", "stream-style.mjs", "moderation-ui.mjs"];
exports.panelSource = () => [...panelModules, "panel.js"].map((file) =>
  fs.readFileSync(__dirname + "/../gui/" + file, "utf8").replace(/^const \{ invoke \} =.*$/gm, "").replace(/^import .*;\r?$/gm, "").replace(/^export \{.*\};\r?$/gm, "").replace(/^export (?=(?:async )?function |const |let |class )/gm, "")
).join("\n");

exports.panelStyles = () => ["panel-fonts.css", "panel.css"].map((file) => fs.readFileSync(__dirname + "/../gui/" + file, "utf8")).join("\n");
