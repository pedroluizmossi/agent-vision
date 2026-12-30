// O que o painel do Navegador pede ao plugin, nos dois modos: histórico, ícones, tamanho de tela e o elemento apontado.
import { useEffect, useRef, useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import i18next from "i18next";
import { api } from "@/api";

export async function callBrowser<T = Record<string, unknown>>(pluginId: string, tool: string, args: Record<string, unknown> = {}): Promise<T> {
  const res = await api.mcpAppCall("plugin", pluginId, tool, args);
  const content = Array.isArray(res.content) ? (res.content as { text?: string }[]) : [];
  if (res.isError) throw new Error(content[0]?.text || i18next.t("nativeBrowser.error"));
  if (res.structuredContent && typeof res.structuredContent === "object") return res.structuredContent as T;
  const raw = content[0]?.text;
  return (raw ? JSON.parse(raw) : {}) as T;
}

export type DeviceSize = [width: number, height: number];

export interface BrowserTab {
  id: string;
  title: string;
  url: string;
  active: boolean;
  loading?: boolean;
  /** As tarefas que trabalham nesta aba. */
  tasks?: string[];
  /** O ícone do site, em `data:`. No modo web, o painel pede ao plugin. */
  icon?: string | null;
  device?: DeviceSize | null;
}

/** A aba sem página: no lugar dela aparece a tela inicial. */
export const isBlank = (tab: { url: string } | undefined) => !tab || !tab.url || tab.url === "about:blank";

export interface VisitedPage {
  url: string;
  title: string;
}

export const HISTORY_KEY = ["browser-history"] as const;

export function useBrowserHistory(pluginId: string, query: string, limit: number, enabled = true) {
  return useQuery({
    queryKey: [...HISTORY_KEY, pluginId, query, limit],
    queryFn: async () => (await callBrowser<{ pages?: VisitedPage[] }>(pluginId, "app_history", { query, limit })).pages ?? [],
    enabled,
    retry: false,
    staleTime: 0,
    placeholderData: keepPreviousData,
  });
}

/** Conta ao plugin cada página que o usuário abre. As que ele pede pela barra no modo web o plugin já guarda, e não se repetem. */
export function useVisits(pluginId: string, tabs: BrowserTab[]) {
  const seen = useRef(new Map<string, string>());
  useEffect(() => {
    const open = new Set(tabs.map((tab) => tab.id));
    for (const id of seen.current.keys()) if (!open.has(id)) seen.current.delete(id);
    for (const { id, url, title, loading } of tabs) {
      if (loading || !/^https?:/.test(url) || !title) continue;
      const visit = url + "\n" + title;
      if (seen.current.get(id) === visit) continue;
      seen.current.set(id, visit);
      callBrowser(pluginId, "app_visit", { url, title }).catch(() => {});
    }
  }, [pluginId, tabs]);
}

/** Um endereço "blob:" para a imagem: a CSP do app não aceita "data:" numa <img>. */
export function useImageUrl(base64: string | null | undefined, mime: string): string | undefined {
  const [url, setUrl] = useState<string>();
  useEffect(() => {
    if (!base64) {
      setUrl(undefined);
      return;
    }
    let next: string;
    try {
      next = URL.createObjectURL(blobOf(base64, mime));
    } catch {
      // Quem manda o ícone é a página: um base64 inválido fica sem imagem, em vez de derrubar o painel.
      setUrl(undefined);
      return;
    }
    setUrl(next);
    return () => URL.revokeObjectURL(next);
  }, [base64, mime]);
  return url;
}

export function blobOf(base64: string, mime: string): Blob {
  return new Blob([Uint8Array.from(atob(base64), (c) => c.charCodeAt(0))], { type: mime });
}

export interface PickedElement {
  selector: string;
  name: string;
  text: string;
  html: string;
  url: string;
  title: string;
}

export interface Picked {
  tab: string;
  element: PickedElement;
  image: { data: string; mime: string } | null;
}

const PICK_INTERVAL = 250;

/** Apontar um elemento da página: `start` liga na aba, e `picked` chega quando o usuário clica num. */
export function usePicker(pluginId: string, onError: (message: string) => void) {
  const [tab, setTab] = useState<string | null>(null);
  const [picked, setPicked] = useState<Picked | null>(null);
  const fail = useRef(onError);
  fail.current = onError;
  useEffect(() => {
    if (!tab) return;
    let timer: number | undefined;
    let over = false;
    // A página tirou a camada sozinha, ou ela nunca chegou lá.
    let settled = false;
    const stop = (message?: string) => {
      settled = true;
      if (over) return;
      if (message) fail.current(message);
      setTab(null);
    };
    const poll = async () => {
      try {
        const now = await callBrowser<{ state: string; element?: PickedElement; image?: Picked["image"] }>(pluginId, "app_pick", { id: tab, action: "poll" });
        if (over) return;
        if (now.state === "waiting") timer = window.setTimeout(poll, PICK_INTERVAL);
        else {
          if (now.state === "done" && now.element) setPicked({ tab, element: now.element, image: now.image ?? null });
          stop();
        }
      } catch (e) {
        stop(e instanceof Error ? e.message : String(e));
      }
    };
    const started = callBrowser(pluginId, "app_pick", { id: tab, action: "start" });
    started.then(() => !over && void poll(), (e: unknown) => stop(e instanceof Error ? e.message : String(e)));
    return () => {
      over = true;
      window.clearTimeout(timer);
      if (!settled) void started.then(() => callBrowser(pluginId, "app_pick", { id: tab, action: "cancel" })).catch(() => {});
    };
  }, [pluginId, tab]);
  return {
    picking: tab,
    picked,
    start: (id: string) => {
      setPicked(null);
      setTab(id);
    },
    cancel: () => setTab(null),
    clear: () => setPicked(null),
  };
}

export interface Recording {
  name: string;
  seconds: number;
  kb: number;
}

/** O GIF inteiro. Ele vem em pedaços: a resposta de uma ferramenta tem teto. */
export async function loadRecording(pluginId: string, name: string): Promise<Blob> {
  const parts: Blob[] = [];
  for (let offset: number | null = 0; offset !== null;) {
    const part: { data: string; next: number | null } = await callBrowser(pluginId, "app_recording", { name, offset });
    parts.push(blobOf(part.data, "image/gif"));
    offset = part.next;
  }
  return new Blob(parts, { type: "image/gif" });
}

const MAX_RECORDING = 120;

/**
 * Gravar uma aba. Parada a gravação, o GIF fica em "done" até o usuário decidir o que fazer com ele. Quem grava é o plugin: o painel que
 * saiu da tela e voltou pergunta pela gravação da aba à vista, e termina a que chegou ao tempo máximo.
 */
export function useRecorder(pluginId: string, tabs: BrowserTab[], onError: (message: string) => void) {
  const [now, setNow] = useState<{ tab: string; until: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<{ recording: Recording; gif: Blob } | null>(null);
  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    try {
      await work();
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  const stop = () => run(async () => {
    if (!now) return;
    setNow(null);
    const recording = await callBrowser<Recording & Record<string, unknown>>(pluginId, "app_record", { id: now.tab, action: "stop" });
    setDone({ recording, gif: await loadRecording(pluginId, recording.name) });
  });
  const finish = useRef(stop);
  finish.current = stop;

  const active = tabs.find((tab) => tab.active);
  const asked = now || !active || isBlank(active) ? undefined : active.id;
  useEffect(() => {
    if (!asked) return;
    let over = false;
    callBrowser<{ recording?: number | null }>(pluginId, "app_record", { id: asked, action: "status" })
      .then(({ recording }) => {
        if (!over && typeof recording === "number") setNow({ tab: asked, until: Date.now() + (MAX_RECORDING - recording) * 1000 });
      })
      .catch(() => {});
    return () => {
      over = true;
    };
  }, [pluginId, asked]);

  // A aba fechou, e a gravação foi com ela.
  const gone = !!now && !tabs.some((tab) => tab.id === now.tab);
  useEffect(() => {
    if (gone) setNow(null);
  }, [gone]);
  useEffect(() => {
    if (!now) return;
    const timer = window.setTimeout(() => void finish.current(), Math.max(0, now.until - Date.now()));
    return () => window.clearTimeout(timer);
  }, [now]);

  return {
    tab: now?.tab ?? null,
    busy,
    done,
    clear: () => setDone(null),
    start: (id: string) => run(async () => {
      setDone(null);
      await callBrowser(pluginId, "app_record", { id, action: "start" });
      setNow({ tab: id, until: Date.now() + MAX_RECORDING * 1000 });
    }),
    stop,
  };
}
