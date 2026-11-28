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
  /** Título do board ao lado do quadro. */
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
export function sourceCommentLabel(t: TFunction, provider: IntegrationProvider) {
  const known = builtin(provider);
  return known ? t(known.comment) : t("sourceComment.open.other");
}

/** Título do board de itens ao lado do quadro. */
export function sourceBoardTitle(t: TFunction, provider: IntegrationProvider, info?: Pick<IntegrationInfo, "name"> | null) {
  const known = builtin(provider);
  return known ? t(known.board) : t("itemsBoard.title.other", { name: sourceName(t, provider, info) });
}

/** `#12` (GitHub), `Bug 345` ou `#345` (Azure DevOps); numa outra fonte, o próprio id (`PROJ-12`). */
export function itemNumber(provider: IntegrationProvider, id: string, kind?: string | null) {
  if (provider === "azure_devops" && kind) return `${kind} ${id}`;
  return isBuiltinProvider(provider) ? `#${id}` : id;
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
