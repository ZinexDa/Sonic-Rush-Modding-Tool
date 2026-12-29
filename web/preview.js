// Lightweight inspection renderer. Geometry stays on the GPU, only the
// matrix palette changes between DCA frames. Lighting is for inspection.
"use strict";
class RushPreview {
  constructor(canvas) {
    this.canvas = canvas;
    const gl = this.gl = canvas.getContext("webgl2", { alpha: true, antialias: true });
    if (!gl) throw new Error("3D preview needs WebGL 2. Check your graphics driver or WebView2 settings.");
    const program = this.program = gl.createProgram();
    function shader(type, source) {
      const part = gl.createShader(type);
      gl.shaderSource(part, source);
      gl.compileShader(part);
      if (!gl.getShaderParameter(part, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(part));
      gl.attachShader(program, part);
      gl.deleteShader(part);
    }
    shader(gl.VERTEX_SHADER, `#version 300 es
      layout(location=0) in vec3 position;
      layout(location=1) in vec2 uv;
      layout(location=2) in vec3 normal;
      layout(location=3) in vec3 color;
      layout(location=4) in float entry;
      uniform highp sampler2D transforms;
      uniform vec3 center;
      uniform vec3 scale;
      uniform vec4 angle;
      uniform vec4 affine;
      out vec2 texcoord;
      out vec3 tint;
      vec3 orbit(vec3 p) {
        vec2 xz = mat2(angle.x, -angle.y, angle.y, angle.x) * p.xz;
        vec2 yz = mat2(angle.z, angle.w, -angle.w, angle.z) * vec2(p.y, xz.y);
        return vec3(xz.x, yz);
      }
      void main() {
        int j = int(entry);
        mat4x3 pose = mat4x3(
          texelFetch(transforms, ivec2(0, j), 0).xyz,
          texelFetch(transforms, ivec2(1, j), 0).xyz,
          texelFetch(transforms, ivec2(2, j), 0).xyz,
          texelFetch(transforms, ivec2(3, j), 0).xyz);
        gl_Position = vec4(orbit(pose * vec4(position, 1.) - center) * scale, 1.);
        texcoord = affine.xy * uv + affine.zw;
        vec3 n = orbit(mat3(pose) * normal);
        float light = length(n) > 0.0001 ? .72 + .38 * max(0., dot(normalize(n), vec3(-.35, .45, .82))) : 1.;
        tint = color * light;
      }`);
    shader(gl.FRAGMENT_SHADER, `#version 300 es
      precision highp float;
      in vec2 texcoord;
      in vec3 tint;
      uniform sampler2D image;
      uniform vec4 factor;
      out vec4 pixel;
      void main() {
        pixel = texture(image, texcoord) * factor * vec4(tint, 1.);
        if (pixel.a < .05) discard;
      }`);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
    gl.useProgram(program);
    const uniform = name => gl.getUniformLocation(program, name);
    this.uniform = Object.fromEntries(["scale", "angle", "center", "affine", "factor"].map(name => [name, uniform(name)]));
    gl.uniform1i(uniform("transforms"), 1);
    gl.uniform1i(uniform("image"), 0);
    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.BLEND);
    gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.activeTexture(gl.TEXTURE1);
    this.matrixTexture = this.texture();
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB32F, 4, 256, 0, gl.RGB, gl.FLOAT, null);
    this.matrices = new Float32Array(256 * 12);
    gl.activeTexture(gl.TEXTURE0);
    this.white = this.texture();
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([255, 255, 255, 255]));
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
    for (const [i, size, start] of [[0, 3, 0], [1, 2, 3], [2, 3, 5], [3, 3, 8], [4, 1, 11]]) {
      gl.enableVertexAttribArray(i);
      gl.vertexAttribPointer(i, size, gl.FLOAT, false, 48, start * 4);
    }
    this.images = [];
    this.observer = new ResizeObserver(() => this.draw());
    this.observer.observe(canvas);
    canvas.addEventListener("pointerdown", e => {
      canvas.setPointerCapture(e.pointerId);
      this.drag = [e.clientX, e.clientY, this.yaw, this.pitch];
    });
    canvas.addEventListener("pointermove", e => {
      if (!canvas.hasPointerCapture(e.pointerId) || !this.drag) return;
      this.yaw = this.drag[2] + (e.clientX - this.drag[0]) * .012;
      this.pitch = this.drag[3] + (e.clientY - this.drag[1]) * .012;
      this.draw();
    });
    canvas.addEventListener("wheel", e => {
      e.preventDefault();
      this.zoom = Math.min(8, Math.max(.2, this.zoom * Math.exp(-e.deltaY * .0015)));
      this.draw();
    }, { passive: false });
  }
  texture() {
    const gl = this.gl;
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    return texture;
  }
  clear() {
    this.images.forEach(image => this.gl.deleteTexture(image));
    this.images = [];
    this.model = null;
    this.gl.clear(this.gl.COLOR_BUFFER_BIT | this.gl.DEPTH_BUFFER_BIT);
  }
  load(model) {
    this.clear();
    const gl = this.gl;
    this.model = model;
    this.images = model.images.map(image => {
      const texture = this.texture();
      const pixels = RushFormat.decode(model.bytes, image);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, image.width, image.height, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(pixels.buffer));
      return texture;
    });
    gl.bufferData(gl.ARRAY_BUFFER, model.vertices, gl.STATIC_DRAW);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, model.indices, gl.STATIC_DRAW);
    this.setFrame(null, 0, true);
  }
  setFrame(clip, frame, reset = false) {
    const gl = this.gl, matrices = this.matrices;
    this.clip = clip;
    const pose = RushFormat.pose(this.model, clip, frame);
    pose.forEach((matrix, i) => matrices.set(matrix, i * 12));
    gl.activeTexture(gl.TEXTURE1);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 4, pose.length, gl.RGB, gl.FLOAT, matrices);
    gl.activeTexture(gl.TEXTURE0);
    if (reset) this.reset();
    else this.draw();
  }
  reset() {
    const v = this.model.vertices;
    const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
    // Use a few points across the motion so a stride stays comfortably
    // in frame without making the camera chase the actor every frame.
    const include = m => {
      for (const index of this.model.indices) {
        const i = index * 12, j = v[i + 11] * 12;
        for (let k = j; k < j + 3; k++) {
          const x = v[i] * m[k] + v[i+1] * m[k+3] + v[i+2] * m[k+6] + m[k+9];
          lo[k - j] = Math.min(lo[k - j], x);
          hi[k - j] = Math.max(hi[k - j], x);
        }
      }
    };
    include(this.matrices);
    if (this.clip) {
      const sample = new Float32Array(this.matrices.length);
      const steps = Math.min(8, this.clip.frames - 1, Math.floor(1500000 / this.model.indices.length));
      for (let i = 1; i <= steps; i++) {
        const frame = Math.round(i * (this.clip.frames - 1) / steps);
        RushFormat.pose(this.model, this.clip, frame).forEach((matrix, j) => sample.set(matrix, j * 12));
        include(sample);
      }
    }
    this.center = lo.map((x, i) => (x + hi[i]) * .5);
    this.extent = Math.max(.0001, ...lo.map((x, i) => hi[i] - x));
    this.yaw = -.45;
    this.pitch = .1;
    this.zoom = 1;
    this.draw();
  }
  draw() {
    const gl = this.gl, c = this.canvas, u = this.uniform;
    if (!this.model || !c.clientWidth || !c.clientHeight) return;
    const w = Math.round(c.clientWidth * devicePixelRatio), h = Math.round(c.clientHeight * devicePixelRatio);
    if (c.width !== w || c.height !== h) {
      c.width = w; c.height = h;
      gl.viewport(0, 0, w, h);
    }
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    const fit = Math.min(w, h) * 1.68 * this.zoom / this.extent;
    gl.uniform3fv(u.center, this.center);
    gl.uniform3f(u.scale, fit / w, fit / h, -.2 / this.extent);
    gl.uniform4f(u.angle, Math.cos(this.yaw), Math.sin(this.yaw), Math.cos(this.pitch), Math.sin(this.pitch));
    for (const { material, start, count } of this.model.draws) {
      const { image, flags, alpha, uv, diffuse } = material;
      const wrap = (repeat, flip) => flags & repeat ? (flags & flip ? gl.MIRRORED_REPEAT : gl.REPEAT) : gl.CLAMP_TO_EDGE;
      gl.bindTexture(gl.TEXTURE_2D, this.images[image] || this.white);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap(1, 4));
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap(2, 8));
      gl.uniform4fv(u.affine, flags & 1024 ? uv : [1, 1, 0, 0]);
      const color = image === 65535 ? diffuse : 0xffffff;
      gl.uniform4f(u.factor, ((color >> 16) & 255) / 255, ((color >> 8) & 255) / 255, (color & 255) / 255, alpha || 1);
      gl.drawElements(gl.TRIANGLES, count, gl.UNSIGNED_INT, start * 4);
    }
  }
}
