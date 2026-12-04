const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const test = require("node:test");
const gui = name => fs.readFileSync(path.join(__dirname, "../gui", name), "utf8");

async function fixture(kind, seconds, hidden = false, emojis) {
  const calls = [], frames = [], payloads = [];
  const surface = { getBoundingClientRect: () => ({ left: 0, top: 0, width: 800, height: 600 }), hidden: true, className: "", children: [], append(node) { this.children.push(node); } };
  let now = 0;
  const window = {
    __RELAY_GAME_EFFECT__: {kind, seconds, language: "fr-FR", emojis},
    __TAURI__: {core: {invoke: async (name, args) => { calls.push([name, args.phase]); payloads.push(args); }}},
  };
  const doc = {hidden, documentElement: {}, getElementById: () => surface, createElement: () => ({textContent: "", style: {setProperty() {}}, getBoundingClientRect: () => ({ left: 200, top: 240, right: 600, bottom: 360 })})};
  const source = gui("game-effect.mjs").replace(/^import .*?;\s*/, "");
  const context = vm.createContext({ window, document:doc, performance:{now:()=>now}, requestAnimationFrame:cb=>frames.push(cb),
    loadLanguage:async language=>{assert.equal(language,"fr");return {trollCountdown:"Fermeture dans {seconds} s",trollConnectionLost:"Connexion perdue"};}
  });
  await vm.runInContext("(async()=>{" + source + "})()", context);
  return {window, surface, calls, payloads, frame(time) {now=time;for(const cb of frames.splice(0)) cb();}};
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

test("ink, a dense emoji rain, a black screen and a silent localized connection alert stay inside their bounded private surface",async()=>{
  for(const [kind,seconds] of [["ink",5],["rain",5],["lost",3],["black",15]]) {
    const f=await fixture(kind,seconds);f.window.beginRelayGameEffect();
    assert.equal(f.surface.className,kind);
    if(kind==="rain") assert.equal(f.surface.children.length,70);
    if(kind==="lost") assert.equal(f.surface.children[0].textContent,"Connexion perdue");
    f.frame(seconds*1000);assert.equal(f.surface.hidden,true);
  }
  assert.equal((await fixture("rain",30)).surface.children.length,420,"a long rain stays as dense");
  const pog="https://cdn.discordapp.com/emojis/123456789012345678.webp?size=128&animated=true";
  const discord=await fixture("rain",5,false,[pog,"http://127.0.0.1/x.png"]);
  assert.ok(discord.surface.children.every(drop=>drop.src===pog),"only Discord emoji images rain");
  assert.match(gui("game-effect.html"),/img-src https:\/\/cdn\.discordapp\.com;/);
  const rejected=await fixture("custom",5);assert.equal(rejected.calls.length,0);
  for(const [kind,seconds] of [["rain",31],["black",31]]) assert.equal((await fixture(kind,seconds)).calls.length,0);
  const css=gui("game-effect.css");assert.match(css,/prefers-reduced-motion: reduce/);
  assert.doesNotMatch(css,/infinite|steps\(/);
  assert.doesNotMatch(gui("game-effect.html")+gui("game-effect.mjs"),/<audio|new Audio|startDragging|SetForegroundWindow/i);
  const cap=JSON.parse(fs.readFileSync(path.join(__dirname,"../src-tauri/capabilities/game-effect.json"),"utf8"));
  assert.deepEqual(cap.windows,["game-effect-*"]);assert.deepEqual(cap.permissions,["allow-game-effect-ack"]);assert.equal(cap.remote,undefined);
});

test("a prepared countdown paints five before reveal, then grants five fresh seconds", async () => {
  const page = await fixture("countdown", 5);
  page.window.prepareRelayCountdown();
  page.window.prepareRelayCountdown();
  page.frame(16);
  page.frame(32);
  assert.deepEqual(page.calls, [["game_effect_ack", "ready"], ["game_effect_ack", "painted"]]);
  assert.deepEqual(Array.from(page.payloads[1].bounds), [0.25, 0.4, 0.75, 0.6]);
  page.frame(1500);
  assert.equal(page.surface.children[0].textContent, "Fermeture dans 5 s");
  page.window.beginRelayGameEffect();
  page.frame(2501);
  assert.equal(page.surface.children[0].textContent, "Fermeture dans 4 s");
  for (const time of [2517, 2533, 3501, 3517, 3533, 4501, 4517, 4533, 5501, 5517, 5533]) page.frame(time);
  assert.deepEqual(page.payloads.filter(p => p.phase === "tick").map(p => p.second), [4, 3, 2, 1]);
  page.frame(6499);
  assert.equal(page.surface.children[0].textContent, "Fermeture dans 1 s");
  page.frame(6500);
  assert.equal(page.surface.hidden, true);
  assert.equal(page.payloads.filter(p => p.phase === "painted").length, 1, "one prepared frame belongs to this popup");
});
