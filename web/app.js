"use strict";
const $ = id => document.getElementById(id);
const all = query => document.querySelectorAll(query);
const field = name => $("metadata").elements.namedItem(name);
const leaf = path => path.split(/[\\/]/).pop();
const say = text => { $("status").textContent = $("status").title = text; };
const showPath = (id, text) => { $(id).textContent = $(id).title = text; };
const defaultGameplay = {
  super_enabled: false,
  super_require_clear: true,
  super_ring_cost: 50,
  super_ring_drain: 60,
  super_speed_mult: 135,
  super_jump_mult: 115,
  super_allow_bosses: true,
  super_invincible: true,
  super_trigger: "any",
  air_boost: false,
  homing_rush: false,
  stomp: false,
  special_stage_retry: false,
  phys_top_mult: 100,
  phys_accel_mult: 100,
  phys_jump_mult: 100
};
const metaKeys = ["name", "id", "author", "version", "description"];
const gameplayRanges = {
  super_ring_cost: [1, 999, "Ring cost"],
  super_ring_drain: [15, 600, "Drain frames"],
  super_speed_mult: [100, 200, "Super speed multiplier"],
  super_jump_mult: [100, 160, "Super jump multiplier"],
  phys_top_mult: [50, 200, "Top speed multiplier"],
  phys_accel_mult: [50, 200, "Acceleration multiplier"],
  phys_jump_mult: [50, 200, "Jump height multiplier"]
};
const gameplayBools = [
  "super_enabled",
  "super_require_clear",
  "super_allow_bosses",
  "super_invincible",
  "air_boost",
  "homing_rush",
  "stomp",
  "special_stage_retry"
];
const emptyMeta = { name: "", id: "", author: "", version: "1.0.0", description: "", gameplay: { ...defaultGameplay } };
let state = { project: null, disc: null, blender: null };
let currentTab = "project", creating = true, manualId = false, working = false;

const art = new Image();
art.onload = () => {
  $("logo").src = art.src;
  document.documentElement.classList.add("art");
};
art.src = "launcher/title_logo_eng.png";

function message(title, detail, confirm) {
  stopPlayback();
  $("busy").hidden = true;
  const dialog = $("message");
  $("messageTitle").textContent = title;
  $("details").textContent = detail;
  $("dismiss").hidden = !confirm;
  $("accept").textContent = confirm || "OK";
  dialog.returnValue = "";
  return new Promise(resolve => {
    dialog.onclose = () => resolve(dialog.returnValue === "ok");
    dialog.showModal();
    $(confirm ? "dismiss" : "accept").focus();
  });
}
$("dismiss").onclick = () => $("message").close();
$("accept").onclick = () => $("message").close("ok");

async function run(action, busyText) {
  if (working) return;
  working = true;
  const overlay = $("busy");
  if (busyText) {
    overlay.firstElementChild.textContent = busyText;
    overlay.hidden = false;
    document.querySelector("main").inert = true;
  }
  try {
    return await action();
  } catch (error) {
    if (String(error) === "Cancelled.") {
      say("Cancelled");
      return;
    }
    say("Action failed");
    await message("Could not finish", String(error?.message || error));
  } finally {
    overlay.hidden = true;
    document.querySelector("main").inert = false;
    working = false;
  }
}
function click(id, action, busyText) {
  $(id).onclick = () => run(action, busyText);
}
function submit(id, action, busyText) {
  $(id).onsubmit = e => {
    e.preventDefault();
    run(action, busyText);
  };
}
async function invoke(command, args = {}) {
  if (!window.__TAURI__?.core) throw new Error("Start Sonic Rush Modding Tool from the desktop app.");
  return window.__TAURI__.core.invoke(command, args);
}
const selectFile = kind => invoke("select_file", { kind });
const readFile = async path => new Uint8Array(await invoke("read_file", { path }));
function showTab(tab) {
  if (tab !== "models") stopPlayback();
  currentTab = tab;
  for (const button of all("nav button")) {
    if (button.dataset.tab === tab) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  }
  for (const page of all("#pages > section")) page.hidden = page.id !== tab;
  $("heading").textContent = tab.toUpperCase();
  $("pages").scrollTop = 0;
}
for (const button of all("nav button")) {
  button.id = button.dataset.tab + "Tab";
  click(button.id, () => showTab(button.dataset.tab));
}

