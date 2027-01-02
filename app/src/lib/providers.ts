// Os provedores (`GET /api/providers`): os plugins que atendem issues, pull requests, CI... As telas perguntam pela
// capacidade ou por uma regra daqui, nunca pelo nome do serviço. A lista vive no cache do Query; até ela chegar valem os
// oficiais, que já vêm com o app (`bindings/providers.json`, gerado dos manifestos).
import { useQuery } from "@tanstack/react-query";
import { api, type Capability, type ConversationLink, type IntegrationProvider, type Provider } from "@/api";
import official from "@/bindings/providers.json";
import { keys, queryClient } from "./daemon/cache";

const OFFICIAL = official as Provider[];

/** Quem mostra algo que depende destas regras a chama, para se redesenhar quando a lista chega ou muda. A raiz do app a
 *  mantém viva. */
export function useProviders(enabled = true) {
  return useQuery({ queryKey: keys.providers, queryFn: api.providers, retry: false, enabled });
}

/** O que se sabe do provedor agora, para as regras puras. `null`: nenhum plugin o atende. */
export function providerOf(id: IntegrationProvider): Provider | null {
  const list = queryClient.getQueryData<Provider[]>(keys.providers) ?? OFFICIAL;
  return list.find((p) => p.id === id) ?? null;
}

function all(): Provider[] {
  return queryClient.getQueryData<Provider[]>(keys.providers) ?? OFFICIAL;
}

export const offers = (provider: Provider, capability: Capability) => provider.enabled && provider.capabilities.includes(capability);

// ------------------------------------------------------- regras de endereço
// O mesmo que `crates/core/src/providers/rules.rs`, que decide; aqui só para mostrar e reconhecer um link colado.

type Parts = Record<string, string>;

const captured = (pattern: string) => /^\{(\w+)\}$/.exec(pattern)?.[1];
const segments = (path: string) => path.split("/").filter(Boolean);

function matchHost(pattern: string, host: string): Parts | null {
  if (pattern === "*") return { host };
  const wanted = pattern.split(".");
  const found = host.split(".");
  if (wanted.length !== found.length) return null;
  const parts: Parts = { host };
  for (const [at, label] of wanted.entries()) {
    const name = captured(label);
    if (name) parts[name] = found[at]!;
    else if (label.toLowerCase() !== found[at]) return null;
  }
  return parts;
}

/** Casa o começo do caminho; com `exact`, o caminho inteiro. */
function matchPath(pattern: string, path: string, exact = false): Parts | null {
  const wanted = segments(pattern);
  const found = segments(path);
  if (found.length < wanted.length || (exact && found.length !== wanted.length)) return null;
  const parts: Parts = {};
  for (const [at, segment] of wanted.entries()) {
    const name = captured(segment);
    if (!name) {
      if (segment.toLowerCase() !== found[at]!.toLowerCase()) return null;
    } else if (name === "id" && !/^\d+$/.test(found[at]!)) {
      return null;
    } else {
      parts[name] = found[at]!;
    }
  }
  return parts;
}

const fill = (template: string, parts: Parts) => template.replace(/\{(\w+)\}/g, (all, name: string) => parts[name] ?? all);

function parseUrl(raw: string): URL | null {
  try {
    const url = new URL(raw.trim());
    return url.protocol === "https:" || url.protocol === "http:" ? url : null;
  } catch {
    return null;
  }
}

/** `any`: as regras que valem para qualquer host (`*`), que só entram quando nenhuma com o host escrito casou. */
function placeOf(provider: Provider, url: URL, any?: boolean) {
  for (const rule of provider.rules.places) {
    if (any !== undefined && any !== (rule.host === "*")) continue;
    const host = matchHost(rule.host, url.host.toLowerCase());
    const path = host && matchPath(rule.path, url.pathname);
    if (host && path) return { rule, home: fill(rule.homes[0]!, { ...path, ...host }).toLowerCase() };
  }
  return null;
}

/** Onde os itens do endereço moram (o repositório, a organização), numa chave para comparar. */
export function itemHome(provider: IntegrationProvider, raw: string): string | null {
  const url = parseUrl(raw);
  const known = providerOf(provider);
  return (url && known && placeOf(known, url)?.home) || null;
}

/** Um item reconhecido no endereço: a fonte, o número e onde ele mora. */
export interface ItemLink {
  provider: IntegrationProvider;
  id: string;
  home: string;
}

/** O item de um link colado, inclusive o de um board com o item aberto (`?workitem=1`). */
export function parseItemLink(raw: string): ItemLink | null {
  const url = parseUrl(raw);
  if (!url) return null;
  for (const any of [false, true]) {
    for (const provider of all()) {
      const place = placeOf(provider, url, any);
      for (const pattern of place?.rule.items ?? []) {
        const query = /^\?(\w+)=\{id\}$/.exec(pattern)?.[1];
        const id = query ? /^\d+$/.exec(url.searchParams.get(query) ?? "")?.[0] : matchPath(pattern, url.pathname, true)?.id;
        if (id) return { provider: provider.id, id, home: place!.home };
      }
    }
  }
  return null;
}

/** O endereço de um pull request ou de uma issue ligada à conversa; vazio se nenhum plugin o conhece. */
export function linkUrl({ provider, kind, host, owner, repo, number }: Pick<ConversationLink, "provider" | "kind" | "host" | "owner" | "repo" | "number">): string {
  const rule = providerOf(provider)?.rules.links.find((r) => r.kind === kind && matchHost(r.host, host));
  if (!rule) return "";
  const encode = (text: string) => text.split("/").map(encodeURIComponent).join("/");
  return fill(rule.web || `https://{host}/${rule.path}`, { host, owner: encode(owner), repo: encode(repo), number: String(number) });
}
