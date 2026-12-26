// Apresentação das fontes de work items. O comportamento de cada uma (número, estados que fecham, formato do comentário,
// endereços) vem do provedor (`lib/providers.ts`). Aqui ficam só a cor e os textos das fontes que o app conhece pelo nome;
// qualquer outra usa o padrão neutro, com o nome vindo do daemon (`IntegrationInfo.name`).
import type { TFunction } from "i18next";
import type { IntegrationInfo, IntegrationProvider } from "@/api";
import type { Brand } from "./brands";
import { itemHome, providerOf, type ItemLink } from "./providers";

export { itemHome, parseItemLink, type ItemLink } from "./providers";

/** Formato do id de uma fonte (o mesmo do daemon). */
export const PROVIDER_ID = /^[a-z][a-z0-9_-]{1,31}$/;

interface Presentation {
  brand: Brand;
  /** Nome da fonte (`GitHub`). */
  name: string;
  /** Rótulo do item de origem (`Issue do GitHub`). */
  label: string;
  /** Ação de comentar na origem. */
  comment: string;
  /** Título do board da fonte no painel da sprint. */
  board: string;
}

const KNOWN: Record<string, Presentation> = {
  github: {
    brand: "github",
    name: "workItems.provider.github",
    label: "workItems.label.github",
    comment: "sourceComment.open.github",
    board: "itemsBoard.title.github",
  },
  azure_devops: {
    brand: "azure",
    name: "workItems.provider.azure_devops",
    label: "workItems.label.azure_devops",
    comment: "sourceComment.open.azure_devops",
    board: "itemsBoard.title.azure_devops",
  },
};

const presentation = (provider: IntegrationProvider) => (Object.hasOwn(KNOWN, provider) ? KNOWN[provider]! : null);

/** Cor da fonte: a marca das conhecidas, a neutra do tema nas outras. */
export function sourceBrand(provider: IntegrationProvider): Brand {
  return presentation(provider)?.brand ?? "other";
}

/** Nome da fonte: o traduzido das conhecidas; nas outras, o que o daemon mandou (ou o id). */
export function sourceName(t: TFunction, provider: IntegrationProvider, info?: Pick<IntegrationInfo, "name"> | null) {
  const known = presentation(provider);
  return known ? t(known.name) : info?.name || providerOf(provider)?.label || provider;
}

/** Rótulo do item de origem de uma tarefa. */
export function sourceItemLabel(t: TFunction, provider: IntegrationProvider) {
  const known = presentation(provider);
  return known ? t(known.label) : t("workItems.label.other");
}

/** A chave i18n de "comentar no item" da fonte. */
export function sourceCommentKey(provider: IntegrationProvider) {
  return presentation(provider)?.comment ?? "sourceComment.open.other";
}

export function sourceCommentLabel(t: TFunction, provider: IntegrationProvider) {
  return t(sourceCommentKey(provider));
}

/** Título do board da fonte no painel da sprint do quadro. */
export function sourceBoardTitle(t: TFunction, provider: IntegrationProvider, info?: Pick<IntegrationInfo, "name"> | null) {
  const known = presentation(provider);
  return known ? t(known.board) : t("itemsBoard.title.other", { name: sourceName(t, provider, info) });
}

/** O nome do que a fonte lista: o da fonte que o app conhece (`Issue do GitHub`), ou o nome dela. */
export function sourceTitle(t: TFunction, provider: IntegrationProvider, info?: Pick<IntegrationInfo, "name"> | null) {
  return presentation(provider) ? sourceItemLabel(t, provider) : sourceName(t, provider, info);
}

/** `#12`, ou `Bug 345` quando a fonte tem tipos; numa de id próprio, o id (`PROJ-12`). */
export function itemNumber(provider: IntegrationProvider, id: string, kind?: string | null) {
  if (!providerOf(provider)?.work_items.numeric_ids) return id;
  return kind ? `${kind} ${id}` : `#${id}`;
}

/** A fonte do projeto em que o link mora; `null` se for de outra organização ou repositório. */
export function sourceOfLink<T extends Pick<IntegrationInfo, "provider" | "url">>(link: ItemLink, sources: readonly T[]): T | null {
  return sources.find((s) => s.provider === link.provider && itemHome(s.provider, s.url) === link.home) ?? null;
}

/** Como a fonte mostra o comentário publicado. Sem saber, texto puro. */
export function commentFormat(provider: IntegrationProvider): "markdown" | "plain" {
  return providerOf(provider)?.work_items.markdown_comments ? "markdown" : "plain";
}

/**
 * O destino fecha o item? Pede confirmação antes de mudar. Vale o que o provedor declara; sem isso, um nome de estado
 * encerrado comum (Closed, Done, Removed, Resolved, Completed, Fechado, Concluído...).
 */
export function closesItem(provider: IntegrationProvider, state: { id: string; label: string }) {
  const declared = providerOf(provider)?.work_items.closed_states ?? [];
  if (declared.length > 0) return declared.includes(state.id);
  const closed = /closed|done|removed|resolved|complete|cancel|fechad|conclu|finaliz|removid|resolvid/i;
  return closed.test(state.id) || closed.test(state.label);
}
