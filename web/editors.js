"use strict";
let preview, modelPath, clips = [], animPath = "", playback = null;
let edit;

function modelMode(convert) {
  stopPlayback();
  $("viewer").hidden = convert;
  $("convert").hidden = !convert;
  $("viewMode").setAttribute("aria-pressed", String(!convert));
  $("convertMode").setAttribute("aria-pressed", String(convert));
  showTab("models");
}
function stopPlayback() {
  cancelAnimationFrame(playback);
  playback = null;
  $("play").textContent = "Play";
}
function setFrame(frame, reset = false) {
  const clip = clips[Number($("clip").value)];
  if (preview?.model) preview.setFrame(clip, frame, reset);
  $("time").value = frame;
  $("frame").value = clip ? (frame + 1) + " / " + clip.frames : "0 / 0";
}
function selectClip() {
  stopPlayback();
  const clip = clips[Number($("clip").value)];
  $("play").disabled = $("time").disabled = !clip;
  $("time").max = clip ? clip.frames - 1 : 0;
  setFrame(0, true);
}
function setClips(items, path = "") {
  clips = items;
  animPath = path;
  $("clip").replaceChildren(new Option("Bind pose", "-1"), ...clips.map((c, i) => new Option(c.name, i)));
  $("clip").value = clips.length ? "0" : "-1";
  $("clip").disabled = !clips.length;
  $("clip").title = path;
  selectClip();
}
function clearModel() {
  stopPlayback();
  preview?.clear();
  modelPath = "";
  setClips([]);
  for (const button of all("[data-model]")) button.disabled = true;
  $("preview").hidden = $("modelInfo").hidden = $("orbit").hidden = true;
  $("previewEmpty").hidden = false;
}
function invalidateEditors(path) {
  if (!path || modelPath === path) clearModel();
  else if (animPath === path) setClips([]);
  if (!path || (edit?.path === path && !colorDirty())) {
    edit = null;
    $("colorEdit").hidden = true;
  }
}
async function openModel(path) {
  if (!path) return;
  const model = RushFormat.model(await readFile(path));
  modelMode(false);
  if (!preview) preview = new RushPreview($("preview"));
  clearModel();
  preview.load(model);
  modelPath = path;
  $("preview").hidden = $("modelInfo").hidden = $("orbit").hidden = false;
  $("previewEmpty").hidden = true;
  $("modelInfo").textContent = leaf(path) + "\n" + model.joints.length + " joints\n" + (model.indices.length / 3).toLocaleString("en-US") + " triangles";
  $("modelColors").disabled = !model.images.length;
  for (const button of all("[data-model]")) button.disabled = false;
  $("gameAnim").disabled = model.joints.length !== 36;
  $("gameAnim").title = "Use player/son.dca with the 36-joint Sonic or Blaze body rig.";
  say("Previewing " + path);
}
async function openClips(path) {
  if (!path) return;
  if (!preview?.model) throw new Error("Load a matching model in Models before opening an animation.");
  const items = RushFormat.animation(await readFile(path), preview.model);
  modelMode(false);
  setClips(items, path);
  say("Loaded " + clips.length + " clips from " + path);
}
click("viewMode", () => modelMode(false));
click("convertMode", () => modelMode(true));
click("goConvert", () => modelMode(true));
click("setup", () => showTab("blender"));
click("pickModel", async () => openModel(await selectFile("dcm")));
click("loadBase", async () => {
  if (await ensureDisc()) await openModel("base:" + $("baseModel").value);
});
click("pickAnim", async () => openClips(await selectFile("dca")));
click("gameAnim", async () => {
  if (await ensureDisc()) await openClips("base:player/son.dca");
});
click("modelColors", () => openColors(modelPath, preview.model.bytes.slice()));
click("reset", () => preview.reset());
$("clip").onchange = () => run(selectClip);
$("time").oninput = () => {
  stopPlayback();
  run(() => setFrame(Number($("time").value)));
};
click("play", () => {
  if (playback !== null) return stopPlayback();
  $("play").textContent = "Pause";
  const clip = clips[Number($("clip").value)];
  const start = performance.now(), offset = Number($("time").value);
  function tick(now) {
    try {
      const frame = (offset + Math.floor(Math.max(0, now - start) * .060)) % clip.frames;
      if (frame !== Number($("time").value)) setFrame(frame);
      playback = requestAnimationFrame(tick);
    } catch (error) {
      stopPlayback();
      message("Playback failed", error.message);
    }
  }
  playback = requestAnimationFrame(tick);
});
document.addEventListener("visibilitychange", () => { if (document.hidden) stopPlayback(); });
clearModel();

