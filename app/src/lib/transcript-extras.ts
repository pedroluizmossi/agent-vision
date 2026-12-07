// Itens que não são eventos da conversa (os pedidos a bots, por exemplo) encaixados no histórico pelo horário. O
// histórico continua montado só pelos eventos (`lib/transcript.ts`); estes itens só ganham um lugar entre as mensagens.

/** Um item encaixado no histórico: `at` é o horário (ISO) que decide o lugar. */
export interface TimelineItem<N = unknown> {
  key: string;
  at: string;
  node: N;
}

/**
 * Onde cada item entra: depois da última mensagem criada até o horário dele, ou antes de todas (`-1`). Devolve, pelo
 * índice da mensagem, os itens em ordem de horário. Mensagem sem horário fica com o da anterior.
 */
export function placeByTime<T extends { at: string }>(times: ReadonlyArray<Date | undefined>, items: readonly T[]): Map<number, T[]> {
  const placed = new Map<number, T[]>();
  if (items.length === 0) return placed;
  const known: number[] = [];
  let previous = Number.NEGATIVE_INFINITY;
  for (const time of times) {
    const ms = time?.getTime();
    previous = ms != null && !Number.isNaN(ms) ? ms : previous;
    known.push(previous);
  }
  const sorted = [...items].sort((a, b) => a.at.localeCompare(b.at));
  for (const item of sorted) {
    const at = Date.parse(item.at);
    let index = -1;
    for (let i = 0; i < known.length; i++) {
      if (known[i] <= at) index = i;
      else break;
    }
    const list = placed.get(index);
    if (list) list.push(item);
    else placed.set(index, [item]);
  }
  return placed;
}
