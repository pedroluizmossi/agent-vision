import { createContext, useContext, useState, type ReactNode } from "react";
import type { Task, TaskFile } from "@/api";
import { loadUserSettings } from "@/lib/user-settings";

export type FileMode = "diff" | "edit";

export interface FileTab {
  path: string;
  mode: FileMode;
}

export interface Workspace {
  filesOpen: boolean;
  message: string;
  tab: string;
  /** Arquivos abertos no editor, na ordem das abas. */
  files: FileTab[];
  active: string | null;
  drafts: Record<string, TaskFile>;
}

export type WorkspaceUpdate = (change: (previous: Workspace) => Workspace) => void;

interface WorkspaceStore {
  tasks: Record<string, Workspace>;
  update: (id: string, initial: Workspace, change: (previous: Workspace) => Workspace) => void;
}

const Context = createContext<WorkspaceStore | null>(null);

export function TaskWorkspaceProvider({ children }: { children: ReactNode }) {
  const [tasks, setTasks] = useState<Record<string, Workspace>>({});
  return (
    <Context.Provider value={{
      tasks,
      update: (id, initial, change) => {
        setTasks((current) => ({ ...current, [id]: change(current[id] ?? initial) }));
      },
    }}>
      {children}
    </Context.Provider>
  );
}

/** Estado de trabalho (painel de arquivos, rascunhos) guardado por chave enquanto o app está aberto. */
export function useWorkspace(key: string, tab: string) {
  const store = useContext(Context);
  if (!store) throw new Error("TaskWorkspaceProvider ausente");
  const saved = store.tasks[key];
  // O painel começa como a configuração manda; depois vale o que o usuário fez nesta tarefa.
  const initial: Workspace = saved ?? {
    filesOpen: loadUserSettings().openFiles, message: "", tab, files: [], active: null, drafts: {},
  };
  const update: WorkspaceUpdate = (change) => store.update(key, initial, change);
  return { workspace: initial, update };
}

export function useTaskWorkspace(task: Task) {
  return useWorkspace(task.id, task.worktree ? "changed" : "all");
}

/** Sessões locais compartilham os arquivos do projeto, então o rascunho é do projeto. */
export function useProjectWorkspace(projectId: string) {
  return useWorkspace(`project:${projectId}`, "changed");
}

/** Abre (ou foca) a aba de um arquivo no modo pedido. */
export function openFile(state: Workspace, path: string, mode: FileMode): Workspace {
  const files = state.files.some((file) => file.path === path)
    ? state.files.map((file) => (file.path === path ? { path, mode } : file))
    : [...state.files, { path, mode }];
  return { ...state, files, active: path };
}

/** Fecha a aba e descarta o rascunho dela; o foco vai para a vizinha. */
export function closeFile(state: Workspace, path: string): Workspace {
  const index = state.files.findIndex((file) => file.path === path);
  if (index < 0) return state;
  const files = state.files.filter((file) => file.path !== path);
  const drafts = { ...state.drafts };
  delete drafts[path];
  const active = state.active === path ? (files[Math.min(index, files.length - 1)]?.path ?? null) : state.active;
  return { ...state, files, active, drafts };
}
