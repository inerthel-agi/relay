const test = require("node:test");
const assert = require("node:assert/strict");

class Element extends EventTarget {
  constructor(tag) {
    super();
    this.tag = tag; this.children = []; this.attributes = {}; this.style = {};
    this.hidden = false; this.textContent = ""; this.className = "";
  }
  append(...children) { for (const child of children) { child.parent = this; this.children.push(child); } }
  replaceChildren(...children) { this.children = []; this.append(...children); }
  after(node) { node.parent = this.parent; this.parent.children.splice(this.parent.children.indexOf(this) + 1, 0, node); }
  remove() { if (this.parent) this.parent.children = this.parent.children.filter((child) => child !== this); }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  removeAttribute(name) { delete this.attributes[name]; }
  getAttribute(name) { return this.attributes[name] ?? null; }
  focus() {}
}
class Input extends Element {
  get value() { return this._value ?? ""; }
  set value(value) { this._value = String(value); }
}

global.HTMLInputElement = Input;
global.document = { createElement: (tag) => (tag === "input" ? new Input(tag) : new Element(tag)) };
const { initializeIdPicker, refreshIdPickers } = require("../gui/id-picker.mjs");

const all = (root) => [root, ...root.children.flatMap(all)];
const text = (root) => all(root).map((node) => node.textContent).filter(Boolean);
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
const t = (key) => key;
const formatTranslation = (key, values) => `${key}:${Object.values(values).join(",")}`;

function setup(value, kind, invoke) {
  const parent = new Element("div");
  const input = new Input("input");
  input.value = value;
  parent.append(input);
  const changes = [];
  input.addEventListener("change", () => changes.push(input.value));
  initializeIdPicker(input, { kind, t, formatTranslation, invoke, label: () => "label" });
  const picker = parent.children[1];
  const search = all(picker).find((node) => node.attributes.role === "combobox");
  return { input, picker, search, changes };
}

test("saved member IDs show names, keep unknown IDs and remove one without touching the others", async () => {
  const calls = [];
  const invoke = async (command, args) => {
    calls.push([command, args]);
    return [{ id: "100000000000000001", name: "Nyxara", handle: "nyxara", avatarUrl: "" }];
  };
  const { input, picker, changes } = setup("100000000000000001, 100000000000000002", "member", invoke);
  await settle();
  assert.equal(input.hidden, true, "the raw ID field is replaced by the list");
  assert.deepEqual(calls, [["resolve_discord_members", { ids: ["100000000000000001", "100000000000000002"] }]]);
  assert.ok(text(picker).includes("Nyxara"));
  assert.ok(text(picker).includes("@nyxara"));
  assert.ok(text(picker).includes("pickerNotFound"));
  assert.ok(text(picker).includes("100000000000000002"), "an unresolved member stays visible by ID");
  const remove = all(picker).find((node) => node.attributes["aria-label"] === "pickerRemove:100000000000000002");
  remove.dispatchEvent(new Event("click"));
  assert.deepEqual(changes, ["100000000000000001"]);
});

test("removing an entry also fires input for editors that track edits on input", async () => {
  const invoke = async () => [];
  const { input, picker } = setup("100000000000000007, 100000000000000008", "member", invoke);
  const inputs = [];
  input.addEventListener("input", () => inputs.push(input.value));
  await settle();
  all(picker).find((node) => node.attributes["aria-label"] === "pickerRemove:100000000000000007").dispatchEvent(new Event("click"));
  assert.deepEqual(inputs, ["100000000000000008"]);
  await settle();
  assert.ok(!all(picker).some((node) => /is-new/.test(node.className)), "a removal animates nothing");
});

test("names stay unavailable while the bot is offline and a later saved value redraws the list", async () => {
  let online = false;
  const invoke = async () => {
    if (!online) throw new Error("The Discord bot is not connected.");
    return [{ id: "100000000000000004", name: "Basile", handle: "basile_b", avatarUrl: "" }];
  };
  const { input, picker, changes } = setup("100000000000000003", "member", invoke);
  await settle();
  assert.ok(text(picker).includes("pickerNameUnavailable"));
  assert.ok(text(picker).includes("100000000000000003"));
  online = true;
  input.value = "100000000000000004";
  await settle(); await settle();
  assert.ok(text(picker).includes("Basile"));
  assert.deepEqual(changes, [], "loading saved settings is not a user change");
});

test("a member search adds the highlighted result, and a pasted ID can be added directly", async () => {
  const invoke = async (command, args) => {
    if (command === "search_discord_members") {
      assert.equal(args.query, "Or");
      return [{ id: "100000000000000005", name: "Orlane", handle: "orlane", avatarUrl: "" }];
    }
    return [];
  };
  const { picker, search, changes } = setup("", "member", invoke);
  await settle();
  assert.ok(text(picker).includes("pickerNoMembers"));
  search.value = "Or";
  search.dispatchEvent(new Event("input"));
  await new Promise((resolve) => setTimeout(resolve, 300));
  assert.ok(text(picker).includes("Orlane"));
  const enter = new Event("keydown"); enter.key = "Enter"; enter.preventDefault = () => {};
  search.dispatchEvent(enter);
  assert.deepEqual(changes, ["100000000000000005"]);

  search.value = "100000000000000006";
  search.dispatchEvent(new Event("input"));
  await new Promise((resolve) => setTimeout(resolve, 300));
  assert.ok(text(picker).includes("pickerAddId:100000000000000006"));
  search.dispatchEvent(enter);
  assert.deepEqual(changes.at(-1), "100000000000000005, 100000000000000006");
});

