// Desenha o visual Ilha do Mundo (`src/skins/island/`): todos os SVG da pasta saem daqui. O `skin.json` é escrito à mão, e daqui se
// leem as medidas e os lugares onde alguém pisa, que ficam livres de enfeite.
//
//   node scripts/ilha.mjs           grava os SVG
//   node scripts/ilha.mjs --check   só diz o que está diferente
//
// O teste `ilha.test.mjs` falha se um SVG da pasta não for o que este arquivo desenha.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

export const DIR = resolve(import.meta.dirname, "../src/skins/island");
export const spec = JSON.parse(readFileSync(join(DIR, "skin.json"), "utf8"));

const n = (value) => String(Math.round(value * 10) / 10 || 0);
const svg = (width, height, body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}">${body}</svg>\n`;
const at = (x, y, scale, body) => `<g transform="translate(${n(x)} ${n(y)})${scale === 1 ? "" : ` scale(${scale})`}">${body}</g>`;

/** Sorteio que dá sempre o mesmo resultado: o desenho não pode mudar a cada vez que se roda. */
function dice(seed) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), state | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  return { next, between: (a, b) => a + next() * (b - a), pick: (list) => list[Math.floor(next() * list.length)] };
}

/** Uma curva fechada e macia que passa perto dos pontos. */
function smooth(points) {
  const middle = points.map(([x, y], i) => {
    const [nx, ny] = points[(i + 1) % points.length];
    return [(x + nx) / 2, (y + ny) / 2];
  });
  const last = middle.at(-1);
  return `M${n(last[0])} ${n(last[1])}${points.map(([x, y], i) => `Q${n(x)} ${n(y)} ${n(middle[i][0])} ${n(middle[i][1])}`).join("")}Z`;
}

// ---- As ilhas

/** De que cada terra é feita, da rocha ao que cresce em cima. `""` é a terra comum. */
const LANDS = {
  "": { rock: "#b98d58", dark: "#96703f", edge: "#f0d9a3", low: "#74b05c", ground: "#86c06a", light: "#9bd07c" },
  pines: { rock: "#86603f", dark: "#684830", edge: "#bb9060", low: "#347a42", ground: "#3f8a4c", light: "#4f9b58" },
  desert: { rock: "#b5603a", dark: "#8f4527", edge: "#dcab69", low: "#dfb873", ground: "#ecc987", light: "#f5d99f" },
  snow: { rock: "#74879b", dark: "#586a7e", edge: "#bccddc", low: "#d3dfea", ground: "#e6eef5", light: "#f8fcff" },
};

/** O meio e o raio do chão de cada terreno. A altura da rocha é a mesma em todos. */
const GROUNDS = {
  "home.svg": { cx: 210, cy: 206, rx: 186, ry: 66, phase: 0.6 },
  "terrain-small.svg": { cx: 165, cy: 128, rx: 142, ry: 56, phase: 2.4 },
  "terrain-large.svg": { cx: 250, cy: 150, rx: 226, ry: 88, phase: 4.1 },
  "terrain-huge.svg": { cx: 350, cy: 208, rx: 318, ry: 122, phase: 5.2 },
};
const ROCK = 22;
const POINTS = 44;

/** Quanto a costa entra e sai em cada direção: baías e pontas, no lugar de um oval. */
const coast = (phase, angle) => 0.955 + 0.028 * Math.sin(3 * angle + phase) + 0.017 * Math.sin(5 * angle + 2.1 * phase);

/** O contorno do chão, `grow` pontos para fora e `down` para baixo. Na vertical tudo encolhe, como o próprio chão. */
function outline({ cx, cy, rx, ry, phase }, grow = 0, down = 0) {
  return Array.from({ length: POINTS }, (_, i) => {
    const angle = (i / POINTS) * 2 * Math.PI;
    const reach = coast(phase, angle);
    return [cx + Math.cos(angle) * (rx * reach + grow), cy + down + Math.sin(angle) * (ry * reach + grow * 0.55)];
  });
}

/** Se um ponto está no chão, a `margin` da beira. */
export function onGround(name, [x, y], margin = 0) {
  const { cx, cy, rx, ry, phase } = GROUNDS[name];
  const [u, v] = [(x - cx) / rx, (y - cy) / ry];
  return Math.hypot(u, v) <= coast(phase, Math.atan2(v, u)) - margin / rx;
}

