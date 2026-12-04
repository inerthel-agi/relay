import { parseDiscordIdList } from "./privacy-filters.mjs";

// Shared by every picker: names are looked up once per panel session.
let online = true;
let members = new Map(); // id -> info, or null when Discord says the member is not on the server
let roles = null; // Map id -> role, or null until a catalog loads
let rolesLoading = null;
const pickers = new Set();
let uid = 0;

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

function initial(name) {
  return Array.from(String(name || "?").trim())[0]?.toUpperCase() || "?";
}

function roleColor(color) {
  return color ? "#" + Number(color).toString(16).padStart(6, "0") : "";
}

async function loadRoles(invoke) {
  if (!online) return null;
  if (roles) return roles;
  const session = members;
  rolesLoading ||= invoke("get_reaction_access_options")
    .then((catalog) => {
      if (session !== members) return null;
      if (!Array.isArray(catalog?.roles)) throw new Error("Unavailable catalog");
      roles = new Map(catalog.roles.map((role) => [role.id, role]));
      return roles;
    })
    .catch(() => null)
    .finally(() => { if (session === members) rolesLoading = null; });
  return rolesLoading;
}

/** Looks up the IDs not seen yet. Returns false when Discord could not be asked. */
async function loadMembers(invoke, ids) {
  if (!online) return false;
  const session = members;
  const missing = ids.filter((id) => !members.has(id));
  if (!missing.length) return true;
  try {
    const found = await invoke("resolve_discord_members", { ids: missing });
    if (session !== members) return false;
    for (const id of missing) members.set(id, null);
    for (const info of found || []) members.set(info.id, info);
    return true;
  } catch {
    return false;
  }
}

/** Every picker redraws, for example after a language change or when the bot connects. */
export function refreshIdPickers({ connected = online } = {}) {
  if (online !== connected) {
    online = connected;
    members = new Map();
    roles = null;
    rolesLoading = null;
  }
  for (const picker of pickers) picker.refresh();
}

function discordAvatar(url) {
  return typeof url === "string" && url.startsWith("https://cdn.discordapp.com/") && !url.includes("\\");
}

/**
 * Shows a comma-separated Discord ID input as a list of names with a search field.
 * The input stays in the form, hidden, and remains the value the panel saves.
 */
