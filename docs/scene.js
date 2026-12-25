// Scena 3D: kamera idzie przez kolejne „stacje” w miarę scrollowania.
// Wszystkie postacie i przedmioty są zbudowane w kodzie, to oryginalne projekty.
import * as THREE from "three";
import { EffectComposer } from "three/addons/postprocessing/EffectComposer.js";
import { RenderPass } from "three/addons/postprocessing/RenderPass.js";
import { UnrealBloomPass } from "three/addons/postprocessing/UnrealBloomPass.js";
import { OutputPass } from "three/addons/postprocessing/OutputPass.js";

const canvas = document.getElementById("scene");
const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
const small = () => innerWidth < 800;
const GAP = 34;
const EMBER = 0xff6a1f;

const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, powerPreference: "high-performance" });
renderer.toneMapping = THREE.ACESFilmicToneMapping;
renderer.toneMappingExposure = 1.3;

const scene = new THREE.Scene();
scene.background = new THREE.Color(0x090706);
scene.fog = new THREE.FogExp2(0x090706, 0.032);
const camera = new THREE.PerspectiveCamera(48, 1, 0.1, 200);

const composer = new EffectComposer(renderer);
composer.addPass(new RenderPass(scene, camera));
const bloom = new UnrealBloomPass(new THREE.Vector2(innerWidth, innerHeight), 0.55, 0.5, 0.8);
composer.addPass(bloom);
composer.addPass(new OutputPass());

scene.add(new THREE.HemisphereLight(0x8a91b4, 0x2a160c, 2.4));
const moon = new THREE.DirectionalLight(0xb4c4f0, 2.6);
moon.position.set(-6, 12, 8);
scene.add(moon);

// ------------------------------------------------------------------ pomocnicze
const mat = (color, extra = {}) => new THREE.MeshStandardMaterial({ color, roughness: 0.75, metalness: 0.25, flatShading: true, ...extra });
const glow = (color, strength = 2.5) => new THREE.MeshStandardMaterial({ color: 0x000000, emissive: color, emissiveIntensity: strength });

function mesh(parent, geometry, material, [x, y, z] = [0, 0, 0], [rx, ry, rz] = [0, 0, 0], scale) {
  const m = new THREE.Mesh(geometry, material);
  m.position.set(x, y, z);
  m.rotation.set(rx, ry, rz);
  if (scale) m.scale.set(...scale);
  parent.add(m);
  return m;
}

/** Zwężająca się rura wzdłuż krzywej: rogi, ogony, ramiona. */
function taper(points, from, to, segments = 24, sides = 7) {
  const curve = new THREE.CatmullRomCurve3(points.map((p) => new THREE.Vector3(...p)));
  const geometry = new THREE.TubeGeometry(curve, segments, 1, sides, false);
  const pos = geometry.attributes.position;
  const centre = new THREE.Vector3();
  const v = new THREE.Vector3();
  for (let i = 0; i <= segments; i++) {
    curve.getPointAt(i / segments, centre);
    const radius = THREE.MathUtils.lerp(from, to, i / segments);
    for (let j = 0; j <= sides; j++) {
      const k = i * (sides + 1) + j;
      v.fromBufferAttribute(pos, k).sub(centre).multiplyScalar(radius).add(centre);
      pos.setXYZ(k, v.x, v.y, v.z);
    }
  }
  geometry.computeVertexNormals();
  return geometry;
}

const spin = []; // funkcje wywoływane co klatkę: (czas) => void

// Chłodne światło zza pleców i ciepłe z boku wydobywają sylwetki z mroku.
// Jedna para idzie za kamerą: osobne w każdej stacji dławiłyby słabsze karty.
const rimLight = new THREE.PointLight(0x7f9bff, 90, 20, 1.6);
const warmLight = new THREE.PointLight(0xffa35c, 45, 18, 1.6);
scene.add(rimLight, warmLight);