/** A frente da rocha entre duas alturas, da ponta esquerda à direita, pela beira de baixo do chão. */
function cliff(ground, from, to, color) {
  // A metade da frente: do lado direito (ângulo 0) ao esquerdo (π).
  const front = (down) => outline(ground, 0, down).slice(0, POINTS / 2 + 1);
  const line = (points) => points.map(([x, y]) => `${n(x)} ${n(y)}`).join("L");
  return `<path d="M${line(front(from))}L${line(front(to).reverse())}Z" fill="${color}" stroke="${color}" stroke-linejoin="round"/>`;
}

/** Fendas na rocha, para a frente não ser uma faixa lisa. */
function cracks(ground, color, roll) {
  const front = outline(ground).slice(2, POINTS / 2 - 1);
  const lines = front.filter((_, i) => i % 2 === 0).map(([x, y]) => {
    const top = roll.between(5, 11);
    return `M${n(x + roll.between(-3, 3))} ${n(y + top)}l${n(roll.between(-2, 2))} ${n(roll.between(4, 9))}`;
  });
  return `<path d="${lines.join("")}" stroke="${color}" stroke-width="2.5" stroke-linecap="round" fill="none"/>`;
}

function shore(ground) {
  const ring = (grow) => smooth(outline(ground, grow, ROCK - 1));
  return `<path d="${ring(16)}" fill="#bff0e8" opacity=".3"/><path d="${ring(10)}" fill="#c9f3ea" opacity=".45"/>`
    + `<path d="${ring(7)}" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-dasharray="46 16 24 12 70 20" opacity=".85"/>`
    + `<path d="${ring(2)}" fill="#0f4a5c" opacity=".28"/>`;
}

const shadow = (rx, ry, x = 6) => `<ellipse cx="${x}" cy="1" rx="${rx}" ry="${ry}" fill="#12303a" opacity=".2"/>`;

/** O que se espalha pelo chão. Pequeno e baixo: quem importa ali é o mascote. */
const LITTER = {
  "": (roll) => roll.next() > 0.45
    ? '<path d="M-6 0l-2-7M0 0v-9M6 0l2-7" stroke="#5a9a48" stroke-width="2.6" stroke-linecap="round"/>'
    : `<path d="M0 0v-7" stroke="#5a9a48" stroke-width="2.2" stroke-linecap="round"/><circle cy="-9" r="3.4" fill="${roll.pick(["#fff", "#f7c948", "#f28fb0"])}"/><circle cy="-9" r="1.2" fill="#e8963a"/>`,
  pines: (roll) => roll.next() > 0.4
    ? '<path d="M-6 0l-2-7M0 0v-9M6 0l2-7" stroke="#2b6b3a" stroke-width="2.6" stroke-linecap="round"/>'
    : '<path d="M0 0v-7" stroke="#fff4e0" stroke-width="4"/><path d="M-7-6a7 7 0 0 1 14 0Z" fill="#d9544a"/><circle cx="-2" cy="-9" r="1.2" fill="#fff"/>',
  desert: (roll) => roll.next() > 0.5
    ? '<ellipse rx="8" ry="4.6" fill="#a9713f"/><ellipse cx="-1" cy="-1.5" rx="6" ry="3" fill="#c98f58"/>'
    : '<path d="M-14 0q7-5 14 0t14 0" stroke="#d9b06c" stroke-width="2.6" fill="none" stroke-linecap="round"/>',
  snow: (roll) => roll.next() > 0.5
    ? '<ellipse rx="15" ry="5.5" fill="#d3dfea"/><ellipse cy="-1.5" rx="14" ry="5" fill="#fff"/>'
    : '<path d="M-12 0q6-4 12 0t12 0" stroke="#c6d5e2" stroke-width="2.4" fill="none" stroke-linecap="round"/>',
};

const tree = `${shadow(22, 6)}<path d="M0 0v-26" stroke="#8a6242" stroke-width="8" stroke-linecap="round"/><path d="M2.5-1V-24" stroke="#6f4c32" stroke-width="3" stroke-linecap="round"/>`
  + '<circle cx="-13" cy="-36" r="16" fill="#458c4c"/><circle cx="13" cy="-36" r="16" fill="#3f8246"/><circle cy="-51" r="19" fill="#5aa65a"/><circle cx="-6" cy="-56" r="9" fill="#7cc274"/>';
