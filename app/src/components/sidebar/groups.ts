// Tarefas e sessões agrupadas por projeto ou pasta.

import { isSettled, type Project, type Task, type TaskSummary } from "@/api";
import { basename } from "@/lib/format";
import { trimPath } from "@/lib/paths";
import { type HiddenFolder, hiddenBy } from "@/lib/hidden-folders";
import { projectOf } from "@/lib/projects";
import type { LocalSession } from "@/lib/sessions";
import type { Filter } from "@/router-search";
import { applyFilter, type TaskListFilter } from "./filters";

export type Group = {
  key: string;
  project?: Project;
  cwd: string;
  tasks: Task[];
  sessions: LocalSession[];
  activeTasks: number;
  activeSessions: number;
  /** Fora da lista: as ocultações que cobrem todas as tarefas desta pasta. */
  hiddenBy?: HiddenFolder[];
};

/** A session counts as active with an open terminal or when its history changed recently. */
export const RECENT_SESSION_MS = 5 * 60_000;

/** Mantém o objeto do grupo que não mudou: com ele igual, o projeto dele não é redesenhado (`memo`). */
export function reuseGroups(previous: readonly Group[], next: Group[]): Group[] {
  const old = new Map(previous.map((group) => [group.key, group]));
  const same = <T,>(a: readonly T[], b: readonly T[]) => a.length === b.length && a.every((item, i) => item === b[i]);
  return next.map((group) => {
    const before = old.get(group.key);
    return before && before.project === group.project && before.cwd === group.cwd
      && before.activeTasks === group.activeTasks && before.activeSessions === group.activeSessions
      && same(before.tasks, group.tasks) && same(before.sessions, group.sessions) && same(before.hiddenBy ?? [], group.hiddenBy ?? [])
      ? before : group;
  });
}

export function groups(
  projects: Project[],
  tasks: Task[],
  filter: Filter,
  extra: TaskListFilter,
  sessions: LocalSession[],
  isSessionActive: (session: LocalSession) => boolean,
  locale: string | undefined,
  countSubtasks = false,
  activeChats: TaskSummary[] = [],
  hidden: readonly HiddenFolder[] = [],
): Group[] {
  const group = (key: string, cwd: string, project?: Project): Group =>
    ({ key, project, cwd, tasks: [], sessions: [], activeTasks: 0, activeSessions: 0 });
  const registered = new Map<string, Group>(
    projects.map((p) => [p.id, group(p.id, p.path, p)]),
  );
  const outside = new Map<string, Group>();
  /** Pastas com uma tarefa que nenhuma ocultação cobre. */
  const uncovered = new Set<Group>();
  const shown = new Set(applyFilter(tasks, filter, extra));
  for (const task of tasks) {
    const project = projectOf(task.origin_dir ?? task.cwd, projects);
    let target = project && registered.get(project.id);
    if (!target) {
      const cwd = trimPath(task.cwd);
      target = outside.get(cwd);
      if (!target) outside.set(cwd, (target = group(`cwd:${cwd}`, cwd)));
      // Conta toda tarefa, também a que o filtro da lista esconde: é a tarefa nova que traz a pasta de volta.
      const by = hiddenBy(task, hidden);
      if (!by) uncovered.add(target);
      else if (!target.hiddenBy?.includes(by)) (target.hiddenBy ??= []).push(by);
    }
    if (shown.has(task)) target.tasks.push(task);
    // O selo do projeto segue "Contar subtarefas", como o filtro "Ativas" do topo.
    if (!isSettled(task.status) && (countSubtasks || !task.parent_id)) target.activeTasks++;
  }
  for (const chat of activeChats) {
    const target = registered.get(projectOf(chat.worktree?.repo ?? chat.cwd, projects)?.id ?? "");
    if (target && (countSubtasks || !chat.parent_id)) target.activeTasks++;
  }
  for (const session of sessions) {
    const project = projectOf(session.cwd, projects);
    const target = project && registered.get(project.id);
    if (!target) continue;
    target.sessions.push(session);
    if (isSessionActive(session)) target.activeSessions++;
  }
  const byName = (a: Group, b: Group) =>
    (a.project?.name ?? basename(a.cwd)).localeCompare(b.project?.name ?? basename(b.cwd), locale);
  for (const g of uncovered) delete g.hiddenBy;
  const visibleOutside = [...outside.values()].filter((g) => g.hiddenBy || g.tasks.length > 0);
  return [...[...registered.values()].sort(byName), ...visibleOutside.sort(byName)];
}
