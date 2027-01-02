import { expect, test } from "vitest";
import type { Project, UsageRow } from "@/api";
import {
  NEUTRAL_COLOR, NO_PROJECT, OTHER, axisTicks, seriesOrder, isDefaultModel, change, dailyTotals, metricValue, periodDays, rowsInPeriod, sumUsage, summarizeUsage,
} from "@/lib/usage";
import { projectOf } from "@/lib/projects";
import { usageRowDefaults } from "@/test/fixtures";

const projects: Project[] = [
  { id: "a", name: "app", path: "/p/app", created_at: "" },
  { id: "b", name: "lib", path: "/p/app/lib", created_at: "" },
];

const row = (day: string, cwd: string, cost: number, extra: Partial<UsageRow> = {}): UsageRow => ({ ...usageRowDefaults,
  day, agent: "claude_code", model: "opus", cwd, tasks: 1, failed: 0, cost_usd: cost, duration_s: 60, ...extra,
});

test("projeto mais específico ganha e pastas parecidas não contam", () => {
  expect(projectOf("/p/app/lib/src", projects)?.id).toBe("b");
  expect(projectOf("/p/app", projects)?.id).toBe("a");
  expect(projectOf("/p/application", projects)).toBeUndefined();
});

test("dias do período terminam hoje, no fuso local", () => {
  expect(periodDays(3, new Date(2026, 0, 1, 23, 0))).toEqual(["2025-12-30", "2025-12-31", "2026-01-01"]);
});

test("agrupa por projeto, ordena pelo custo e empilha por dia", () => {
  const today = new Date(2026, 10, 24);
  const rows = [
    row("2026-11-24", "/p/app", 2),
    row("2026-11-24", "/p/app/lib", 5, { failed: 1 }),
    row("2026-11-23", "/tmp/x", 1, { agent: "codex", model: null }),
    row("2026-10-01", "/p/app", 100),
  ];
  const s = summarizeUsage(rows, projects, "project", "cost", 7, today);
  expect(s.groups.map((g) => g.key)).toEqual(["a", "b", NO_PROJECT]);
  expect(s.totals).toMatchObject({ tasks: 4, failed: 1, cost: 108 });
  expect(s.days).toHaveLength(7);
  const last = s.days[6];
  expect(last.total).toBe(7);
  expect(last.parts.slice(0, 2)).toEqual([2, 5]);

  const byTasks = summarizeUsage(rows, projects, "agent", "tasks", 7, today);
  expect(byTasks.groups.map((g) => [g.key, g.tasks])).toEqual([["claude_code", 3], ["codex", 1]]);
  expect(byTasks.days[5].total).toBe(1);
});

test("métricas novas: tokens, horas e equivalente em API", () => {
  const r = row("2026-11-24", "/p/app", 1, { tokens_in: 100, tokens_out: 20, duration_s: 5400, api_equivalent_usd: 3 });
  expect(metricValue(r, "tokens")).toBe(120);
  expect(metricValue(r, "hours")).toBe(1.5);
  expect(metricValue(r, "api")).toBe(3);
  const s = summarizeUsage([r, row("2026-11-24", "/x", 0, { tokens_in: 500 })], projects, "project", "tokens", 1, new Date(2026, 10, 24));
  expect(s.groups.map((g) => g.key)).toEqual([NO_PROJECT, "a"]);
  expect(s.days[0].total).toBe(620);
});

test("período anterior, variação e custo estimado", () => {
  const today = new Date(2026, 10, 24);
  const rows = [row("2026-11-24", "/x", 1), row("2026-11-17", "/x", 2), row("2026-11-18", "/x", 4, { estimated_usd: 4 })];
  expect(rowsInPeriod(rows, 7, today).map((r) => r.day)).toEqual(["2026-11-24", "2026-11-18"]);
  expect(rowsInPeriod(rows, 7, today, 1).map((r) => r.day)).toEqual(["2026-11-17"]);
  expect(sumUsage(rowsInPeriod(rows, 7, today)).estimated).toBe(4);
  expect(change(15, 10)).toBe(0.5);
  expect(change(3, 0)).toBeNull();
  expect(dailyTotals(rows, "cost", 2, today)).toEqual([{ day: "2026-11-23", total: 0 }, { day: "2026-11-24", total: 1 }]);
});

