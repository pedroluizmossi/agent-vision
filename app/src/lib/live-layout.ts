// Em que visão o Ao vivo abre. Fica fora do quadro para quem leva a pessoa direto ao Mundo, como a prévia de um visual na loja.
export const LIVE_LAYOUT_KEY = "av.live.layout";
export type LiveLayout = "canvas" | "world" | "list";

export function openInWorld() {
  const world: LiveLayout = "world";
  remember(LIVE_LAYOUT_KEY, world);
}

/** A tela da tarefa abre na conversa entre os agents, em fluxo: ela lembra a aba e a forma por estas chaves. */
export function openInFlow() {
  remember("av.taskView", "comms");
  remember("av.commsLayout", "flow");
}

function remember(key: string, value: string) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Sem espaço: a tela abre assim mesmo, na visão de antes.
  }
}
