const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const read = file => fs.readFileSync(path.join(__dirname, "..", file), "utf8");
test("every module action is registered and permitted only in the bundled control panel", () => {
  const sources = ["modules.mjs", "reaction-trim.mjs", "live-comfort.mjs", "screen-settings.mjs", "game-troll.mjs", "panic.mjs", "discord-check.mjs", "obs-setup.mjs", "moderation-ui.mjs", "stream-style.mjs", "autosave.mjs", "overview.mjs", "panel.js", "tray.js"]
    .map((file) => read(`gui/${file}`)).join("\n");
  const commands = new Set([...sources.matchAll(/invoke\("([a-z_]+)"/g)].map(match => match[1]));
  const handlers = read("src-tauri/src/lib.rs");
  const manifest = read("src-tauri/build.rs");
  const permissions = read("src-tauri/permissions/relay.toml");
  for (const command of commands) {
    assert.match(handlers, new RegExp(`\\b${command}\\s*,`), command);
    assert.ok(manifest.includes(`"${command}"`), command + " is declared to Tauri");
    assert.ok(permissions.includes(`"allow-${command.replaceAll("_", "-")}"`), command + " is allowed in panel");
  }
  const local = JSON.parse(read("src-tauri/capabilities/default.json"));
  const outputs = JSON.parse(read("src-tauri/capabilities/overlay.json"));
  assert.ok(local.permissions.includes("allow-app-ipc"));
  assert.ok(outputs.windows.includes("reaction-widget"));
  assert.ok(!outputs.permissions.includes("allow-app-ipc"));
  assert.ok(outputs.permissions.every(permission => permission.startsWith("core:window:")));
});
test("module previews have local blob support without widening script or network origins", () => {
  // The panel page adds its own meta CSP: the stricter of both applies, so check both.
  const panelCsp = read("gui/panel.html").match(/http-equiv="Content-Security-Policy"\s+content="([^"]+)"/)[1];
  for (const csp of [JSON.parse(read("src-tauri/tauri.conf.json")).app.security.csp, panelCsp]) {
    assert.match(csp, /img-src[^;]+blob:/);
    assert.match(csp, /media-src[^;]+blob:/);
    assert.match(csp, /img-src[^;]+https:\/\/media\.tenor\.com/);
    assert.match(csp, /script-src 'self';/);
    assert.doesNotMatch(csp, /unsafe-eval|script-src[^;]*blob:|asset:/);
  }
});

test("the private review window can read the preview and decide only on held media", () => {
  const review = JSON.parse(read("src-tauri/capabilities/review.json"));
  assert.deepEqual(review.windows, ["review-overlay"]);
  assert.deepEqual(review.permissions.filter(permission => !permission.startsWith("core:")).sort(),
    ["allow-approve-pending-media", "allow-get-review-overlay", "allow-reject-pending-media"]);
  assert.match(read("src-tauri/build.rs"), /"get_review_overlay"/);
  assert.match(read("src-tauri/src/lib.rs"), /review_overlay::get_review_overlay,/);
});

test("Game Troll arming, configuration and game selection belong only to the owner's main window", () => {
  const grant=JSON.parse(read("src-tauri/capabilities/game-troll-owner.json"));
  assert.deepEqual(grant.windows,["main"]);
  assert.deepEqual(grant.permissions,["allow-game-troll-owner"]);
  const caps = path.join(__dirname, "..", "src-tauri", "capabilities");
  for (const file of fs.readdirSync(caps).filter(name => name.endsWith(".json") && name !== "game-troll-owner.json")) {
    const other = JSON.parse(read("src-tauri/capabilities/" + file));
    assert.ok(!other.permissions.some(permission => typeof permission === "string" && /game-troll-owner|(?:allow-get-game-troll-status|allow-set-game-troll-armed|allow-save-game-troll-settings|allow-pick-game-troll-game)/.test(permission)));
  }
  const permissions=read("src-tauri/permissions/relay.toml");
  const ordinary=permissions.split('identifier = "allow-game-troll-owner"')[0];
  const isolated=permissions.split('identifier = "allow-game-troll-owner"')[1];
  for (const name of ["pick-game-troll-game","save-game-troll-settings","set-game-troll-armed","get-game-troll-status"]) {
    assert.ok(isolated.includes('"allow-' + name + '"'));
    assert.ok(!ordinary.includes('"allow-' + name + '"'));
  }
});
