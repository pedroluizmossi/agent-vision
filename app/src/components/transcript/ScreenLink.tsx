// Onde o usuário estava ao escrever ao Assistente: uma linha discreta embaixo do balão (ADR 0104). O agent recebe também o id.

import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { AppWindowIcon, FolderIcon, MessageSquareIcon } from "lucide-react";
import { conversationRoute } from "@/lib/chats";
import { useProjects, useTask } from "@/lib/daemon";
import { screenAt } from "@/lib/screen-context";
import type { ScreenLine } from "@/lib/screen-line";
import { validateRootSearch } from "@/router-search";

const ICON = { task: MessageSquareIcon, project: FolderIcon, screen: AppWindowIcon };
const ROW = "text-muted-fg inline-flex max-w-[85%] min-w-0 items-center gap-1.5 text-xs";
const LINK = `${ROW} hover:text-fg no-underline hover:underline`;

/** O que a mensagem citou pode não existir mais: aí fica só o nome, sem link. */
export function ScreenLink({ screen }: { screen: ScreenLine }) {
  const { t } = useTranslation();
  const task = useTask(screen.kind === "task" ? screen.target : "").data;
  const project = useProjects().data?.find((p) => screen.kind === "project" && p.id === screen.target);
  const page = screen.kind === "screen" ? screenAt(screen.target) : null;
  const Icon = ICON[screen.kind];
  const at = t("transcript.screen.at", { name: screen.label || t(`transcript.screen.${screen.kind}`) });
  const content = <><Icon aria-hidden className="size-3.5 shrink-0" /><span className="min-w-0 truncate">{at}</span></>;
  const link = { className: LINK, title: `${t(`transcript.screen.open.${screen.kind}`)}: ${screen.label}` };
  if (task) return <Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => validateRootSearch(s)} {...link}>{content}</Link>;
  if (project) return <Link to="/projects/$projectId" params={{ projectId: project.id }} search={(s) => validateRootSearch(s)} {...link}>{content}</Link>;
  if (page) return <Link to={page} search={(s) => validateRootSearch(s)} {...link}>{content}</Link>;
  return <span className={ROW} title={screen.label}>{content}</span>;
}