test("a tarefa em várias linhas conta uma vez em cada total, grupo e dia", () => {
  const ids = (...list: string[]) => ({ tasks: list.length, failed: 1, subjects: { counted: list, failed: ["a"], cancelled: [] } });
  // A tarefa "a" falhou, com dois modelos, num deles em dois dias; a "b" só usou o segundo.
  const rows = [
    row("2026-11-23", "/p/app", 1, { model: "opus", ...ids("a") }),
    row("2026-11-23", "/p/app", 1, { model: "haiku", ...ids("a", "b") }),
    row("2026-11-24", "/p/app", 1, { model: "haiku", ...ids("a") }),
  ];
  const today = new Date(2026, 10, 24);
  expect(sumUsage(rows)).toMatchObject({ tasks: 2, failed: 1, cost: 3 });
  const byAgent = summarizeUsage(rows, projects, "agent", "tasks", 2, today);
  expect(byAgent.totals).toMatchObject({ tasks: 2, failed: 1, cost: 3 });
  expect(byAgent.groups.map((g) => [g.tasks, g.failed])).toEqual([[2, 1]]);
  expect(byAgent.days.map((d) => [d.total, d.parts[0]])).toEqual([[2, 2], [1, 1]]);
  const byModel = summarizeUsage(rows, projects, "model", "tasks", 2, today);
  expect(byModel.groups.map((g) => [g.label, g.tasks, g.failed])).toEqual([["haiku", 2, 1], ["opus", 1, 1]]);
  // Cada modelo conta a tarefa, mas o dia não a soma duas vezes.
  expect(byModel.days[0]).toMatchObject({ total: 2, parts: [2, 1, 0, 0, 0, 0] });
  expect(dailyTotals(rows, "tasks", 2, today).map((d) => d.total)).toEqual([2, 1]);
  // Um daemon de antes não manda os ids: vale a soma das linhas.
  expect(sumUsage(rows.map((r) => ({ ...r, subjects: undefined })))).toMatchObject({ tasks: 4, failed: 3 });
});

test("eixo do gráfico: todo dia em 7, segundas em 30 e dia 1 em 90", () => {
  expect(axisTicks(periodDays(7, new Date(2026, 10, 24)))).toHaveLength(7);
  const month = periodDays(30, new Date(2026, 10, 24));
  expect(axisTicks(month).map((i) => month[i])).toEqual(["2026-10-26", "2026-11-02", "2026-11-09", "2026-11-16", "2026-11-23"]);
  const quarter = periodDays(90, new Date(2026, 10, 24));
  expect(axisTicks(quarter).map((i) => quarter[i])).toEqual(["2026-09-01", "2026-10-01", "2026-11-01"]);
});

test("a partir do sexto grupo tudo vira outros", () => {
  const rows = Array.from({ length: 7 }, (_, i) => row("2026-11-24", "/x", 10 - i, { model: `m${i}` }));
  const s = summarizeUsage(rows, [], "model", "cost", 1, new Date(2026, 10, 24));
  expect(s.groups.map((g) => g.series)).toEqual([1, 2, 3, 4, 5, 6, 6]);
  expect(s.legend.at(-1)?.key).toBe(OTHER);
  expect(s.days[0].parts[5]).toBe(5 + 4);
});

