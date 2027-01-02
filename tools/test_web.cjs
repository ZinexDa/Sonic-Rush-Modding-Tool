// node tools/test_web.cjs [path-to-Chrome-or-Edge]
// Optional headless run uses a fresh profile and a Tauri stub. All fixtures are
// synthetic, including the animated triangle and the single sprite palette.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { spawnSync } = require("node:child_process");
const { tmpdir } = require("node:os");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const format = require("../web/formats.js");

function fixture(magic, length) {
  const b = Buffer.alloc(length);
  b.write(magic);
  b.writeUInt16LE(1, 4);
  return {
    b,
    u16: (p, n) => b.writeUInt16LE(n, p),
    u32: (p, n) => b.writeUInt32LE(n, p),
    floats: (p, numbers) => numbers.forEach((x, i) => b.writeFloatLE(x, p + i * 4))
  };
}
function triangle() {
  const { b, u16, u32, floats } = fixture("DCM1", 544);
  u16(6, 140);
  u32(8, b.length);
  b.write("test", 12);
  b[28] = 2;
  for (const p of [32, 34, 38, 40, 42]) u16(p, 1);
  u32(44, 1);
  u32(48, 3);
  const offsets = [140, 204, 208, 0, 0, 216, 256, 272, 288, 296, 416];
  offsets.forEach((n, i) => u32(52 + i * 4, n));
  u16(140, 65535);
  floats(156, [1, 0, 0, 0, 1, 0, 0, 0, 1]);
  floats(192, [1, 1, 1]);
  b[220] = 31;
  u16(256, 8);
  u16(258, 8);
  u32(264, 416);
  u32(268, 128);
  u16(272, 65535);
  u32(284, 1);
  u16(292, 3);
  floats(296, [-1, -1, 0, 0, 0]);
  floats(328, [1, -1, 0, 1, 0]);
  floats(360, [0, 1, 0, 0, 1]);
  for (let p = 416; p < b.length; p += 2) u16(p, 0xfc00);
  return b;
}
function translation() {
  const { b, u16, u32, floats } = fixture("DCA1", 92);
  u16(6, 1);
  u32(8, b.length);
  u16(12, 1);
  u16(14, 1);
  u32(16, 20);
  b.write("Slide", 20);
  u16(36, 2);
  u16(38, 1);
  u32(40, 52);
  u32(44, 68);
  b[52] = 3;
  floats(68, [0, 0, 0, .25, .5, .75]);
  return b;
}
function swatches() {
  const { b, u16 } = fixture("DCPL", 52);
  u16(12, 1);
  for (let i = 1; i < 16; i++) u16(16 + i * 2, 0x8000 + i);
  u16(48, 65534);
  return b;
}

function testFormats() {
  const all = Buffer.alloc(131072);
  for (let i = 0; i < 65536; i++) all.writeUInt16LE(i, i * 2);
  for (const index of format.formats.keys()) {
    const out = Buffer.alloc(all.length);
    const image = { offset: 0, width: 256, height: 256, format: index };
    format.encode(out, image, format.decode(all, image));
    assert.deepEqual(out, all, format.formats[index]);
  }
  const m = format.model(triangle());
  assert.equal(m.indices.length, 3);
  assert.deepEqual(Array.from(format.decode(m.bytes, m.images[0]).slice(0, 4)), [255, 0, 0, 255]);
  const [clip] = format.animation(translation(), m);
  assert.equal(clip.name, "Slide");
  assert.deepEqual(format.pose(m, clip, 0)[0].slice(9), [0, 0, 0]);
  assert.deepEqual(format.pose(m, clip, 1)[0].slice(9), [.25, .5, .75]);
  const [palette] = format.palettes(swatches());
  assert.equal(palette.mask, 65534);
  assert.equal(palette.offset, 16);
  assert.throws(() => format.palettes(swatches().subarray(0, 45)));
  for (const offset of [52, 60, 72, 76, 80, 84, 88, 264, 288]) {
    const malformed = triangle();
    malformed.writeUInt32LE(0xffffffff, offset);
    assert.throws(() => format.model(malformed), "Invalid offset " + offset);
  }
  const badClip = translation();
  badClip.writeUInt32LE(0xffffffff, 44);
  assert.throws(() => format.animation(badClip, m));
  console.log("Web codecs passed");
}

