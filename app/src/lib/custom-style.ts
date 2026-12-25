// O estilo próprio do app (ADR 0067): o CSS gravado no daemon e a prévia que o assistente mostrou. O daemon confere e
// guarda; aqui se lê, se responde e se diz quando a tela precisa aparecer com o visual original.
import { useEffect, useSyncExternalStore } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type AgentKind, type Appearance, type Task } from "@/api";
import { ASSISTANT_CONVERSATION, ASSISTANT_ROLE } from "@/lib/assistant";

export const APPEARANCE_KEY = ["appearance"] as const;

export function useAppearance(enabled = true) {
  return useQuery({ queryKey: APPEARANCE_KEY, queryFn: () => api.appearance(), retry: false, staleTime: Infinity, enabled });
}

export function useChangeAppearance() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (change: { undo: true } | { css: string } | { draft: string; keep: boolean }) =>
      "undo" in change ? api.undoAppearance() : "css" in change ? api.saveAppearance(change.css) : api.answerAppearance(change.draft, change.keep),
    onSuccess: (next: Appearance) => qc.setQueryData(APPEARANCE_KEY, next),
  });
}

let guards = 0;
const listeners = new Set<() => void>();
const changed = (by: number) => {
  guards += by;
  listeners.forEach((listener) => listener());
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

/**
 * Enquanto `active`, o app inteiro fica com o visual original: o que o usuário autoriza não pode ter sido redesenhado
 * por um CSS que um agent escreveu. Um elemento coberto ou trocado por outro escaparia de proteger só o cartão.
 */
export function useOriginalLook(active: boolean) {
  useEffect(() => {
    if (!active) return;
    changed(1);
    return () => changed(-1);
  }, [active]);
}

export const useOriginalLookNeeded = () => useSyncExternalStore(subscribe, () => guards > 0);

/** O que o usuário apontou na tela: como achar no CSS, como chamar, e o visual que tem agora. */
export interface StyleTarget {
  selector: string;
  /** O id da peça ou da área; vazio num botão de ação, que já traz o `label`. */
  piece?: string;
  area?: string;
  label: string;
  element: Element;
}

const TARGETS = "[data-piece], [data-action-id], [data-ui]";

/** O alvo mais próximo do ponteiro, de dentro para fora. */
export function targetOf(from: Element | null): StyleTarget | null {
  const found = from?.closest(TARGETS);
  if (!found) return null;
  // O invólucro da peça não tem caixa: o que se vê é o primeiro filho.
  const element = found.hasAttribute("data-piece") ? found.querySelector("button, a") ?? found.firstElementChild ?? found : found;
  const label = element.getAttribute("aria-label") || (found.hasAttribute("data-ui") ? "" : element.textContent?.trim().slice(0, 60)) || "";
  for (const kind of ["data-piece", "data-action-id", "data-ui"] as const) {
    const id = found.getAttribute(kind);
    if (!id) continue;
    return { selector: `[${kind}="${id}"]`, piece: kind === "data-piece" ? id : undefined, area: kind === "data-ui" ? id : undefined, label, element };
  }
  return null;
}

const SHOWN = ["color", "background-color", "border", "border-radius", "font-size", "font-weight", "padding", "width", "height"];

/** O visual atual do alvo, para o assistente partir dele. */
export function currentLook(target: StyleTarget): string {
  const style = getComputedStyle(target.element);
  return SHOWN.map((name) => `${name}: ${style.getPropertyValue(name)}`).join("; ");
}

/** Abre uma conversa do assistente com o pedido (ADR 0039). */
export async function askForStyle(prompt: string, agent: AgentKind, submit: (spec: Parameters<typeof api.submit>[0]) => Promise<Task>) {
  const { preset, cwd } = await api.openAssistant({ agent });
  return submit({
    agent, prompt, cwd, autonomy: preset.autonomy, preset_id: preset.id, chat: true, meta: { [ASSISTANT_ROLE]: ASSISTANT_CONVERSATION },
  });
}
