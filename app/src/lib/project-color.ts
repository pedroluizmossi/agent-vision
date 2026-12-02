/**
 * Cor fixa de um projeto, tirada do nome: sempre a mesma para o mesmo projeto, em qualquer tela (a série do
 * projeto no gráfico do Uso, o selo de linha do tema Metrô). O matiz nunca cai perto das cores de estado
 * (rodando, concluída, falhou), para um projeto não parecer um estado. É clara nos dois modos: texto por cima usa
 * `text-on-chat`, como as cores dos participantes do chat.
 */
/** Matizes de falhou, concluída e rodando (`--failed`, `--completed`, `--running` em `index.css`). */
export const STATE_HUES = [25, 155, 250];
/** Distância mínima, em graus, do matiz de um estado. */
export const STATE_GAP = 25;

/** Faixas de matiz permitidas: a roda inteira menos `STATE_GAP` em volta de cada estado. */
const ARCS: [number, number][] = STATE_HUES.map((hue, i) => {
  const next = STATE_HUES[(i + 1) % STATE_HUES.length]! + (i + 1 === STATE_HUES.length ? 360 : 0);
  return [hue + STATE_GAP, next - STATE_GAP];
});
const SPAN = ARCS.reduce((sum, [from, to]) => sum + (to - from), 0);

/** Hash FNV-1a de um nome, sem sinal: a base das cores tiradas de um nome (projetos, participantes do chat). */
export function nameHash(name: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < name.length; i++) hash = Math.imul(hash ^ name.charCodeAt(i), 0x01000193);
  return hash >>> 0;
}

/** Cor de um matiz, clara nos dois modos: texto por cima usa `text-on-chat`. */
export function hueColor(hue: number): string {
  return `oklch(0.68 0.15 ${hue})`;
}

export function projectHue(name: string): number {
  let position = ((nameHash(name) * 0.618033988749895) % 1) * SPAN;
  for (const [from, to] of ARCS) {
    if (position < to - from) return Math.round(from + position) % 360;
    position -= to - from;
  }
  return ARCS[0]![0];
}

export function projectColor(name: string): string {
  return hueColor(projectHue(name));
}