function mock(model, animation, palette) {
  const state = { project: null, blender: "blender.exe", disc: "disc" };
  const failures = window.failures = [];
  const calls = window.calls = [];
  addEventListener("error", e => failures.push(e.message));
  addEventListener("unhandledrejection", e => failures.push(String(e.reason)));
  const snapshot = () => structuredClone(state);
  window.__TAURI__ = { core: { async invoke(command, args, options) {
    calls.push(command);
    switch (command) {
      case "status": return snapshot();
      case "create_project":
        state.project = { root: args.meta.id, meta: args.meta, files: [] };
        return snapshot();
      case "save_project":
        state.project.meta = structuredClone(args.meta);
        window.lastSavedMeta = structuredClone(args.meta);
        return snapshot();
      case "select_file": return { model: "triangle.fbx", dca: "clip.dca", asset: "disc/player/asset.bin", palette: "ui/palettes.bin" }[args.kind];
      case "import_file": state.project.files.push({ path: args.target, size: 2 }); return snapshot();
      case "remove_file": state.project.files = state.project.files.filter(f => f.path !== args.path); return snapshot();
      case "install_addon": return "Installed";
      case "convert_model":
        if (args.source !== "triangle.fbx" || args.textureSize !== 256) throw Error("Unexpected converter arguments.");
        state.project.files.push({ path: args.target, size: model.length });
        return { ...snapshot(), report: { triangles: 1, textures: 1, joints: 1, warnings: ["Test warning"] } };
      case "read_file":
        return Uint8Array.from(args.path.endsWith("dca") ? animation : args.path.endsWith("bin") ? palette : model).buffer;
      case "write_file": {
        const path = decodeURIComponent(options.headers["x-rush-path"]);
        const expected = path === "player/son.dcm" ? model : path === "ui/palettes.bin" ? palette : null;
        if (!(args instanceof Uint8Array) || !expected || args.length !== expected.length || !args.some((v, i) => v !== expected[i])) {
          throw Error("Binary write missing or unchanged.");
        }
        return snapshot();
      }
      case "validate_project": return "Valid";
      case "build_zip": return "test.zip";
      case "open_docs": return;
      default: throw Error("Unexpected command " + command);
    }
  }}};
}

