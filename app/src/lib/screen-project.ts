import { useParams } from "@tanstack/react-router";
import type { Project } from "@/api";
import { useTask } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";

/** Projeto da tela atual (visão do projeto, quadro do projeto ou tarefa), se houver. */
export function useScreenProject(projects: Project[]): Project | null {
  const params = useParams({ strict: false }) as { projectId?: string; taskId?: string };
  const task = useTask(params.taskId ?? "").data;
  if (params.projectId) return projects.find((p) => p.id === params.projectId) ?? null;
  if (task) return projectOf(task.origin_dir ?? task.cwd, projects) ?? null;
  return null;
}
