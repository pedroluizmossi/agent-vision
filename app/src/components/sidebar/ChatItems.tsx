import { memo, useEffect, useMemo } from "react";
import { useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { ChevronRightIcon, CornerDownRightIcon } from "lucide-react";
import { isSettled, succeeded, type Project, type Task } from "@/api";
import { awaitsPlan } from "@/lib/assistant";
import { conversationRoute } from "@/lib/chats";
import { useChatSubtasks, useProjectChats } from "@/lib/daemon";
import { usePanel } from "@/lib/bottom-panel";
import { cx } from "@/lib/cx";
import { taskName } from "@/lib/task-name";
import { setSubtasksOpen, useSidebarState } from "@/lib/sidebar-state";
import { aggregateStatus, nestSubtasks } from "@/lib/task-tree";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { count } from "@/lib/format";
import { TaskDuration } from "@/components/LiveTime";
import { SidebarRow } from "@/components/SidebarRow";
import { StatusDot } from "@/components/StatusBadge";
import { TaskCli, TaskMark } from "@/components/TaskFace";
import { applyFilter } from "./filters";
import { EntryMenu, PinnedMark, ProjectShortcut, RowState, Section, ShowMore, SidebarDate, SubtaskMark, SUBTASKS_PREFIX, useLimited } from "./sidebar-parts";

const EMPTY_TASKS: Task[] = [];

/**
 * As conversas avulsas (os chats do usuário) abertas na pasta do projeto, filtradas pelo daemon. Ficam numa seção
 * própria, que se comporta como a de tarefas: fixadas primeiro, os mesmos filtros e o que cada uma delegou
 * dentro dela. Clicar abre a conversa na tela de chat. O atalho de novo chat aparece mesmo sem conversas.
 */
export function ChatItems({ project, label, stateKey }: { project: Project; label: string; stateKey: string }) {
  const { t } = useTranslation();
  const mine = useProjectChats(project.id).data ?? EMPTY_TASKS;
  const delegated = useChatSubtasks().data ?? EMPTY_TASKS;
  const filter = useSearch({ from: "__root__", select: (s) => s.filter }) ?? "all";
  const pinnedOnly = useSidebarState((s) => s.pinnedOnly);
  const tag = useSidebarState((s) => s.label);
  const expanded = useSidebarState((s) => s.subtasks);
  const nested = useMemo(() => {
    const ids = new Set(mine.map((chat) => chat.id));
    const all = [...mine, ...delegated.filter((task) => ids.has(task.root_id ?? task.parent_id ?? ""))];
    return nestSubtasks(applyFilter(all, filter, { pinnedOnly, label: tag }).sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned)));
  }, [mine, delegated, filter, pinnedOnly, tag]);
  const { tabs, active, open } = usePanel();
  const routed = useParams({ strict: false, select: ({ taskId }) =>
    taskId && nested.some((n) => n.task.id === taskId || n.subtasks.some((sub) => sub.id === taskId)) ? taskId : undefined });
  const tab = open ? tabs.find((item) => item.id === active) : undefined;
  const shown = routed ?? (tab?.kind === "chat" ? tab.taskId : undefined);
  const selected = nested.findIndex((n) => n.task.id === shown || n.subtasks.some((sub) => sub.id === shown));
  const selectedParent = selected >= 0 && nested[selected]!.task.id !== shown ? nested[selected]!.task.id : undefined;
  useEffect(() => {
    if (selectedParent) setSubtasksOpen(selectedParent, true);
  }, [selectedParent]);
  const page = useLimited(nested, selected);
  if (mine.length === 0) return (
    <div className="text-muted-fg flex items-center justify-between ps-5 text-xs font-medium">
      {t("sidebar.chatCount", { count: 0 })}
      <ProjectShortcut project={project} chat />
    </div>
  );
  return (
    <Section title={t("sidebar.chatCount", { count: nested.length })} stateKey={stateKey} reveal={selected >= 0}
      action={<ProjectShortcut project={project} chat />}>
      {nested.length === 0 ? <p className="text-muted-fg px-1 text-xs">{t("sidebar.noMatchingChats")}</p> : (
        <ul aria-label={t("sidebar.projectChats", { name: label })} className="flex flex-col gap-0.5">
          {page.visible.flatMap(({ task: chat, subtasks }) => {
            const rows = [<ChatRow key={chat.id} chat={chat} current={chat.id === shown} />];
            if (subtasks.length === 0) return rows;
            const unfolded = !!expanded[chat.id];
            rows.push(<ChatSubtasksToggle key={`${SUBTASKS_PREFIX}${chat.id}`} chat={chat} subtasks={subtasks} open={unfolded} />);
            if (unfolded) rows.push(...subtasks.map((sub) => <ChatRow key={sub.id} chat={sub} current={sub.id === shown} nested />));
            return rows;
          })}
        </ul>
      )}
      <ShowMore {...page} />
    </Section>
  );
}

