import { tauriCore } from "@/lib/sessions";
import type { BrowserLinks } from "@/lib/browser-address";

export function externalHttpsUrl(url: string | null): URL | null {
  if (!url) return null;
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" && !parsed.username && !parsed.password ? parsed : null;
  } catch {
    return null;
  }
}

/** O Navegador do app, quando há um que mostre a página na janela (`useLinksInBrowser`). */
let inApp: { open: (url: string) => Promise<void>; links: BrowserLinks } | null = null;
export const setInAppBrowser = (next: typeof inApp) => { inApp = next; };

function isLocal(url: string) {
  try {
    const { hostname } = new URL(url);
    return /^(localhost|127(\.\d+){3}|\[::1\])$/.test(hostname) || hostname.endsWith(".localhost");
  } catch {
    return false;
  }
}

function canOpenInApp(url: string) {
  if (!inApp || !/^https?:/i.test(url)) return false;
  // Atrás de um diálogo aberto o painel não apareceria. A confirmação do link não conta: ela fecha com o clique.
  if (document.querySelector('[data-slot="dialog-content"]:not([data-link-confirm]), [data-slot="alert-dialog-content"]')) return false;
  return true;
}

/** O link abre no Navegador do app num clique sem Ctrl. */
export function prefersInApp(url: string) {
  return canOpenInApp(url) && (inApp!.links === "all" || (inApp!.links === "local" && isLocal(url)));
}

function belongsInApp(url: string) {
  if (!canOpenInApp(url)) return false;
  const preferred = prefersInApp(url);
  // Ctrl (ou Cmd) no clique vai para o outro lugar. O evento em curso evita passar por todos os botões que abrem um link.
  const click = window.event;
  return click instanceof MouseEvent && (click.ctrlKey || click.metaKey) ? !preferred : preferred;
}

/** Abre um link (issue, PR, porta de um serviço) no Navegador do app ou no do sistema, como o usuário escolheu. */
export function openExternal(url: string): Promise<void> {
  if (!belongsInApp(url)) return openInSystem(url);
  return inApp!.open(url).catch((e: unknown) => {
    console.warn("o link vai para o navegador do sistema:", e);
    return openInSystem(url);
  });
}

/** Abre no navegador do sistema, qualquer que seja a preferência. */
export function openInSystem(url: string): Promise<void> {
  const core = tauriCore();
  if (core) return core.invoke<void>("open_url", { url });
  window.open(url, "_blank", "noopener,noreferrer");
  return Promise.resolve();
}
