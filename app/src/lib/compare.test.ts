import { expect, test } from "vitest";
import type { FileDiff, Task } from "@/api";
import { compareCandidates, mergeFiles } from "@/lib/compare";

const base = { agent: "codex", cwd: "/p", autonomy: "edit", status: "completed", created_at: "", started_at: null, finished_at: null, exit_code: 0, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1 } as const;
const t = (id: string, prompt: string, extra: Partial<Task> = {}): Task => ({ ...base, id, prompt, ...extra }) as Task;

test("candidatos: reenvios e mesmo prompt, sem subtarefas", () => {
  const a = t("a", "Corrigir login");
  const tasks = [a, t("b", "corrigir login "), t("c", "outra", { retry_of: "a" }), t("d", "corrigir login", { parent_id: "x" }), t("e", "nada")];
  expect(compareCandidates(a, tasks).map((x) => x.id)).toEqual(["b", "c"]);
});

test("arquivos unidos dizem quem alterou cada um", () => {
  const f = (path: string): FileDiff => ({ path, old_path: null, change: "modified", additions: 1, deletions: 0, binary: false, truncated: false, patch: "" });
  expect(mergeFiles([f("b.ts"), f("a.ts")], [f("a.ts"), f("c.ts")]).map((x) => [x.path, x.side])).toEqual([
    ["a.ts", "both"],
    ["b.ts", "left"],
    ["c.ts", "right"],
  ]);
});
