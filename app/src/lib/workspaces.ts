import { useCallback, useMemo, useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type Project, type Workspace } from "@/api";
import { useProjects } from "./daemon/projects";
import { updateSidebarState, useSidebarState } from "./sidebar-state";

export type ProjectScope = "all" | "unassigned" | "none" | `workspace:${string}` | `project:${string}`;
export const workspaceKey = ["workspaces"] as const;
const EMPTY: Workspace[] = [];

export function useWorkspaces() {
  return useQuery({ queryKey: workspaceKey, queryFn: api.workspaces, retry: false, staleTime: 60_000 });
}

export function scopeParam(scope: ProjectScope) {
  if (scope === "all") return undefined;
  return scope.startsWith("project:") ? scope.slice(8) : scope;
}

export function inScope(id: string | undefined, scope: ProjectScope, spaces: Workspace[]) {
  if (scope === "all") return true;
  if (!id) return scope === "none";
  if (scope === "unassigned") return !spaces.some(w => w.projects.includes(id));
  return scope === `project:${id}` || spaces.some(w => scope === `workspace:${w.id}` && w.projects.includes(id));
}

export function setProjectScope(scope: ProjectScope) {
  updateSidebarState(state => ({ ...state, scope }));
  setScopeFirst(true);
}

/**
 * O recorte foi escolhido depois da tela atual? Entre ele e o projeto da conversa aberta, os painéis de arquivos mostram o que o
 * usuário escolheu por último. Só em memória: ao reabrir o app, vale a tela.
 */
let scopeFirst = false;
const firstListeners = new Set<() => void>();

function setScopeFirst(next: boolean) {
  if (next === scopeFirst) return;
  scopeFirst = next;
  firstListeners.forEach(listener => listener());
}

/** O usuário foi a outra tela: o projeto dela passa a ser a escolha mais recente. */
export const screenChanged = () => setScopeFirst(false);

const subscribeFirst = (listener: () => void) => {
  firstListeners.add(listener);
  return () => void firstListeners.delete(listener);
};

export const useScopeFirst = () => useSyncExternalStore(subscribeFirst, () => scopeFirst);

export function useProjectScope() {
  return useSidebarState(s => s.scope ?? "all");
}

export function useScope() {
  const scope = useProjectScope();
  const spaces = useWorkspaces();
  // Estável enquanto o recorte não muda: a barra de projetos depende dele para não refazer a lista.
  const includes = useCallback((id?: string) =>
    (scope !== "unassigned" || !!spaces.data) && inScope(id, scope, spaces.data ?? EMPTY), [scope, spaces.data]);
  return { scope, spaces: spaces.data ?? EMPTY, param: scopeParam(scope), includes };
}

export function effectiveProject(project: Project, spaces: Workspace[]): Project {
  const source = spaces.find(w => w.primary_for.includes(project.id));
  if (!source) return project;
  const local = project.defaults;
  const inherited = source.defaults;
  return { ...project, defaults: {
    ...local,
    agent: local?.agent ?? inherited.agent,
    preset_id: local?.preset_id ?? inherited.preset_id,
    autonomy: local?.autonomy ?? inherited.autonomy,
    isolated: local?.isolated ?? inherited.isolated,
    account: local?.account ?? inherited.account,
  } };
}

export function useEffectiveProjects() {
  const projects = useProjects();
  const spaces = useWorkspaces().data ?? EMPTY;
  return useMemo(() => projects.data?.map(p => effectiveProject(p, spaces)) ?? [], [projects.data, spaces]);
}

/** Os projetos do espaço na ordem da conversa no espaço (ADR 0056): os que herdam dele primeiro, depois por nome. */
export function workspaceMembers(space: Workspace, projects: readonly Project[], locale?: string): Project[] {
  const primary = (p: Project) => (space.primary_for.includes(p.id) ? 0 : 1);
  return projects
    .filter(p => space.projects.includes(p.id))
    .sort((a, b) => primary(a) - primary(b) || a.name.localeCompare(b.name, locale));
}
