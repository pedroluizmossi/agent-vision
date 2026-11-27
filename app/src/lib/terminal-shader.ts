// Shaders de pós-processamento do terminal. O xterm (addon WebGL) não aceita shader próprio, então uma
// segunda tela WebGL2 fica por cima da dele: a cada quadro que o xterm desenha (`onRender`, ainda no
// mesmo quadro, antes de o navegador descartar o buffer), a imagem dele vira textura e passa pelos
// efeitos em cadeia: cada um desenha num framebuffer que é o `iChannel0` do seguinte, e o último desenha
// na tela. A tela de cima não recebe ponteiro: clique, seleção e rolagem continuam no xterm.
//
// Formato do Shadertoy, o mesmo dos shaders do Ghostty: `void mainImage(out vec4 fragColor, in vec2
// fragCoord)`, com a imagem de entrada em `iChannel0` e `iResolution`, `iTime`, `iTimeDelta`, `iFrame`,
// `iMouse`, `iDate` e `iChannelResolution`. Extras do agent-vision: `avRadius` é o raio dos cantos do
// tema, em pixels, para um efeito que mude a forma da tela (como o CRT) arredondar igual ao resto do app;
// `avStatus` e `avStatusColor` são o estado do terminal (0 nada, 1 trabalhando, 2 esperando você,
// 3 terminou, 4 falhou) e a cor do tema para ele (ver `TerminalStatus`). Só o renderizador WebGL tem
// canvas; sem ele não há efeito.

/** Efeitos que dá para ligar; `custom` usa o código das configurações. */
export const TERMINAL_EFFECTS = ["phosphor", "glow", "rain", "status", "custom", "crt"] as const;
export type TerminalEffect = (typeof TERMINAL_EFFECTS)[number];

/** Limite do código colado nas configurações. */
export const MAX_SHADER_LENGTH = 20_000;

/** Lista de efeitos válida, na ordem salva, sem repetidos. */
export function readEffects(value: unknown): TerminalEffect[] {
  if (!Array.isArray(value)) return [];
  const out: TerminalEffect[] = [];
  for (const item of value) {
    if ((TERMINAL_EFFECTS as readonly unknown[]).includes(item) && !out.includes(item as TerminalEffect)) {
      out.push(item as TerminalEffect);
    }
  }
  return out;
}

// Cor de fundo da imagem de entrada: mediana de sete pontos da coluna da direita, que quase nunca tem
// texto (a mediana ignora uma barra de status ou uma linha que chegue até a borda). Vale também depois
// de outro efeito, que pode ter mudado o fundo.
const BACKGROUND = `
float avLuma(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }

vec3 avBackground() {
  vec3 s[7];
  for (int i = 0; i < 7; i++) s[i] = texture(iChannel0, vec2(0.999, (float(i) + 0.5) / 7.0)).rgb;
  for (int i = 0; i < 7; i++) {
    for (int j = 0; j < 6 - i; j++) {
      if (avLuma(s[j]) > avLuma(s[j + 1])) { vec3 t = s[j]; s[j] = s[j + 1]; s[j + 1] = t; }
    }
  }
  return s[3];
}
`;

// Distância até a borda de um retângulo arredondado do tamanho da tela (negativa dentro).
const ROUNDED_BOX = `
float avBoxDistance(vec2 p, float radius) {
  vec2 halfSize = iResolution.xy * 0.5;
  vec2 q = abs(p - halfSize) - (halfSize - vec2(radius));
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}
`;

