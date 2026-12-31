// O Navegador dentro da janela do app desktop: cada aba é uma webview do CEF, que o shell (`src-tauri/src/browser.rs`) põe sobre
// o lugar que `NativeBrowser.tsx` reserva. No navegador comum nada disto existe, e a tela é a que o plugin desenha.
import { useEffect } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type PluginInfo } from "@/api";
import type { BrowserLinks } from "@/lib/browser-address";
import type { BrowserTab, DeviceSize } from "@/lib/browser-plugin";
import { setInAppBrowser } from "@/lib/links";
import { openMcpAppInSidePanel } from "@/lib/mcp-apps";
import { tauri } from "@/lib/tauri";

export interface NativeTab extends BrowserTab {
  loading: boolean;
  /** Só a aba ativa diz. */
  can_back: boolean;
  can_forward: boolean;
  tasks: string[];
  icon: string | null;
  device: DeviceSize | null;
}

/** O lugar do painel na janela, em pixels físicos. */
export interface NativePlace {
  x: number;
  y: number;
  width: number;
  height: number;
}

const TABS_KEY = ["native-browser"] as const;
/** Aviso do shell: uma aba abriu, fechou ou mudou. */
export const NATIVE_BROWSER_CHANGED = "av://browser";

function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const desktop = tauri();
  if (!desktop) return Promise.reject(new Error("só no app desktop"));
  return desktop.core.invoke<T>(command, args);
}

export const nativeBrowser = {
  place: (place: NativePlace | null) => invoke<void>("browser_place", { place }),
  raise: () => invoke<void>("browser_raise"),
  devtools: (id: string) => invoke<void>("browser_devtools", { id }),
  open: (url?: string) => invoke<string>("browser_open", { url: url ?? null }),
  go: (target: { url: string } | { action: "back" | "forward" | "reload" | "stop" }) =>
    invoke<void>("browser_go", { url: null, action: null, ...target }),
  select: (id: string) => invoke<void>("browser_select", { id }),
  close: (id: string) => invoke<void>("browser_close", { id }),
};

export function useNativeTabs() {
  const client = useQueryClient();
  useEffect(() => {
    let stop: (() => void) | undefined;
    let disposed = false;
    void tauri()?.event?.listen(NATIVE_BROWSER_CHANGED, () => void client.invalidateQueries({ queryKey: TABS_KEY })).then((unlisten) => {
      if (disposed) unlisten();
      else stop = unlisten;
    });
    return () => {
      disposed = true;
      stop?.();
    };
  }, [client]);
  // Uma página que troca de endereço sem carregar de novo não avisa: por isso a releitura.
  return useQuery({ queryKey: TABS_KEY, queryFn: () => invoke<NativeTab[]>("browser_tabs"), refetchInterval: 1500, retry: false });
}

/** O plugin ligado cuja tela é o navegador da janela. */
export function nativeBrowserPlugin(plugins: PluginInfo[] | undefined): string | undefined {
  return plugins?.find((p) => p.embedded && p.status === "enabled" && p.actions?.some((a) => a.native_browser))?.id;
}

/**
 * Entrega ao plugin o controle das abas da janela, para os agents usarem as mesmas que o usuário vê. Repete quando o daemon volta
 * ou o plugin é religado. Desligada a preferência, o plugin volta ao navegador dele.
 */
export function useNativeBrowserLink(plugins: PluginInfo[] | undefined, wanted: boolean, online: boolean) {
  const plugin = nativeBrowserPlugin(plugins);
  useEffect(() => {
    if (!plugin || !online || !tauri()) return;
    let stale = false;
    const link = async () => {
      const endpoint = wanted ? await invoke<string>("browser_endpoint") : "";
      if (!stale) await api.mcpAppCall("plugin", plugin, "app_attach", { endpoint });
    };
    // Sem o controle, o painel continua servindo ao usuário, e os agents usam o navegador sem janela.
    link().catch((e: unknown) => console.warn("navegador da janela:", e));
    return () => {
      stale = true;
    };
  }, [plugin, wanted, online]);
}

/** Abre o endereço e mostra o painel. A aba do usuário que já está nele volta à frente, em vez de abrir outra igual. */
async function openInPanel(plugin: string, url: string) {
  const { href } = new URL(url);
  const open = (await invoke<NativeTab[]>("browser_tabs")).find((tab) => tab.url === href && !tab.tasks.length);
  const id = open?.id ?? await nativeBrowser.open(href);
  if (open) await nativeBrowser.select(id);
  openMcpAppInSidePanel(plugin, { content: [{ type: "text", text: JSON.stringify({ meta: { id } }) }] });
}

/** Os links do app abrem no Navegador. Só com a página na janela: em imagens, a aba do navegador em que a interface já está é melhor. */
export function useLinksInBrowser(plugins: PluginInfo[] | undefined, wanted: boolean, links: BrowserLinks, online: boolean) {
  const plugin = nativeBrowserPlugin(plugins);
  useEffect(() => {
    if (!plugin || !wanted || !online || !tauri()) return;
    setInAppBrowser({ links, open: (url) => openInPanel(plugin, url) });
    return () => setInAppBrowser(null);
  }, [plugin, wanted, links, online]);
}
