const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const source = name => fs.readFileSync(path.join(__dirname, "..", "src-tauri", "src", name), "utf8");

function before(text, first, second) {
  assert.ok(text.includes(first) && text.includes(second) && text.indexOf(first) < text.indexOf(second), first + " must precede " + second);
}

test("the session marker and window milestone precede loading the core; bot and widgets start concurrently", () => {
  const app = source("lib.rs");
  const setup = app.slice(app.indexOf(".setup(|app|"), app.indexOf(".invoke_handler("));
  before(setup, "begin_session(", "present_main_window(");
  before(setup, "present_main_window(", "AppCore::load(");
  before(setup, 'set_alert("session"', "start_bot(");
  before(setup, "set_media_delivery(", "tokio::join!(connect, restore)");
  assert.match(setup, /let restore = async\s*\{[\s\S]*restore_widget\(/);
  assert.match(setup, /let connect = async\s*\{[\s\S]*start_bot\(/);
  assert.match(app, /window\.show\(\)\.is_ok\(\)[\s\S]{0,40}app_log::window_shown\(/);
});

test("music clicks and clip submissions acknowledge before playback or Discord card work", () => {
  const music = source("bot/music_handlers.rs");
  const clicks = music.slice(music.indexOf("async fn handle_music_component("), music.indexOf("fn opens_clip_modal("));
  before(clicks, "CreateInteractionResponse::Acknowledge", "take_selection_to_start(");
  before(clicks, "CreateInteractionResponse::Acknowledge", "announce_music_playback(");
  assert.match(clicks, /if !opens_clip_modal\(custom_id\)/);
  assert.match(clicks, /CreateInteractionResponse::Modal\(modal\)/);
  const clip = music.slice(music.indexOf("async fn handle_music_custom_modal("), music.indexOf("async fn take_selection_to_start("));
  before(clip, "defer_ephemeral(", "take_selection_to_start(");
  before(clip, "defer_ephemeral(", "start_music_custom(");
  assert.match(music.slice(music.indexOf("async fn respond_music_modal(")), /edit_response\(/);
  const custom = source("custom_commands.rs").split("async fn handle_custom_component(")[1];
  before(custom, "CreateInteractionResponse::Acknowledge", "finish_custom_component(");
});