const palm = `${shadow(20, 6, 12)}<path d="M0 0Q-2-30 10-58" stroke="#8a6242" stroke-width="8" fill="none" stroke-linecap="round"/>`
  + '<path d="M10-58Q-2-84-24-84M10-58Q24-86 42-82M10-58Q8-40-8-34" stroke="#4f9a55" stroke-width="10" fill="none" stroke-linecap="round"/>'
  + '<path d="M10-58Q-14-76-28-54M10-58Q34-78 48-54" stroke="#6bb366" stroke-width="10" fill="none" stroke-linecap="round"/><circle cx="7" cy="-54" r="4.5" fill="#6f4c32"/><circle cx="14" cy="-53" r="4.5" fill="#7d5839"/>';
function pine(snowy) {
  const layers = [[-10, 24], [-28, 19], [-46, 14]].map(([y, r]) =>
    `<path d="M${-r} ${y}L0 ${y - 32}L${r} ${y}Z" fill="#3b8c55" stroke="#3b8c55" stroke-width="4" stroke-linejoin="round"/><path d="M4 ${y}L0 ${y - 32}L${r} ${y}Z" fill="#2c7244" stroke="#2c7244" stroke-width="4" stroke-linejoin="round"/>`
    + (snowy ? `<path d="M${n(-r / 2)} ${y - 16}L0 ${y - 32}L${n(r / 2)} ${y - 16}Q0 ${y - 9} ${n(-r / 2)} ${y - 16}Z" fill="#fff" stroke="#fff" stroke-width="3" stroke-linejoin="round"/>` : ""));
  return `${shadow(22, 6)}<path d="M0 0v-14" stroke="#7a5236" stroke-width="8" stroke-linecap="round"/>${layers.join("")}`;
}
const cactus = `${shadow(20, 6)}<path d="M0 0V-58M0-24H-19V-42M0-32H20V-50" fill="none" stroke="#3f8650" stroke-width="13" stroke-linecap="round" stroke-linejoin="round"/>`
  + '<path d="M-2-4V-56M-19-26V-42M18-34V-50" stroke="#6fb878" stroke-width="4" stroke-linecap="round"/><circle cy="-67" r="6" fill="#f0739a"/><circle cx="-1.5" cy="-68.5" r="2" fill="#ffc2d4"/>';
const PLANT = { "": tree, pines: pine(false), desert: cactus, snow: pine(true) };

/** Onde crescem as plantas de cada terreno, na beira de trás: `[x, y, tamanho]`. */
export const PLANTS = {
  "home.svg": [[62, 200, 0.8]],
  "terrain-small.svg": [[62, 124, 0.75]],
  "terrain-large.svg": [[78, 138, 0.95], [428, 130, 0.85]],
  "terrain-huge.svg": [[108, 154, 0.95], [300, 112, 0.8], [556, 136, 0.9]],
};
/** Quantos enfeites cabem em cada um sem virar bagunça. */
const LITTERS = { "home.svg": 7, "terrain-small.svg": 5, "terrain-large.svg": 9, "terrain-huge.svg": 16 };

function island(name, land, { size: [width, height], spots = [], places }) {
  const ground = GROUNDS[name];
  const { rock, dark, edge, low, ground: main, light } = LANDS[land];
  const roll = dice([...name + land].reduce((sum, letter) => sum * 31 + letter.charCodeAt(0), 7));
  const plants = PLANTS[name];
  // Quem pisa e o que o app põe em cima ficam livres.
  const busy = [...spots, ...Object.values(places), ...plants];
  const litter = [];
  for (let tries = 0; litter.length < LITTERS[name] && tries < 400; tries++) {
    const spot = [roll.between(0, width), roll.between(0, height)];
    if (!onGround(name, spot, 34)) continue;
    if (busy.some(([x, y]) => Math.hypot(x - spot[0], (y - spot[1]) * 1.7) < 34) || litter.some(([x, y]) => Math.hypot(x - spot[0], (y - spot[1]) * 1.7) < 40)) continue;
    litter.push(spot);
  }
  const inner = { ...ground, cx: ground.cx - 8, cy: ground.cy - 5, phase: ground.phase + 1.3 };
  return svg(width, height, shore(ground)
    + cliff(ground, 0, ROCK, dark) + cliff(ground, 0, ROCK * 0.6, rock) + cracks(ground, dark, roll)
    + `<path d="${smooth(outline(ground))}" fill="${edge}"/>`
    // A sombra da borda no chão, e uma parte mais clara, para onde o sol bate.
    + `<path d="${smooth(outline(ground, -15, -2))}" fill="${low}"/><path d="${smooth(outline(ground, -18, -4.5))}" fill="${main}"/><path d="${smooth(outline(inner, -46))}" fill="${light}"/>`
    + [...litter.map(([x, y]) => [y, at(x, y, 1, LITTER[land](roll))]), ...plants.map(([x, y, scale]) => [y, at(x, y, scale, PLANT[land])])].sort((a, b) => a[0] - b[0]).map(([, body]) => body).join(""));
}