export function initializeIdPicker(input, { kind, label, max = 200, t, formatTranslation, invoke }) {
  const root = el("div", "id-picker");
  const list = el("ul", kind === "role" ? "id-picker__roles" : "id-picker__people");
  const empty = el("p", "id-picker__empty");
  const adder = el("div", "id-picker__adder");
  const search = el("input");
  const results = el("ul", "id-picker__results");
  const listId = "id-picker-" + ++uid;
  results.id = listId;
  results.setAttribute("role", "listbox");
  results.hidden = true;
  search.type = "text";
  search.autocomplete = "off";
  search.spellcheck = false;
  search.setAttribute("role", "combobox");
  search.setAttribute("aria-expanded", "false");
  search.setAttribute("aria-controls", listId);
  search.setAttribute("aria-autocomplete", "list");
  const plus = el("span", "id-picker__plus", "+");
  plus.setAttribute("aria-hidden", "true");
  adder.append(plus, search);
  // In the page flow, not a floating popover: the settings cards clip overflow.
  root.append(list, empty, adder, results);
  input.hidden = true;
  input.after(root);

  // Programmatic writes (loading saved settings) must redraw the list too.
  const native = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), "value"); // input or textarea
  Object.defineProperty(input, "value", {
    configurable: true,
    get() { return native.get.call(input); },
    set(value) { native.set.call(input, value); queueMicrotask(() => void render()); },
  });

  let unavailable = false;
  let drawn = null;
  let options = [];
  let active = -1;
  let searchTimer;
  let searchRun = 0;

  const ids = () => parseDiscordIdList(native.get.call(input), kind === "role" ? "role" : "user", Infinity).ids;

  function commit(next) {
    native.set.call(input, next.join(", "));
    // Some editors track edits on "input" (Game Troll, custom commands), autosave on "change".
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
    void render();
  }

  function entry(id) {
    if (kind === "role") {
      const role = roles?.get(id);
      const item = el("li", "id-picker__role" + (role ? "" : " is-unknown"));
      const dot = el("span", "id-picker__dot");
      dot.setAttribute("aria-hidden", "true");
      if (role?.color) dot.style.background = roleColor(role.color);
      item.append(dot, el("span", "", role ? role.name : t(unavailable ? "pickerNameUnavailable" : "pickerRoleNotFound") + " · " + id));
      item.append(removeButton(id, role?.name || id));
      return item;
    }
    const info = members.get(id);
    const known = Boolean(info);
    const item = el("li", "id-picker__person" + (known ? "" : " is-unknown"));
    const avatar = el("span", "id-picker__avatar", known ? initial(info.name) : "?");
    avatar.setAttribute("aria-hidden", "true");
    if (discordAvatar(info?.avatarUrl)) {
      const image = el("img");
      image.alt = "";
      image.src = info.avatarUrl;
      image.addEventListener("error", () => image.remove(), { once: true });
      avatar.append(image);
    }
    const name = el("span", "id-picker__name");
    if (known) name.append(el("strong", "", info.name), el("small", "", "@" + info.handle));
    else name.append(el("strong", "", t(members.has(id) ? "pickerNotFound" : "pickerNameUnavailable")), el("small", "id-picker__id", id));
    item.append(avatar, name, removeButton(id, info?.name || id));
    return item;
  }

  function removeButton(id, name) {
    const button = el("button", "id-picker__remove", "×");
    button.type = "button";
    button.setAttribute("aria-label", formatTranslation("pickerRemove", { name }));
    button.title = t("modRemove");
    button.addEventListener("click", () => {
      commit(ids().filter((value) => value !== id));
      search.focus();
    });
    return button;
  }

  async function render() {
    const current = ids();
    if (kind === "role") unavailable = !(await loadRoles(invoke));
    else {
      unavailable = !(await loadMembers(invoke, current));
    }
    const shown = ids();
    list.replaceChildren(...shown.map((id) => {
      const item = entry(id);
      if (drawn && !drawn.has(id)) item.className += " is-new"; // only entries the user just added slide in
      return item;
    }));
    drawn = new Set(shown);
    list.hidden = !list.children.length;
    empty.textContent = t(kind === "role" ? "pickerNoRoles" : "pickerNoMembers");
    empty.hidden = Boolean(list.children.length);
    search.placeholder = t(kind === "role" ? "pickerAddRole" : "pickerAddMember");
    search.setAttribute("aria-label", label());
    search.disabled = ids().length >= max;
  }

  let looking = false;

  function close() {
    clearTimeout(searchTimer);
    searchRun++;
    looking = false;
    results.hidden = true;
    search.setAttribute("aria-expanded", "false");
    search.removeAttribute("aria-activedescendant");
    active = -1;
  }

  function highlight(index) {
    active = index;
    [...results.children].forEach((item, position) => item.setAttribute("aria-selected", String(position === index)));
    if (index >= 0) search.setAttribute("aria-activedescendant", results.children[index].id);
    else search.removeAttribute("aria-activedescendant");
  }

  function show(choices, message = "") {
    looking = false;
    options = choices;
    results.replaceChildren(...choices.map((choice, index) => {
      const item = el("li", "id-picker__option");
      item.id = `${listId}-${index}`;
      item.setAttribute("role", "option");
      if (choice.role) {
        const dot = el("span", "id-picker__dot");
        if (choice.role.color) dot.style.background = roleColor(choice.role.color);
        item.append(dot, el("span", "", choice.role.name));
      } else if (choice.member) {
        const avatar = el("span", "id-picker__avatar", initial(choice.member.name));
        if (discordAvatar(choice.member.avatarUrl)) {
          const image = el("img");
          image.alt = "";
          image.src = choice.member.avatarUrl;
          image.addEventListener("error", () => image.remove(), { once: true });
          avatar.append(image);
        }
        const name = el("span", "id-picker__name");
        name.append(el("strong", "", choice.member.name), el("small", "", "@" + choice.member.handle));
        item.append(avatar, name);
      } else item.append(el("span", "", formatTranslation("pickerAddId", { id: choice.id })));
      item.addEventListener("mousedown", (event) => { event.preventDefault(); add(choice); });
      return item;
    }));
    if (message) results.append(el("li", "id-picker__message", message));
    results.hidden = !results.children.length;
    search.setAttribute("aria-expanded", String(!results.hidden));
    highlight(choices.length ? 0 : -1);
  }

  function add(choice) {
    if (choice.member) members.set(choice.id, choice.member);
    const current = ids();
    if (!current.includes(choice.id) && current.length < max) commit([...current, choice.id]);
    search.value = "";
    close();
    search.focus();
  }

  async function lookup() {
    const query = search.value.trim();
    looking = true;
    const run = ++searchRun;
    const selected = new Set(ids());
    const typedId = parseDiscordIdList(query, kind === "role" ? "role" : "user", 1).ids[0];
    const byId = typedId && !selected.has(typedId) ? [{ id: typedId }] : [];
    if (kind === "role") {
      const catalog = await loadRoles(invoke);
      if (run !== searchRun) return;
      const needle = query.toLowerCase();
      const found = [...(catalog?.values() || [])]
        .filter((role) => !selected.has(role.id) && role.name.toLowerCase().includes(needle))
        .slice(0, 8)
        .map((role) => ({ id: role.id, role }));
      const known = found.some((choice) => choice.id === typedId);
      show([...(known ? [] : byId), ...found], catalog ? (found.length || byId.length ? "" : t("pickerNoMatch")) : t("pickerRolesUnavailable"));
      return;
    }
    if (typedId || query.length < 2) { show(byId); return; }
    if (!online) { show([], t("pickerSearchFailed")); return; }
    let found = [];
    let message = "";
    try {
      found = (await invoke("search_discord_members", { query })) || [];
    } catch {
      message = t("pickerSearchFailed");
    }
    if (run !== searchRun) return;
    for (const info of found) members.set(info.id, info);
    const choices = found.filter((info) => !selected.has(info.id)).map((info) => ({ id: info.id, member: info }));
    const known = choices.some((choice) => choice.id === typedId);
    if (!message && !choices.length && !byId.length) message = t("pickerNoMatch");
    show([...(known ? [] : byId), ...choices], message);
  }

  search.addEventListener("input", () => {
    close();
    if (/^\d{17,20}$/.test(search.value.trim())) { void lookup(); return; }
    looking = true;
    searchTimer = setTimeout(() => void lookup(), kind === "role" ? 0 : 250);
  });
  search.addEventListener("focus", () => { if (kind === "role") void lookup(); });
  search.addEventListener("blur", close);
  search.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (results.hidden) { void lookup(); return; }
      if (options.length) highlight((active + (event.key === "ArrowDown" ? 1 : options.length - 1)) % options.length);
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (!results.hidden && active >= 0) add(options[active]);
    } else if (event.key === "Escape" && (looking || !results.hidden)) {
      event.stopPropagation();
      close();
    }
  });

  const picker = { refresh() { close(); void render(); } };
  pickers.add(picker);
  void render();
  return picker;
}