function fileSize(n) {
  if (n < 1024) return n + " B";
  return n < 1048576 ? (n / 1024).toFixed(1) + " KB" : (n / 1048576).toFixed(1) + " MB";
}
function renderFiles(project) {
  const list = $("fileList");
  list.replaceChildren();
  if (!project?.files.length) {
    const tip = document.createElement("p");
    tip.textContent = project
      ? gameplayActive(project.meta.gameplay)
        ? "No replacement files yet. This gameplay-only mod can still be validated and built as Format 2."
        : "Use Add file to import a replacement, or save one from Models or Colors."
      : "Create or open a project to add files.";
    list.append(tip);
    return;
  }
  for (const { path, size } of project.files) {
    const row = document.createElement("div"), name = document.createElement("code"), info = document.createElement("small");
    row.className = "file";
    name.textContent = path;
    info.textContent = fileSize(size);
    row.append(name, info);
    function action(label, fn) {
      const button = document.createElement("button");
      button.textContent = label;
      button.className = "compact";
      button.onclick = () => run(fn);
      row.append(button);
    }
    if (/\.dcm$/i.test(path)) action("Preview", () => openModel(path));
    if (/\.(dcm|argb1555)$|(^|\/)palettes\.bin$/i.test(path)) action("Colors", () => openColors(path));
    if (/\.dca$/i.test(path)) action("Play", () => openClips(path));
    action("Remove", async () => {
      if (colorDirty() && $("outPath").value === path) throw new Error("Save or reset your color edits before removing this file.");
      const next = await invoke("remove_file", { path });
      if (!next.project.files.some(f => f.path === path)) {
        invalidateEditors(path);
        say("Removed " + path);
      }
      update(next);
    });
    list.append(row);
  }
}

