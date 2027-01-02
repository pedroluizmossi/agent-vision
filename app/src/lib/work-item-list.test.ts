import { expect, test } from "vitest";
import type { Task, TaskStatus, WorkItem } from "@/api";
import { workItemDefaults } from "@/test/fixtures";
import { commonPrefix, dueState, filterList, groupList, isBlockedTag, parseTags, plainText, runState, shortTitle } from "./work-item-list";
import { summarizeSourceTasks } from "./work-items";

const item = (id: string, patch: Partial<WorkItem> = {}): WorkItem =>
  ({ ...workItemDefaults, provider: "azure_devops", id, title: id, url: "u", ...patch }) as WorkItem;
const task = (status: TaskStatus, created_at: string, id = "1") => ({ status, created_at, source: { id } }) as unknown as Task;
const summary = (...tasks: Task[]) => summarizeSourceTasks(tasks).get("1");

test("o título perde colchetes e códigos do começo, que viram contexto sem o prefixo comum", () => {
  const titles = [
    "[ABC] ABC-331 - [aws] Atualizar o Node",
    "[ABC | 4821 | Incidente] 401 na chamada",
    "[ABC] custom-rules - Indisponível",
    "Solto",
  ];
  const common = commonPrefix(titles);
  expect(common).toBe("ABC");
  expect(titles.map((title) => shortTitle(title, common))).toEqual([
    { title: "Atualizar o Node", context: ["ABC-331", "aws"] },
    { title: "401 na chamada", context: ["4821", "Incidente"] },
    { title: "custom-rules - Indisponível", context: [] },
    { title: "Solto", context: [] },
  ]);
  // Só colchetes: o título fica como está. Colchetes no meio não saem.
  expect(shortTitle("[ABC] [x]", "ABC")).toEqual({ title: "[ABC] [x]", context: [] });
  expect(shortTitle("[e] Teste - [método] [/x]", null)).toEqual({ title: "Teste - [método] [/x]", context: ["e"] });
  expect(commonPrefix(["[ABC] um", "[ABC] dois"])).toBeNull();
});

test("a tag de bloqueio casa inteira ou como começo de palavra", () => {
  const tags = parseTags(" Blocked, bloqueado ,");
  expect(tags).toEqual(["blocked", "bloqueado"]);
  expect(["blocked", "Bloqueado-externo", "unblocked", "blockedby"].map((tag) => isBlockedTag(tag, tags))).toEqual([true, true, false, false]);
});

test("a execução segue as tarefas ativas e, sem elas, a mais recente", () => {
  expect(runState(undefined)).toBe("none");
  expect(runState(summary(task("waiting", "1")))).toBe("running");
  expect(runState(summary(task("running", "2"), task("blocked", "1")))).toBe("user");
  expect(runState(summary(task("review", "2"), task("failed", "1")))).toBe("user");
  expect(runState(summary(task("completed", "2"), task("review", "1")))).toBe("done");
  expect(runState(summary(task("cancelled", "2")))).toBe("failed");
});

test("colunas fora do board vão para um grupo só, no fim", () => {
  const list = [
    item("e", { column: "Em andamento" }), item("t", { column: null, state: "New" }),
    item("a", { column: "Teste" }), item("b", { column: "Backlog" }),
  ];
  const names = (columns?: string[]) => groupList(list, "column", columns, new Map()).map((g) => [g.type, g.name, g.items.map((i) => i.id).join()]);
  expect(names(["Backlog", "Vazia", "Teste"])).toEqual([["named", "Backlog", "b"], ["named", "Teste", "a"], ["off", "", "e,t"]]);
  // Sem a ordem da fonte (issues do GitHub), não há o que chamar de fora.
  expect(names().every(([type]) => type === "named")).toBe(true);
});

test("agrupa por execução e por tipo, e os filtros valem juntos", () => {
  const list = [item("1", { kind: "Bug", labels: ["a"] }), item("2", { kind: "Task", labels: ["a", "b"] })];
  const summaries = summarizeSourceTasks([task("running", "1")]);
  expect(groupList(list, "run", undefined, summaries).map((g) => g.name)).toEqual(["running", "none"]);
  expect(groupList(list, "kind", undefined, summaries).map((g) => g.name)).toEqual(["Bug", "Task"]);
  expect(filterList(list, { kinds: ["Bug", "Task"], labels: ["b"] }).map((i) => i.id)).toEqual(["2"]);
  expect(filterList(list, { kinds: [], labels: [] })).toHaveLength(2);
});

test("o prazo só vence depois do fim do dia", () => {
  const due = new Date(2026, 8, 30, 0, 0).toISOString();
  const at = (day: number, hour: number) => dueState(due, new Date(2026, 8, day, hour).getTime());
  expect([at(20, 9), at(28, 9), at(30, 23)]).toEqual(["later", "soon", "soon"]);
  expect(dueState(due, new Date(2026, 9, 1, 0, 1).getTime())).toBe("late");
});

test("o resumo da tarefa perde as marcas do Markdown", () => {
  expect(plainText("## Feito\n\nO card [195](https://x/195) está **ok**.\n- `um`\n1. dois")).toBe("Feito O card 195 está ok. um dois");
});

test("as tarefas do item vêm da mesma fonte, e subtarefas e citações ficam à parte", () => {
  const ref = (id: string, org = "acme") => ({ provider: "azure_devops", id, title: "t", url: `https://dev.azure.com/${org}/P/_workitems/edit/${id}` });
  const t = (id: string, patch: object) => ({ id, status: "completed", created_at: id, ...patch }) as unknown as Task;
  const summaries = summarizeSourceTasks([
    t("a", { source: ref("1") }), t("b", { source: ref("1"), parent_id: "a" }), t("c", { source: ref("1", "outra") }),
    t("d", { source: ref("2", "outra"), related: [ref("1")] }),
  ], { provider: "azure_devops", url: "https://dev.azure.com/acme/P/_boards" });
  const one = summaries.get("1")!;
  expect([one.tasks, one.subtasks, one.mentions].map((list) => list.map((task) => task.id))).toEqual([["a"], ["b"], ["d"]]);
  expect(summaries.has("2")).toBe(false);
  // Só citado não conta como executado.
  const cited = summarizeSourceTasks([t("e", { source: null, related: [ref("3")] })]).get("3");
  expect([cited!.status, runState(cited)]).toEqual([null, "none"]);
});

test("a citação conta quando a origem tem o mesmo número em outro repositório", () => {
  const ref = (repo: string) => ({ provider: "github", id: "5", title: "t", url: `https://github.com/o/${repo}/issues/5` });
  const t = (id: string, source: string) => ({ id, status: "completed", created_at: id, source: ref(source), related: [ref("a")] }) as unknown as Task;
  const five = summarizeSourceTasks([t("k", "b"), t("m", "a")], { provider: "github", url: "https://github.com/o/a/issues" }).get("5")!;
  // A que saiu do próprio item não entra de novo como citação.
  expect([five.tasks, five.mentions].map((list) => list.map((task) => task.id))).toEqual([["m"], ["k"]]);
});
