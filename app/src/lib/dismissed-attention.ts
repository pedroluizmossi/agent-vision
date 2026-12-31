import { useSyncExternalStore } from "react";
import type { DismissedAttention } from "./home-tasks";

/** O que o usuário dispensou de **Sua atenção** e de **Aguardando você**: uma lista só para os dois lugares. */
const KEY = "av.attention.dismissed";
const EMPTY: DismissedAttention = {};
const listeners = new Set<() => void>();
let raw: string | null | undefined;
let value: DismissedAttention = EMPTY;

function read(): DismissedAttention {
  let next: string | null = null;
  try {
    next = localStorage.getItem(KEY);
  } catch {
    // Armazenamento indisponível: vale o que está na memória.
    return value;
  }
  if (next !== raw) {
    raw = next;
    try {
      const parsed: unknown = next ? JSON.parse(next) : EMPTY;
      value = parsed && typeof parsed === "object" ? (parsed as DismissedAttention) : EMPTY;
    } catch {
      value = EMPTY;
    }
  }
  return value;
}

function set(next: DismissedAttention) {
  value = next;
  try {
    const text = JSON.stringify(next);
    localStorage.setItem(KEY, text);
    raw = text;
  } catch {
    // Segue só em memória: `raw` continua igual ao gravado, para a próxima leitura não trazer o antigo de volta.
  }
  listeners.forEach((listener) => listener());
}

export function useDismissedAttention() {
  const dismissed = useSyncExternalStore((listener) => {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  }, read);
  return [dismissed, set] as const;
}