async function workflow() {
  const wait = () => new Promise(resolve => setTimeout(resolve, 30));
  const check = (test, detail) => { if (!test) throw Error(detail); };
  async function click(id) {
    const el = typeof id === "string" ? document.getElementById(id) : id;
    check(el && !el.disabled, "Disabled " + id);
    el.click();
    // Headless virtual time may skip the frame that dispatches the close event.
    if (id === "accept") $("message").dispatchEvent(new Event("close"));
    await wait();
  }
  function type(el, text) {
    el.value = text;
    el.dispatchEvent(new Event("input", { bubbles: true }));
  }
  try {
    await wait();
    type(field("name"), "Test Project");
    check(field("id").value === "test-project", "Generated mod ID");
    await click("save");
    type(field("author"), "Test");
    await click("save");
    await click("gameplayTab");
    check($("formatBadge").textContent.startsWith("Format 1"), "Initial format badge");
    $("gp_super_enabled").checked = true;
    $("gp_super_enabled").dispatchEvent(new Event("change", { bubbles: true }));
    $("gp_stomp").checked = true;
    $("gp_stomp").dispatchEvent(new Event("change", { bubbles: true }));
    type($("gp_super_ring_cost"), "75");
    check($("formatBadge").textContent.startsWith("Format 2"), "Active format badge");
    await click("saveGameplay");
    check(
      window.lastSavedMeta?.gameplay?.super_enabled === true &&
      window.lastSavedMeta?.gameplay?.stomp === true &&
      window.lastSavedMeta?.gameplay?.super_ring_cost === 75,
      "Saved gameplay metadata"
    );
    check(!metaDirty() && $("saveGameplay").disabled, "Gameplay clean after save");
    await click("filesTab");
    await click("add");
    type($("importTarget"), "player/asset.bin");
    await click($("importForm").querySelector(".primary"));
    await click($("fileList").firstElementChild.lastElementChild);
    await click("blenderTab");
    await click("install");
    await click("accept");
    await click("goConvert");
    await click("chooseSource");
    await click($("convert").querySelector(".primary"));
    check($("details").textContent.includes("Test warning"), "Missing Blender report");
    await click("accept");
    await click("pickAnim");
    check($("clip").value === "0", "Joint animation");
    type($("time"), "1");
    await wait();
    check($("frame").value === "2 / 2", "Frame stepping");
    const gl = $("preview").getContext("webgl2");
    preview.draw();
    const pixel = new Uint8Array(4);
    gl.readPixels(Math.floor(gl.drawingBufferWidth / 2), Math.floor(gl.drawingBufferHeight / 2), 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    check(gl.getError() === gl.NO_ERROR && pixel[0] > 200 && pixel[1] === 0, "Red triangle preview " + pixel);
    await click("modelColors");
    for (const path of ["player/son.dcm", "ui/palettes.bin"]) {
      if (path.endsWith(".bin")) await click("pickPalette");
      check($("outPath").value === path, "Output path");
      type($("picker"), "#00ff00");
      await click("recolor");
      await click("saveColor");
      check(!colorDirty(), "Color save");
    }
    await click("check");
    await click("accept");
    await click("build");
    await click("accept");
    await click("docs");
    check(calls.filter(c => c === "write_file").length === 2 && calls.includes("build_zip") && calls.includes("open_docs"), "Incomplete workflow");
    check(!failures.length, failures.join(", "));
    document.body.dataset.smoke = "passed";
  } catch (error) {
    document.body.dataset.smoke = [error.message, $("details").textContent, calls, failures].join(" / ");
  }
}
function browserTest(browser) {
  const web = path.resolve(__dirname, "../web");
  const temp = fs.mkdtempSync(path.join(tmpdir(), "rush-tools-web-"));
  try {
    const file = path.join(temp, "test.html");
    const base = pathToFileURL(web + path.sep).href;
    const fixtures = [triangle(), translation(), swatches()].map(b => JSON.stringify(Array.from(b)));
    const head = '<head><base href="' + base + '"><script>(' + mock + ')(' + fixtures.join(",") +
      ');addEventListener("DOMContentLoaded",' + workflow + ');</script>';
    const html = fs.readFileSync(path.join(web, "index.html"), "utf8").replace("<head>", () => head);
    fs.writeFileSync(file, html);
    const result = spawnSync(browser, [
      "--headless", "--disable-extensions", "--disable-background-networking", "--no-first-run",
      "--user-data-dir=" + path.join(temp, "profile"), "--allow-file-access-from-files",
      "--enable-unsafe-swiftshader", "--window-size=940,600", "--virtual-time-budget=3000",
      "--dump-dom", pathToFileURL(file).href
    ], { windowsHide: true, timeout: 30000, encoding: "utf8" });
    if (result.error) throw result.error;
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout.match(/data-smoke="([^"]+)"/)?.[1], "passed");
    console.log("Headless UI workflow passed");
  } finally {
    if (path.dirname(temp) === path.resolve(tmpdir()) && path.basename(temp).startsWith("rush-tools-web-")) {
      fs.rmSync(temp, { force: true, recursive: true, maxRetries: 3 });
    }
  }
}
testFormats();
if (process.argv[2]) browserTest(process.argv[2]);
