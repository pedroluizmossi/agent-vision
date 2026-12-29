// Apresentação das fontes de work items. Tudo vem do provedor (`lib/providers.ts`): o comportamento (número, estados que
// fecham, formato do comentário, endereços) e a aparência que o plugin declara em `[provides.work_items.appearance]`.
// O que ele não declara usa o padrão neutro. Nada aqui cita uma fonte pelo nome.
import type { TFunction } from "i18next";
import type { IntegrationInfo, IntegrationProvider, ItemColor, ItemIcon, ItemTexts } from "@/api";
import type { Brand } from "./brands";
import i18n from "./i18n";
import { itemHome, providerOf, type ItemLink } from "./providers";

export { itemHome, parseItemLink, type ItemLink } from "./providers";

/** Formato do id de uma fonte (o mesmo do daemon). */
export const PROVIDER_ID = /^[a-z][a-z0-9_-]{1,31}$/;

/** As cores que um plugin pode pedir, nas marcas que já passam no contraste de todos os temas (`theme-contrast.test.ts`). */
const COLORS: Record<ItemColor, Brand> = {
  neutral: "other",
  purple: "github",
  blue: "azure",
  cyan: "openai",
  orange: "mistral",
  red: "groq",
  pink: "omp",
};

// Um daemon anterior não manda a aparência.
const appearance = (provider: IntegrationProvider) => providerOf(provider)?.work_items.appearance;

/** O texto da fonte no idioma do app; sem ele em português, o inglês. `undefined`: o plugin não o declarou. */
function declared(provider: IntegrationProvider, key: keyof ItemTexts): string | undefined {
  const labels = appearance(provider)?.labels;
  const own = i18n.resolvedLanguage?.startsWith("pt") ? labels?.pt[key] : undefined;
  return own ?? labels?.en[key] ?? undefined;
}

/** Cor da fonte: a que o plugin escolheu, ou a neutra do tema. */
export function sourceBrand(provider: IntegrationProvider): Brand {
  return COLORS[appearance(provider)?.color ?? "neutral"] ?? "other";
}

/** Ícone dos itens da fonte (`ProviderIcon`). */
export function sourceIcon(provider: IntegrationProvider): ItemIcon {
  return appearance(provider)?.icon ?? "list";
}

/** Nome da fonte: o que o daemon mandou, o do provedor ou o id. */
export function sourceName(provider: IntegrationProvider, info?: Pick<IntegrationInfo, "name"> | null) {
  return info?.name || providerOf(provider)?.label || provider;
}

/** Rótulo do item de origem de uma tarefa (`Issue do GitHub`). */
export function sourceItemLabel(t: TFunction, provider: IntegrationProvider) {
  return declared(provider, "item") ?? t("workItems.label.other");
}

/** A ação de comentar no item da fonte, como ela a chama; `undefined` usa a genérica. */
export function sourceCommentText(provider: IntegrationProvider) {
  return declared(provider, "comment");
}

export function sourceCommentLabel(t: TFunction, provider: IntegrationProvider) {
  return sourceCommentText(provider) ?? t("sourceComment.open.other");
}

/** Título do board da fonte no painel da sprint do quadro. */
export function sourceBoardTitle(t: TFunction, provider: IntegrationProvider, info?: Pick<IntegrationInfo, "name"> | null) {
  return declared(provider, "board") ?? t("itemsBoard.title.other", { name: sourceName(provider, info) });
}

/** O nome do que a fonte lista: o que ela declara (`Issue do GitHub`), ou o nome dela. */
export function sourceTitle(provider: IntegrationProvider, info?: Pick<IntegrationInfo, "name"> | null) {
  return declared(provider, "item") ?? sourceName(provider, info);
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
