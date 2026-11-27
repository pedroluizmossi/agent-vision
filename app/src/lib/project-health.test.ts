import { expect, test } from "vitest";
import type { Project, Task, UsageRow } from "@/api";
import { change, localDay, median, sortGroups, summarizeHealth, validPeriod } from "@/lib/project-health";
import { taskDefaults, usageRowDefaults } from "@/test/fixtures";

const projects: Project[] = [
  { id: "a", name: "app", path: "/p/app", created_at: "" },
  { id: "b", name: "lib", path: "/p/app/lib", created_at: "" },
];
const today = new Date(2026, 10, 24, 15);

const row = (day: string, cost: number, extra: Partial<UsageRow> = {}): UsageRow => ({ ...usageRowDefaults,
  day, agent: "claude_code", model: "opus", cwd: "/p/app", tasks: 1, failed: 0, cost_usd: cost, duration_s: 60, ...extra,
});

let n = 0;
const at = (day: number, hour = 12) => new Date(2026, 10, day, hour).toISOString();
function task(day: number, status: Task["status"], seconds: number | null, extra: Partial<Task> = {}): Task {
  const created = at(day);
  return { ...taskDefaults,
    id: `t${++n}`, agent: "claude_code", prompt: "p", cwd: "/p/app", role: null, model: "opus", autonomy: "edit", status,
    created_at: created, started_at: seconds == null ? null : created,
    finished_at: seconds == null ? null : new Date(Date.parse(created) + seconds * 1000).toISOString(),
    exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1, ...extra,
  };
}

test("mediana com quantidade par e ímpar, e vazia", () => {
  expect(median([])).toBeNull();
  expect(median([5, 1, 3])).toBe(3);
  expect(median([4, 1, 3, 10])).toBe(3.5);
});

test("variação só quando o período anterior tem base", () => {
  expect(change(15, 10)).toBeCloseTo(0.5);
  expect(change(5, 10)).toBeCloseTo(-0.5);
  expect(change(5, 0)).toBeNull();
  expect(change(null, 3)).toBeNull();
});

test("período salvo inválido volta ao padrão", () => {
  expect(validPeriod(7)).toBe(7);
  expect(validPeriod(12)).toBe(30);
  expect(validPeriod("x")).toBe(30);
});

test("dia local do instante", () => {
  expect(localDay(new Date(2026, 0, 2, 0, 30).toISOString())).toBe("2026-01-02");
  expect(localDay("lixo")).toBeNull();
});

test("separa o período atual do anterior de mesmo tamanho e ignora outras pastas", () => {
  const rows = [
    row("2026-11-24", 2),
    row("2026-11-18", 1, { tasks: 2 }),
    row("2026-11-17", 4), // anterior (7 dias: 18 a 24 é o atual)
    row("2026-11-11", 8), // anterior, primeiro dia
    row("2026-11-10", 100), // fora dos dois períodos
    row("2026-11-24", 50, { cwd: "/p/app/lib" }), // projeto mais específico
    row("2026-11-24", 50, { cwd: "/outro" }),
  ];
  const tasks = [
    task(24, "completed", 60, { cost_usd: 1 }),
    task(23, "completed", 120, { cost_usd: 3 }),
    task(22, "failed", 30, { failure: "network" }),
    task(22, "cancelled", null),
    task(21, "running", null),
    task(15, "completed", 10),
    task(15, "failed", 20),
    task(24, "failed", 5, { cwd: "/outro" }),
  ];
  const s = summarizeHealth(rows, tasks, projects, "a", 7, today);
  expect(s.current.tasks).toBe(3);
  expect(s.current.cost).toBe(3);
  expect(s.previous.tasks).toBe(2);
  expect(s.previous.cost).toBe(12);
  // 2 concluídas de 4 terminadas; a que roda não conta.
  expect(s.current.success).toBe(0.5);
  expect(s.current.avgCost).toBe(2);
  expect(s.current.medianDuration).toBe(60);
  expect(s.previous.success).toBe(0.5);
  expect(s.previous.avgCost).toBe(0);
  expect(s.previous.medianDuration).toBe(15);
  expect(s.days).toHaveLength(7);
  expect(s.days[0]).toEqual({ day: "2026-11-18", cost: 1 });
  expect(s.days[6]).toEqual({ day: "2026-11-24", cost: 2 });
  expect(s.failures.map((t) => t.failure)).toEqual(["network"]);
});

test("sem tarefas terminadas, sucesso e duração ficam vazios", () => {
  const s = summarizeHealth([], [task(24, "running", null)], projects, "a", 30, today);
  expect(s.current).toEqual({ tasks: 0, success: null, cost: 0, avgCost: null, medianDuration: null });
});

test("agrupa por agent e modelo e ordena com vazios no fim", () => {
  const rows = [
    row("2026-11-24", 5, { tasks: 3 }),
    row("2026-11-24", 1, { agent: "codex", model: null }),
    row("2026-11-24", 2, { agent: "omp", model: "x" }),
  ];
  const tasks = [
    task(24, "completed", 100),
    task(24, "failed", 300),
    task(24, "completed", 10, { agent: "codex", model: null }),
  ];
  const s = summarizeHealth(rows, tasks, projects, "a", 7, today);
  const label = (g: { agent: string; model: string | null }) => `${g.agent} ${g.model ?? ""}`;
  const opus = s.groups.find((g) => g.agent === "claude_code")!;
  expect(opus).toMatchObject({ tasks: 3, success: 0.5, cost: 5, medianDuration: 200 });
  expect(s.groups.find((g) => g.agent === "omp")).toMatchObject({ success: null, medianDuration: null });

  expect(sortGroups(s.groups, { key: "cost", dir: "desc" }, label).map((g) => g.agent)).toEqual(["claude_code", "omp", "codex"]);
  expect(sortGroups(s.groups, { key: "success", dir: "asc" }, label).map((g) => g.agent)).toEqual(["claude_code", "codex", "omp"]);
  expect(sortGroups(s.groups, { key: "success", dir: "desc" }, label).map((g) => g.agent)).toEqual(["codex", "claude_code", "omp"]);
  expect(sortGroups(s.groups, { key: "group", dir: "asc" }, label).map((g) => g.agent)).toEqual(["claude_code", "codex", "omp"]);
});

test("falhas recentes: no máximo cinco, da mais nova para a mais antiga", () => {
  const tasks = Array.from({ length: 7 }, (_, i) => task(18 + i, "failed", 1));
  const s = summarizeHealth([], tasks, projects, "a", 7, today);
  expect(s.failures).toHaveLength(5);
  expect(s.failures[0].created_at).toBe(at(24));
});