// ---- O mar

/** O ladrilho emenda nas bordas: o que passa de um lado volta do outro. */
function sea([width, height], { deep, light, dark, crest }) {
  const roll = dice(41);
  const wrapped = (x, y, reach, body) => [-width, 0, width].flatMap((dx) => [-height, 0, height].map((dy) => [x + dx, y + dy]))
    .filter(([px, py]) => px > -reach && px < width + reach && py > -reach && py < height + reach).map(([px, py]) => body(px, py)).join("");
  const patches = Array.from({ length: 9 }, (_, i) => {
    const rx = roll.between(130, 240);
    const ry = rx * roll.between(0.17, 0.26);
    const phase = roll.between(0, 6);
    return wrapped(roll.between(0, width), ((i + 0.5) * height) / 9 + roll.between(-20, 20), rx * 1.3, (x, y) =>
      `<path d="${smooth(Array.from({ length: 20 }, (_, k) => {
        const angle = (k / 20) * 2 * Math.PI;
        const wave = 1 + 0.09 * Math.sin(3 * angle + phase) + 0.05 * Math.sin(7 * angle + 2 * phase);
        return [x + Math.cos(angle) * rx * wave, y + Math.sin(angle) * ry * wave];
      }))}" fill="${i % 2 ? light : dark}"/>`);
  });
  const crests = [];
  for (let row = 0; row < 7; row++) {
    for (let column = 0; column < 8; column++) {
      if (roll.next() > 0.45) continue;
      const wide = roll.pick([11, 14, 17]);
      const arc = `q${n(wide / 2)} -6 ${wide} 0`;
      const twice = roll.next() > 0.5;
      crests.push(wrapped((column * width) / 8 + roll.between(16, 70), (row * height) / 7 + roll.between(14, 74), 50, (x, y) => `M${n(x)} ${n(y)}${arc}${twice ? arc : ""}`));
    }
  }
  return svg(width, height, `<path d="M0 0H${width}V${height}H0Z" fill="${deep}"/>${patches.join("")}<path d="${crests.join("")}" fill="none" stroke="${crest}" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" opacity=".8"/>`);
}

// ---- As peças

/** Quadros lado a lado: o app anda por eles. */
const strip = ([width, height], frames) => svg(width * frames.length, height, frames.map((body, i) => at(i * width, 0, 1, body)).join(""));
/** O que tem luz própria: o resto escurece e a luz fica por cima. */
const lit = (body, light) => `<g style="filter:brightness(.72) saturate(.9)">${body}</g>${light}`;

