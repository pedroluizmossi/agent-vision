// O que o usuário digita na barra do Navegador: um endereço ou uma busca.

export const BROWSER_SEARCHES = ["google", "duckduckgo", "bing", "brave"] as const;
export type BrowserSearch = (typeof BROWSER_SEARCHES)[number];

/** Onde ficam as abas: em cima, numa coluna ao lado, ou nela só com os ícones. */
export const BROWSER_TABS = ["top", "side", "icons"] as const;
export type BrowserTabsPlace = (typeof BROWSER_TABS)[number];

/** Que links do app abrem no Navegador: todos, só os desta máquina (as portas dos serviços) ou nenhum. */
export const BROWSER_LINKS = ["all", "local", "system"] as const;
export type BrowserLinks = (typeof BROWSER_LINKS)[number];

export const SEARCH_LABEL: Record<BrowserSearch, string> = { google: "Google", duckduckgo: "DuckDuckGo", bing: "Bing", brave: "Brave Search" };
const SEARCH_URL: Record<BrowserSearch, string> = {
  google: "https://www.google.com/search?q=",
  duckduckgo: "https://duckduckgo.com/?q=",
  bing: "https://www.bing.com/search?q=",
  brave: "https://search.brave.com/search?q=",
};

export const searchUrl = (text: string, search: BrowserSearch) => SEARCH_URL[search] + encodeURIComponent(text.trim());

/** Tem cara de endereço? O esquema que falta é o plugin ou o app que põe (`normalize_url`). */
export function isAddress(raw: string): boolean {
  const text = raw.trim();
  if (/^https?:\/\/[^\s/]/i.test(text) || text.toLowerCase() === "about:blank") return true;
  const authority = text.split(/[/?#]/, 1)[0];
  if (!authority || /[\s@]/.test(authority) || /\s/.test(text)) return false;
  if (/^\[[\da-f:.]+\](:\d{1,5})?$/i.test(authority)) return true;
  const [, host, port] = /^([^:]+)(:\d{1,5})?$/.exec(authority) ?? [];
  if (!host) return false;
  if (port || /^(.+\.)?localhost$/i.test(host) || /^\d{1,3}(\.\d{1,3}){3}$/.test(host)) return true;
  // Um domínio: rótulos sem espaço e o último só com letras.
  return /^([\p{L}\p{N}_-]+\.)+(\p{L}{2,}|xn--[a-z\d-]+)\.?$/iu.test(host);
}

/** Para onde ir: o endereço como foi digitado, ou a busca por ele. */
export const resolveAddress = (text: string, search: BrowserSearch) => (isAddress(text) ? text.trim() : searchUrl(text, search));

/** O endereço sem o que só ocupa espaço numa lista. */
export const shortUrl = (url: string) => url.replace(/^https?:\/\/(www\.)?/i, "").replace(/\/$/, "");

/** O endereço como a barra o mostra parada: o site em destaque e o resto apagado. O `http://` de um site de fora continua à vista. */
export function addressParts(address: string): { before: string; host: string; after: string } | null {
  try {
    const { protocol, host, hostname, pathname, search, hash } = new URL(address);
    if (!host || !/^https?:$/.test(protocol)) return null;
    const local = /^(localhost|127\.|\[::1\])/.test(hostname) || hostname.endsWith(".localhost");
    return { before: protocol === "http:" && !local ? "http://" : "", host, after: (pathname === "/" ? "" : pathname) + search + hash };
  } catch {
    return null;
  }
}