click("chooseSource", async () => {
  const file = await selectFile("model");
  if (file) $("source").value = file;
});
click("chooseMap", async () => {
  const file = await selectFile("map");
  if (file) {
    $("map").value = file;
    $("clearMap").hidden = false;
  }
});
click("clearMap", () => {
  $("map").value = "";
  $("clearMap").hidden = true;
});
submit("convert", async () => {
  const source = $("source").value, target = $("target").value.trim().replaceAll("\\", "/");
  if (!source) throw new Error("Choose a source model.");
  if (colorDirty() && $("outPath").value === target) throw new Error("Save or reset your color edits before replacing the model.");
  if (!state.blender) {
    showTab("blender");
    throw new Error("Select Blender first. Return to Models to continue converting.");
  }
  if (!await ensureDisc()) return;
  const next = await invoke("convert_model", {
    source, target, fit: $("fit").value, map: $("map").value, textureSize: Number($("textureSize").value)
  });
  if (!next) return;
  update(next);
  invalidateEditors(target);
  if (next.report) {
    const { triangles, joints, textures, fallback_vertices, warnings } = next.report;
    const lines = [
      "Saved disc/" + target,
      triangles + " triangles • " + joints + " joints • " + textures + " textures"
    ];
    if (fallback_vertices) lines.push("Transferred weights from the reference mesh for " + fallback_vertices + " vertices. Check the limbs in motion.");
    if (warnings?.length) lines.push("", ...warnings.map(w => "• " + w));
    await message("Model converted", lines.join("\n"));
  }
  await openModel(target);
}, "Converting in Blender…");