export const SHADER_PRESETS: Record<Exclude<TerminalEffect, "custom">, string> = {
  status: `// Estado: luz na borda na cor do estado do terminal. Pulsa enquanto o agent trabalha, fica parada
// quando é a sua vez ou quando o processo termina, e some quando não há nada a dizer.
${ROUNDED_BOX}
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
  vec4 base = texture(iChannel0, fragCoord / iResolution.xy);
  if (avStatus == 0) {
    fragColor = base;
    return;
  }
  float inside = max(-avBoxDistance(fragCoord, avRadius), 0.0);
  float width = max(6.0, 0.018 * min(iResolution.x, iResolution.y));
  float pulse = avStatus == 1 ? 0.55 + 0.45 * sin(iTime * 3.0) : 1.0;
  float glow = exp(-inside / width) * 0.55 * pulse;
  float line = 1.0 - smoothstep(1.0, 2.5, inside);
  fragColor = vec4(mix(base.rgb, avStatusColor, clamp(glow + line * 0.85, 0.0, 1.0)), base.a);
}
`,
  rain: `// Chuva: gotas no vidro que escorrem e refratam o texto, e riscos de chuva caindo ao fundo.
${BACKGROUND}
float avHash(vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}

// Uma camada de gotas: a tela vira uma grade e cada coluna desce num ritmo; nem toda célula tem gota.
// Devolve o desvio (xy) para a refração e quanto do pixel está dentro de uma gota (z).
vec3 dropLayer(vec2 p, float t, float size) {
  vec2 cells = p / size;
  float column = floor(cells.x);
  cells.y += t * (0.15 + 0.35 * avHash(vec2(column, 7.0)));
  vec2 id = floor(cells);
  if (avHash(id) < 0.6) return vec3(0.0);
  vec2 local = fract(cells) - 0.5;
  vec2 center = (vec2(avHash(id + 3.1), avHash(id + 5.7)) - 0.5) * 0.5;
  vec2 d = local - center;
  d.y *= 1.3;
  float radius = 0.1 + 0.12 * avHash(id + 9.2);
  float mask = smoothstep(radius, radius * 0.7, length(d));
  return vec3(d * mask, mask);
}

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
  vec2 uv = fragCoord / iResolution.xy;
  vec3 near = dropLayer(fragCoord, iTime, 46.0);
  vec3 far = dropLayer(fragCoord + 23.0, iTime * 0.6, 24.0);
  vec2 offset = (near.xy * 1.0 + far.xy * 0.6) * 22.0 / iResolution.xy;
  float drop = max(near.z, far.z);
  vec4 base = texture(iChannel0, uv - offset);
  vec3 background = avBackground();
  vec3 tint = avLuma(background) > 0.5 ? vec3(0.0) : vec3(1.0);
  vec3 color = mix(base.rgb, tint, drop * 0.06);

  // Riscos finos e inclinados, em poucas colunas, caindo rápido.
  vec2 s = vec2(fragCoord.x + fragCoord.y * 0.18, fragCoord.y);
  float column = floor(s.x / 5.0);
  float seed = avHash(vec2(column, 1.0));
  float y = s.y / 110.0 + iTime * (2.2 + 1.8 * seed) + seed * 10.0;
  float streak = smoothstep(0.0, 0.08, fract(y)) * smoothstep(0.32, 0.08, fract(y));
  streak *= step(0.9, seed) * smoothstep(0.3, 0.0, abs(fract(s.x / 5.0) - 0.5));
  color = mix(color, tint, streak * 0.14);
  fragColor = vec4(color, base.a);
}
`,
  crt: `// CRT: tela curva, linhas de varredura, aberração cromática e vinheta. Fora da curva fica transparente,
// com a borda suavizada; a vinheta e as linhas pesam menos no tema claro.
${BACKGROUND}
${ROUNDED_BOX}
vec2 curve(vec2 uv) {
  uv = uv * 2.0 - 1.0;
  // Quanto maior o divisor, mais reta a tela.
  vec2 offset = abs(uv.yx) / vec2(11.0, 9.5);
  uv = uv + uv * offset * offset;
  return uv * 0.5 + 0.5;
}

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
  vec2 px = 1.0 / iResolution.xy;
  vec2 uv = curve(fragCoord * px);
  vec3 background = avBackground();
  // Retângulo arredondado com o raio do tema, medido na tela já curvada; a borda tem 1,5 px de suavização.
  float shape = 1.0 - smoothstep(-1.5, 0.0, avBoxDistance(uv * iResolution.xy, avRadius));
  vec2 inside = clamp(uv, 0.0, 1.0);
  float shift = 0.8 * px.x;
  vec3 color = vec3(
    texture(iChannel0, inside + vec2(shift, 0.0)).r,
    texture(iChannel0, inside).g,
    texture(iChannel0, inside - vec2(shift, 0.0)).b
  );
  float dark = 1.0 - smoothstep(0.35, 0.6, avLuma(background));
  // No fundo claro, linhas fortes viram listras cinza: lá elas ficam bem mais leves.
  color *= 1.0 - mix(0.025, 0.08, dark) * (0.5 + 0.5 * sin(fragCoord.y * 2.0));
  float vignette = pow(16.0 * inside.x * inside.y * (1.0 - inside.x) * (1.0 - inside.y), 0.08);
  color *= mix(1.0, vignette, dark * 0.6);
  color *= 0.99 + 0.01 * sin(iTime * 90.0);
  // Fora da curva fica transparente: aparece o fundo do painel, como a moldura de um monitor.
  fragColor = vec4(color, shape * texture(iChannel0, inside).a);
}
`,
  glow: `// Brilho: o texto espalha luz em volta (no tema claro, escurece em volta, como tinta).
${BACKGROUND}
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
  vec2 uv = fragCoord / iResolution.xy;
  vec4 input0 = texture(iChannel0, uv);
  vec3 base = input0.rgb;
  vec2 px = 1.0 / iResolution.xy;
  vec3 blur = vec3(0.0);
  float total = 0.0;
  for (int ring = 1; ring <= 3; ring++) {
    float radius = float(ring) * 1.8;
    float weight = 1.0 / float(ring);
    for (int i = 0; i < 8; i++) {
      float angle = float(i) * 0.785398 + float(ring) * 0.3;
      blur += texture(iChannel0, uv + vec2(cos(angle), sin(angle)) * radius * px).rgb * weight;
      total += weight;
    }
  }
  blur /= total;
  vec3 color = base + (blur - avBackground()) * 0.7;
  // Mantém o alfa da entrada: depois de um CRT, os cantos continuam transparentes.
  fragColor = vec4(clamp(color, 0.0, 1.0), input0.a);
}
`,
  phosphor: `// Fósforo verde: monocromático, com brilho e linhas de varredura. No tema claro, inverte.
${BACKGROUND}
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
  vec2 uv = fragCoord / iResolution.xy;
  bool light = avLuma(avBackground()) > 0.5;
  vec2 px = 1.0 / iResolution.xy;
  float glow = 0.0;
  for (int i = 0; i < 8; i++) {
    float angle = float(i) * 0.785398;
    float l = avLuma(texture(iChannel0, uv + vec2(cos(angle), sin(angle)) * 2.0 * px).rgb);
    glow += light ? 1.0 - l : l;
  }
  vec4 input0 = texture(iChannel0, uv);
  float level = avLuma(input0.rgb);
  if (light) level = 1.0 - level;
  level = level + glow / 8.0 * 0.35;
  level *= 0.88 + 0.12 * sin(fragCoord.y * 2.0);
  vec3 color = vec3(0.25, 1.0, 0.45) * level + vec3(0.01, 0.03, 0.015);
  fragColor = vec4(clamp(color, 0.0, 1.0), input0.a);
}
`,
};

