// A tela em que o usuário está, para o assistente entender "esta tarefa" ou "esta tela" (ADR 0104). O usuário vê e desliga.
import { useTranslation } from "react-i18next";
import { useParams, useRouterState } from "@tanstack/react-router";
import { useProjects, useTask } from "@/lib/daemon";
import { taskName } from "@/lib/task-name";

const TITLES: Record<string, string> = {
  "/": "nav.home", "/chat": "nav.chat", "/orchestration": "orch.nav", "/board": "nav.board", "/live": "nav.live", "/bots": "nav.bots",
  "/workflows": "nav.workflows", "/schedules": "nav.agenda", "/usage": "nav.usage", "/store": "nav.store",
};

export interface ScreenContext {
  kind: "screen" | "task" | "project";
  /** O nome que o usuário vê. */
  label: string;
  /** A linha que vai no fim da mensagem. */
  line: string;
}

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
    return { kind: "task", label, line: t("help.screen.task", { label, id: task.id }) };
  }
  if (project) {
    const label = plain(project.name);
    return { kind: "project", label, line: t("help.screen.project", { label, id: project.id }) };
  }
  const base = "/" + (path.split("/")[1] ?? "");
  const title = TITLES[base];
  return title ? { kind: "screen", label: t(title), line: t("help.screen.page", { label: t(title), path }) } : null;
}
