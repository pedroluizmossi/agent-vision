import { expect, test } from "vitest";
import type { Task, WorkItem } from "@/api";
import { integrationInfoDefaults, taskDefaults, workItemDefaults } from "@/test/fixtures";
import {
  DEFAULT_WORK_ITEMS_VIEW,
  citedItems,
  groupWorkItems,
  isDelegateWorkItem,
  onWorkItemSelected,
  peekPendingWorkItem,
  selectWorkItem,
  itemLabelFromUrl,
  orderColumns,
  otherSourceLinks,
  replaceWorkItemBlock,
  readWorkItemsView,
  sameSource,
  summarizeSourceTasks,
  workItemPrompt,
} from "./work-items";

const item = (id: string, patch: Partial<WorkItem> = {}): WorkItem => ({
  ...workItemDefaults,
  provider: "azure_devops",
  id,
  title: `Item ${id}`,
  kind: "User Story",
  state: "Active",
  url: `https://dev.azure.com/acme/P/_workitems/edit/${id}`,
  labels: [],
  assignees: [],
  updated_at: null,
  column: null,
  ...patch,
});

const task = (id: string, source: string | null, status: Task["status"], created: string): Task => ({
  ...taskDefaults,
  id,
  agent: "codex",
  prompt: "p",
  cwd: "/p",
  autonomy: "full",
  status,
  created_at: created,
  source: source ? { provider: "azure_devops", id: source, title: "t", url: "u" } : null,
} as Task);

test("agrupa pela coluna do board, senão pelo estado, na ordem em que aparecem", () => {
  const groups = groupWorkItems([
    item("1", { column: "Doing" }),
    item("2", { column: "New" }),
    item("3", { column: "Doing" }),
    item("4", { column: null, state: "Closed" }),
    item("5", { column: null, state: null }),
  ]);
  expect(groups.map((g) => [g.name, g.items.map((i) => i.id)])).toEqual([
    ["Doing", ["1", "3"]],
    ["New", ["2"]],
    ["Closed", ["4"]],
    ["", ["5"]],
  ]);
});

test("o selo mostra rodando quando alguma tarefa está ativa, senão o estado da mais recente", () => {
  const summary = summarizeSourceTasks([
    task("a", "1", "completed", "2026-11-20T10:00:00Z"),
    task("b", "1", "running", "2026-11-19T10:00:00Z"),
    task("c", "2", "failed", "2026-11-21T10:00:00Z"),
    task("d", "2", "completed", "2026-11-20T10:00:00Z"),
    task("e", null, "running", "2026-11-22T10:00:00Z"),
  ]);
  expect(summary.get("1")).toMatchObject({ count: 2, active: 1, status: "running" });
  expect(summary.get("1")!.tasks.map((t) => t.id)).toEqual(["a", "b"]);
  expect(summary.get("2")).toMatchObject({ count: 2, active: 0, status: "failed" });
  expect(summary.size).toBe(2);
});

const labels = {
  source: "Origem",
  parent: "Item pai",
  children: "Itens filhos",
  comments: "Comentários recentes",
  date: (iso: string) => iso.slice(0, 10),
};

