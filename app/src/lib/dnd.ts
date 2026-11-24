/** "Não perturbe": até quando os avisos de tarefa ficam calados. Preferência só deste app (`av.dnd`). */
const KEY = "av.dnd";
export const DND_EVENT = "av-dnd";

export function dndUntil(now = Date.now()): number | null {
  try {
    const value = Number(localStorage.getItem(KEY));
    return Number.isFinite(value) && value > now ? value : null;
  } catch {
    return null;
  }
}

export function setDnd(until: number | null) {
  try {
    if (until == null) localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, String(until));
  } catch {
    // Sem armazenamento, o "não perturbe" simplesmente não fica guardado.
  }
  window.dispatchEvent(new Event(DND_EVENT));
}

/** Próximo horário `hour`:00 local depois de `now` (amanhã cedo, se já passou hoje). */
export function nextMorning(now: number, hour = 8): number {
  const date = new Date(now);
  date.setHours(hour, 0, 0, 0);
  if (date.getTime() <= now) date.setDate(date.getDate() + 1);
  return date.getTime();
}
