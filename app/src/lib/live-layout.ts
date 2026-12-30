// Em que visão o Ao vivo abre. Fica fora do quadro para quem leva a pessoa direto ao Mundo, como a prévia de um visual na loja.
export const LIVE_LAYOUT_KEY = "av.live.layout";
export type LiveLayout = "canvas" | "world" | "list";

export function openInWorld() {
  const world: LiveLayout = "world";
  localStorage.setItem(LIVE_LAYOUT_KEY, JSON.stringify(world));
}
