// A seção "Composição do contexto" do painel Detalhes: em qual conversa está aberta, e o "Ver detalhes" do anel de uso, que a abre. Vale só
// nesta visita e para uma conversa por vez: aberta, ela busca dados, e cada conversa começa com ela fechada.
import { useEffect, useRef, useSyncExternalStore } from "react";

let open: string | null = null;
let ask: { task: string; id: number } | null = null;
/** O último pedido que cada parte da tela atendeu: montar de novo não o repete. */
const answered = new Map<string, number>();
const listeners = new Set<() => void>();

const change = (next: () => void) => {
  next();
  for (const listener of listeners) listener();
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export function useContextOpen(task: string | undefined) {
  const value = useSyncExternalStore(subscribe, () => task !== undefined && open === task);
  return [value, (next: boolean) => change(() => { open = next ? task ?? null : null; })] as const;
}

/** Pede a seção aberta e à vista. Quem chama já leva à tela da conversa. */
export const askContextDetails = (task: string) => change(() => {
  open = task;
  ask = { task, id: (ask?.id ?? 0) + 1 };
});

/** Atende o "Ver detalhes" da conversa uma vez. `part`: o nome de quem atende. */
export function useContextAsk(task: string, part: string, run: () => void) {
  const id = useSyncExternalStore(subscribe, () => (ask?.task === task ? ask.id : 0));
  const latest = useRef(run);
  latest.current = run;
  useEffect(() => {
    if (!id || answered.get(part) === id) return;
    answered.set(part, id);
    latest.current();
  }, [id, part]);
}
