import {
  CodeIcon, CopyIcon, DownloadIcon, EyeOffIcon, FolderPlusIcon, FolderXIcon, LayoutDashboardIcon, MessagesSquareIcon, OctagonXIcon, PauseIcon,
  PlusIcon, SettingsIcon, SheetIcon, SquareKanbanIcon, SquareTerminalIcon,
} from "lucide-react";
import type { Project } from "@/api";
import { runAction, type ActionContext, type ActionDef } from "@/lib/actions";
import type { DelegatePrefill } from "@/lib/ask-agent";

/**
 * As operações de um projeto (ou de uma pasta com sessões fora dos projetos), declaradas uma vez. O alvo é só
 * dado; quem executa é o `ProjectActionHost`, dono também das confirmações (remover, parar tudo).
 */
export type ProjectTarget = { kind: "project"; project?: Project; cwd: string };

export function isProjectTarget(value: unknown): value is ProjectTarget {
  return !!value && typeof value === "object" && "kind" in value && value.kind === "project"
    && "cwd" in value && typeof value.cwd === "string";
}

export const projectTargetOf = ({ payload }: Pick<ActionContext, "payload">) => isProjectTarget(payload) ? payload : undefined;
export const projectOfTarget = (ctx: Pick<ActionContext, "payload">) => projectTargetOf(ctx)?.project;

const project = (id: string, title: string, icon: ActionDef["icon"], [group, order]: [number, number],
  rule: (target: ProjectTarget) => boolean = (x) => !!x.project, extra: Partial<ActionDef> = {}): ActionDef => ({
  id, title, icon, category: "view", contextual: true,
  menu: { kind: "project", group, order },
  visible: (ctx) => { const target = projectTargetOf(ctx); return !!target && rule(target); },
  ...extra,
});

export const PROJECT_ACTIONS: ActionDef[] = [
  project("project.overview", "sidebar.projectOverview", LayoutDashboardIcon, [0, 0]),
  project("project.conversation", "projectConversation.open", MessagesSquareIcon, [0, 1]),
  project("project.board", "projectView.board", SquareKanbanIcon, [0, 2]),
  project("project.delegate", "palette.delegate", PlusIcon, [1, 0], undefined, {
    run: (ctx) => {
      const target = projectTargetOf(ctx);
      if (target) runAction("tasks.delegate", { kind: "prefill", cwd: target.cwd, prompt: "" } satisfies DelegatePrefill);
    },
  }),
  project("project.openEditor", "editor.open", CodeIcon, [1, 1]),
  project("project.openTerminal", "terminal.open", SquareTerminalIcon, [1, 2]),
  project("project.copyPath", "sidebar.copyPath", CopyIcon, [1, 3], () => true),
  // Só para o que o agent-vision clonou: as outras pastas não têm espelho para falar com o remoto.
  project("project.fetch", "projects.fetch.action", DownloadIcon, [1, 4], (x) => !!x.project?.origin),
  project("project.settings", "contextMenu.projectSettings", SettingsIcon, [2, 0]),
  project("project.exportTasks", "exportTasks.button", SheetIcon, [2, 1]),
  // Pausar: tarefas novas esperam na fila até retomar.
  project("project.pause", "pause.pause", PauseIcon, [2, 2], undefined, {
    titleFor: (ctx) => projectOfTarget(ctx)?.paused ? "pause.resume" : "pause.pause",
  }),
  project("project.add", "sidebar.addAsProject", FolderPlusIcon, [3, 0], (x) => !x.project),
  // Só fora dos projetos; remover um projeto já oculta a pasta dele.
  project("project.hide", "sidebar.hideFolder", EyeOffIcon, [3, 1], (x) => !x.project),
  project("project.stopAll", "stopAll.button", OctagonXIcon, [3, 1], undefined, { destructive: true }),
  project("project.remove", "sidebar.removeProject", FolderXIcon, [3, 2], undefined, { destructive: true }),
];
