// The page's background: currents of small dots, like traffic, that light up
// under the pointer and turn green from the earth outwards once it's connected.
(() => {
  const canvas = document.getElementById("field"), gl = canvas.getContext("webgl", { alpha: true, premultipliedAlpha: true, antialias: false });
  if (!gl) return;
  const CELL = 3;
  const VERTEX = "attribute vec2 a; void main() { gl_Position = vec4(a, 0.0, 1.0); }";
  const FRAGMENT = `
    precision highp float;
    uniform vec2 size, focus, pointer;
    uniform float time, radius, wave, green, near, scroll, power, hero;
    float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
    float noise(vec2 p) {
      vec2 i = floor(p), f = fract(p);
      f = f * f * (3.0 - 2.0 * f);
      return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
    }
    // Which dots of a 4 by 4 block come on first, so shades are made of dots.
    float order(vec2 c) {
      vec2 a = mod(c, 2.0), b = mod(floor(c / 2.0), 2.0);
      float x = a.x + b.x * 0.0;
      float one = mod(2.0 * a.y + 3.0 * a.x, 4.0) + 0.0 * x, two = mod(2.0 * b.y + 3.0 * b.x, 4.0);
      return (4.0 * one + two + 0.5) / 16.0;
    }
    void main() {
      vec2 cell = floor(vec2(gl_FragCoord.x, size.y - gl_FragCoord.y));
      vec2 p = cell * ${CELL}.0, whole = size * ${CELL}.0;
      float d = distance(p, focus);
      vec2 q = vec2(p.x, p.y + scroll * 0.35) * 0.0026;
      vec2 bend = vec2(noise(q * 0.8 + time * 0.03), noise(q * 0.8 + 9.0 - time * 0.025));
      float n = noise(q * 1.1 + bend * 2.6 + vec2(time * 0.02, 0.0));
      float current = pow(1.0 - abs(2.0 * n - 1.0), 7.0);
      float flow = 0.35 + 0.65 * smoothstep(0.35, 0.8, noise(q * 5.0 + bend * 3.0 - vec2(time * 0.35, time * 0.12)));
      // Weaker where the words are.
      float side = mix(0.35 + 0.65 * smoothstep(0.22, 0.5, abs(p.x / whole.x - 0.5)), mix(0.3, 1.0, smoothstep(0.25, 0.6, p.x / whole.x)), hero);
      float v = current * flow * 0.6 * side;
      v += 0.42 * exp(-max(0.0, d / radius - 1.0) * 3.2) * (0.5 + 0.5 * n) * step(0.0, radius - 1.0);
      v *= power;
      v += near * 0.26 * exp(-pow(distance(p, pointer) / 130.0, 2.0)) * (0.4 + n);
      float crest = wave > 0.0 ? exp(-pow((d - wave) / 46.0, 2.0)) * exp(-wave / 1300.0) : 0.0;
      v += crest * 0.6;
      float star = step(0.9986, hash(cell + 3.0)) * (0.35 + 0.65 * sin(time * 1.4 + hash(cell) * 40.0) * 0.5 + 0.3);
      float lit = max(step(order(cell), v), star * power);
      float in_wave = green * smoothstep(wave + 30.0, wave - 30.0, d);
      vec3 color = mix(vec3(0.33, 0.33, 0.36), vec3(0.2, 0.55, 0.385), in_wave) * (0.55 + 0.75 * min(1.0, v));
      gl_FragColor = vec4(color, 1.0) * lit * 0.85;
    }`;
  const make = (type, text) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, text);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) console.error(gl.getShaderInfoLog(s));
    return s;
  };
  const program = gl.createProgram();
  gl.attachShader(program, make(gl.VERTEX_SHADER, VERTEX));
  gl.attachShader(program, make(gl.FRAGMENT_SHADER, FRAGMENT));
  gl.linkProgram(program);
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.bindAttribLocation(program, 0, "a");
  gl.vertexAttribPointer(gl.getAttribLocation(program, "a"), 2, gl.FLOAT, false, 0, 0);
  const at = {};
  for (const n of ["size", "focus", "pointer", "time", "radius", "wave", "green", "near", "scroll", "power", "hero"]) at[n] = gl.getUniformLocation(program, n);

  const pointer = { x: 0, y: 0, near: 0, here: false };
  addEventListener("pointermove", (e) => e.pointerType === "mouse" && Object.assign(pointer, { x: e.clientX, y: e.clientY, here: true }), { passive: true });
  document.documentElement.addEventListener("pointerleave", () => (pointer.here = false));

  let on = false, since = 0, green = 0;
  /** Draws a frame. `focus` is what the currents gather around: x, y and its size. */
  window.FIELD = (now, dt, { focus, connected, power, hero }) => {
    const w = Math.ceil(innerWidth / CELL), h = Math.ceil(canvas.clientHeight / CELL);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      gl.viewport(0, 0, w, h);
    }
    if (connected !== on) {
      on = connected;
      if (on) since = now;
    }
    green += ((on ? 1 : 0) - green) * (1 - Math.exp(-dt / (on ? 60 : 260)));
    pointer.near += ((pointer.here ? 1 : 0) - pointer.near) * (1 - Math.exp(-dt / 200));
    gl.uniform2f(at.size, w, h);
    gl.uniform2f(at.focus, focus[0], focus[1]);
    gl.uniform1f(at.radius, focus[2]);
    gl.uniform2f(at.pointer, pointer.x, pointer.y);
    gl.uniform1f(at.near, pointer.near);
    gl.uniform1f(at.time, (now / 1000) % 3600);
    gl.uniform1f(at.wave, green > 0.01 ? (now - since) * 0.9 : 0);
    gl.uniform1f(at.green, green);
    gl.uniform1f(at.scroll, scrollY);
    gl.uniform1f(at.power, power);
    gl.uniform1f(at.hero, hero);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
})();
