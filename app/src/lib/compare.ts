import type { FileDiff, Task } from "@/api";

/** Tarefas que valem comparar com `task`: reenvios ligados a ela e as do mesmo prompt. */
export function compareCandidates(task: Task, tasks: Task[]): Task[] {
  const prompt = task.prompt.trim().toLowerCase();
  return tasks.filter(
    (other) =>
      other.id !== task.id &&
      !other.parent_id &&
      (other.retry_of === task.id || task.retry_of === other.id || other.prompt.trim().toLowerCase() === prompt),
  );
}

export const MAX_COMPARE = 4;

/** Ids da rota de comparação: `ids=a,b,c` e, para links antigos, `a`/`b`; sem repetidos, no máximo quatro. */
export function compareIds(search: { ids?: string; a?: string; b?: string }): string[] {
  const all = [...(search.ids ?? "").split(","), search.a ?? "", search.b ?? ""].map((id) => id.trim()).filter(Boolean);
  return [...new Set(all)].slice(0, MAX_COMPARE);
}

export interface FileRow {
  path: string;
  /** Diff de cada tarefa, na ordem das colunas; `undefined` quando ela não mexeu no arquivo. */
  diffs: (FileDiff | undefined)[];
  /** Quantas tarefas mexeram no arquivo. */
  touched: number;
}

/** Une os arquivos alterados de N tarefas numa linha por arquivo, com o +/− de cada uma. */
export function mergeFiles(lists: (FileDiff[] | undefined)[]): FileRow[] {
  const map = new Map<string, FileRow>();
  lists.forEach((files, column) => {
    for (const f of files ?? []) {
      const row = map.get(f.path) ?? { path: f.path, diffs: lists.map(() => undefined), touched: 0 };
      row.diffs[column] = f;
      row.touched += 1;
      map.set(f.path, row);
    }
  });
  return [...map.values()].sort((a, b) => a.path.localeCompare(b.path));
}

/** Linhas alteradas (+ e −) de uma lista de arquivos. */
export function changedLines(files: FileDiff[]): number {
  return files.reduce((sum, f) => sum + f.additions + f.deletions, 0);
}

/** Tempo de execução em ms de uma tarefa que terminou; `null` enquanto roda ou sem horários. */
export function elapsedMs(task: Task): number | null {
  if (!task.started_at || !task.finished_at) return null;
  const ms = Date.parse(task.finished_at) - Date.parse(task.started_at);
  return Number.isFinite(ms) ? Math.max(0, ms) : null;
}

export interface Contender {
  id: string;
  cost: number | null;
  ms: number | null;
  lines: number | null;
}

export interface Winners {
  cost: string[];
  time: string[];
  lines: string[];
}

/** Quem ganha em cada critério (menor valor; empates levam todos). Só conta com duas ou mais tarefas medidas. */
export function winners(contenders: Contender[]): Winners {
  const best = (key: "cost" | "ms" | "lines") => {
    const measured = contenders.filter((c) => c[key] != null);
    if (measured.length < 2) return [];
    const min = Math.min(...measured.map((c) => c[key] as number));
    return measured.filter((c) => c[key] === min).map((c) => c.id);
  };
  return { cost: best("cost"), time: best("ms"), lines: best("lines") };
}
