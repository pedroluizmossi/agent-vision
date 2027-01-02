import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type Dispatch, type SetStateAction } from "react";

/**
 * O que está num campo de mensagem e ainda não foi enviado (anexos, referências do `@`, opções e, no chat novo, o
 * texto). Fica em memória, fora dos componentes: trocar de aba desmonta o campo, e o envio de um anexo ao daemon
 * pode terminar com ele fora da tela. Não vai para o `localStorage` porque os anexos são arquivos. O texto de uma
 * tarefa que já existe é do workspace (`lib/task-workspace.tsx`), e o da Home e da tela de chat é de
 * `hooks/use-chat-draft.ts`: os dois sobrevivem ao app.
 *
 * Cada campo tem um escopo (`task:<id>`, `panel:<aba>`, `plan:<id>`, `chat`...).
 */
const drafts = new Map<string, ReadonlyMap<string, unknown>>();
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((listener) => listener());
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

export const taskDraftScope = (taskId: string) => `task:${taskId}`;
export const panelDraftScope = (tabId: string) => `panel:${tabId}`;
export const sessionDraftScope = (agent: string, id: string) => `session:${agent}:${id}`;
/** A orientação de um plano: a mesma no painel da conversa e no inspetor da central. */
export const planDraftScope = (planId: string) => `plan:${planId}`;

export const hasDraft = (scope: string) => drafts.has(scope);

/** O rascunho foi enviado, ou o dono dele (a tarefa, a aba) deixou de existir. */
export function clearDraft(scope: string) {
  if (drafts.delete(scope)) emit();
}

/** Só para os testes: cada um começa sem rascunhos. */
export function resetDrafts() {
  drafts.clear();
  emit();
}

function write<T>(scope: string, field: string, initial: T, change: SetStateAction<T>) {
  const fields = new Map(drafts.get(scope));
  const previous = fields.has(field) ? (fields.get(field) as T) : initial;
  const next = typeof change === "function" ? (change as (previous: T) => T)(previous) : change;
  if (Object.is(next, previous)) return;
  // Voltar ao valor inicial é não ter rascunho daquele campo.
  if (Object.is(next, initial)) fields.delete(field);
  else fields.set(field, next);
  if (fields.size) drafts.set(scope, fields);
  else drafts.delete(scope);
  emit();
}

/**
 * Um `useState` que continua valendo depois que o componente sai da tela. Sem `scope`, é um `useState` comum.
 * `initial` precisa ser estável (primitivo ou constante do módulo).
 */
export function useDraftState<T>(scope: string | undefined, field: string, initial: T): [T, Dispatch<SetStateAction<T>>] {
  const [local, setLocal] = useState(initial);
  const stored = useSyncExternalStore(subscribe, () => (scope === undefined ? undefined : drafts.get(scope)?.get(field)));
  const setStored = useCallback(
    (change: SetStateAction<T>) => {
      if (scope !== undefined) write(scope, field, initial, change);
    },
    [scope, field, initial],
  );
  if (scope === undefined) return [local, setLocal];
  return [stored === undefined ? initial : (stored as T), setStored];
}

/** Sem conteúdo (texto, anexo ou referência), as escolhas em volta do campo não esperam a volta: ele recomeça do padrão. */
export function useDropEmptyDraft(scope: string | undefined, hasContent: boolean) {
  const content = useRef(hasContent);
  content.current = hasContent;
  useEffect(
    () => () => {
      if (scope !== undefined && !content.current) clearDraft(scope);
    },
    [scope],
  );
}