const windows = (color) => `<g fill="${color}"><rect x="27" y="63" width="15" height="15" rx="3"/><rect x="75" y="63" width="15" height="15" rx="3"/></g>`;
const house = (glass) => '<ellipse cx="64" cy="109" rx="50" ry="8" fill="#12303a" opacity=".2"/><rect x="20" y="46" width="76" height="62" rx="4" fill="#fbf0d6"/><path d="M70 46h22a4 4 0 0 1 4 4v54a4 4 0 0 1-4 4H70Z" fill="#ecdcb8"/><path d="M20 102h76v2a4 4 0 0 1-4 4H24a4 4 0 0 1-4-4Z" fill="#b9a27c"/>'
  + '<path d="M80 8h12v28l-12-10Z" fill="#ecdcb8"/><path d="M78 6h16v5H78Z" fill="#b9a27c"/>'
  + '<path d="M8 50L58 6l50 44Z" fill="#d9694a" stroke="#d9694a" stroke-width="6" stroke-linejoin="round"/><path d="M58 6l50 44H70Z" fill="#c2563a" stroke="#c2563a" stroke-width="6" stroke-linejoin="round"/><path d="M34 34l8 0M26 42l10 0M48 26l8 0M50 40l9 0" stroke="#e98a6c" stroke-width="3" stroke-linecap="round"/>'
  + `<rect x="48" y="74" width="20" height="34" rx="4" fill="#8a6242"/><path d="M60 74h4a4 4 0 0 1 4 4v30h-8Z" fill="#734f34"/><circle cx="63" cy="92" r="1.8" fill="#f0d9a3"/>${windows(glass)}`
  + '<path d="M34.5 63v15M27 70.5h15M82.5 63v15M75 70.5h15" stroke="#fbf0d6" stroke-width="2"/>';

const LAMP = '<rect x="22" y="22" width="20" height="20" rx="3" fill="#ffe27a"/>';
const tower = '<ellipse cx="37" cy="165" rx="25" ry="6" fill="#12303a" opacity=".2"/><path d="M14 164l8-116h20l8 116Z" fill="#f5efe2"/><path d="M19.5 84h25l2 28h-29ZM15.6 140h32.8l1.6 24h-36Z" fill="#d5563f"/><path d="M36 48h6l8 116H38Z" fill="#12303a" opacity=".12"/>'
  + '<path d="M28 164v-14a4 4 0 0 1 8 0v14Z" fill="#7a3a2c"/><path d="M29 64h6v9h-6ZM29 122h6v9h-6Z" fill="#5f6a83"/><rect x="15" y="42" width="34" height="7" rx="2" fill="#5f6a83"/><path d="M18 42V34M46 42V34M15 35h34" stroke="#5f6a83" stroke-width="2"/><path d="M18 23Q32 4 46 23Z" fill="#d5563f"/><circle cx="32" cy="10" r="3" fill="#b4432e"/>';

const mill = (turn) => '<ellipse cx="51" cy="111" rx="23" ry="6" fill="#12303a" opacity=".2"/><path d="M30 110l7-60h18l7 60Z" fill="#fbf0d6"/><path d="M48 50h7l7 60H51Z" fill="#ecdcb8"/><path d="M42 110V97a4 4 0 0 1 8 0v13Z" fill="#8a6242"/><path d="M34 52q12-16 24 0Z" fill="#d9694a"/>'
  + [0, 90, 180, 270].map((side) => `<path transform="rotate(${turn + side} 46 50)" d="M46 50l-5-40h10Z" fill="#fff" stroke="#8a6242"/>`).join("") + '<circle cx="46" cy="50" r="4" fill="#8a6242"/>';

const cloud = (step) => '<g fill="#93a2b4"><ellipse cx="75" cy="53" rx="70" ry="15"/><circle cx="117" cy="44" r="17"/></g><g fill="#a9b6c6"><ellipse cx="73" cy="48" rx="70" ry="15"/><circle cx="47" cy="38" r="22"/><circle cx="85" cy="30" r="28"/><circle cx="115" cy="41" r="16"/></g><g fill="#c2ccd8"><circle cx="78" cy="22" r="14"/><circle cx="42" cy="32" r="10"/></g>'
  + `<path d="${Array.from({ length: 5 }, (_, i) => `M${22 + i * 24 - ((step + i) % 3) * 3} ${72 + ((step + i) % 3) * 10}l-5 14`).join("")}" stroke="#3f8fd6" stroke-width="3.5" stroke-linecap="round"/>`;