function gameplayActive(gp) {
  const g = { ...defaultGameplay, ...(gp || {}) };
  return !!(
    g.super_enabled || g.air_boost || g.homing_rush || g.stomp || g.special_stage_retry ||
    g.phys_top_mult !== 100 || g.phys_accel_mult !== 100 || g.phys_jump_mult !== 100
  );
}
function gameplayValue() {
  const gp = {};
  for (const key of gameplayBools) gp[key] = $("gp_" + key).checked;
  gp.super_trigger = $("gp_super_trigger").value;
  for (const key of Object.keys(gameplayRanges)) gp[key] = Number($("gp_" + key).value);
  return gp;
}
function fillGameplay(gp) {
  const g = { ...defaultGameplay, ...(gp || {}) };
  for (const key of gameplayBools) $("gp_" + key).checked = !!g[key];
  $("gp_super_trigger").value = ["any", "select", "lr"].includes(g.super_trigger) ? g.super_trigger : "any";
  for (const key of Object.keys(gameplayRanges)) $("gp_" + key).value = String(g[key]);
}
function metadata() {
  const meta = Object.fromEntries(metaKeys.map(key => [key, field(key).value.trim()]));
  meta.gameplay = gameplayValue();
  return meta;
}
function projectFieldsDirty() {
  const initial = creating ? emptyMeta : state.project.meta;
  return metaKeys.some(key => field(key).value.trim() !== initial[key]);
}
function gameplayDirty() {
  if (creating || !state.project) return false;
  const initial = { ...defaultGameplay, ...(state.project.meta.gameplay || {}) };
  const current = gameplayValue();
  return Object.keys(defaultGameplay).some(key => current[key] !== initial[key]);
}
function gameplayIsDefault() {
  const current = gameplayValue();
  return Object.keys(defaultGameplay).every(key => current[key] === defaultGameplay[key]);
}
function metaDirty() {
  return projectFieldsDirty() || gameplayDirty();
}
function refreshGameplayUi() {
  const project = creating ? null : state.project;
  const current = gameplayValue();
  const active = gameplayActive(current);
  const badge = $("formatBadge");
  badge.textContent = active ? "Format 2 • Gameplay" : "Format 1 • Assets";
  badge.classList.toggle("is-format2", active);
  $("superFields").disabled = !project || !current.super_enabled;
  for (const key of ["phys_top_mult", "phys_accel_mult", "phys_jump_mult"]) {
    $("gp_" + key + "_val").textContent = $("gp_" + key).value + "%";
  }
  for (const el of $("gameplayForm").querySelectorAll("input, select")) {
    if (el.closest("#superFields")) continue;
    el.disabled = !project;
  }
  $("saveGameplay").disabled = !project || !metaDirty();
  $("resetGameplay").disabled = !project || gameplayIsDefault();
}
function refreshLabels() {
  $("save").disabled = !creating && !metaDirty();
  $("revert").hidden = !state.project && !metaDirty();
  $("revert").textContent = creating && state.project ? "Cancel" : "Reset";
  $("revert").disabled = !creating && !metaDirty();
  refreshGameplayUi();
}
function fillMetadata() {
  const meta = creating ? emptyMeta : state.project.meta;
  for (const key of metaKeys) field(key).value = meta[key];
  fillGameplay(meta.gameplay);
  manualId = !creating;
  refreshLabels();
}
function update(next, reset = false) {
  state = next;
  if (reset) {
    creating = !state.project;
    fillMetadata();
  }
  const project = creating ? null : state.project;
  const files = project?.files || [], count = files.length;
  for (const button of all("[data-project]")) button.disabled = !project;
  refreshGameplayUi();
  $("folder").hidden = !project;
  $("projectTitle").textContent = creating ? "New project" : "Mod details";
  $("save").textContent = creating ? "Create project" : "Save changes";
  showPath("projectPath", project?.root || "Choose a parent folder when you create the project.");
  showPath("discPath", state.disc || "Select the port's disc folder for game models and animations.");
  showPath("blenderPath", state.blender || "Select your Blender executable.");
  showPath("current", project?.meta.name || project?.meta.id || "No project open");
  const gpSaved = project && gameplayActive(project.meta.gameplay);
  $("stats").textContent = project
    ? (gpSaved ? "Format 2  •  " : "") + count + (count === 1 ? " file" : " files") + "  •  " +
      (count === 0 && gpSaved ? "Gameplay only" : fileSize(files.reduce((sum, f) => sum + f.size, 0)))
    : "Create or open a project to build a ZIP.";
  $("install").disabled = !state.blender;
  $("disc").textContent = state.disc ? "Change disc" : "Select disc";
  renderFiles(project);
}
function resetEditors() {
  invalidateEditors();
  $("source").value = $("map").value = "";
  $("clearMap").hidden = true;
}
async function allowSwitch() {
  return !(metaDirty() || colorDirty()) || await message("Unsaved changes", "Switching projects will discard the pending edits.", "Continue");
}
click("new", async () => {
  if (!await allowSwitch()) return;
  creating = true;
  fillMetadata();
  update(state);
  showTab("project");
  field("name").focus();
});
click("revert", () => update(state, true));
click("open", async () => {
  if (!await allowSwitch()) return;
  const next = await invoke("open_project");
  if (!next.project || (next.project.root === state.project?.root && !creating)) return;
  resetEditors();
  update(next, true);
  showTab("project");
  say("Opened " + next.project.meta.name);
});
click("refresh", async () => {
  const next = await invoke("status");
  if (!next.project || next.project.root !== state.project?.root) throw new Error("Reopen your project to refresh its files.");
  update(next);
  say("File list updated");
});
click("docs", () => invoke("open_docs"));
click("folder", () => invoke("show_project"));
click("disc", () => ensureDisc(true));
async function ensureDisc(force = false) {
  if (force || !state.disc) {
    const previous = state.disc;
    update(await invoke("set_disc"));
    if (previous !== state.disc) say("Game data selected");
  }
  return !!state.disc;
}
field("id").oninput = () => { manualId = !!field("id").value; };
field("name").oninput = () => {
  if (!manualId) field("id").value = field("name").value.toLowerCase().replace(/[^a-z0-9]+/g, "-").slice(0, 63).replace(/^-|-$/g, "");
};
$("metadata").oninput = refreshLabels;
$("gameplayForm").oninput = refreshLabels;
$("gameplayForm").onchange = refreshLabels;
click("resetGameplay", () => {
  fillGameplay(defaultGameplay);
  refreshLabels();
  say("Gameplay reset to defaults. Save to update mod.ini.");
});
async function saveMeta() {
  const meta = metadata();
  if (!/^[a-z0-9][a-z0-9._-]{0,62}$/.test(meta.id) || meta.id.endsWith(".")) {
    throw new Error("Use 1–63 lowercase letters, digits, dots, hyphens or underscores for the mod ID. Start with a letter or digit and avoid a final dot.");
  }
  const limits = { name: 127, author: 127, version: 63, description: 511 };
  for (const [key, limit] of Object.entries(limits)) {
    if (new TextEncoder().encode(meta[key]).length > limit) throw new Error("The " + key + " field allows up to " + limit + " UTF-8 bytes.");
  }
  for (const [key, [min, max, label]] of Object.entries(gameplayRanges)) {
    const val = meta.gameplay[key];
    if (!Number.isInteger(val) || val < min || val > max) {
      throw new Error(label + " must be a whole number between " + min + " and " + max + ".");
    }
  }
  const isNew = creating;
  const next = await invoke(isNew ? "create_project" : "save_project", { meta });
  if (isNew && (!next.project || next.project.root === state.project?.root)) return;
  if (isNew) resetEditors();
  update(next, true);
  say(isNew ? "Project created. Add files, tune gameplay or convert a model." : "Saved mod.ini");
}
submit("metadata", saveMeta);
submit("gameplayForm", saveMeta);