function colorDirty() { return !!edit?.dirty; }
function rawDimensions(bytes) {
  if (!bytes.length || bytes.length % 2) throw new Error("Expected 16-bit ARGB1555 data.");
  const sizes = [];
  for (let w = 1; w <= 4096; w *= 2) {
    const h = bytes.length / (2 * w);
    if (Number.isInteger(h) && h <= 4096) sizes.push({ width: w, height: h });
  }
  if (!sizes.length) throw new Error("Unsupported atlas dimensions.");
  return sizes.sort((a, b) => Math.abs(a.width - a.height) - Math.abs(b.width - b.height));
}
function selectSize() {
  Object.assign(edit.images[0], edit.sizes[Number($("size").value)]);
  drawImage();
}
async function openColors(path, bytes) {
  if (!path) return;
  if (colorDirty() && !await message("Unsaved colors", "Discard edits and load another file?", "Discard")) return;
  bytes ??= await readFile(path);
  let images, sizes = [], palette = false;
  const magic = String.fromCharCode(...bytes.subarray(0, 4));
  if (magic === "DCM1") images = RushFormat.textures(bytes);
  else if (magic === "DCPL") {
    palette = true;
    images = RushFormat.palettes(bytes);
  } else if (/\.argb1555$/i.test(path)) {
    sizes = rawDimensions(bytes);
    images = [{ name: "Atlas", format: 0, offset: 0, ...sizes[0] }];
  } else throw new Error("Choose a DCM model, ARGB1555 atlas or DCPL palette.");
  if (!images.length) throw new Error("This file contains no embedded textures.");
  edit = { path, bytes, saved: bytes.slice(), images, palette, sizes, dirty: false };
  $("size").hidden = !sizes.length;
  $("size").replaceChildren(...sizes.map((s, i) => new Option(s.width + " × " + s.height, i)));
  $("imageList").replaceChildren(...images.map((s, i) => new Option(sizes.length || palette ? s.name : s.name + " • " + s.width + " × " + s.height, i)));
  $("outPath").value = inferPath(path);
  $("colorPath").value = $("outPath").value;
  $("colorEdit").hidden = false;
  showTab("colors");
  drawImage();
  say("Editing " + path);
}
function currentImage() { return edit.images[Number($("imageList").value)]; }
function rgbText(rgb) { return "#" + rgb.toString(16).padStart(6, "0"); }
function rgbAt(data, i) { return data[i] << 16 | data[i + 1] << 8 | data[i + 2]; }
function chooseColor(index) {
  const data = edit.pixels;
  edit.selected = index;
  const rgb = rgbAt(data, index);
  $("picker").value = rgbText(rgb);
  const disabled = !data[index + 3] || (edit.palette && index === 0);
  $("recolor").disabled = $("picker").disabled = disabled;
  for (const button of $("swatches").children) {
    button.setAttribute("aria-pressed", String(Number(button.value) === index));
  }
  const info = edit.palette ? "Slot " + index / 4 : RushFormat.formats[currentImage().format];
  $("paletteHint").textContent = info + " • " + rgbText(rgb).toUpperCase() + ". " +
    (disabled ? "Transparent color." : edit.palette ? "Changes one palette entry." : "Changes matching pixels in this texture.");
}
function drawImage() {
  const image = currentImage(), canvas = $("texture");
  canvas.width = image.width;
  canvas.height = image.height;
  const pixels = edit.pixels = RushFormat.decode(edit.bytes, image);
  canvas.getContext("2d").putImageData(new ImageData(pixels, image.width, image.height), 0, 0);
  const entries = [];
  if (edit.palette) {
    for (let i = 0; i < 16; i++) entries.push(i * 4);
  } else {
    const counts = new Map();
    for (let i = 0; i < pixels.length; i += 4) {
      if (!pixels[i + 3]) continue;
      const rgb = rgbAt(pixels, i);
      if (!counts.has(rgb)) counts.set(rgb, { first: i, count: 0 });
      counts.get(rgb).count++;
    }
    entries.push(...Array.from(counts.values()).sort((a, b) => b.count - a.count).slice(0, 16).map(c => c.first));
  }
  $("swatches").replaceChildren();
  for (const i of entries) {
    const b = document.createElement("button");
    b.title = rgbText(rgbAt(pixels, i));
    b.setAttribute("aria-label", (edit.palette ? "Slot " + i / 4 + " " : "") + b.title);
    b.style.background = pixels[i + 3] ? b.title : "transparent";
    b.value = i;
    b.onclick = () => chooseColor(i);
    $("swatches").append(b);
  }
  $("undo").disabled = !colorDirty();
  chooseColor(entries.find(i => pixels[i + 3] && !(edit.palette && !i)) ?? 0);
}
$("texture").onclick = e => {
  const image = currentImage(), rect = $("texture").getBoundingClientRect();
  const scale = Math.min(rect.width / image.width, rect.height / image.height);
  const x = Math.floor((e.clientX - rect.x - rect.width / 2) / scale + image.width / 2);
  const y = Math.floor((e.clientY - rect.y - rect.height / 2) / scale + image.height / 2);
  if (x >= 0 && x < image.width && y >= 0 && y < image.height) {
    const index = (y * image.width + x) * 4;
    const matching = Array.from($("swatches").children).find(b => b.title === rgbText(rgbAt(edit.pixels, index)));
    chooseColor(!edit.palette && matching && edit.pixels[index + 3] ? Number(matching.value) : index);
  }
};
function commitPixels(pixels) {
  RushFormat.encode(edit.bytes, currentImage(), pixels);
  edit.dirty = true;
  drawImage();
  say("Unsaved colors • Save to project to keep changes");
}
click("recolor", () => {
  const pixels = edit.pixels, rgb = Number.parseInt($("picker").value.slice(1), 16);
  const match = rgbAt(pixels, edit.selected);
  for (let i = 0; i < pixels.length; i += 4) {
    if (edit.palette ? i !== edit.selected : !pixels[i + 3] || rgbAt(pixels, i) !== match) continue;
    pixels[i] = rgb >> 16;
    pixels[i + 1] = (rgb >> 8) & 255;
    pixels[i + 2] = rgb & 255;
  }
  commitPixels(pixels);
});
click("replace", () => {
  $("png").value = "";
  $("png").click();
});
$("png").onchange = () => run(async () => {
  const file = $("png").files[0], image = currentImage();
  if (!file) return;
  const header = new DataView(await file.slice(0, 24).arrayBuffer());
  if (header.byteLength !== 24 || header.getUint32(0) !== 0x89504e47 || header.getUint32(4) !== 0x0d0a1a0a ||
      header.getUint32(16) !== image.width || header.getUint32(20) !== image.height) {
    throw new Error("Use a PNG with the original dimensions of " + image.width + " × " + image.height + " pixels.");
  }
  const bitmap = await createImageBitmap(file);
  const canvas = document.createElement("canvas");
  canvas.width = image.width;
  canvas.height = image.height;
  const context = canvas.getContext("2d");
  context.drawImage(bitmap, 0, 0);
  bitmap.close();
  const pixels = context.getImageData(0, 0, image.width, image.height).data;
  if (edit.palette) pixels.set(edit.pixels.subarray(0, 4));
  commitPixels(pixels);
});
click("export", async () => {
  const blob = await new Promise(resolve => $("texture").toBlob(resolve, "image/png"));
  if (!blob || blob.size > 16 * 1024 * 1024) throw new Error("PNG export supports files up to 16 MiB.");
  const name = currentImage().name.replace(/[^a-zA-Z0-9_.-]/g, "_") + ".png";
  const path = await invoke("export_png", { name, bytes: Array.from(new Uint8Array(await blob.arrayBuffer())) });
  if (path) say("Saved " + path);
}, "Exporting PNG…");
click("undo", async () => {
  if (!await message("Reset colors", "Discard all edits since the last save?", "Reset")) return;
  edit.bytes.set(edit.saved);
  edit.dirty = false;
  drawImage();
  say("Color edits reset");
});
click("saveColor", async () => {
  const path = $("outPath").value.trim().replaceAll("\\", "/");
  if (!path) throw new Error("Enter an output path inside the project's disc folder.");
  // Send a binary IPC body, avoiding large serialized arrays for model files.
  const next = await window.__TAURI__.core.invoke("write_file", edit.bytes, {
    headers: { "x-rush-path": encodeURIComponent(path) }
  });
  if (!next) return;
  edit.saved.set(edit.bytes);
  edit.dirty = false;
  edit.path = path;
  $("undo").disabled = true;
  update(next);
  if (path === modelPath) clearModel();
  say("Saved " + path);
}, "Saving to project…");
click("pickTexture", async () => openColors(await selectFile("texture")));
click("pickPalette", async () => openColors(await selectFile("palette")));
click("loadColor", async () => {
  if (await ensureDisc()) await openColors("base:" + $("colorPath").value.trim());
});
$("imageList").onchange = () => run(drawImage);
$("size").onchange = () => run(selectSize);