function station(index) {
  const group = new THREE.Group();
  group.position.z = -index * GAP;
  scene.add(group);
  // Kamienna posadzka i pierścień kolumn w każdej stacji.
  mesh(group, new THREE.CylinderGeometry(11, 11.5, 0.4, 40), mat(0x16120f, { roughness: 1 }), [0, -0.2, 0]);
  for (let i = 0; i < 9; i++) {
    const a = Math.PI * (0.62 + (i / 8) * 1.76);
    const height = 4 + ((i * 7 + index * 3) % 5);
    const column = new THREE.Group();
    column.position.set(Math.cos(a) * 9.5, 0, Math.sin(a) * 9.5);
    group.add(column);
    mesh(column, new THREE.CylinderGeometry(0.42, 0.55, height, 8), mat(0x241e19), [0, height / 2, 0]);
    mesh(column, new THREE.BoxGeometry(1.4, 0.35, 1.4), mat(0x2b241d), [0, 0.18, 0]);
    mesh(column, new THREE.BoxGeometry(1.2, 0.3, 1.2), mat(0x2b241d), [0, height, 0], [0, 0, i % 3 === 0 ? 0.18 : 0]);
  }
  return group;
}

function fire(parent, position, scale = 1) {
  const group = new THREE.Group();
  group.position.set(...position);
  group.scale.setScalar(scale);
  parent.add(group);
  const flames = [];
  for (let i = 0; i < 14; i++) {
    const flame = mesh(group, new THREE.ConeGeometry(0.16, 0.8, 5), glow(i % 3 ? EMBER : 0xffc14a, 2.2),
      [Math.cos(i * 2.4) * 0.35 * (i / 14), 0.4, Math.sin(i * 2.4) * 0.35 * (i / 14)]);
    flames.push(flame);
  }
  const light = new THREE.PointLight(EMBER, 30, 16, 1.8);
  light.position.y = 1.2;
  group.add(light);
  spin.push((t) => {
    flames.forEach((f, i) => {
      const s = 0.65 + 0.45 * Math.abs(Math.sin(t * (3 + (i % 4)) + i));
      f.scale.set(1, s, 1);
      f.position.y = 0.4 * s;
    });
    light.intensity = 28 + Math.sin(t * 11) * 4 + Math.sin(t * 23) * 2;
  });
  return group;
}

function sword(length = 3, blade = mat(0x8c8a86, { metalness: 0.85, roughness: 0.35 })) {
  const group = new THREE.Group();
  mesh(group, new THREE.CylinderGeometry(0.02, 0.14, length, 4), blade, [0, length / 2, 0], [0, 0, 0], [1, 1, 0.3]);
  mesh(group, new THREE.BoxGeometry(0.85, 0.11, 0.16), mat(0x6a5430, { metalness: 0.7 }), [0, 0, 0]);
  mesh(group, new THREE.CylinderGeometry(0.06, 0.06, 0.55, 6), mat(0x2a1d14), [0, -0.32, 0]);
  mesh(group, new THREE.OctahedronGeometry(0.12), mat(0x6a5430, { metalness: 0.7 }), [0, -0.66, 0]);
  return group;
}

// ------------------------------------------------------------------ 0 i 6: ognisko
function bonfire(group) {
  fire(group, [0, 0.15, 0], 1.25);
  const blade = sword(2.6, mat(0x3b332d, { metalness: 0.8, emissive: 0x3a1403 }));
  blade.rotation.set(0.06, 0.4, Math.PI - 0.1);
  blade.position.set(0, 2.55, 0);
  group.add(blade);
  for (let i = 0; i < 26; i++) {
    const a = i * 2.39;
    const r = 0.45 + (i % 5) * 0.2;
    mesh(group, new THREE.DodecahedronGeometry(0.12 + (i % 3) * 0.05), mat(i % 4 ? 0x1d1916 : 0x4a3d30),
      [Math.cos(a) * r, 0.08, Math.sin(a) * r], [a, a * 2, 0]);
  }
}

