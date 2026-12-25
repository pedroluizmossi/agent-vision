import { createContext, useEffect, useState } from "react";
import { createStateStore, type StateStore } from "@json-render/core";

/** O painel já foi respondido: os campos e os botões ficam travados. */
export const PanelLocked = createContext(false);

/** A marca de um painel, tirada do texto dele: a mesma em toda abertura da conversa. */
export function panelId(code: string): string {
  let a = 0xdeadbeef, b = 0x41c6ce57;
  for (const char of code.trim()) {
    const n = char.codePointAt(0)!;
    a = Math.imul(a ^ n, 2654435761);
    b = Math.imul(b ^ n, 1597334677);
  }
  a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
  b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
  return `${(b >>> 0).toString(16).padStart(8, "0")}${(a >>> 0).toString(16).padStart(8, "0")}`;
}

export type State = Record<string, unknown>;
const pointer = (key: string) => `/${key.replaceAll("~", "~0").replaceAll("/", "~1")}`;
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** O que foi preenchido e ainda não enviado, por painel: trocar de conversa ou o fim da tarefa desmontam o painel. */
const drafts = new Map<string, State>();
const MAX_DRAFTS = 100;
export const dropDraft = (key: string) => { drafts.delete(key); };
function saveDraft(key: string, state: State) {
  drafts.delete(key);
  drafts.set(key, state);
  if (drafts.size > MAX_DRAFTS) drafts.delete(drafts.keys().next().value!);
}

/**
 * O estado do painel. O que o agent ainda está escrevendo entra por cima só no que mudou, e o que a pessoa já preencheu fica.
 * `saved`: o que estava preenchido quando ela respondeu. `draft`: a chave do rascunho, com o painel já inteiro.
 */
export function usePanelStore(state: State | undefined, saved: State | null, draft: string | null): StateStore {
  const [store] = useState(() => createStateStore({ ...state, ...(saved ?? (draft ? drafts.get(draft) : null)) }));
  const [seen] = useState<{ state: State; saved: State | null }>(() => ({ state: { ...state }, saved }));
  useEffect(() => {
    for (const [key, value] of Object.entries(state ?? {})) {
      if (!same(value, seen.state[key])) store.set(pointer(key), value);
    }
    seen.state = { ...state };
  }, [store, seen, state]);
  useEffect(() => {
    if (saved && !same(saved, seen.saved)) for (const [key, value] of Object.entries(saved)) store.set(pointer(key), value);
    seen.saved = saved;
  }, [store, seen, saved]);
  useEffect(() => {
    if (!draft) return;
    const keep = () => {
      const now = store.getSnapshot();
      if (same(now, seen.saved ?? seen.state)) dropDraft(draft);
      else saveDraft(draft, now);
    };
    // O que foi digitado com o painel ainda chegando.
    keep();
    return store.subscribe(keep);
  }, [store, seen, draft]);
  return store;
}

/** Volta ao estado de antes: o envio falhou, e o que as ações seguintes mostraram não aconteceu. */
export function restore(store: StateStore, before: State) {
  for (const key of new Set([...Object.keys(store.getSnapshot()), ...Object.keys(before)])) {
    if (!same(store.getSnapshot()[key], before[key])) store.set(pointer(key), before[key]);
  }
}

/** O `data` de um `reply` como lista, para a mensagem se ler sem JSON. */
export function readable(data: unknown, yes: string, no: string): string {
  const plain = (value: unknown): string => {
    if (value === null || value === undefined || value === "") return "—";
    if (typeof value === "boolean") return value ? yes : no;
    return typeof value === "object" ? JSON.stringify(value) : String(value);
  };
  // O `id` das listas é da tela, não da pessoa.
  const fields = (value: object, inList: boolean) => Object.entries(value).filter(([key]) => !(inList && key === "id"));
  if (Array.isArray(data)) {
    return data.map((item, i) => `${i + 1}. ${item && typeof item === "object" ? fields(item, true).map(([k, v]) => `${k}: ${plain(v)}`).join("; ") : plain(item)}`).join("\n");
  }
  if (data && typeof data === "object") {
    return fields(data, false).map(([key, value]) => {
      const nested = value && typeof value === "object" && Object.keys(value).length > 0;
      return nested ? `- ${key}:\n${readable(value, yes, no).replace(/^/gm, "  ")}` : `- ${key}: ${plain(value)}`;
    }).join("\n");
  }
  return plain(data);
}
