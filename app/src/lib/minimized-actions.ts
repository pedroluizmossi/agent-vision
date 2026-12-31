import { useState } from "react";
import type { AssistantAction } from "@/api";

/**
 * O cartão dos pedidos e dos planos que o usuário minimizou, por conversa. Guarda o que ele viu ao minimizar: um pedido ou
 * plano novo, ou a mesma proposta refeita pelo assistente, abre o cartão de novo.
 */
const KEY = "av.actions.minimized";
const MAX_CONVERSATIONS = 50;

type Minimized = Record<string, string[]>;

function read(): Minimized {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return saved && typeof saved === "object" && !Array.isArray(saved) ? (saved as Minimized) : {};
  } catch {
    return {};
  }
}

function hash(text: string): string {
  let value = 5381;
  for (let i = 0; i < text.length; i++) value = ((value * 33) ^ text.charCodeAt(i)) >>> 0;
  return value.toString(36);
}

/** Muda com o que o assistente refez, e não com o que o usuário editou ou aceitou na proposta. */
export function seenKey(action: AssistantAction): string {
  const { revised, removed } = (action.arguments ?? {}) as { revised?: unknown; removed?: unknown };
  return revised || removed ? `${action.id}:${hash(JSON.stringify([revised ?? null, removed ?? null]))}` : action.id;
}

/** Se o cartão da conversa está minimizado, com os pedidos e os planos (`leads`) dele, e como mudar isso. Fica gravado: vale ao trocar de tela e ao reabrir o app. */
export function useMinimizedActions(task: string, pending: AssistantAction[], leads: string[] = []) {
  const [, redraw] = useState(0);
  const seen = read()[task];
  const keys = [...pending.map(seenKey), ...leads.map((id) => `plan:${id}`)];
  const minimized = keys.length > 0 && Array.isArray(seen) && keys.every((key) => seen.includes(key));
  const setMinimized = (on: boolean) => {
    const { [task]: _, ...others } = read();
    // A conversa mexida por último fica no fim: as mais antigas saem primeiro.
    const next = Object.entries(on ? { ...others, [task]: keys } : others).slice(-MAX_CONVERSATIONS);
    try {
      localStorage.setItem(KEY, JSON.stringify(Object.fromEntries(next)));
    } catch {
      // Armazenamento indisponível: o cartão fica como está.
    }
    redraw((n) => n + 1);
  };
  return [minimized, setMinimized] as const;
}