// ------------------------------------------------------------------ 1: oręż
function armory(group) {
  const ring = new THREE.Group();
  ring.position.y = 3;
  group.add(ring);
  const items = [];
  const gold = mat(0xb08a4c, { metalness: 0.9, roughness: 0.3 });

  const axe = new THREE.Group();
  mesh(axe, new THREE.CylinderGeometry(0.08, 0.08, 2.6, 6), mat(0x3a2718));
  const head = new THREE.Shape();
  head.moveTo(0, -0.25); head.quadraticCurveTo(0.9, -0.85, 1.05, 0); head.quadraticCurveTo(0.9, 0.85, 0, 0.25);
  mesh(axe, new THREE.ExtrudeGeometry(head, { depth: 0.1, bevelEnabled: true, bevelSize: 0.03, bevelThickness: 0.03 }), mat(0x77756f, { metalness: 0.85 }), [0.05, 0.85, -0.05]);
  items.push(axe);

  const shield = new THREE.Group();
  mesh(shield, new THREE.CylinderGeometry(0.95, 0.95, 0.14, 6), mat(0x3b1d16), [0, 0, 0], [Math.PI / 2, 0, 0], [1, 1, 1.25]);
  mesh(shield, new THREE.TorusGeometry(0.95, 0.08, 6, 6), gold, [0, 0, 0.05], [0, 0, Math.PI / 2], [1.25, 1, 1]);
  mesh(shield, new THREE.OctahedronGeometry(0.32), gold, [0, 0, 0.16]);
  items.push(shield);

  const flask = new THREE.Group();
  const profile = [[0, -0.7], [0.45, -0.62], [0.55, -0.25], [0.4, 0.15], [0.16, 0.35], [0.16, 0.65], [0.22, 0.7]].map(([x, y]) => new THREE.Vector2(x, y));
  mesh(flask, new THREE.LatheGeometry(profile, 12), mat(0x6b5a2a, { transparent: true, opacity: 0.55, metalness: 0.4 }));
  mesh(flask, new THREE.SphereGeometry(0.36, 10, 8), glow(0xffa62b, 1.6), [0, -0.3, 0]);
  items.push(flask);

  const key = new THREE.Group();
  mesh(key, new THREE.TorusGeometry(0.38, 0.09, 8, 20), gold, [0, 0.75, 0]);
  mesh(key, new THREE.CylinderGeometry(0.08, 0.08, 1.4, 8), gold, [0, -0.3, 0]);
  mesh(key, new THREE.BoxGeometry(0.42, 0.12, 0.1), gold, [0.22, -0.9, 0]);
  mesh(key, new THREE.BoxGeometry(0.3, 0.12, 0.1), gold, [0.16, -0.65, 0]);
  items.push(key);

  const great = sword(2.4);
  great.position.y = -1;
  const holder = new THREE.Group();
  holder.add(great);
  items.push(holder);

  const soul = new THREE.Group();
  mesh(soul, new THREE.IcosahedronGeometry(0.3, 1), glow(0x8fd8ff, 2.2));
  mesh(soul, new THREE.IcosahedronGeometry(0.55, 1), /* bez flatShading: na drutach daje NaN, a poświata czerni wtedy cały ekran */
    mat(0x8fd8ff, { wireframe: true, flatShading: false, emissive: 0x2b6f8f }));
  items.push(soul);

  items.forEach((item, i) => {
    const a = (i / items.length) * Math.PI * 2;
    item.position.set(Math.cos(a) * 3.1, 0, Math.sin(a) * 3.1);
    ring.add(item);
    spin.push((t) => {
      item.rotation.y = t * 0.9 + i;
      item.position.y = Math.sin(t * 1.3 + i * 1.7) * 0.35;
    });
  });
  spin.push((t) => (ring.rotation.y = t * 0.22));
  fire(group, [0, 0.1, 0], 0.7);
}

