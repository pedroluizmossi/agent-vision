import { expect, test } from "vitest";
import type { Task, TaskStatus } from "@/api";
import { applyFilter, filterCount, isFiltered } from "@/components/ProjectSidebar";
import { taskLink } from "@/components/TaskExport";
import { documentTitle, unseenFailures } from "@/hooks/use-document-title";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

function task(id: string, status: TaskStatus, extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id,
    agent: "codex",
    prompt: id,
    cwd: "/projetos/app",
    role: null,
    model: null,
    autonomy: "full",
    status,
    created_at: "2026-11-24T00:00:00Z",
    started_at: null,
    finished_at: null,
    exit_code: null,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    ...extra,
  };
}

const tasks = [
  task("a", "running", { pinned: true, labels: ["bug"] }),
  task("b", "failed", { labels: ["bug", "ui"] }),
  task("c", "completed", { pinned: true }),
  task("d", "failed", { pinned: true, labels: ["ui"] }),
];
const ids = (list: Task[]) => list.map((t) => t.id);

test("filtro de estado sozinho continua como antes", () => {
  expect(ids(applyFilter(tasks, "all"))).toEqual(["a", "b", "c", "d"]);
  expect(ids(applyFilter(tasks, "active"))).toEqual(["a"]);
  expect(ids(applyFilter(tasks, "failed"))).toEqual(["b", "d"]);
});

test("Ativas inclui aguardando subtarefas e entrega retida, nas tarefas e na contagem", () => {
  const list = [task("w", "waiting"), task("k", "blocked"), task("v", "review"), task("q", "queued")];
  expect(ids(applyFilter(list, "active"))).toEqual(["w", "k", "q"]);
  const counts = { ...taskCountsDefaults, queued: 1, waiting: 2, blocked: 3, review: 4, completed: 5 };
  expect(filterCount(counts, "active")).toBe(6);
  expect(filterCount(counts, "all")).toBe(15);
});

test("só fixadas e etiqueta combinam com o estado e entre si", () => {
  expect(ids(applyFilter(tasks, "all", { pinnedOnly: true }))).toEqual(["a", "c", "d"]);
  expect(ids(applyFilter(tasks, "all", { label: "bug" }))).toEqual(["a", "b"]);
  expect(ids(applyFilter(tasks, "failed", { label: "ui" }))).toEqual(["b", "d"]);
  expect(ids(applyFilter(tasks, "failed", { pinnedOnly: true, label: "ui" }))).toEqual(["d"]);
  expect(ids(applyFilter(tasks, "active", { pinnedOnly: true, label: "ui" }))).toEqual([]);
  expect(ids(applyFilter(tasks, "all", { pinnedOnly: false, label: null }))).toEqual(["a", "b", "c", "d"]);
});

test("isFiltered diz se algum filtro está ligado", () => {
  expect(isFiltered("all")).toBe(false);
  expect(isFiltered("all", { pinnedOnly: false, label: null })).toBe(false);
  expect(isFiltered("active")).toBe(true);
  expect(isFiltered("all", { pinnedOnly: true })).toBe(true);
  expect(isFiltered("all", { label: "bug" })).toBe(true);
});

test("título da janela mostra rodando e falhas não vistas", () => {
  expect(documentTitle(0, 0)).toBe("agent-vision");
  expect(documentTitle(2, 1)).toBe("(2 ▶ · 1 ✕) agent-vision");
  expect(documentTitle(3, 0)).toBe("(3 ▶) agent-vision");
  expect(documentTitle(0, 4)).toBe("(4 ✕) agent-vision");
  expect(documentTitle(2, 1, true)).toBe("(2 ▶ · 1 ✕ · ✦) agent-vision");
  expect(documentTitle(0, 0, true)).toBe("(✦) agent-vision");
});

test("falhas não vistas são as novas desde a última olhada", () => {
  expect(unseenFailures(undefined, undefined)).toBe(0);
  expect(unseenFailures(5, undefined)).toBe(0);
  expect(unseenFailures(5, 5)).toBe(0);
  expect(unseenFailures(7, 5)).toBe(2);
  expect(unseenFailures(3, 5)).toBe(0);
});

test("link da tarefa usa o endereço do app com a rota em hash", () => {
  expect(taskLink("abc", { origin: "http://localhost:1420", pathname: "/" })).toBe("http://localhost:1420/#/tasks/abc");
  expect(taskLink("abc", { origin: "tauri://localhost", pathname: "/index.html" })).toBe("tauri://localhost/index.html#/tasks/abc");
});

test("Sua vez mostra só as principais para revisar, retidas ou com falha, e soma com fixadas e etiqueta", () => {
  const list = [
    task("v", "review", { pinned: true, labels: ["ui"] }), task("k", "blocked"), task("f", "failed", { labels: ["ui"] }),
    task("w", "waiting"), task("c", "completed"), task("filha", "failed", { parent_id: "v" }),
  ];
  expect(ids(applyFilter(list, "yours"))).toEqual(["v", "k", "f"]);
  expect(ids(applyFilter(list, "yours", { label: "ui" }))).toEqual(["v", "f"]);
  expect(ids(applyFilter(list, "yours", { pinnedOnly: true, label: "ui" }))).toEqual(["v"]);
  const counts = { ...taskCountsDefaults, review: 1, blocked: 2, failed: 3, completed: 9 };
  expect(filterCount(counts, "yours", true)).toBe(6);
  expect(filterCount(counts, "yours")).toBeUndefined();
});
