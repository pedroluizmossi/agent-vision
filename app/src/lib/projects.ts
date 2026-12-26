import { isSettled, type Project, type Task, type TaskSummary } from "@/api";
import { isWithin, pathDepth } from "@/lib/paths";
import { tauriCore } from "@/lib/sessions";

/** O projeto mais específico que contém `cwd` (regra de caminho em `lib/paths.ts`, também no Windows). */
export function projectOf(cwd: string | null, projects: Project[]): Project | undefined {
  if (!cwd) return undefined;
  let best: Project | undefined;
  for (const project of projects) {
    if (isWithin(cwd, project.path) && (!best || pathDepth(project.path) > pathDepth(best.path))) best = project;
  }
  return best;
}

/** Quantas tarefas e chats principais ainda andam no projeto: é o que "Parar tudo" alcança, com `countChats` ou sem. */
export function activeInProject(projectId: string, projects: Project[], tasks: Task[] = [], chats: TaskSummary[] = []): number {
  return [
    ...tasks.map((task) => ({ task, dir: task.origin_dir ?? task.cwd })),
    ...chats.map((task) => ({ task, dir: task.worktree?.repo ?? task.cwd })),
  ].filter(({ task, dir }) => !task.parent_id && !isSettled(task.status) && projectOf(dir, projects)?.id === projectId).length;
}

export const canPickDirectory = () => Boolean(tauriCore());

/** A pasta escolhida no seletor do sistema, como está: o daemon roda no mesmo sistema que o app. */
export async function pickDirectory(title: string): Promise<string | null> {
  const core = tauriCore();
  if (!core) return null;
  const picked = await core.invoke<string | string[] | null>("plugin:dialog|open", {
    options: { directory: true, multiple: false, title },
  });
  return Array.isArray(picked) ? (picked[0] ?? null) : picked;
}