// ------------------------------------------------------------------ 2: rogaty demon
function demon(group) {
  const body = new THREE.Group();
  group.add(body);
  const hide = mat(0x2c1a16, { roughness: 0.95 });
  const bone = mat(0x9b8b6c, { roughness: 0.6 });
  const chest = mesh(body, new THREE.IcosahedronGeometry(1.35, 1), hide, [0, 3.6, 0], [0, 0, 0], [1.15, 1, 0.85]);
  mesh(body, new THREE.IcosahedronGeometry(0.85, 1), hide, [0, 2.35, 0]);
  mesh(body, new THREE.IcosahedronGeometry(0.62, 1), hide, [0, 5.05, 0.45], [0, 0, 0], [1, 0.95, 1.1]);
  mesh(body, new THREE.ConeGeometry(0.32, 0.75, 5), hide, [0, 4.78, 1.02], [2.0, 0, 0]);
  for (const s of [-1, 1]) {
    mesh(body, new THREE.SphereGeometry(0.09, 8, 6), glow(EMBER, 6), [s * 0.23, 5.14, 1.04]);
    mesh(body, taper([[s * 0.4, 5.4, 0.3], [s * 1.25, 5.9, 0.1], [s * 1.7, 6.6, 0.45], [s * 1.35, 7.25, 1]], 0.26, 0.02), bone);
    mesh(body, taper([[s * 1.2, 4.2, 0], [s * 2.15, 3.3, 0.25], [s * 2.25, 2.1, 0.85]], 0.5, 0.24), hide);
    mesh(body, new THREE.IcosahedronGeometry(0.4, 0), hide, [s * 2.25, 1.95, 0.9]);
    for (let c = -1; c <= 1; c++) mesh(body, new THREE.ConeGeometry(0.08, 0.55, 5), bone, [s * 2.25 + c * 0.2, 1.5, 1.05], [Math.PI - 0.25, 0, 0]);
    mesh(body, taper([[s * 0.55, 2.2, 0], [s * 1.15, 1.35, 0.55], [s * 0.95, 0.65, -0.25], [s * 1.05, 0.15, 0.3]], 0.52, 0.2), hide);
    mesh(body, new THREE.IcosahedronGeometry(0.6, 0), hide, [s * 1.35, 4.35, 0]);
    mesh(body, new THREE.ConeGeometry(0.2, 0.9, 5), bone, [s * 1.6, 4.95, -0.1], [0, 0, -s * 0.5]);
  }
  mesh(body, taper([[0, 2.1, -0.5], [0.3, 1.1, -1.8], [1.7, 0.35, -1.9], [3, 0.5, -0.3]], 0.35, 0.03, 36), hide);
  const core = mesh(body, new THREE.IcosahedronGeometry(0.34, 0), glow(EMBER, 3), [0, 3.55, 1.05]);
  // Maczuga wsparta o posadzkę.
  const club = new THREE.Group();
  club.position.set(2.45, 1.9, 1);
  club.rotation.z = -0.28;
  body.add(club);
  mesh(club, new THREE.CylinderGeometry(0.16, 0.12, 4.2, 6), mat(0x241a12), [0, 0.7, 0]);
  mesh(club, new THREE.DodecahedronGeometry(0.7), mat(0x39332d), [0, 2.9, 0]);
  for (let i = 0; i < 8; i++) {
    const a = (i / 8) * Math.PI * 2;
    mesh(club, new THREE.ConeGeometry(0.13, 0.55, 5), bone, [Math.cos(a) * 0.72, 2.9, Math.sin(a) * 0.72], [Math.sin(a) * 1.57, 0, -Math.cos(a) * 1.57]);
  }
  body.scale.setScalar(1.08);
  const light = new THREE.PointLight(0xff3d12, 22, 14, 1.8);
  light.position.set(0, 3, 3);
  group.add(light);
  fire(group, [-4.2, 0.1, 1.5], 0.8);
  fire(group, [4.6, 0.1, -0.5], 0.8);
  spin.push((t) => {
    chest.scale.y = 1 + Math.sin(t * 1.6) * 0.035;
    core.scale.setScalar(1 + Math.sin(t * 3.2) * 0.12);
    body.rotation.y = Math.sin(t * 0.45) * 0.14;
  });
}

