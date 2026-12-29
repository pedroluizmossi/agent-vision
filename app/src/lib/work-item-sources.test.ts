import { afterEach, expect, test } from "vitest";
import type { Provider } from "@/api";
import { keys, queryClient } from "./daemon/cache";
import i18n from "./i18n";
import { providerOf } from "./providers";
import { closesItem, itemNumber, sourceBoardTitle, sourceBrand, sourceCommentLabel, sourceIcon, sourceItemLabel, sourceName, sourceTitle } from "./work-item-sources";

const language = i18n.language;
afterEach(async () => {
  queryClient.removeQueries({ queryKey: keys.providers });
  await i18n.changeLanguage(language);
});

const base = providerOf("github")!;

/** Um Jira de fora, com o que o manifesto dele declarou. */
function jira(appearance?: Provider["work_items"]["appearance"]) {
  queryClient.setQueryData<Provider[]>(keys.providers, [
    { ...base, id: "jira", plugin: "jira", label: "Jira", official: false, work_items: { ...base.work_items, appearance: appearance! } },
  ]);
}
const none = { item: null, comment: null, board: null };
const texts = () => [sourceItemLabel(i18n.t, "jira"), sourceCommentLabel(i18n.t, "jira"), sourceBoardTitle(i18n.t, "jira"), sourceTitle("jira")];

test("a aparência de uma fonte é a que o plugin declara, no idioma do app", async () => {
  jira({ icon: "board", color: "cyan", labels: {
    en: { item: "Jira ticket", comment: "Comment on the ticket", board: "Jira board" },
    pt: { item: "Ticket: Jira", comment: null, board: "Quadro do Jira" },
  } });
  expect([sourceBrand("jira"), sourceIcon("jira"), sourceName("jira")]).toEqual(["openai", "board", "Jira"]);
  await i18n.changeLanguage("pt-BR");
  // Sem o texto em português, vale o inglês.
  expect(texts()).toEqual(["Ticket: Jira", "Comment on the ticket", "Quadro do Jira", "Ticket: Jira"]);
  await i18n.changeLanguage("en");
  expect(texts()).toEqual(["Jira ticket", "Comment on the ticket", "Jira board", "Jira ticket"]);
});

test("sem aparência declarada, ou com um daemon que não a manda, vale a genérica", async () => {
  await i18n.changeLanguage("pt-BR");
  for (const appearance of [undefined, { icon: "list", color: "neutral", labels: { en: none, pt: none } } as const]) {
    jira(appearance);
    expect([sourceBrand("jira"), sourceIcon("jira")]).toEqual(["other", "list"]);
    expect(texts()).toEqual(["Item de origem", "Comentar no item de origem", "Itens de Jira", "Jira"]);
  }
});

test("as que vêm com o app mantêm os textos e os ícones de antes", async () => {
  await i18n.changeLanguage("pt-BR");
  const of = (id: string) => [sourceIcon(id), sourceName(id), sourceItemLabel(i18n.t, id), sourceCommentLabel(i18n.t, id), sourceBoardTitle(i18n.t, id)];
  expect(of("github")).toEqual(["issue", "GitHub", "Issue do GitHub", "Comentar na issue", "Issues do GitHub"]);
  expect(of("azure_devops")).toEqual(["board", "Azure DevOps", "Work item do Azure DevOps", "Comentar no work item", "Board do Azure DevOps"]);
});

test("as embutidas têm marca e número próprios; outra fonte usa o padrão", () => {
  expect([sourceBrand("github"), sourceBrand("azure_devops"), sourceBrand("jira")]).toEqual(["github", "azure", "other"]);
  expect(itemNumber("github", "12")).toBe("#12");
  expect(itemNumber("azure_devops", "345", "Bug")).toBe("Bug 345");
  expect(itemNumber("azure_devops", "345")).toBe("#345");
  expect(itemNumber("jira", "PROJ-12", "Bug")).toBe("PROJ-12");
});

test("fechar o item pede confirmação", () => {
  expect(closesItem("github", { id: "closed", label: "Closed" })).toBe(true);
  expect(closesItem("github", { id: "open", label: "Open" })).toBe(false);
  for (const label of ["Closed", "Done", "Removed", "Resolved", "Completed", "Fechado", "Concluído"]) {
    expect(closesItem("azure_devops", { id: label, label })).toBe(true);
  }
  expect(closesItem("jira", { id: "31", label: "Feito / Concluído" })).toBe(true);
  for (const label of ["New", "Active", "Em andamento"]) {
    expect(closesItem("jira", { id: label, label })).toBe(false);
  }
});