test("o prompt leva descrição, pai, filhos, comentários e o link, só o que existe", () => {
  const full = workItemPrompt(
    item("345", {
      title: "Checkout em duas etapas",
      body: "Descrição\n\n## Critérios de aceite\n\n- paga",
      parent: { id: "10", title: "Checkout novo", kind: "Feature", state: "Active", url: "u" },
      children: [{ id: "401", title: "API", kind: "Task", state: null, url: "u" }],
      comments: [
        { author: "Ana", created_at: "2026-11-20T10:00:00Z", body: "Faltou o total" },
        { author: null, created_at: null, body: "sem autor" },
      ],
    }),
    labels,
  );
  expect(full).toBe(
    [
      "Checkout em duas etapas",
      "Descrição\n\n## Critérios de aceite\n\n- paga",
      "## Item pai\n\nFeature 10: Checkout novo (Active)",
      "## Itens filhos\n\n- Task 401: API",
      "## Comentários recentes\n\n**Ana, 2026-11-20:** Faltou o total\n\nsem autor",
      "Origem: https://dev.azure.com/acme/P/_workitems/edit/345",
    ].join("\n\n"),
  );
  // O item de fonte com id próprio não leva `#`; o de número, sim.
  const parent = (provider: string, id: string) => workItemPrompt(item("1", { provider, parent: { id, title: "Login", kind: null, state: null, url: "u" } }), labels);
  expect(parent("jira", "PROJ-12")).toContain("## Item pai\n\nPROJ-12: Login");
  expect(parent("github", "7")).toContain("## Item pai\n\n#7: Login");
  expect(workItemPrompt(item("1", { title: "Só título" }), labels)).toBe(
    "Só título\n\nOrigem: https://dev.azure.com/acme/P/_workitems/edit/1",
  );
});

test("a preferência da janela volta ao padrão com valores estranhos", () => {
  expect(readWorkItemsView(null)).toEqual(DEFAULT_WORK_ITEMS_VIEW);
  expect(readWorkItemsView({ projectId: 3, provider: "Git Lab!", mine: "sim", sprint: false, grouping: "x", collapsed: [1, "off"] })).toEqual({
    projectId: null,
    provider: null,
    mine: true,
    sprint: false,
    grouping: "column",
    collapsed: ["off"],
  });
  // Qualquer fonte no formato do daemon vale (a de um plugin, por exemplo); só o formato é conferido.
  expect(readWorkItemsView({ provider: "gitlab" }).provider).toBe("gitlab");
  expect(readWorkItemsView({ provider: "azure_devops" }).provider).toBe("azure_devops");
  expect(readWorkItemsView({ provider: "j" }).provider).toBeNull();
  expect(readWorkItemsView({ provider: 7 }).provider).toBeNull();
  expect(isDelegateWorkItem({ kind: "work-item", projectId: "p1", item: item("1") })).toBe(true);
  expect(isDelegateWorkItem({ kind: "prefill", prompt: "", cwd: "" })).toBe(false);
});

test("as colunas do board seguem o fluxo: novo, em andamento, revisão, feito", () => {
  const names = (list: string[]) =>
    orderColumns(groupWorkItems(list.map((column, i) => item(String(i), { column: column || null, state: null })))).map((g) => g.name);
  expect(names(["Closed", "Code Review", "Doing", "", "Bloqueado", "New"])).toEqual([
    "New",
    "Doing",
    "Bloqueado",
    "Code Review",
    "Closed",
    "",
  ]);
  expect(names(["Teste", "Em Desenvolvimento", "Priorizado"])).toEqual(["Priorizado", "Em Desenvolvimento", "Teste"]);
});

test("a ordem da fonte manda, com as colunas vazias, e as que ela não listou vão no fim", () => {
  const groups = groupWorkItems(["Outra", "Teste", "Novo"].map((column, i) => item(String(i), { column })));
  expect(orderColumns(groups, ["Teste", "Vazia", "Novo"]).map((g) => [g.name, g.items.length])).toEqual([
    ["Teste", 1], ["Vazia", 0], ["Novo", 1], ["Outra", 1],
  ]);
});

test("o bloco de outro item toma o lugar do anterior, e o texto do usuário fica onde estava", () => {
  const a = "Item A\n\nOrigem: https://x/_workitems/edit/1";
  const b = "Item B\n\nOrigem: https://x/_workitems/edit/2";
  expect(replaceWorkItemBlock("", null, a)).toBe(a);
  expect(replaceWorkItemBlock("revise:", null, a)).toBe(`revise:\n\n${a}`);
  expect(replaceWorkItemBlock(`revise:\n\n${a}\n\nfoco em segurança`, a, b)).toBe(`revise:\n\n${b}\n\nfoco em segurança`);
  expect(replaceWorkItemBlock(`revise:\n\n${a}`, a, null)).toBe("revise:");
  // Editado à mão: o anterior não aparece inteiro, então o novo vai no fim.
  expect(replaceWorkItemBlock(`Item A editado\n\nOrigem: https://x/_workitems/edit/1`, a, b)).toBe(
    `Item A editado\n\nOrigem: https://x/_workitems/edit/1\n\n${b}`,
  );
});

