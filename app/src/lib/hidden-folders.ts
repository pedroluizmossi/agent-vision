/**
 * As pastas fora dos projetos ocultas na lateral. Oculta só a lista: tarefas, conversas e arquivos ficam como
 * estão. Guarda a hora em vez das tarefas: a pasta volta com a primeira tarefa criada depois dela, e as antigas,
 * inclusive as que só chegam em "Carregar tarefas mais antigas", não a trazem de volta.
 */
import type { Project, Task } from "@/api";
import { isWithin, samePath } from "./paths";

export type HiddenFolder = {
  path: string;
  /** Quando foi oculta (ms). */
  at: number;
  /** Projeto removido: vale também para as subpastas e as worktrees dele, que virariam grupos soltos. */
  tree: boolean;
};

/** A ocultação que cobre a tarefa, se houver. */
export function hiddenBy(task: Pick<Task, "cwd" | "origin_dir" | "created_at">, hidden: readonly HiddenFolder[]) {
  return hidden.find((folder) => Date.parse(task.created_at) <= folder.at
    && (folder.tree ? isWithin(task.origin_dir ?? task.cwd, folder.path) : samePath(task.cwd, folder.path)));
}

export function hideIn(hidden: HiddenFolder[], path: string, at: number, tree = false): HiddenFolder[] {
  const same = hidden.find((folder) => samePath(folder.path, path));
  // Ocultar de novo a pasta de um projeto removido não solta as subpastas dela.
  return [...hidden.filter((folder) => folder !== same), { path, at, tree: tree || !!same?.tree }];
}

export function showIn(hidden: HiddenFolder[], path: string): HiddenFolder[] {
  const next = hidden.filter((folder) => !samePath(folder.path, path));
  return next.length === hidden.length ? hidden : next;
}

/** Oculta as pastas dos projetos que saíram entre `before` e `now` e esquece as que estão num projeto cadastrado. */
export function syncProjects(hidden: HiddenFolder[], before: readonly Project[], now: readonly Project[], at: number): HiddenFolder[] {
  const ids = new Set(now.map((project) => project.id));
  const next = before.filter((project) => !ids.has(project.id))
    .reduce((list, project) => hideIn(list, project.path, at, true), hidden);
  const kept = next.filter((folder) => !now.some((project) => isWithin(folder.path, project.path)));
  return kept.length === next.length ? next : kept;
}