const flag = (cloth, fold) => `<ellipse cx="14" cy="88" rx="12" ry="3.5" fill="#12303a" opacity=".2"/><path d="M8 88V6" stroke="#8a6242" stroke-width="5" stroke-linecap="round"/><path d="${cloth}" fill="#2fae6c"/><path d="${fold}" fill="#259459"/><circle cx="8" cy="5" r="3.5" fill="#f0d9a3"/>`;
const box = (x, y) => `<rect x="${x}" y="${y}" width="26" height="25" rx="3" fill="#c98d4f" stroke="#8a5c2e"/><path d="M${x + 1} ${y + 20}h24v2a3 3 0 0 1-3 3H${x + 4}a3 3 0 0 1-3-3Z" fill="#a9713a"/><path d="M${x + 13} ${y}v25M${x + 1} ${y + 8}h24" stroke="#8a5c2e" stroke-width="2.4"/>`;
const mail = '<rect x="5" y="8" width="34" height="24" rx="4" fill="#fffaf0" stroke="#8b8a80"/><path d="M6 30l13-11M38 30L25 19" stroke="#c9c5b6" stroke-width="1.6"/><path d="M6 11l16 13 16-13" fill="none" stroke="#8b8a80" stroke-width="2"/><circle cx="22" cy="22" r="3.4" fill="#d9544a"/>';

const PIECES = {
  "house.svg": () => svg(116, 118, house("#7fb8d6")),
  "house-night.svg": () => svg(116, 118, lit(house("#5b4a35"), windows("#ffd977"))),
  "tower.svg": () => svg(64, 172, tower + LAMP),
  "tower-night.svg": () => svg(64, 172, lit(tower, LAMP)),
  "mill.svg": () => strip([92, 118], [0, 22.5, 45, 67.5].map(mill)),
  "cloud.svg": () => strip([150, 112], [0, 1, 2].map(cloud)),
  "flag.svg": () => strip([60, 92], [flag("M10 8l42 11-42 14Z", "M10 24l28-1-28 10Z"), flag("M10 8q20-2 36 13-18 0-36 12Z", "M10 25q12-5 26-4-14 1-26 12Z")]),
  "crates.svg": () => svg(60, 58, `<ellipse cx="33" cy="54" rx="27" ry="4" fill="#12303a" opacity=".2"/>${box(2, 31)}${box(30, 31)}${box(16, 5)}`),
  "tent.svg": () => svg(90, 78, '<ellipse cx="48" cy="73" rx="41" ry="5" fill="#12303a" opacity=".2"/><path d="M45 6V2" stroke="#8a6242" stroke-width="3" stroke-linecap="round"/><path d="M4 74L45 6l41 68Z" fill="#d9694a"/><path d="M45 6l41 68H62Z" fill="#c2563a"/><path d="M31 74l14-44 14 44Z" fill="#7a4a34"/><path d="M31 74l14-44-4 44Z" fill="#f0a98f"/>'),
  "boat.svg": () => svg(104, 46, '<path d="M14 40q38 9 76 0" stroke="#fff" stroke-width="2.4" fill="none" stroke-linecap="round" stroke-dasharray="14 7" opacity=".8"/><path d="M4 12h96q-5 30-24 32H28Q9 42 4 12Z" fill="#8a6242"/><path d="M10 28q42 7 84 0-6 14-18 16H28Q16 42 10 28Z" fill="#734f34"/><path d="M4 12h96" stroke="#f0d9a3" stroke-width="6" stroke-linecap="round"/>'),
  "mail.svg": () => strip([44, 44], [mail, at(0, 5, 1, mail)]),
};

/** Todos os arquivos do pacote: nome → conteúdo. */
export function draw() {
  const files = new Map(Object.entries(PIECES).map(([name, make]) => [name, make()]));
  files.set("home.svg", island("home.svg", "", spec.home));
  for (const terrain of spec.terrains) {
    files.set(terrain.art, island(terrain.art, "", terrain));
    for (const [land, { art }] of Object.entries(terrain.lands)) files.set(art, island(terrain.art, land, terrain));
  }
  files.set("water.svg", sea(spec.water.size, { deep: spec.sea[0], light: "#66b8c8", dark: "#5aafc0", crest: "#b5e4e2" }));
  files.set("water-night.svg", sea(spec.water.size, { deep: spec.sea[1], light: "#19384d", dark: "#152f42", crest: "#3f6a80" }));
  return files;
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const check = process.argv.includes("--check");
  const changed = [...draw()].filter(([name, body]) => !existsSync(join(DIR, name)) || readFileSync(join(DIR, name), "utf8") !== body);
  if (!check) for (const [name, body] of changed) writeFileSync(join(DIR, name), body);
  console.log(changed.length ? `${changed.length} ${check ? "diferentes" : "gravados"}: ${changed.map(([name]) => name).join(", ")}` : "tudo em dia");
  if (check && changed.length) process.exitCode = 1;
}
