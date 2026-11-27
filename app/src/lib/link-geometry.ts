// Geometria das linhas que ligam um cartão de work item às tarefas dele no quadro. Funções puras,
// em coordenadas relativas à área das linhas.

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export const boxOf = (rect: { left: number; top: number; right: number; bottom: number }, origin: { left: number; top: number }): Box => ({
  left: rect.left - origin.left,
  top: rect.top - origin.top,
  right: rect.right - origin.left,
  bottom: rect.bottom - origin.top,
});

export function intersect(a: Box, b: Box): Box | null {
  const box = { left: Math.max(a.left, b.left), top: Math.max(a.top, b.top), right: Math.min(a.right, b.right), bottom: Math.min(a.bottom, b.bottom) };
  return box.right > box.left && box.bottom > box.top ? box : null;
}

const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), Math.max(min, max));

/**
 * A parte do cartão que aparece dentro das áreas que rolam (`clips`, da externa à interna). Um
 * cartão rolado para fora vira um traço na borda por onde saiu, e `hidden` avisa para desenhar
 * a linha tracejada.
 */
export function visibleBox(box: Box, clips: readonly Box[]): { box: Box; hidden: boolean } {
  let current = box;
  for (const clip of clips) {
    const inside = intersect(current, clip);
    if (inside) {
      current = inside;
      continue;
    }
    const x = clamp((current.left + current.right) / 2, clip.left, clip.right);
    const y = clamp((current.top + current.bottom) / 2, clip.top, clip.bottom);
    return { box: { left: x, top: y, right: x, bottom: y }, hidden: true };
  }
  return { box: current, hidden: false };
}

export interface LinkEnds {
  from: { x: number; y: number };
  to: { x: number; y: number };
  path: string;
}

/**
 * Curva de um cartão ao outro, saindo pela borda que olha para o destino: laterais quando eles
 * estão mais lado a lado, topo e base quando estão mais um sobre o outro.
 */
export function linkPath(from: Box, to: Box): LinkEnds {
  const fx = (from.left + from.right) / 2;
  const fy = (from.top + from.bottom) / 2;
  const tx = (to.left + to.right) / 2;
  const ty = (to.top + to.bottom) / 2;
  const sideways = Math.abs(tx - fx) >= Math.abs(ty - fy);
  const start = sideways
    ? { x: tx >= fx ? from.right : from.left, y: fy }
    : { x: fx, y: ty >= fy ? from.bottom : from.top };
  const end = sideways
    ? { x: tx >= fx ? to.left : to.right, y: ty }
    : { x: tx, y: ty >= fy ? to.top : to.bottom };
  const bend = Math.max(32, (sideways ? Math.abs(end.x - start.x) : Math.abs(end.y - start.y)) / 2);
  const round = (n: number) => Math.round(n * 10) / 10;
  const c1 = sideways ? { x: start.x + Math.sign(end.x - start.x || 1) * bend, y: start.y } : { x: start.x, y: start.y + Math.sign(end.y - start.y || 1) * bend };
  const c2 = sideways ? { x: end.x - Math.sign(end.x - start.x || 1) * bend, y: end.y } : { x: end.x, y: end.y - Math.sign(end.y - start.y || 1) * bend };
  return {
    from: start,
    to: end,
    path: `M ${round(start.x)} ${round(start.y)} C ${round(c1.x)} ${round(c1.y)}, ${round(c2.x)} ${round(c2.y)}, ${round(end.x)} ${round(end.y)}`,
  };
}
