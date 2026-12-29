// Binary layouts follow dreamcast/game/model/model_format.h and conv_sprites.c.
// All offsets and counts are checked before allocating preview data or editing.
"use strict";
const RushFormat = (() => {
  function check(test, message = "Invalid or incomplete game asset.") {
    if (!test) throw new Error(message);
  }
  const repeat = (n, fn) => Array.from({ length: n }, (_, i) => fn(i));
  function reader(bytes, magic) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    function range(start, length) {
      check(start >= 0 && length >= 0 && start + length <= bytes.length);
      return start;
    }
    function name(at, len = 16) {
      range(at, len);
      return new TextDecoder().decode(bytes.subarray(at, at + len)).split("\0")[0];
    }
    check(name(0, 4) === magic, "Expected a " + magic + " file.");
    const u8 = at => view.getUint8(at);
    const u16 = at => view.getUint16(at, true);
    const i16 = at => view.getInt16(at, true);
    const u32 = at => view.getUint32(at, true);
    const float = at => {
      const n = view.getFloat32(at, true);
      check(Number.isFinite(n));
      return n;
    };
    const floats = (at, n = 3) => repeat(n, i => float(at + i * 4));
    function table(header, count, stride, read) {
      const base = range(u32(header), count * stride);
      return repeat(count, i => read(base + i * stride, i));
    }
    if (magic !== "DCPL") check(u32(8) === bytes.length, "File size differs from its header.");
    return { u8, u16, i16, u32, float, floats, range, name, table };
  }

  // Texture editing replaces only the existing pixel range, leaving headers,
  // alignment, UVs and any other embedded resources intact.
  const formats = ["ARGB1555", "RGB565", "ARGB4444"];
  function decode(bytes, { offset, width, height, format }) {
    const out = new Uint8ClampedArray(width * height * 4);
    for (let p = offset, i = 0; i < out.length; p += 2, i += 4) {
      const v = bytes[p] | (bytes[p + 1] << 8);
      if (format === 2) {
        out[i] = ((v >> 8) & 15) * 17;
        out[i + 1] = ((v >> 4) & 15) * 17;
        out[i + 2] = (v & 15) * 17;
        out[i + 3] = (v >> 12) * 17;
      } else {
        out[i] = ((v >> (format ? 11 : 10)) & 31) * 255 / 31;
        out[i + 1] = format ? ((v >> 5) & 63) * 255 / 63 : ((v >> 5) & 31) * 255 / 31;
        out[i + 2] = (v & 31) * 255 / 31;
        out[i + 3] = format || v & 32768 ? 255 : 0;
      }
    }
    return out;
  }
  function encode(bytes, { offset, width, height, format }, rgba) {
    check(rgba.length === width * height * 4 && offset >= 0 && offset + rgba.length / 2 <= bytes.length);
    for (let p = offset, i = 0; i < rgba.length; p += 2, i += 4) {
      const r = rgba[i], g = rgba[i + 1], b = rgba[i + 2], a = rgba[i + 3];
      let v;
      if (format === 2) v = (a >> 4) << 12 | (r >> 4) << 8 | (g >> 4) << 4 | b >> 4;
      else if (format === 1) v = (r >> 3) << 11 | (g >> 2) << 5 | b >> 3;
      else v = (a >> 7) << 15 | (r >> 3) << 10 | (g >> 3) << 5 | b >> 3;
      bytes[p] = v & 255;
      bytes[p + 1] = v >> 8;
    }
  }
  function palettes(bytes) {
    const { u16, range } = reader(bytes, "DCPL");
    check(u16(4) === 1 && u16(12) > 0, "Expected DCPL v1 with at least one palette.");
    const count = u16(12), offset = (16 + u16(6) + 3) & ~3;
    range(offset, count * 34 + u16(8) * 3 + u16(10) * 2);
    return repeat(count, i => ({
      width: 16, height: 1, format: 0, offset: offset + i * 32,
      name: "Palette " + (i + 1), mask: u16(offset + count * 32 + i * 2)
    }));
  }
  function textures(bytes) {
    const { u16, u32, range, table, name } = reader(bytes, "DCM1");
    check([1, 2].includes(u16(4)) && u16(40) <= 64, "Unsupported DCM header.");
    const labels = u16(4) === 2 ? u32(144) : 0;
    let total = 0;
    return table(76, u16(40), 16, (p, i) => {
      const width = u16(p), height = u16(p + 2), format = u16(p + 4), len = u32(p + 12);
      const offset = range(u32(p + 8), len);
      check(width && height && width <= 1024 && height <= 1024 && format <= 2);
      check(offset >= u32(92) && len === width * height * 2);
      check((total += len) <= 32 * 1024 * 1024, "Too much texture data to preview.");
      const label = labels ? name(labels + i * 40) : "";
      return { width, height, format, offset, name: label || "Texture " + (i + 1) };
    });
  }
  function model(bytes) {
    const { u8, u16, i16, u32, name, floats, float, range, table } = reader(bytes, "DCM1");
    const images = textures(bytes);
    const nj = u16(32), np = u16(34), nv = u32(48), ns = u32(44);
    check(nj <= 256 && np <= 256 && ns <= 150000 && nv && nv <= 500000, "Model exceeds the preview limits.");
    const joints = table(52, nj, 64, p => ({
      parent: i16(p), t: floats(p + 4), r: floats(p + 16, 9), s: floats(p + 52)
    }));
    const ordered = new Set();
    const order = table(56, nj, 2, p => {
      const j = u16(p);
      check(j < nj && !ordered.has(j) && (joints[j].parent === -1 || ordered.has(joints[j].parent)), "Invalid skeleton order.");
      ordered.add(j);
      return j;
    });
    const mix = table(64, u16(36), 8, p => {
      const j = u16(p), node = u16(p + 2);
      check(j < nj && node < nj && u32(68));
      return { j, inverse: floats(u32(68) + node * 48, 12), weight: float(p + 4) };
    });
    const palette = table(60, np, 8, (p, i) => {
      const kind = u8(p), j = u16(p + 2), start = u32(p + 4), n = u8(p + 1);
      check(kind <= 4);
      if (kind === 0) check(j < nj);
      if (kind === 1) check(n && start + n <= mix.length);
      if (kind === 2 || kind === 3) check(j < i);
      return { kind, j, mix: kind === 1 ? mix.slice(start, start + n) : [] };
    });
    const materials = table(72, u16(38), 40, p => {
      const image = u16(p);
      check(image === 65535 || image < images.length);
      return { image, flags: u16(p + 2), alpha: u8(p + 4) / 31, diffuse: u32(p + 8), uv: floats(p + 24, 4) };
    });
    // Expand PVR strips into indexed triangles. Group by draw to preserve
    // material order and keep draw calls independent of polygon count.
    const strips = range(u32(84), ns * 8);
    const indices = [];
    const draws = table(80, u16(42), 16, p => {
      const material = materials[u8(p + 3)], first = u32(p + 8), count = u32(p + 12);
      check(material && first + count <= ns);
      const start = indices.length;
      if (u16(p) === 65535 || u8(p + 2)) {
        for (let i = 0; i < count; i++) {
          const entry = strips + (first + i) * 8;
          const v = u32(entry), n = u16(entry + 4);
          check(n >= 3 && v + n <= nv && indices.length + (n - 2) * 3 <= 1500000);
          for (let t = 0; t < n - 2; t++) {
            const a = v + t;
            if (t & 1) indices.push(a + 1, a, a + 2);
            else indices.push(a, a + 1, a + 2);
          }
        }
      }
      return { material, start, count: indices.length - start };
    }).filter(draw => draw.count);
    check(indices.length > 0, "This model has no visible triangles.");
    const vertices = new Float32Array(nv * 12);
    range(u32(88), nv * 32);
    for (let i = 0, p = u32(88); i < nv; i++, p += 32) {
      const k = i * 12, pal = u8(p + 26), flags = u8(p + 27);
      check(pal < np);
      for (let j = 0; j < 5; j++) vertices[k + j] = float(p + 4 * j);
      for (let j = 0; j < 3; j++) {
        vertices[k + 5 + j] = flags & 2 ? i16(p + 20 + 2 * j) / 16384 : 0;
        vertices[k + 8 + j] = flags & 1 ? u8(p + 30 - j) / 255 : 1;
      }
      vertices[k + 11] = pal;
    }
    return { name: name(12), bytes, images, vertices, draws, indices: new Uint32Array(indices),
      joints, order, palette, si3d: u8(28) === 2 };
  }

  const unit = [1, 1, 1], identity = [1, 0, 0, 0, 1, 0, 0, 0, 1];
  function quaternion(q) {
    const len = Math.hypot(...q) || 1;
    const [w, x, y, z] = q.map(v => v / len);
    return [
      1 - 2 * (y*y + z*z), 2 * (x*y + z*w), 2 * (x*z - y*w),
      2 * (x*y - z*w), 1 - 2 * (x*x + z*z), 2 * (y*z + x*w),
      2 * (x*z + y*w), 2 * (y*z - x*w), 1 - 2 * (x*x + y*y)
    ];
  }
  function animation(bytes, model) {
    const { u8, u16, u32, i16, range, name, floats, table } = reader(bytes, "DCA1");
    check(u16(4) === 1 && u16(6) === 1, "Expected a DCA joint animation.");
    check(u16(12) > 0 && u16(12) <= 1024, "Unsupported number of animation clips.");
    return table(16, u16(12), 32, (p, i) => {
      const frames = u16(p + 16), count = u16(p + 18), pool = u32(p + 24);
      check(frames && count <= model.joints.length, "Animation uses more joints than the current model.");
      const tracks = table(p + 20, count, 16, (q, j) => {
        function track(axis, bind, initial) {
          const mode = u8(q + axis), matrix = u8(q + 3) & 1;
          if (!mode) return () => bind;
          if (mode === 1) return () => initial;
          check(mode <= 3);
          const stride = axis === 1 ? (matrix ? 18 : 8) : 12;
          const start = range(pool + u32(q + 4 + axis * 4), stride * (mode === 3 ? frames : 1));
          return frame => {
            const at = start + (mode === 3 ? frame * stride : 0);
            if (axis !== 1) return floats(at);
            const v = repeat(stride / 2, k => i16(at + 2 * k) / 16384);
            return matrix ? v : quaternion(v);
          };
        }
        const { t, r, s } = model.joints[j];
        return { t: track(0, t, [0, 0, 0]), r: track(1, r, identity), s: track(2, s, unit) };
      });
      return { name: name(p) || "Clip " + (i + 1), frames, tracks };
    });
  }

  // DS row-vector convention. Rows 0..2 are the linear map, row 3 is translation.
  function multiply(a, b) {
    const out = new Array(12);
    for (let k = 0; k < 12; k += 3) {
      for (let i = 0; i < 3; i++) {
        out[k + i] = a[k] * b[i] + a[k + 1] * b[i + 3] + a[k + 2] * b[i + 6] + (k === 9 ? b[9 + i] : 0);
      }
    }
    return out;
  }
  function pose(m, clip, frame) {
    const scale = [], world = [], palette = [];
    for (const j of m.order) {
      const joint = m.joints[j], p = joint.parent, track = clip?.tracks[j];
      const s = track ? track.s(frame) : joint.s;
      const r = track ? track.r(frame) : joint.r;
      const t = track ? track.t(frame) : joint.t;
      const parentScale = m.si3d && p >= 0 ? scale[p] : unit;
      scale[j] = s.map((v, k) => v * parentScale[k]);
      const local = r.map((v, k) => v * scale[j][Math.floor(k / 3)] / (parentScale[k % 3] || 1)).concat(t);
      world[j] = p >= 0 ? multiply(local, world[p]) : local;
    }
    for (const { kind, j, mix } of m.palette) {
      if (kind === 0) palette.push(world[j]);
      if (kind === 1) {
        const sum = Array(12).fill(0);
        for (const weight of mix) {
          const mat = multiply(weight.inverse, world[weight.j]);
          for (let k = 0; k < 12; k++) sum[k] += mat[k] * weight.weight;
        }
        palette.push(sum);
      }
      if (kind === 2 || kind === 3) palette.push(palette[j]);
      if (kind === 4) palette.push(identity.concat(0, 0, 0));
    }
    return palette;
  }
  return { formats, decode, encode, palettes, textures, model, animation, pose };
})();

// Exercise the exact production codecs from the dependency-free Node tests.
if (typeof module !== "undefined" && module.exports) module.exports = RushFormat;
