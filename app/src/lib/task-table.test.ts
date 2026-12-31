import { expect, test } from "vitest";
import type { Project, Task } from "@/api";
import {
  ANY_BOT, EMPTY_FILTERS, NO_PROJECT, botOptions, filterTable, hasFilters, modelOptions, sortTasks, tableCsv, type TableFilters,
} from "@/lib/task-table";
import { CSV_BOM } from "@/lib/usage-csv";
import { tableFiltersFromSearch, tableSearchFromFilters, validateTaskTableSearch } from "@/router-search";

const t = (id: string, extra: Partial<Task>): Task => ({
  id, agent: "codex", prompt: id, cwd: "/p", autonomy: "full", status: "completed", created_at: "2026-11-24T00:00:00Z",
  started_at: null, finished_at: null, exit_code: 0, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1, ...extra,
}) as Task;

test("ordena por custo e duração com os vazios no fim", () => {
  const tasks = [
    t("a", { cost_usd: 1 }),
    t("b", { cost_usd: null }),
    t("c", { cost_usd: 3, started_at: "2026-11-24T00:00:00Z", finished_at: "2026-11-24T00:01:00Z" }),
  ];
  expect(sortTasks(tasks, { key: "cost", dir: "desc" }, 0).map((x) => x.id)).toEqual(["c", "a", "b"]);
  expect(sortTasks(tasks, { key: "cost", dir: "asc" }, 0).map((x) => x.id)).toEqual(["a", "c", "b"]);
  expect(sortTasks(tasks, { key: "duration", dir: "desc" }, 0)[0].id).toBe("c");
});

test("filtra por texto e período", async () => {
  const { filterTasks } = await import("@/lib/task-table");
  const now = new Date(2026, 10, 24, 12);
  const tasks = [
    t("abc", { prompt: "Corrigir o LOGIN", created_at: new Date(2026, 10, 24, 9).toISOString() }),
    t("def", { prompt: "outra", role: "revisor", created_at: new Date(2026, 10, 20).toISOString() }),
  ];
  expect(filterTasks(tasks, "login", "all", now).map((x) => x.id)).toEqual(["abc"]);
  expect(filterTasks([t("x1", { prompt: "veja isso", title: "Trocar o banco" })], "BANCO", "all", now)).toHaveLength(1);
  expect(filterTasks(tasks, "revisor", "week", now).map((x) => x.id)).toEqual(["def"]);
  expect(filterTasks(tasks, "", "today", now).map((x) => x.id)).toEqual(["abc"]);
  expect(filterTasks(tasks, "de", "all", now).map((x) => x.id)).toEqual(["def"]);
});

test("a busca aceita as palavras fora de ordem, sem acento, e a etiqueta; ontem vai de uma meia-noite à outra", async () => {
  const { filterTasks } = await import("@/lib/task-table");
  const now = new Date(2026, 10, 24, 12);
  const at = (day: number, hour: number, minute = 0) => new Date(2026, 10, day, hour, minute).toISOString();
  const tasks = [
    t("a", { prompt: "Revisar a migração\ndo banco", labels: ["urgência"], created_at: at(23, 23, 59) }),
    t("b", { prompt: "banco de horas", created_at: at(24, 0) }),
    t("c", { prompt: "outra", created_at: at(22, 23, 59) }),
  ];
  const ids = (text: string, period: "all" | "yesterday" = "all") => filterTasks(tasks, text, period, now).map((x) => x.id);
  expect(ids("banco migracao")).toEqual(["a"]);
  expect(ids("URGENCIA banco")).toEqual(["a"]);
  expect(ids("banco")).toEqual(["a", "b"]);
  expect(ids("", "yesterday")).toEqual(["a"]);
});

test("o filtro escrito à mão no endereço vale também quando é um número", () => {
  expect(validateTaskTableSearch({ q: 404, label: 2026, period: "yesterday" })).toEqual({ q: "404", label: "2026", period: "yesterday" });
  expect(validateTaskTableSearch({ q: {}, label: null })).toEqual({});
});

test("ordena o estado pela vida da tarefa, da fila ao fim", () => {
  const tasks = (["cancelled", "completed", "running", "blocked", "queued"] as const).map((status) => t(status, { status }));
  expect(sortTasks(tasks, { key: "status", dir: "asc" }, 0).map((x) => x.id)).toEqual(["queued", "running", "blocked", "completed", "cancelled"]);
});

const projects: Project[] = [{ id: "p1", path: "/proj", name: "Proj" } as Project];

