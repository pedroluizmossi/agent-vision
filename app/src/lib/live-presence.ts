// Quem chega e quem vai embora do Mundo. O que saiu dos dados fica mais um pouco na tela, no lugar em que estava, para dar tempo
// de a equipe ir embora; o que chegou se anuncia. Só muda o que se vê: o estado continua sendo o do daemon.
export type Phase = "arriving" | "here" | "leaving";

export interface Shown<T> {
  item: T;
  phase: Phase;
  /** Quando a chegada ou a partida acaba. */
  until: number;
}

export const ARRIVE_MS = 1400;
export const LEAVE_MS = 2300;
/** Mudança grande de uma vez é outra coisa (trocar de projeto no seletor, voltar a conexão), e não uma equipe chegando. */
const CROWD = 3;

export function mergeShown<T extends { key: string }>(shown: readonly Shown<T>[], items: readonly T[], now: number, quiet = false): Shown<T>[] {
  const before = new Map(shown.map((entry) => [entry.item.key, entry]));
  const keys = new Set(items.map((item) => item.key));
  const gone = shown.filter((entry) => !keys.has(entry.item.key));
  const fresh = items.filter((item) => !before.has(item.key));
  const still = quiet || gone.filter((entry) => entry.phase !== "leaving").length + fresh.length > CROWD;
  const next = items.map((item): Shown<T> => {
    const old = before.get(item.key);
    if (old && old.phase !== "leaving") return { ...old, item };
    return old || still ? { item, phase: "here", until: 0 } : { item, phase: "arriving", until: now + ARRIVE_MS };
  });
  if (still) return next;
  for (const entry of gone) {
    next.splice(Math.min(shown.indexOf(entry), next.length), 0, entry.phase === "leaving" ? entry : { ...entry, phase: "leaving", until: now + LEAVE_MS });
  }
  return next;
}

/** Quem acabou de chegar já está; quem acabou de sair some. Sem nada a mudar, devolve a mesma lista. */
export function settleShown<T>(shown: Shown<T>[], now: number): Shown<T>[] {
  if (!shown.some((entry) => entry.phase !== "here" && entry.until <= now)) return shown;
  return shown.flatMap((entry) => entry.phase === "here" || entry.until > now ? [entry] : entry.phase === "leaving" ? [] : [{ ...entry, phase: "here" as const }]);
}
