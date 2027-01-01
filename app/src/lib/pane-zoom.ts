import { createContext, useContext, useSyncExternalStore } from "react";
import { zoomBy } from "./file-zoom";

/**
 * O tamanho de cada tela e janela, em porcentagem (`av.zoom` no localStorage). Cada uma tem a sua chave, e mudar uma não mexe
 * nas outras. As telas usam o caminho da aba (`tabIdentity`), então a conversa fica do mesmo tamanho na tela e ao lado.
 */
const KEY = "av.zoom";
/** As mais antigas saem: uma conversa apagada não avisa. */
const MAX = 200;

type Zooms = ReadonlyMap<string, number>;

function load(): Zooms {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    const valid = (Array.isArray(raw) ? raw : []).filter((item): item is [string, number] =>
      Array.isArray(item) && typeof item[0] === "string" && typeof item[1] === "number" && Number.isFinite(item[1]));
    return new Map(valid.slice(-MAX).map(([key, percent]) => [key, zoomBy(percent)]));
  } catch {
    return new Map();
  }
}

let zooms: Zooms | null = null;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
const current = () => (zooms ??= load());
const zoomOf = (key: string) => current().get(key) ?? 100;

/** `steps` passos acima ou abaixo; 0 volta ao normal. */
export function zoomPane(key: string, steps: number) {
  const percent = steps ? zoomBy(zoomOf(key), steps) : 100;
  if (percent === zoomOf(key)) return;
  const next = new Map(current());
  next.delete(key);
  if (percent !== 100) next.set(key, percent);
  zooms = new Map([...next].slice(-MAX));
  try {
    localStorage.setItem(KEY, JSON.stringify([...zooms]));
  } catch {
    // Armazenamento indisponível: vale só nesta visita.
  }
  listeners.forEach((listener) => listener());
}

export const usePaneZoom = (key: string) => useSyncExternalStore(subscribe, () => zoomOf(key));

/** A área de zoom em volta (`ZoomPane`); `null` fora delas. */
export const PaneZoomContext = createContext<string | null>(null);

/** A porcentagem da área em volta, para quem desenha fora do CSS, como o terminal. */
export function useSurroundingZoom(): number {
  return usePaneZoom(useContext(PaneZoomContext) ?? "");
}

/** Só para os testes: relê do armazenamento. */
export function reloadPaneZoom() {
  zooms = null;
  listeners.forEach((listener) => listener());
}