/** Código GLSL de cada efeito ligado, na ordem; o personalizado vazio fica de fora. */
export function effectSources(effects: readonly TerminalEffect[], custom: string): string[] {
  return effects.flatMap((effect) => {
    if (effect !== "custom") return [SHADER_PRESETS[effect]];
    return custom.trim() ? [custom] : [];
  });
}

/** Se o efeito anima: só os que usam `iTime` pedem um quadro novo sem o terminal mudar. */
export function shaderAnimates(source: string): boolean {
  return /\biTime\b/.test(source);
}

const PRELUDE = `#version 300 es
precision highp float;
uniform vec3 iResolution;
uniform float iTime;
uniform float iTimeDelta;
uniform int iFrame;
uniform vec4 iMouse;
uniform vec4 iDate;
uniform sampler2D iChannel0;
uniform vec3 iChannelResolution[4];
uniform float avRadius;
uniform int avStatus;
uniform vec3 avStatusColor;
#define texture2D texture
`;
const PRELUDE_LINES = PRELUDE.split("\n").length - 1;

const EPILOGUE = `
out vec4 avFragColor;
void main() { mainImage(avFragColor, gl_FragCoord.xy); }
`;

/** Fragment shader completo: o código do usuário entre as declarações do Shadertoy e o `main`. */
export function fragmentShader(source: string): string {
  // O cabeçalho é nosso; um `#version` ou `precision` vindo de outro lugar quebraria a compilação.
  const body = source.replace(/^\s*#version[^\n]*$/gm, "").replace(/^\s*precision\s+\w+\s+float\s*;\s*$/gm, "");
  return PRELUDE + body + EPILOGUE;
}

/** Ajusta os números de linha do log do compilador para o código que o usuário escreveu. */
export function userErrorLog(log: string): string {
  return log
    .replace(/\b(\d+):(\d+):/g, (_, file: string, line: string) => `${file}:${Math.max(1, Number(line) - PRELUDE_LINES)}:`)
    .replace(/\0/g, "")
    .trim();
}

const VERTEX = `#version 300 es
in vec2 position;
void main() { gl_Position = vec4(position, 0.0, 1.0); }
`;

type Program = { program: WebGLProgram; error?: undefined } | { program?: undefined; error: string };

function compile(gl: WebGL2RenderingContext, source: string): Program {
  const shader = (type: number, code: string) => {
    const s = gl.createShader(type)!;
    gl.shaderSource(s, code);
    gl.compileShader(s);
    if (gl.getShaderParameter(s, gl.COMPILE_STATUS)) return { shader: s };
    const error = gl.getShaderInfoLog(s) ?? "";
    gl.deleteShader(s);
    return { error };
  };
  const vertex = shader(gl.VERTEX_SHADER, VERTEX);
  const fragment = shader(gl.FRAGMENT_SHADER, fragmentShader(source));
  if (!fragment.shader) return { error: userErrorLog(fragment.error) || "compile error" };
  if (!vertex.shader) return { error: vertex.error || "compile error" };
  const program = gl.createProgram();
  gl.attachShader(program, vertex.shader);
  gl.attachShader(program, fragment.shader);
  // Todas as passadas usam o mesmo triângulo, no mesmo atributo.
  gl.bindAttribLocation(program, 0, "position");
  gl.linkProgram(program);
  gl.deleteShader(vertex.shader);
  gl.deleteShader(fragment.shader);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    const error = gl.getProgramInfoLog(program) ?? "link error";
    gl.deleteProgram(program);
    return { error: userErrorLog(error) };
  }
  return { program };
}