/** A linha "↳ N" de um chat que delegou: o mesmo desenho da lista de tarefas, num botão. */
function ChatSubtasksToggle({ chat, subtasks, open }: { chat: Task; subtasks: Task[]; open: boolean }) {
  const { t } = useTranslation();
  const status = aggregateStatus(subtasks) ?? "completed";
  const state = t(`task.status.${status}`);
  return (
    <li className="ms-4">
      <Button
        aria-expanded={open}
        aria-label={t(open ? "sidebar.hideSubtasks" : "sidebar.showSubtasks", { count: subtasks.length, status: state })}
        onClick={() => setSubtasksOpen(chat.id, !open)}
        className="text-muted-fg hover:text-fg hover:bg-muted h-auto w-full justify-start gap-1.5 rounded-lg border-transparent bg-transparent px-2 py-0.5 text-xs font-normal shadow-none"
      >
        <ChevronRightIcon aria-hidden className={cx("size-3 shrink-0", open && "rotate-90")} />
        <CornerDownRightIcon aria-hidden className="size-3 shrink-0" />
        <span className="tabular-nums">{count(subtasks.length)}</span>
        <StatusDot status={status} title={state} />
        <span className="truncate">{t("sidebar.subtaskCount", { count: subtasks.length })}</span>
      </Button>
    </li>
  );
}

const ChatRow = memo(function ChatRow({ chat, current, nested = false }: { chat: Task; current: boolean; nested?: boolean }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  // A orquestração sem plano aprovado tem worktree aberta, mas nada para revisar (ADR 0076).
  const planning = succeeded(chat.status) && awaitsPlan(chat);
  const state = t(planning ? "orch.noPlan" : `task.status.${chat.status}`);
  return (
    <li className={cx("av-entry relative", nested && "ms-4")}>
      <TaskMenu task={chat}>
        <Button
          onClick={() => void navigate({ to: conversationRoute(chat), params: { taskId: chat.id }, search: (s) => s })}
          aria-current={current ? "true" : undefined}
          data-settled={isSettled(chat.status) ? "true" : undefined}
          title={taskName(chat)}
          className="av-sidebar-row av-sidebar-chat h-auto w-full justify-start rounded-md border-transparent bg-transparent text-left font-normal shadow-none"
        >
          <SidebarRow
            mark={<TaskMark task={chat} metadata />}
            title={<><PinnedMark task={chat} />{taskName(chat)}</>}
            extra={<RowState task={chat} />}
            meta={<>
              <StatusDot status={planning ? "waiting" : chat.status} title={state} />
              <span className="sr-only">{state}: </span>
              <TaskCli task={chat} variant="short" />{" "}
              {/* Fora do chat dela (um filtro o escondeu), a subtarefa diz o que é. */}
              {chat.parent_id && !nested && <SubtaskMark />}{" "}
              <span className="av-chat-time ml-auto shrink-0 tabular-nums">
                {isSettled(chat.status) ? <SidebarDate iso={chat.created_at} /> : <TaskDuration task={chat} />}
              </span>
            </>}
          />
        </Button>
        <EntryMenu name={taskName(chat)} />
      </TaskMenu>
    </li>
  );
});