// ------------------------------------------------------------------ 3: król popiołów
function king(group) {
  const figure = new THREE.Group();
  group.add(figure);
  const steel = mat(0x2d2a28, { metalness: 0.8, roughness: 0.45 });
  const trim = mat(0x8a6c39, { metalness: 0.85, roughness: 0.35 });
  const cloth = mat(0x2a1210, { roughness: 1, metalness: 0, side: THREE.DoubleSide, flatShading: false });

  for (const s of [-1, 1]) {
    mesh(figure, new THREE.CylinderGeometry(0.3, 0.22, 2, 7), steel, [s * 0.45, 1.15, 0]);
    mesh(figure, new THREE.BoxGeometry(0.46, 0.28, 0.75), steel, [s * 0.45, 0.14, 0.15]);
    mesh(figure, new THREE.OctahedronGeometry(0.24), trim, [s * 0.45, 1.2, 0.26]);
    mesh(figure, new THREE.SphereGeometry(0.55, 8, 5, 0, Math.PI * 2, 0, Math.PI / 2), steel, [s * 1.05, 4.05, 0], [0, 0, -s * 0.5]);
    mesh(figure, new THREE.TorusGeometry(0.53, 0.05, 5, 16), trim, [s * 1.05, 4.05, 0], [Math.PI / 2, -s * 0.5, 0]);
  }
  const skirt = [[0.95, 1.55], [0.72, 2.0], [0.55, 2.55]].map(([x, y]) => new THREE.Vector2(x, y));
  mesh(figure, new THREE.LatheGeometry(skirt, 12), mat(0x241c17, { side: THREE.DoubleSide }));
  const torso = [[0.52, 2.45], [0.62, 3.0], [0.92, 3.7], [0.8, 4.15], [0.3, 4.4]].map(([x, y]) => new THREE.Vector2(x, y));
  mesh(figure, new THREE.LatheGeometry(torso, 10), steel, [0, 0, 0], [0, 0, 0], [1, 1, 0.7]);
  mesh(figure, new THREE.TorusGeometry(0.6, 0.09, 6, 20), trim, [0, 2.55, 0], [Math.PI / 2, 0, 0], [1, 0.72, 1]);
  mesh(figure, new THREE.OctahedronGeometry(0.19), glow(EMBER, 3.5), [0, 3.55, 0.64]);
  // Hełm i korona.
  mesh(figure, new THREE.SphereGeometry(0.42, 10, 8), steel, [0, 4.8, 0], [0, 0, 0], [0.95, 1.1, 1]);
  mesh(figure, new THREE.BoxGeometry(0.42, 0.06, 0.08), glow(0xffb14a, 4), [0, 4.82, 0.4]);
  mesh(figure, new THREE.TorusGeometry(0.4, 0.06, 6, 20), trim, [0, 5.05, 0], [Math.PI / 2, 0, 0]);
  for (let i = 0; i < 9; i++) {
    const a = (i / 9) * Math.PI * 2;
    mesh(figure, new THREE.ConeGeometry(0.06, i % 2 ? 0.34 : 0.62, 4), trim, [Math.sin(a) * 0.4, i % 2 ? 5.2 : 5.34, Math.cos(a) * 0.4]);
  }
  // Obie dłonie na rękojeści płonącego miecza, ostrze w dół.
  for (const s of [-1, 1]) {
    mesh(figure, taper([[s * 1.1, 3.9, 0], [s * 1.2, 3.0, 0.55], [s * 0.18, 3.1, 1.15]], 0.24, 0.15), steel);
    mesh(figure, new THREE.IcosahedronGeometry(0.2, 0), trim, [s * 0.14, 3.1, 1.17]);
  }
  const blade = sword(3, mat(0x3a1a0c, { emissive: 0xff5a14, emissiveIntensity: 1.7, metalness: 0.6 }));
  blade.rotation.z = Math.PI;
  blade.position.set(0, 3.05, 1.2);
  figure.add(blade);

  const cape = new THREE.PlaneGeometry(2.4, 4, 16, 20);
  const rest = cape.attributes.position.array.slice();
  mesh(figure, cape, cloth, [0, 2.2, -0.62]);
  const light = new THREE.PointLight(EMBER, 26, 13, 1.8);
  light.position.set(0, 1.5, 2.4);
  group.add(light);
  figure.scale.setScalar(1.12);

  spin.push((t) => {
    const pos = cape.attributes.position;
    for (let i = 0; i < pos.count; i++) {
      const x = rest[i * 3];
      const y = rest[i * 3 + 1];
      const loose = (2 - y) / 4; // 0 przy ramionach, 1 na dole
      pos.setX(i, x * (0.75 + loose * 0.55));
      pos.setZ(i, -loose * 0.9 + Math.sin(t * 1.8 + x * 2.4 + y * 1.5) * 0.22 * loose);
    }
    pos.needsUpdate = true;
    cape.computeVertexNormals();
    figure.position.y = Math.sin(t * 1.1) * 0.03;
  });
}