/**
 * Compila o shader numa tela à parte para mostrar o erro nas configurações. `null` quando compila ou
 * quando não dá para saber (sem WebGL2, como nos testes).
 */
export function shaderError(source: string): string | null {
  if (typeof WebGL2RenderingContext === "undefined") return null;
  const gl = document.createElement("canvas").getContext("webgl2");
  if (!gl) return null;
  const result = compile(gl, source);
  if (result.program) gl.deleteProgram(result.program);
  gl.getExtension("WEBGL_lose_context")?.loseContext();
  return result.error ?? null;
}

/** Estado do terminal para o efeito de estado (`avStatus`). */
export const TERMINAL_STATUS = { none: 0, working: 1, waiting: 2, done: 3, failed: 4 } as const;
export type TerminalStatus = keyof typeof TERMINAL_STATUS;

/** Controle dos efeitos postos num terminal. */
export interface ShaderControl {
  dispose(): void;
  /**
   * Muda o estado mostrado pelo efeito de estado. `color` é a cor do tema em 0 a 1; `pulse` pede quadros
   * contínuos (a pulsação de "trabalhando"), e quem chama já desliga quando as animações são reduzidas.
   */
  setStatus(status: TerminalStatus, color: readonly [number, number, number], pulse: boolean): void;
}

/** O que o efeito precisa do terminal do xterm. */
export interface ShaderTarget {
  element: HTMLElement | undefined;
  rows: number;
  onRender(listener: () => void): { dispose(): void };
  refresh(start: number, end: number): void;
}

function makeTexture(gl: WebGL2RenderingContext) {
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  return texture;
}

// Primeira passada, nossa: o canvas do xterm tem colunas × célula e não ocupa o elemento inteiro. Aqui a
// imagem dele vai para o lugar certo dentro da área toda e a sobra (direita e embaixo) leva a cor de
// fundo, para nenhum efeito deixar uma faixa na cor original. `iChannel0` é a imagem do xterm, `avOrigin`
// e `avSize` dizem onde ela fica, em pixels do canvas de cima.
const PLACE = `${BACKGROUND}
uniform vec2 avOrigin;
uniform vec2 avSize;

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
  vec2 uv = (fragCoord - avOrigin) / avSize;
  bool inside = uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0;
  fragColor = vec4(inside ? texture(iChannel0, uv).rgb : avBackground(), 1.0);
}
`;

