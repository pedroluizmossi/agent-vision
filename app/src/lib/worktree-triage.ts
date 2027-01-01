// A triagem do Coveiro (ADR 0124): a ordem dos grupos e o que está marcado. O destino de cada tarefa vem do daemon.
import { useSyncExternalStore } from "react";
import type { WorktreeFate, WorktreeTriage } from "@/api";

/** Do que já pode sair ao que não se mexe. */
export const FATES: readonly WorktreeFate[] = ["unchanged", "merged", "gone", "likely", "lost", "doubtful", "delivered", "busy"];

export const groupByFate = (items: readonly WorktreeTriage[]) =>
  FATES.map((fate) => ({ fate, items: items.filter((item) => item.fate === fate) })).filter((group) => group.items.length > 0);

/** Os laudos que cabem num pedido, como no daemon. */
export const MAX_OPINIONS = 10;

/** Quem pode ter laudo: a dúvida que deu para ler. */
export const canAsk = (item: WorktreeTriage) => (item.fate === "likely" || item.fate === "doubtful") && item.stamp !== "";

/** O que o usuário mudou nas marcas. Marcar vale para o conteúdo que ele viu: se a tarefa mudar, ela volta desmarcada. */
export interface Marks {
  on: ReadonlySet<string>;
  off: ReadonlySet<string>;
}
export const NO_MARKS: Marks = { on: new Set(), off: new Set() };

const seen = (item: WorktreeTriage) => `${item.task.id}:${item.stamp}`;

export const isMarked = (item: WorktreeTriage, marks: Marks) =>
  item.discardable && !marks.off.has(item.task.id) && (item.preselect || marks.on.has(seen(item)));

export function mark(items: readonly WorktreeTriage[], marks: Marks, on: boolean): Marks {
  const next = { on: new Set(marks.on), off: new Set(marks.off) };
  for (const item of items.filter((one) => one.discardable)) {
    if (on) {
      next.off.delete(item.task.id);
      next.on.add(seen(item));
    } else {
      next.on.delete(seen(item));
      next.off.add(item.task.id);
    }
  }
  return next;
}

// A ação da paleta e o botão da janela Revisão abrem a mesma tela.
let open = false;
const listeners = new Set<() => void>();
export function setTriageOpen(next: boolean) {
  open = next;
  listeners.forEach((listener) => listener());
}
export const useTriageOpen = () => useSyncExternalStore((listener) => {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}, () => open);