// ------------------------------------------------------------------ 4: mgła
const fogTime = { value: 0 };
function fogGate(group) {
  const stone = mat(0x2a241e);
  for (const s of [-1, 1]) {
    mesh(group, new THREE.BoxGeometry(1, 6, 1.2), stone, [s * 2.9, 3, 0]);
    mesh(group, new THREE.BoxGeometry(1.35, 0.5, 1.5), stone, [s * 2.9, 0.25, 0]);
  }
  mesh(group, new THREE.TorusGeometry(2.9, 0.55, 6, 24, Math.PI), stone, [0, 6, 0]);
  const shape = new THREE.Shape();
  shape.moveTo(-2.45, 0); shape.lineTo(2.45, 0); shape.lineTo(2.45, 6);
  shape.absarc(0, 6, 2.45, 0, Math.PI, false); shape.lineTo(-2.45, 0);
  const material = new THREE.ShaderMaterial({
    transparent: true,
    depthWrite: false,
    side: THREE.DoubleSide,
    uniforms: { time: fogTime },
    vertexShader: `varying vec2 p; void main() { p = position.xy; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
    fragmentShader: `
      uniform float time; varying vec2 p;
      float hash(vec2 v) { return fract(sin(dot(v, vec2(127.1, 311.7))) * 43758.5453); }
      float noise(vec2 v) {
        vec2 i = floor(v), f = fract(v); f = f * f * (3.0 - 2.0 * f);
        return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
      }
      float fbm(vec2 v) { float s = 0.0, a = 0.5; for (int i = 0; i < 5; i++) { s += a * noise(v); v *= 2.03; a *= 0.5; } return s; }
      void main() {
        vec2 q = p * 0.75;
        float warp = fbm(q + vec2(time * 0.12, -time * 0.2));
        float n = fbm(q * 1.4 + warp * 2.2 + vec2(0.0, -time * 0.35));
        float edge = smoothstep(2.45, 1.7, abs(p.x));
        vec3 colour = mix(vec3(0.34, 0.38, 0.44), vec3(0.95, 0.96, 1.0), smoothstep(0.35, 0.8, n));
        gl_FragColor = vec4(colour * 0.8, smoothstep(0.18, 0.7, n) * edge * 0.92);
      }`,
  });
  mesh(group, new THREE.ShapeGeometry(shape, 32), material);
  const light = new THREE.PointLight(0xbcd0ff, 24, 15, 1.8);
  light.position.set(0, 3, 2);
  group.add(light);
  fire(group, [-4.4, 0.1, 1], 0.6);
}

// ------------------------------------------------------------------ 5: brama z kośćmi
function dice(group) {
  const cubes = [];
  for (let i = 0; i < 7; i++) {
    const die = mesh(group, new THREE.BoxGeometry(0.9, 0.9, 0.9), mat(0x3a3027, { metalness: 0.5 }),
      [(i - 3) * 1.9, 2.5 + (i % 3), -2 - (i % 2) * 2]);
    const edges = new THREE.LineSegments(new THREE.EdgesGeometry(die.geometry), new THREE.LineBasicMaterial({ color: 0xc9aa71 }));
    die.add(edges);
    mesh(die, new THREE.SphereGeometry(0.1, 8, 6), glow(EMBER, 3), [0, 0, 0.47]);
    cubes.push(die);
  }
  spin.push((t) => cubes.forEach((c, i) => {
    c.rotation.set(t * 0.4 + i, t * 0.55 + i * 2, 0);
    c.position.y = 2.6 + (i % 3) + Math.sin(t + i) * 0.4;
  }));
}

[bonfire, armory, demon, king, fogGate, dice, bonfire].forEach((build, i) => build(station(i)));

// ------------------------------------------------------------------ żar w powietrzu
const COUNT = small() ? 700 : 1800;
const points = new Float32Array(COUNT * 3);
const speed = new Float32Array(COUNT);
for (let i = 0; i < COUNT; i++) {
  points[i * 3] = (Math.random() - 0.5) * 24;
  points[i * 3 + 1] = Math.random() * 11;
  points[i * 3 + 2] = 14 - Math.random() * (GAP * 7);
  speed[i] = 0.25 + Math.random() * 0.8;
}
const embers = new THREE.BufferGeometry();
embers.setAttribute("position", new THREE.BufferAttribute(points, 3));
const dot = document.createElement("canvas");
dot.width = dot.height = 32;
const ctx = dot.getContext("2d");
const gradient = ctx.createRadialGradient(16, 16, 0, 16, 16, 16);
gradient.addColorStop(0, "rgba(255,230,180,1)");
gradient.addColorStop(1, "rgba(255,110,20,0)");
ctx.fillStyle = gradient;
ctx.fillRect(0, 0, 32, 32);
scene.add(new THREE.Points(embers, new THREE.PointsMaterial({
  map: new THREE.CanvasTexture(dot), size: 0.11, transparent: true, depthWrite: false, blending: THREE.AdditiveBlending,
})));

// ------------------------------------------------------------------ kamera
const sections = [...document.querySelectorAll("section[data-station]")];
// [przesunięcie w bok, wysokość, odległość, na co patrzeć (wysokość), strona panelu]
const views = [
  [0, 5.2, 12.5, 4.3, 0], // ognisko nisko, pod tekstem
  [1.5, 4.4, 10.5, 2.6, -1], // panel po lewej, więc scena po prawej
  [-2, 3.4, 12.5, 3.6, 1],
  [2, 3.2, 11.5, 3.1, -1],
  [-1.5, 3.4, 12.5, 3.6, 1],
  [0, 4, 13, 3, 0],
  [0, 4.6, 12, 1.8, 0],
];

/** Płynna pozycja między stacjami na podstawie środków sekcji. */
function journey() {
  const middle = scrollY + innerHeight / 2;
  const centres = sections.map((s) => s.offsetTop + s.offsetHeight / 2);
  if (middle <= centres[0]) return 0;
  for (let i = 0; i < centres.length - 1; i++) {
    if (middle < centres[i + 1]) {
      const t = (middle - centres[i]) / (centres[i + 1] - centres[i]);
      // Chwila postoju przy stacji, potem przejście.
      return i + THREE.MathUtils.smoothstep(t, 0.18, 0.82);
    }
  }
  return centres.length - 1;
}

const pointer = new THREE.Vector2();
addEventListener("pointermove", (e) => pointer.set(e.clientX / innerWidth - 0.5, e.clientY / innerHeight - 0.5), { passive: true });

function resize() {
  const width = canvas.clientWidth;
  const height = canvas.clientHeight;
  const ratio = Math.min(devicePixelRatio, small() ? 1.25 : 1.75);
  renderer.setPixelRatio(ratio);
  renderer.setSize(width, height, false);
  composer.setPixelRatio(ratio);
  composer.setSize(width, height);
  camera.aspect = width / height;
  camera.updateProjectionMatrix();
}
addEventListener("resize", resize);
resize();

const target = new THREE.Vector3();
let at = journey();
const clock = new THREE.Clock();
let time = 0;

function frame() {
  const delta = Math.min(clock.getDelta(), 0.05);
  time += calm ? 0 : delta;
  at += (journey() - at) * (calm ? 1 : 1 - Math.exp(-delta * 5));
  const i = Math.min(Math.floor(at), views.length - 2);
  const t = at - i;
  const mix = (k) => THREE.MathUtils.lerp(views[i][k], views[i + 1][k], t);
  const narrow = camera.aspect < 1;
  // Na szerokim ekranie scena odsuwa się od panelu, na wąskim idzie w górę.
  const side = narrow ? 0 : mix(4) * 3.2;
  const z = -at * GAP;
  const back = mix(2) * (narrow ? 1.55 : 1);
  camera.position.set(mix(0) + side + pointer.x * 1.2, mix(1) - pointer.y * 0.7 + Math.sin(t * Math.PI) * 1.2, z + back);
  target.set(side, mix(3) - (narrow ? 1.6 : 0), z);
  camera.lookAt(target);

  rimLight.position.set(3, 7, z - 5);
  warmLight.position.set(-6, 4, z + 4);
  fogTime.value = time;
  spin.forEach((step) => step(time));
  if (!calm) {
    for (let k = 0; k < COUNT; k++) {
      points[k * 3 + 1] += speed[k] * delta;
      points[k * 3] += Math.sin(time + k) * delta * 0.12;
      if (points[k * 3 + 1] > 11) points[k * 3 + 1] = 0;
    }
    embers.attributes.position.needsUpdate = true;
  }
  composer.render();
}
renderer.setAnimationLoop(frame);
document.addEventListener("visibilitychange", () => renderer.setAnimationLoop(document.hidden ? null : frame));
