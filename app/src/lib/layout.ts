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
  "stats",
  "chat",
  "quickDelegate",
  "active",
  "attention",
  "recent",
  "projects",
  "bots",
  "repoStatus",
  "agentStats",
  "agents",
  "limits",
  "commsPending",
  "plannedWork",
] as const;
export type HomeBlock = (typeof HOME_BLOCKS)[number];

/** Zonas da visão geral: faixa de cima, coluna principal e coluna lateral. */
export const HOME_ZONES = ["top", "main", "side"] as const;
export type HomeZone = (typeof HOME_ZONES)[number];

export interface HomeLayout {
  zones: Record<HomeZone, HomeBlock[]>;
  hidden: HomeBlock[];
}

export const DEFAULT_HOME_LAYOUT: HomeLayout = {
  zones: {
    top: ["stats"],
    main: ["chat", "quickDelegate", "active", "attention", "plannedWork", "recent"],
    side: ["projects", "bots", "repoStatus", "limits", "commsPending", "agentStats", "agents"],
  },
  hidden: [],
};

const isBlock = (value: unknown): value is HomeBlock => HOME_BLOCKS.includes(value as HomeBlock);

/** Confere o que veio do armazenamento: sem repetidos nem desconhecidos, e blocos novos no lugar padrão. */
export function readHomeLayout(raw: unknown): HomeLayout {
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
  const hidden = Array.isArray(value.hidden) ? [...new Set(value.hidden.filter(isBlock))] : [];
  return { zones, hidden };
}

export function useHomeLayout() {
  const [stored, setStored] = usePersistentState<unknown>(`${PREFIX}home`, null);
  const layout = readHomeLayout(stored);
  return [layout, (next: HomeLayout | null) => setStored(next)] as const;
}

/** Detalhes da tarefa (diretório, modelo, custo, subtarefas) abertos ou recolhidos. */
export function useTaskDetailsOpen() {
  return usePersistentState(`${PREFIX}taskDetails`, true);
}

/** Detalhes da conversa (ambiente, contexto, alterações) abertos ou recolhidos na tela de chat. */
export function useChatDetailsOpen() {
  return usePersistentState(`${PREFIX}chatDetails`, true);
}

/** Detalhes da sessão local (ambiente, uso, alterações, servidores) abertos ou recolhidos. */
export function useSessionDetailsOpen() {
  return usePersistentState(`${PREFIX}sessionDetails`, true);
}
