const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const test = require("node:test");
const gui = name => fs.readFileSync(path.join(__dirname, "../gui", name), "utf8");

async function fixture(kind, seconds, hidden = false) {
  const calls = [], frames = [];
  const surface = { hidden: true, className: "", children: [], append(node) { this.children.push(node); } };
  let now = 0;
  const window = {
    __RELAY_GAME_EFFECT__: {kind, seconds, language: "fr-FR"},
    __TAURI__: {core: {invoke: async (name, args) => { calls.push([name, args.phase]); }}},
  };
  const doc = {hidden, documentElement: {}, getElementById: () => surface, createElement: () => ({textContent: ""})};
  const source = gui("game-effect.mjs").replace(/^import .*?;\s*/, "");
  const context = vm.createContext({ window, document:doc, performance:{now:()=>now}, requestAnimationFrame:cb=>frames.push(cb),
    loadLanguage:async language=>{assert.equal(language,"fr");return {trollCountdown:"Fermeture dans {seconds} s",trollConnectionLost:"Connexion perdue"};}
  });
  await vm.runInContext("(async()=>{" + source + "})()", context);
  return {window, surface, calls, frame(time) {now=time;for(const cb of frames.splice(0)) cb();}};
}

test("the private countdown acknowledges a painted foreground frame, counts down and disappears by five seconds",async()=>{
  const f=await fixture("countdown",5);
  assert.deepEqual(f.calls,[["game_effect_ack","ready"]]);assert.equal(f.surface.hidden,true);
  f.window.beginRelayGameEffect();assert.equal(f.surface.children[0].textContent,"Fermeture dans 5 s");
  f.frame(16);assert.equal(f.calls.length,1);f.frame(32);
  assert.deepEqual(f.calls[1],["game_effect_ack","painted"]);
  f.frame(1005);assert.equal(f.surface.children[0].textContent,"Fermeture dans 4 s");
  f.frame(4999);assert.equal(f.surface.children[0].textContent,"Fermeture dans 1 s");
  f.frame(5000);assert.equal(f.surface.hidden,true);
  f.window.beginRelayGameEffect();assert.equal(f.surface.hidden,true);
  const hidden=await fixture("countdown",5,true);
  hidden.window.beginRelayGameEffect();hidden.frame(16);hidden.frame(32);
  assert.deepEqual(hidden.calls,[["game_effect_ack","ready"]]);
});

test("ink, gentle emoji rain, and a silent localized connection alert stay inside their bounded private surface",async()=>{
  for(const [kind,seconds] of [["ink",5],["rain",5],["lost",3]]) {
    const f=await fixture(kind,seconds);f.window.beginRelayGameEffect();
    assert.equal(f.surface.className,kind);
    if(kind==="rain") assert.equal(f.surface.children.length,8);
    if(kind==="lost") assert.equal(f.surface.children[0].textContent,"Connexion perdue");
    f.frame(seconds*1000);assert.equal(f.surface.hidden,true);
  }
  const rejected=await fixture("custom",5);assert.equal(rejected.calls.length,0);
  const css=gui("game-effect.css");assert.match(css,/prefers-reduced-motion: reduce/);
  assert.doesNotMatch(css,/infinite|steps\(/);
  assert.doesNotMatch(gui("game-effect.html")+gui("game-effect.mjs"),/<audio|new Audio|startDragging|SetForegroundWindow/i);
  const cap=JSON.parse(fs.readFileSync(path.join(__dirname,"../src-tauri/capabilities/game-effect.json"),"utf8"));
  assert.deepEqual(cap.windows,["game-effect-*"]);assert.deepEqual(cap.permissions,["allow-game-effect-ack"]);assert.equal(cap.remote,undefined);
});
