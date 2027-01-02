import type { Task } from "@/api";
import { normalizedPrompt, normalizePrompt } from "@/lib/duplicate-prompt";
import { citedNames } from "@/lib/message";

/**
 * A busca das listas que já estão no app: todas as palavras, em qualquer ordem, sem diferenciar maiúsculas nem acentos, como na
 * Busca do daemon. Devolve o teste, para normalizar o texto digitado uma vez só; vazio, tudo casa.
 */
export function textMatcher(query: string): (...texts: string[]) => boolean {
  const words = normalizePrompt(query).split(" ").filter(Boolean);
  if (words.length === 0) return () => true;
  return (...texts) => {
    const text = normalizePrompt(texts.join("\n"));
    return words.every((word) => text.includes(word));
  };
}

/** O mesmo teste numa tarefa: o pedido dela, que pode ser longo, os `texts` e o começo do id. */
export function taskMatcher(query: string): (task: Task, ...texts: string[]) => boolean {
  const id = query.trim().toLowerCase();
  const words = normalizePrompt(query).split(" ").filter(Boolean);
  if (words.length === 0) return () => true;
  return (task, ...texts) => {
    if (task.id.startsWith(id)) return true;
    const text = normalizePrompt(texts.join("\n"));
    const cited = normalizePrompt(citedNames(task.parts));
    return words.every((word) => text.includes(word) || normalizedPrompt(task).includes(word) || cited.includes(word));
  };
}