let importSource;
click("add", async () => {
  importSource = await selectFile("asset");
  if (!importSource) return;
  showPath("importSource", importSource);
  $("importTarget").value = inferPath(importSource);
  $("import").showModal();
  $("importTarget").focus();
});
function inferPath(file) {
  const clean = file.replaceAll("\\", "/").replace(/^base:/, "");
  const split = clean.split(/\/disc\//i);
  if (split.length > 1) return split.pop();
  return /^([A-Za-z]:)?\//.test(clean) ? leaf(clean) : clean;
}
click("cancelImport", () => $("import").close());
submit("importForm", async () => {
  const target = $("importTarget").value.trim().replaceAll("\\", "/");
  if (!target) return;
  if (colorDirty() && $("outPath").value === target) throw new Error("Save or reset your color edits before importing this file.");
  const next = await invoke("import_file", { source: importSource, target });
  update(next);
  $("import").close();
  invalidateEditors(target);
  say("Project files refreshed");
});
function requireSaved() {
  if (metaDirty() || colorDirty()) {
    const where = metaDirty() ? (gameplayDirty() && !projectFieldsDirty() ? "Gameplay" : "Project") : "Colors";
    throw new Error("Save or reset your pending " + where + " changes first.");
  }
}
click("check", async () => {
  requireSaved();
  await message("Validation passed", await invoke("validate_project"));
}, "Validating project…");
click("build", async () => {
  requireSaved();
  const path = await invoke("build_zip");
  if (path) {
    say("ZIP ready");
    await message("ZIP ready", path);
  }
}, "Building ZIP…");
click("blenderExe", async () => update(await invoke("set_blender")));
click("install", async () => {
  const result = await invoke("install_addon");
  if (result) await message("Add-on installed", result + "\n\nEnable Sonic Rush in Edit → Preferences → Add-ons.");
}, "Installing Blender add-on…");

document.addEventListener("keydown", e => {
  if (working || document.querySelector("dialog[open]")) return;
  let button;
  if (e.key === "F1") button = "docs";
  if (e.ctrlKey && !e.altKey && !e.shiftKey) {
    const save = currentTab === "colors" && colorDirty()
      ? "saveColor"
      : currentTab === "gameplay" && gameplayDirty()
        ? "saveGameplay"
        : "save";
    button = ({ n: "new", o: "open", s: save, b: "build" })[e.key.toLowerCase()];
  }
  if (!button) return;
  e.preventDefault();
  if (button === "save" && currentTab !== "project" && !metaDirty()) return;
  if (button === "save") showTab("project");
  $(button).click();
});

document.addEventListener("DOMContentLoaded", () => run(async () => {
  update(state, true);
  const appWindow = window.__TAURI__?.window?.getCurrentWindow();
  if (appWindow) {
    await appWindow.onCloseRequested(async event => {
      if (working || metaDirty() || colorDirty()) {
        event.preventDefault();
        if (working || document.querySelector("dialog[open]")) return;
        await run(async () => {
          if (await message("Unsaved changes", "Discard your changes and exit?", "Discard")) await appWindow.destroy();
        });
      }
    });
  }
  update(await invoke("status"), true);
  say("Ready");
}));