test("a cor de cada série vem de quem ela é, não da posição no ranking", () => {
  const today = new Date(2026, 10, 24);
  const day = "2026-11-24";
  // Agent: a cor da marca, a mesma dos chips.
  const agents = summarizeUsage([
    row(day, "/x", 1, { agent: "codex", model: "gpt-6" }),
    row(day, "/x", 9, { agent: "claude_code" }),
  ], [], "agent", "cost", 1, today);
  expect(agents.legend.map((e) => [e.key, e.color])).toEqual([
    ["claude_code", "var(--brand-anthropic)"],
    ["codex", "var(--brand-openai)"],
  ]);

  // Modelo: a marca do provedor, em tons diferentes para modelos da mesma marca. Sem nome de modelo, vale a do
  // agent, se todas as linhas forem de um só.
  const models = summarizeUsage([
    row(day, "/x", 9, { model: "claude-opus-5-5" }),
    row(day, "/x", 5, { model: "claude-haiku-5-5" }),
    row(day, "/x", 3, { agent: "codex", model: "gpt-6" }),
    row(day, "/x", 2, { model: null }),
    row(day, "/x", 1, { agent: "codex", model: "modelo-sem-marca" }),
  ], [], "model", "cost", 1, today);
  const color = Object.fromEntries(models.groups.map((g) => [g.label || g.key, g.color]));
  expect(color["claude-opus-5-5"]).toBe("var(--brand-anthropic)");
  expect(color["claude-haiku-5-5"]).toMatch(/^oklch\(from var\(--brand-anthropic\) /);
  expect(color["gpt-6"]).toBe("var(--brand-openai)");
  // O uso sem modelo é um grupo por agent, com a marca dele.
  const standard = models.groups.find((g) => isDefaultModel(g.key));
  expect(standard?.label).toBe("Claude Code");
  expect(standard?.color).toMatch(/--brand-anthropic/);
  // Modelo de nome desconhecido fica com a marca do agent; é o segundo da OpenAI, então ganha outro tom.
  expect(color["modelo-sem-marca"]).toMatch(/^oklch\(from var\(--brand-openai\) /);

  // Projeto: a cor do projeto, igual em qualquer período; sem projeto e "outros" ficam neutros.
  const week = summarizeUsage([row(day, "/p/app", 1), row(day, "/fora", 5)], projects, "project", "cost", 1, today);
  const month = summarizeUsage([row(day, "/p/app", 9), row(day, "/p/app/lib", 5)], projects, "project", "cost", 1, today);
  expect(week.groups.find((g) => g.key === "a")?.color).toBe(month.groups.find((g) => g.key === "a")?.color);
  expect(week.groups.find((g) => g.key === "a")?.series).not.toBe(month.groups.find((g) => g.key === "a")?.series);
  expect(week.groups.find((g) => g.key === NO_PROJECT)?.color).toBe("var(--ui-muted-foreground)");
});

test("tarefa sem modelo e sem consumo conta no total, mas não vira linha por modelo", () => {
  const day = "2026-11-24";
  const rows = [
    row(day, "/p/app", 2),
    row(day, "/p/app", 0, { model: null, duration_s: 0 }),
    row(day, "/p/app", 0, { agent: "codex", model: null, duration_s: 0, tokens_in: 5 }),
  ];
  const today = new Date(2026, 10, 24);
  const byModel = summarizeUsage(rows, projects, "model", "tasks", 1, today);
  expect(byModel.groups.map((g) => g.label).sort()).toEqual(["Codex", "opus"]);
  expect(byModel.totals.tasks).toBe(3);
  expect(byModel.days[0].total).toBe(3);
  expect(summarizeUsage(rows, projects, "agent", "tasks", 1, today).groups.map((g) => g.tasks)).toEqual([2, 1]);
});

test("com uma paleta escolhida, cada grupo guarda a cor ao trocar o período, e nenhuma se repete", () => {
  const today = new Date(2026, 10, 24);
  const day = "2026-11-24";
  const use = (model: string, cost: number, at = day) => row(at, "/x", cost, { model });
  // Sete modelos, um novo por mês: o sétimo cai na mesma vez do primeiro.
  const old = Array.from({ length: 7 }, (_, i) => use(`m${i}`, 1, `2026-0${i + 1}-01`));
  const all = [...old, use("m0", 1), use("m2", 5), use("m6", 9)];
  const palette = { colors: ["c0", "c1", "c2", "c3", "c4", "c5"], order: seriesOrder(all, [], "model") };
  const colors = (rows: UsageRow[]) => Object.fromEntries(summarizeUsage(rows, [], "model", "cost", 1, today, "equivalent", palette).groups.map((g) => [g.key, g.color]));
  expect(colors([use("m2", 5), use("m0", 1)])).toEqual({ m0: "c0", m2: "c2" });
  expect(colors([use("m2", 1), use("m0", 5)])).toEqual({ m0: "c0", m2: "c2" });
  expect(colors([use("m0", 1), use("m2", 5), use("m6", 9)])).toEqual({ m0: "c0", m2: "c2", m6: "c1" });
  // Sem projeto e "outros" continuam neutros.
  const none = summarizeUsage([row(day, "/fora", 1)], [], "project", "cost", 1, today, "equivalent", palette);
  expect(none.groups[0]).toMatchObject({ key: NO_PROJECT, color: NEUTRAL_COLOR });
});