test("acha os links de origem que não são do item vinculado", () => {
  const prompt = [
    "revise",
    "Source: https://dev.azure.com/o/P/_workitems/edit/183022",
    "Origem: EQUIPE-1",
    "Origem: https://dev.azure.com/o/P/_workitems/edit/89566",
    "Origem: https://dev.azure.com/o/P/_workitems/edit/183022",
  ].join("\n");
  expect(otherSourceLinks(prompt, "https://dev.azure.com/o/P/_workitems/edit/89566")).toEqual([
    "https://dev.azure.com/o/P/_workitems/edit/183022",
  ]);
  expect(otherSourceLinks(prompt, null)).toHaveLength(2);
  expect(itemLabelFromUrl("https://dev.azure.com/o/P/_workitems/edit/183022")).toBe("#183022");
  expect(itemLabelFromUrl("https://github.com/d/r/issues/12")).toBe("#12");
});

test("a escolha feita com a janela fechada sobrevive a um render descartado e é entregue uma vez", () => {
  const selection = { projectId: "p1", provider: "azure_devops" as const, id: "346" };
  selectWorkItem(selection);
  // O valor inicial do estado pode ser calculado mais de uma vez antes de a janela montar.
  expect(peekPendingWorkItem()).toEqual(selection);
  expect(peekPendingWorkItem()).toEqual(selection);

  const seen: string[] = [];
  const stop = onWorkItemSelected((s) => seen.push(s.id));
  expect(seen).toEqual(["346"]);
  expect(peekPendingWorkItem()).toBeNull();

  selectWorkItem({ ...selection, id: "347" });
  expect(seen).toEqual(["346", "347"]);
  expect(peekPendingWorkItem()).toBeNull();
  stop();
});

test("a fonte é a mesma só com o mesmo provedor e o mesmo endereço", () => {
  const source = (provider: string, url: string) => ({ ...integrationInfoDefaults, provider, label: "", url, binary: "", available: true });
  const board = source("azure_devops", "https://dev.azure.com/o/P/_workitems");
  const repo = source("github", "https://github.com/d/r");
  expect(sameSource("azure_devops", [repo, board], [board])).toBe(true);
  expect(sameSource("github", [repo, board], [source("github", "https://github.com/d/outro"), board])).toBe(false);
  expect(sameSource("azure_devops", [board], [])).toBe(false);
  expect(sameSource("jira", [source("jira", "")], [source("jira", "")])).toBe(false);
});

test("acha os itens citados, de board ou do próprio item, menos os vinculados e os do bloco", () => {
  const ref = (id: string) => ({ provider: "azure_devops", id, title: "", url: `https://dev.azure.com/acme/P/_workitems/edit/${id}` });
  const block = "Título\n\nVeja https://dev.azure.com/acme/P/_workitems/edit/5\n\nOrigem: " + ref("2").url;
  const prompt = "Ticket https://dev.azure.com/acme/P%20Q/_boards/board/t/T/Stories?workitem=1, e (https://github.com/d/r/issues/7).\n"
    + "De novo https://acme.visualstudio.com/P/_workitems/edit/1\nOrigem: https://jira.example/browse/PROJ-1\nhttps://exemplo.com/x\n\n" + block;
  expect(citedItems(prompt, [ref("2")], block).map((c) => [c.label, c.link?.provider ?? null])).toEqual([
    ["#1", "azure_devops"], ["#7", "github"], ["https://jira.example/browse/PROJ-1", null],
  ]);
  expect(citedItems(prompt, [ref("1"), ref("2")], block).map((c) => c.label)).not.toContain("#1");
});
