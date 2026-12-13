// Apresentação das fontes de work items. O provedor é um id de texto: `github` e `azure_devops` (as
// embutidas) têm ícone, cor, número e textos próprios; qualquer outro (a fonte de um plugin) usa o padrão
// neutro, com o nome vindo do daemon (`IntegrationInfo.name`) e o número igual ao id do item.
import type { TFunction } from "i18next";
import type { BuiltinProvider, IntegrationInfo, IntegrationProvider } from "@/api";
import { INTEGRATION_BRAND, type Brand } from "./brands";

/** Formato do id de uma fonte (o mesmo do daemon). */
export const PROVIDER_ID = /^[a-z][a-z0-9_-]{1,31}$/;

interface BuiltinPresentation {
  /** Nome da fonte (`GitHub`). */
  name: string;
  /** Rótulo do item de origem (`Issue do GitHub`). */
  label: string;
  /** Ação de comentar na origem. */
  comment: string;
  /** Título do board da fonte no painel da sprint. */
  board: string;
}

const BUILTIN: Record<BuiltinProvider, BuiltinPresentation> = {
  github: {
    name: "workItems.provider.github",
    label: "workItems.label.github",
    comment: "sourceComment.open.github",
    board: "itemsBoard.title.github",
  },
  azure_devops: {
    name: "workItems.provider.azure_devops",
    label: "workItems.label.azure_devops",
    comment: "sourceComment.open.azure_devops",
    board: "itemsBoard.title.azure_devops",
  },
};

export function isBuiltinProvider(provider: string): provider is BuiltinProvider {
  return Object.hasOwn(BUILTIN, provider);
}

const builtin = (provider: IntegrationProvider) => (isBuiltinProvider(provider) ? BUILTIN[provider] : null);

/** Cor da fonte: a marca das embutidas, a neutra do tema nas outras. */
export function sourceBrand(provider: IntegrationProvider): Brand {
  return isBuiltinProvider(provider) ? INTEGRATION_BRAND[provider] : "other";
}

/** Nome da fonte: o traduzido das embutidas; nas outras, o que o daemon mandou (ou o id). */
export function sourceName(t: TFunction, provider: IntegrationProvider, info?: Pick<IntegrationInfo, "name"> | null) {
  const known = builtin(provider);
  return known ? t(known.name) : info?.name || provider;
}

/** Rótulo do item de origem de uma tarefa. */
export function sourceItemLabel(t: TFunction, provider: IntegrationProvider) {
  const known = builtin(provider);
  return known ? t(known.label) : t("workItems.label.other");
}

/** Texto da ação de comentar na origem. */
/** A chave i18n de "comentar no item" da fonte. */
export function sourceCommentKey(provider: IntegrationProvider) {
  return builtin(provider)?.comment ?? "sourceComment.open.other";
}

export function sourceCommentLabel(t: TFunction, provider: IntegrationProvider) {
  return t(sourceCommentKey(provider));
}

/** Título do board da fonte no painel da sprint do quadro. */
export function sourceBoardTitle(t: TFunction, provider: IntegrationProvider, info?: Pick<IntegrationInfo, "name"> | null) {
  const known = builtin(provider);
  return known ? t(known.board) : t("itemsBoard.title.other", { name: sourceName(t, provider, info) });
}

/** `#12` (GitHub), `Bug 345` ou `#345` (Azure DevOps); numa outra fonte, o próprio id (`PROJ-12`). */
export function itemNumber(provider: IntegrationProvider, id: string, kind?: string | null) {
  if (provider === "azure_devops" && kind) return `${kind} ${id}`;
  return isBuiltinProvider(provider) ? `#${id}` : id;
}

/** Um item reconhecido no endereço: a fonte, o número e onde ele mora (organização ou repositório). */
export interface ItemLink {
  provider: BuiltinProvider;
  id: string;
  home: string;
}

function parseUrl(raw: string): URL | null {
  try {
    const url = new URL(raw.trim());
    return url.protocol === "https:" || url.protocol === "http:" ? url : null;
  } catch {
    return null;
  }
}

/** Onde os itens do endereço moram: no Azure DevOps a organização (os números são dela), no GitHub o repositório. */
export function itemHome(provider: IntegrationProvider, raw: string): string | null {
  const url = parseUrl(raw);
  if (!url) return null;
  const host = url.host.toLowerCase();
  const [first, second] = url.pathname.split("/").filter(Boolean);
  if (provider === "azure_devops") {
    if (host.endsWith(".visualstudio.com")) return `azure/${host.slice(0, -".visualstudio.com".length)}`;
    return host === "dev.azure.com" && first ? `azure/${first.toLowerCase()}` : null;
  }
  if (provider === "github") return first && second ? `${host}/${first}/${second}`.toLowerCase() : null;
  return null;
}

/** O item de um link do Azure DevOps (`/_workitems/edit/1`, ou um board com `?workitem=1`) ou de uma issue. */
export function parseItemLink(raw: string): ItemLink | null {
  const url = parseUrl(raw);
  if (!url) return null;
  const azure = itemHome("azure_devops", raw);
  if (azure) {
    const id = /\/_workitems\/edit\/(\d+)/.exec(url.pathname)?.[1] ?? /^\d+$/.exec(url.searchParams.get("workitem") ?? "")?.[0];
    return id ? { provider: "azure_devops", id, home: azure } : null;
  }
  const id = /^\/[^/]+\/[^/]+\/issues\/(\d+)\/?$/.exec(url.pathname)?.[1];
  const home = itemHome("github", raw);
  return id && home ? { provider: "github", id, home } : null;
}

/** A fonte do projeto em que o link mora; `null` se for de outra organização ou repositório. */
export function sourceOfLink<T extends Pick<IntegrationInfo, "provider" | "url">>(link: ItemLink, sources: readonly T[]): T | null {
  return sources.find((s) => s.provider === link.provider && itemHome(s.provider, s.url) === link.home) ?? null;
}

/** Como a fonte mostra o comentário publicado: o Azure DevOps recebe texto puro; as de plugin, não há como saber. */
export function commentFormat(provider: IntegrationProvider): "markdown" | "plain" {
  return provider === "github" ? "markdown" : "plain";
}

/**
 * O destino fecha o item? Pede confirmação antes de mudar. No GitHub é `closed`; nas outras fontes, um
 * nome de estado encerrado comum (Closed, Done, Removed, Resolved, Completed, Fechado, Concluído...).
 */
export function closesItem(provider: IntegrationProvider, state: { id: string; label: string }) {
  if (provider === "github") return state.id === "closed";
  const closed = /closed|done|removed|resolved|complete|cancel|fechad|conclu|finaliz|removid|resolvid/i;
  return closed.test(state.id) || closed.test(state.label);
}