test("a refused search explains how to add a member by ID", async () => {
  const invoke = async (command) => {
    if (command === "search_discord_members") throw new Error("Discord refused the member search.");
    return [];
  };
  const { picker, search, changes } = setup("", "member", invoke);
  search.value = "ny";
  search.dispatchEvent(new Event("input"));
  await new Promise((resolve) => setTimeout(resolve, 300));
  assert.ok(text(picker).includes("pickerSearchFailed"));
  assert.deepEqual(changes, []);
});

test("roles come from the server catalog with their colour and filter by name", async () => {
  const invoke = async (command) => {
    assert.equal(command, "get_reaction_access_options");
    return { channels: [], roles: [
      { id: "200000000000000001", name: "Moderators", color: 0x7fd9b0, guildId: "1", guildName: "S" },
      { id: "200000000000000002", name: "VIP", color: 0, guildId: "1", guildName: "S" },
    ] };
  };
  const { picker, search, changes } = setup("200000000000000001", "role", invoke);
  await settle(); await settle();
  assert.ok(text(picker).includes("Moderators"));
  assert.ok(all(picker).some((node) => node.style.background === "#7fd9b0"));
  search.value = "vi";
  search.dispatchEvent(new Event("input"));
  await settle(); await settle();
  const options = all(picker).filter((node) => node.attributes.role === "option");
  assert.deepEqual(options.map((node) => text(node).join(" ")), ["VIP"]);
  options[0].dispatchEvent(Object.assign(new Event("mousedown"), { preventDefault() {} }));
  assert.deepEqual(changes, ["200000000000000001, 200000000000000002"]);
});

test("disconnect clears member names, an old reply cannot restore them, and reconnect resolves the saved IDs", async () => {
  const id = "100000000000000021";
  let release;
  let delay = false;
  const invoke = async (command, args) => {
    if (command !== "resolve_discord_members") return [];
    if (delay) await new Promise(resolve => { release = resolve; });
    return args.ids.map(id => ({ id, handle: "fixture", name: "Online", avatarUrl: "" }));
  };
  const { input, picker, changes } = setup(id, "member", invoke);
  await settle();
  assert.ok(text(picker).includes("@fixture"));
  delay = true;
  input.value = id + ", 100000000000000022";
  await settle();
  refreshIdPickers({ connected: false });
  await settle();
  release();
  await settle();
  assert.ok(text(picker).includes("pickerNameUnavailable"));
  assert.ok(!text(picker).includes("@fixture"));
  assert.equal(input.value, id + ", 100000000000000022");
  delay = false;
  refreshIdPickers({ connected: true });
  await settle();
  assert.ok(text(picker).includes("@fixture"));
  assert.deepEqual(changes, []);
});

test("Escape or blur cancels delayed searches and Enter on a pasted ID needs no name lookup", async () => {
  let reply;
  const calls = [];
  const { input, picker, search } = setup("", "member", async (command) => {
    calls.push(command);
    if (command === "search_discord_members") await new Promise(resolve => { reply = resolve; });
    return [];
  });
  const result = all(picker).find(n => n.getAttribute("role") === "listbox");
  search.value = "abc";
  search.dispatchEvent(new Event("input"));
  search.dispatchEvent(Object.assign(new Event("keydown"), {key:"Escape"}));
  await new Promise(r=>setTimeout(r,280));
  assert.equal(calls.length, 0);
  search.dispatchEvent(new Event("input"));
  await new Promise(r=>setTimeout(r,280));
  assert.equal(typeof reply, "function");
  search.dispatchEvent(new Event("blur"));
  reply();
  await settle();
  assert.ok(result.hidden);
  search.value = "100000000000000023";
  search.dispatchEvent(new Event("input"));
  search.dispatchEvent(Object.assign(new Event("keydown"), {key:"Enter"}));
  assert.equal(input.value, "100000000000000023");
  assert.equal(search.value, "");
});

test("only Discord CDN HTTPS avatar URLs can be assigned to picker images", async () => {
  const ids = ["100000000000000031", "100000000000000032", "100000000000000033"];
  const urls = ["https://cdn.discordapp.com/avatars/1/a.png", "https://cdn.discordapp.com.example/a", "http://cdn.discordapp.com/a"];
  const { picker, search } = setup(ids.join(", "), "member", async cmd =>
    ids.map((id, i) => ({ id: cmd === "search_discord_members" ? id.replace("003", "004") : id, name:"Fixture",handle:"fixture",avatarUrl:urls[i] })));
  await settle();
  assert.deepEqual(all(picker).filter(n => n.tag === "img").map(n => n.src), [urls[0]]);
  search.value = "fix";
  search.dispatchEvent(new Event("input"));
  await new Promise(r=>setTimeout(r,280));
  const results = all(picker).find(n=>n.getAttribute("role")==="listbox");
  assert.deepEqual(all(results).filter(n=>n.tag==="img").map(n=>n.src), [urls[0]]);
});
