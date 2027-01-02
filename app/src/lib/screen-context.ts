// A tela em que o usuário está, para o assistente entender "esta tarefa" ou "esta tela" (ADR 0104). O usuário vê e desliga.
import { useTranslation } from "react-i18next";
import { useParams, useRouterState } from "@tanstack/react-router";
import { useProjects, useTask } from "@/lib/daemon";
import type { PartOf } from "@/lib/message";
import { taskName } from "@/lib/task-name";

/** As telas que a mensagem cita pelo nome, pelo começo do caminho. */
export const SCREENS = {
  "/": "nav.home", "/chat": "nav.chat", "/orchestration": "orch.nav", "/board": "nav.board", "/live": "nav.live", "/bots": "nav.bots",
  "/workflows": "nav.workflows", "/schedules": "nav.agenda", "/usage": "nav.usage", "/store": "nav.store",
} as const;

/** A tela de um caminho (`/workflows/x` é a de workflows), ou `null` se o app não a tem. */
export const screenAt = (path: string): keyof typeof SCREENS | null => {
  const base = "/" + (path.split("/")[1] ?? "");
  return Object.hasOwn(SCREENS, base) ? base as keyof typeof SCREENS : null;
};

export type ScreenContext = PartOf<"screen">;

/** Um título vem de quem escreveu a tarefa: não pode fechar a marca nem abrir outra linha. */
const plain = (text: string) => text.replace(/[\[\]"“”\s]+/g, " ").trim().slice(0, 80);

/** `exclude`: a própria conversa do assistente, que aberta em tela cheia não é assunto dela mesma. */
export function useScreenContext(exclude?: string | null): ScreenContext | null {
  const { t } = useTranslation();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const params = useParams({ strict: false }) as { projectId?: string; taskId?: string };
  const task = useTask(params.taskId ?? "").data;
  const project = (useProjects().data ?? []).find((p) => p.id === params.projectId);
  if (params.taskId) {
    if (params.taskId === exclude || !task) return null;
    const label = plain(taskName(task));
    return { type: "screen", kind: "task", label, target: task.id, line: t("help.screen.task", { label, id: task.id }) };
  }
  if (project) {
    const label = plain(project.name);
    return { type: "screen", kind: "project", label, target: project.id, line: t("help.screen.project", { label, id: project.id }) };
  }
  const at = screenAt(path);
  const title = at && SCREENS[at];
  return title ? { type: "screen", kind: "screen", label: t(title), target: path, line: t("help.screen.page", { label: t(title), path }) } : null;
}