/**
 * Põe os efeitos por cima do terminal, em cadeia e na ordem dada. Um shader com erro fica de fora.
 * `host` é a caixa do terminal (o elemento do xterm e o espaçamento em volta): o efeito cobre a caixa
 * inteira e, enquanto está ligado, ela e o xterm ficam sem fundo (`data-av-shading`, em index.css), para
 * o que o shader deixar transparente mostrar o painel, e não um retângulo na cor do terminal.
 * Devolve a função que tira os efeitos, ou `null` quando não dá (renderizador sem canvas, sem WebGL2 ou
 * nenhum shader compilou): o terminal continua como está.
 */
export function attachShader(
  term: ShaderTarget,
  host: HTMLElement,
  sources: readonly string[],
  animate: boolean,
): ShaderControl | null {
  const screen = term.element?.querySelector<HTMLElement>(".xterm-screen");
  // O canvas do WebGL é o que não tem classe; o outro é a camada de links (`xterm-link-layer`), em 2D.
  const terminalCanvas = screen?.querySelector<HTMLCanvasElement>(":scope > canvas:not([class])");
  if (!screen || !terminalCanvas || sources.length === 0 || typeof WebGL2RenderingContext === "undefined") {
    return null;
  }

  // Cobre a caixa inteira. A caixa isola as camadas (isolation), então o z-index fica abaixo do textarea
  // de entrada (5), das decorações (6 a 8) e da barra de rolagem (11) do xterm, que continuam visíveis.
  const canvas = document.createElement("canvas");
  canvas.setAttribute("aria-hidden", "true");
  canvas.dataset.avShader = "";
  Object.assign(canvas.style, { position: "absolute", left: "0", top: "0", zIndex: "4", pointerEvents: "none" });
  const gl = canvas.getContext("webgl2", { alpha: true, premultipliedAlpha: false, antialias: false });
  if (!gl) return null;

  const program = (source: string) => {
    const { program } = compile(gl, source);
    if (!program) return [];
    const uniform = (name: string) => gl.getUniformLocation(program, name);
    return [{
      program,
      resolution: uniform("iResolution"),
      time: uniform("iTime"),
      delta: uniform("iTimeDelta"),
      frame: uniform("iFrame"),
      mouse: uniform("iMouse"),
      date: uniform("iDate"),
      channel: uniform("iChannel0"),
      channelResolution: uniform("iChannelResolution"),
      origin: uniform("avOrigin"),
      size: uniform("avSize"),
      radius: uniform("avRadius"),
      status: uniform("avStatus"),
      statusColor: uniform("avStatusColor"),
    }];
  };
  const [place] = program(PLACE);
  const passes = sources.flatMap(program);
  if (!place || passes.length === 0) {
    gl.getExtension("WEBGL_lose_context")?.loseContext();
    return null;
  }

  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  // Um triângulo que cobre a tela inteira.
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);

  const source = makeTexture(gl);
  // O Shadertoy conta o y de baixo para cima, como o gl_FragCoord. Só a imagem do xterm precisa virar;
  // as dos framebuffers já nascem assim.
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
  // Dois framebuffers alternados: a imagem posicionada e as passadas do meio.
  const targets = [0, 1].map(() => ({ texture: makeTexture(gl), framebuffer: gl.createFramebuffer() }));
  // Onde a imagem do xterm fica no canvas de cima, em pixels, com o y de baixo para cima, e o raio dos
  // cantos da caixa (o do tema), também em pixels.
  const origin = { x: 0, y: 0 };
  let radius = 0;

  const layout = () => {
    const scale = terminalCanvas.width / (terminalCanvas.clientWidth || terminalCanvas.width);
    const width = Math.max(1, Math.round(host.clientWidth * scale));
    const height = Math.max(1, Math.round(host.clientHeight * scale));
    const hostBox = host.getBoundingClientRect();
    const screenBox = terminalCanvas.getBoundingClientRect();
    origin.x = Math.round((screenBox.left - hostBox.left) * scale);
    origin.y = height - Math.round((screenBox.top - hostBox.top) * scale) - terminalCanvas.height;
    radius = (parseFloat(getComputedStyle(host).borderTopLeftRadius) || 0) * scale;
    canvas.style.width = `${host.clientWidth}px`;
    canvas.style.height = `${host.clientHeight}px`;
    if (canvas.width === width && canvas.height === height) return;
    canvas.width = width;
    canvas.height = height;
    for (const target of targets) {
      gl.bindTexture(gl.TEXTURE_2D, target.texture);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
      gl.bindFramebuffer(gl.FRAMEBUFFER, target.framebuffer);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, target.texture, 0);
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  };

  const start = performance.now();
  let last = start;
  let frame = 0;
  let hasImage = false;
  let raf = 0;
  let disposed = false;
  let status: number = TERMINAL_STATUS.none;
  let statusColor: readonly [number, number, number] = [0, 0, 0];
  let pulse = false;

  const draw = (now: number) => {
    if (!hasImage || gl.isContextLost()) return;
    const date = new Date();
    const seconds = date.getHours() * 3600 + date.getMinutes() * 60 + date.getSeconds() + date.getMilliseconds() / 1000;
    const { width, height } = canvas;
    gl.viewport(0, 0, width, height);
    gl.activeTexture(gl.TEXTURE0);
    const run = (pass: (typeof passes)[number], input: WebGLTexture, output: WebGLFramebuffer | null, inputSize: [number, number]) => {
      gl.bindFramebuffer(gl.FRAMEBUFFER, output);
      gl.useProgram(pass.program);
      gl.bindTexture(gl.TEXTURE_2D, input);
      gl.uniform1i(pass.channel, 0);
      gl.uniform3f(pass.resolution, width, height, 1);
      gl.uniform3fv(pass.channelResolution, [inputSize[0], inputSize[1], 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
      gl.uniform1f(pass.time, (now - start) / 1000);
      gl.uniform1f(pass.delta, (now - last) / 1000);
      gl.uniform1i(pass.frame, frame);
      gl.uniform4f(pass.mouse, 0, 0, 0, 0);
      gl.uniform4f(pass.date, date.getFullYear(), date.getMonth(), date.getDate(), seconds);
      gl.uniform1f(pass.radius, radius);
      gl.uniform1i(pass.status, status);
      gl.uniform3f(pass.statusColor, statusColor[0], statusColor[1], statusColor[2]);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    };
    gl.useProgram(place.program);
    gl.uniform2f(place.origin, origin.x, origin.y);
    gl.uniform2f(place.size, terminalCanvas.width, terminalCanvas.height);
    run(place, source, targets[0].framebuffer, [terminalCanvas.width, terminalCanvas.height]);
    passes.forEach((pass, i) => {
      const input = targets[i % 2];
      const output = i === passes.length - 1 ? null : targets[(i + 1) % 2].framebuffer;
      run(pass, input.texture, output, [width, height]);
    });
    frame++;
    last = now;
  };

  // Chamado logo depois de o xterm desenhar: a imagem dele ainda está no buffer.
  const capture = () => {
    if (!terminalCanvas.isConnected) {
      dispose();
      return;
    }
    layout();
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, source);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, terminalCanvas);
    hasImage = true;
    if (!raf) draw(performance.now());
  };

  // Quadros contínuos só enquanto algum efeito anima (iTime) ou o estado pulsa; fora disso, um quadro
  // por desenho do xterm.
  const loop = (now: number) => {
    draw(now);
    raf = animate || pulse ? requestAnimationFrame(loop) : 0;
  };
  const wake = () => {
    if (!raf && !disposed && (animate || pulse)) raf = requestAnimationFrame(loop);
  };

  const listener = term.onRender(capture);
  const previousOpacity = terminalCanvas.style.opacity;
  terminalCanvas.style.opacity = "0";
  host.dataset.avShading = "";
  host.append(canvas);
  canvas.addEventListener("webglcontextlost", () => dispose());
  wake();
  term.refresh(0, term.rows - 1);

  function dispose() {
    if (disposed) return;
    disposed = true;
    cancelAnimationFrame(raf);
    raf = 0;
    listener.dispose();
    terminalCanvas!.style.opacity = previousOpacity;
    delete host.dataset.avShading;
    canvas.remove();
    gl!.getExtension("WEBGL_lose_context")?.loseContext();
  }
  return {
    dispose,
    setStatus(next, color, shouldPulse) {
      status = TERMINAL_STATUS[next];
      statusColor = color;
      pulse = shouldPulse;
      if (raf) return;
      draw(performance.now());
      wake();
    },
  };
}
