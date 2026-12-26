import { useUpdateUserSettings, useUserSettings } from "./settings-context";
import type { ResizableStorage } from "@ui-sdk/react/resizable";
import { usePersistentState } from "@/hooks/use-persistent-state";

/**
 * Layout da tela, guardado no navegador como preferência de UI (chaves `av.layout.*`): tamanho dos
 * painéis, detalhes da tarefa recolhidos e os blocos da visão geral.
 */
const PREFIX = "av.layout.";

// O ui-sdk chama a chave de `ui-sdk-resizable:<autoSaveId>`.
const resizableKey = (key: string) => PREFIX + key.replace(/^ui-sdk-resizable:/, "");

/** Onde os `Resizable` guardam os tamanhos (`autoSaveId` vira `av.layout.<id>`). */
export const layoutStorage: ResizableStorage = {
  getItem: (key) => {
    try {
      return localStorage.getItem(resizableKey(key));
    } catch {
      return null;
    }
  },
  setItem: (key, value) => {
    try {
      localStorage.setItem(resizableKey(key), value);
    } catch {
      // Armazenamento indisponível (janela privada): o layout vale só nesta visita.
    }
  },
};

export const HOME_BLOCKS = [
  "chat",
  "overview",
  "now",
  "recent",
  "bots",
  "repoStatus",
  "agentStats",
  "agents",
  "limits",
  "commsPending",
] as const;
export type HomeBlock = (typeof HOME_BLOCKS)[number] | `plugin.${string}`;

/** Zonas da visão geral: faixa de cima, coluna principal e coluna lateral. */
export const HOME_ZONES = ["top", "main", "side"] as const;
export type HomeZone = (typeof HOME_ZONES)[number];

export interface HomeLayout {
  zones: Record<HomeZone, HomeBlock[]>;
  hidden: HomeBlock[];
}

export const DEFAULT_HOME_LAYOUT: HomeLayout = {
  zones: {
    top: ["chat", "overview"],
    main: ["now", "recent"],
    side: ["bots", "repoStatus", "limits", "commsPending", "agentStats", "agents"],
  },
  hidden: [],
};



/** Confere o que veio do armazenamento: sem repetidos nem desconhecidos, e blocos novos no lugar padrão. */
export function readHomeLayout(raw: unknown, extras: HomeBlock[] = []): HomeLayout {
  const known = new Set<HomeBlock>([...HOME_BLOCKS, ...extras]);
  const isBlock = (value: unknown): value is HomeBlock => known.has(value as HomeBlock);
  const value = (raw ?? {}) as Partial<{ zones: Partial<Record<string, unknown>>; hidden: unknown }>;
  const seen = new Set<HomeBlock>();
  const zones = {} as Record<HomeZone, HomeBlock[]>;
  for (const zone of HOME_ZONES) {
    const list = Array.isArray(value.zones?.[zone]) ? (value.zones[zone] as unknown[]) : [];
    zones[zone] = list.filter((block): block is HomeBlock => {
      if (!isBlock(block) || seen.has(block)) return false;
      seen.add(block);
      return true;
    });
  }
  for (const zone of HOME_ZONES) {
    for (const block of DEFAULT_HOME_LAYOUT.zones[zone]) {
      if (!seen.has(block)) zones[zone].push(block);
    }
  }
  zones.side.unshift(...extras.filter((block) => !seen.has(block)));
  const hidden = Array.isArray(value.hidden) ? [...new Set(value.hidden.filter(isBlock))] : [];
  return { zones, hidden };
}

export function useHomeLayout(extras: HomeBlock[] = []) {
  const [stored, setStored] = usePersistentState<unknown>(`${PREFIX}home`, null);
  const layout = readHomeLayout(stored, extras);
  return [layout, (next: HomeLayout | null) => setStored(next && keepAbsentPlugins(stored, next, extras))] as const;
}

/**
 * Guarda de volta os blocos de plugin que estavam salvos mas não estão na tela agora (plugin desligado, lista
 * ainda carregando): sem isso, salvar o layout nessa hora perderia a posição e o "escondido" deles.
 */
export function keepAbsentPlugins(raw: unknown, next: HomeLayout, extras: HomeBlock[]): HomeLayout {
  const value = (raw ?? {}) as Partial<{ zones: Partial<Record<string, unknown>>; hidden: unknown }>;
  const present = new Set<unknown>([...extras, ...HOME_ZONES.flatMap((zone) => next.zones[zone]), ...next.hidden]);
  const absent = (list: unknown): HomeBlock[] => (Array.isArray(list) ? list : []).filter(
    (block): block is HomeBlock => typeof block === "string" && block.startsWith("plugin.") && !present.has(block));
  const zones = { ...next.zones };
  for (const zone of HOME_ZONES) zones[zone] = [...next.zones[zone], ...absent(value.zones?.[zone])];
  return { zones, hidden: [...next.hidden, ...absent(value.hidden)] };
}

/** Detalhes da conversa (ambiente, contexto, alterações, subtarefas) abertos ou recolhidos, na tarefa e no chat. */
export function useConversationDetailsOpen() {
  const { detailsOpen } = useUserSettings();
  const update = useUpdateUserSettings();
  return [detailsOpen, (open: boolean) => update({ detailsOpen: open })] as const;
}

/** Detalhes da sessão local (ambiente, uso, alterações, servidores) abertos ou recolhidos. */
export function useSessionDetailsOpen() {
  return usePersistentState(`${PREFIX}sessionDetails`, true);
}
