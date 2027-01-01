import { scaleOf } from "@/lib/scale";

/** Onde a leitura parou: a mensagem no topo da área visível e quanto dela já tinha passado. */
export type ReadingPoint = { atBottom: boolean; message?: string; offset: number };

// Em memória, por conversa, para trocar de aba sem perder o ponto de leitura. Guarda a mensagem e não a altura:
// a conversa reabre montando só o fim (`use-transcript-window.ts`), e a altura de antes não vale mais.
const points = new Map<string, ReadingPoint>();
const MAX_POINTS = 50;

const rows = (el: HTMLElement) => el.querySelectorAll<HTMLElement>("li[data-message]");

/** A primeira mensagem que passa de `y`. Busca binária: roda a cada evento de rolagem. */
export function messageAt(el: HTMLElement, y: number): HTMLElement | undefined {
  const all = rows(el);
  let low = 0;
  let high = all.length - 1;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (all[middle]!.getBoundingClientRect().bottom > y) high = middle;
    else low = middle + 1;
  }
  return all[low];
}

/** A conversa está no fim, com a folga de quem parou quase nele. */
export const atEnd = (el: HTMLElement) => el.scrollHeight - el.scrollTop - el.clientHeight < 24;

export function rememberReading(taskId: string, el: HTMLElement) {
  // Reinserida, a conversa em uso vai para o fim da fila: quem sai é a menos lida.
  if (!points.delete(taskId) && points.size >= MAX_POINTS) {
    const oldest = points.keys().next().value;
    if (oldest) points.delete(oldest);
  }
  const atBottom = atEnd(el);
  if (atBottom) {
    points.set(taskId, { atBottom, offset: 0 });
    return;
  }
  const top = el.getBoundingClientRect().top;
  const row = messageAt(el, top);
  points.set(taskId, { atBottom, message: row?.dataset.message, offset: row ? (row.getBoundingClientRect().top - top) / scaleOf(el) : 0 });
}

/** A mensagem em que a leitura parou; nada quando a conversa estava no fim. */
export const readingMessage = (taskId: string) => points.get(taskId)?.message;

/** A próxima abertura da conversa vai ao fim dela. */
export const forgetReading = (taskId: string) => void points.delete(taskId);

export function restoreReading(taskId: string, el: HTMLElement) {
  const saved = points.get(taskId);
  if (!saved?.message) return;
  const row = Array.from(rows(el)).find((item) => item.dataset.message === saved.message);
  if (!row) return;
  // Fora da tela, o `content-visibility: auto` dá a ela uma altura provisória, menor que o trecho já lido.
  row.style.contentVisibility = "visible";
  el.scrollTop += (row.getBoundingClientRect().top - el.getBoundingClientRect().top) / scaleOf(el) - saved.offset;
}