test("filtra por estado, agent, modelo, projeto e etiqueta", () => {
  const now = new Date(2026, 10, 24, 12);
  const tasks = [
    t("a", { status: "failed", agent: "claude_code", model: "opus", cwd: "/proj/sub", labels: ["bug"] }),
    t("b", { status: "running", agent: "codex", model: "gpt-5", cwd: "/outro" }),
    // Sem modelo no envio: vale o que a CLI disse ter usado.
    t("c", { status: "completed", agent: "omp", cwd: "/proj", model_used: "deepseek" }),
  ];
  const ids = (f: Partial<TableFilters>) => filterTable(tasks, { ...EMPTY_FILTERS, ...f }, projects, now).map((x) => x.id);
  expect(ids({})).toEqual(["a", "b", "c"]);
  expect(ids({ status: ["failed", "running"] })).toEqual(["a", "b"]);
  expect(ids({ status: ["failed", "running"], agent: ["codex"] })).toEqual(["b"]);
  expect(ids({ model: "opus" })).toEqual(["a"]);
  expect(ids({ model: "deepseek" })).toEqual(["c"]);
  expect(ids({ project: "p1" })).toEqual(["a", "c"]);
  expect(ids({ project: NO_PROJECT })).toEqual(["b"]);
  expect(ids({ label: "bug" })).toEqual(["a"]);
  expect(hasFilters(EMPTY_FILTERS)).toBe(false);
  expect(hasFilters({ ...EMPTY_FILTERS, period: "week" })).toBe(true);
  expect(modelOptions(tasks, "sonnet")).toEqual(["deepseek", "gpt-5", "opus", "sonnet"]);
});

test("filtra pelo bot que abriu a tarefa (meta bot.id)", () => {
  const now = new Date(2026, 10, 24, 12);
  const tasks = [
    t("a", { meta: { "bot.id": "b1", "bot.name": "Revisor" } }),
    t("b", { meta: { "bot.id": "b2", "bot.name": "Docs" } }),
    t("c", { meta: { "schedule.id": "s1" } }),
    t("d", {}),
  ];
  const ids = (f: Partial<TableFilters>) => filterTable(tasks, { ...EMPTY_FILTERS, ...f }, projects, now).map((x) => x.id);
  expect(ids({ bot: ANY_BOT })).toEqual(["a", "b"]);
  expect(ids({ bot: "b2" })).toEqual(["b"]);
  expect(hasFilters({ ...EMPTY_FILTERS, bot: "b2" })).toBe(true);
  expect(botOptions(tasks)).toEqual([{ id: "b2", name: "Docs" }, { id: "b1", name: "Revisor" }]);
  expect(tableSearchFromFilters(tableFiltersFromSearch({ bot: "b1" }))).toEqual({ bot: "b1" });
});

test("CSV com as colunas visíveis, escape RFC 4180 e decimal do separador", () => {
  const tasks = [
    t("a", { prompt: 'diz "oi"; tchau', cost_usd: 1.5, created_at: new Date(2026, 10, 24, 9, 5).toISOString(),
      started_at: "2026-11-24T00:00:00Z", finished_at: "2026-11-24T00:01:30Z" }),
    t("b", { prompt: "linha\noutra", cost_usd: null }),
  ];
  const options = {
    now: 0,
    headers: { task: "Tarefa", id: "ID", created: "Criada", status: "Estado", agent: "Agent", duration: "Tempo (s)", cost: "Custo" },
    title: (x: Task) => x.prompt,
    status: (s: string) => s.toUpperCase(),
    agent: (a: string) => a,
  };
  const pt = tableCsv(tasks, { ...options, separator: "semicolon" });
  expect(pt.startsWith(CSV_BOM)).toBe(true);
  const lines = pt.slice(1).split("\r\n");
  expect(lines[0]).toBe("Tarefa;ID;Criada;Estado;Agent;Tempo (s);Custo");
  expect(lines[1]).toBe('"diz ""oi""; tchau";a;2026-11-24 09:05;COMPLETED;codex;90;1,5');
  expect(lines[2].startsWith('"linha\noutra";b;')).toBe(true);
  expect(lines[2].endsWith(";;")).toBe(true);
  const en = tableCsv(tasks.slice(0, 1), { ...options, separator: "comma" });
  expect(en.slice(1).split("\r\n")[1]).toBe('"diz ""oi""; tchau",a,2026-11-24 09:05,COMPLETED,codex,90,1.5');
});

test("filtros na URL: valida, descarta o inválido e volta igual", () => {
  const f = tableFiltersFromSearch({ status: "failed,bogus,running", agent: ["codex", "x"], period: "week", q: "login", model: "", project: 3 });
  expect(f).toEqual({ ...EMPTY_FILTERS, status: ["running", "failed"], agent: ["codex"], period: "week", text: "login" });
  expect(tableSearchFromFilters(f)).toEqual({ status: "running,failed", agent: "codex", period: "week", q: "login" });
  expect(validateTaskTableSearch({ period: "all", status: "nada" })).toEqual({});
});
