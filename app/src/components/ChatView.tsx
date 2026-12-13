import { TaskMenu } from "@/components/menus/TaskMenu";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { ArrowDownIcon, ArrowUpRightIcon, PanelRightIcon, SquareIcon } from "lucide-react";
import type { ReactNode } from "react";
import type { UIMessage } from "@tanstack/ai";
import { Button } from "@ui-sdk/react/button";
import {
  ScrollArea,
  ScrollAreaContent,
  ScrollAreaScrollbar,
  ScrollAreaScrollToEnd,
  ScrollAreaThumb,
  ScrollAreaViewport,
} from "@ui-sdk/react/scroll-area";
import { isIdle, type Task } from "@/api";
import { cx } from "@/lib/cx";
import { pointerFocusProps } from "@/lib/pointer-focus";
import { useCancelTask, useTaskEvents, useTaskTree } from "@/lib/daemon";
import { basename } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { useTaskChat } from "@/lib/task-chat";
import { taskName } from "@/lib/task-name";
import { useTaskWorkspace } from "@/lib/task-workspace";
import { subtaskFace, TaskCli, TaskFace, TaskFaceLine } from "./TaskFace";
import { Composer, useActiveSubtasks } from "./Composer";
import { PromoteChatButton, RenameTaskButton } from "./ConversationActions";
import { PluginChat, MessageActions, MessageDraft } from "./PluginSurfaces";
import { Transcript } from "./Transcript";
import { taskRoots } from "./ChangedFiles";
import { ConversationHeader } from "./ConversationHeader";
import { WaitReason } from "./WaitReason";
import { useBotRequests } from "./BotRequestCards";
import { defineControl } from "@/lib/control-actions";

const cancelAllAction = defineControl("chatView.cancelAll", "task.cancelAll");
const openFullAction = defineControl("chatView.openFull", "panel.openFull");
const detailsAction = defineControl("chatView.details", "contextMenu.actions");


const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/**
 * Conversa de uma tarefa: transcript ao vivo e campo para continuar. `compact` (o bot de ajuda) tira
 * a pasta e a autonomia da barra e aperta as margens. O rascunho é o mesmo da tela da tarefa.
 */
export function ChatView({ task, compact = false, details }: {
  task: Task;
  compact?: boolean;
  /** Na tela de chat: o painel de detalhes ao lado, com o botão que o abre e fecha no cabeçalho. */
  details?: { open: boolean; toggle: () => void; render: (messages: ReadonlyArray<UIMessage>) => ReactNode };
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const eventsQuery = useTaskEvents(task.id);
  const events = eventsQuery.data ?? [];
  const chat = useTaskChat(task, events);
  const cancel = useCancelTask();
  const { workspace: { message }, update } = useTaskWorkspace(task);
  const running = !isIdle(task.status);
  const spent = costText(taskParts(task), useCostDisplay());
  const closed = task.worktree != null && task.worktree.state !== "active";
  // Rostos de quem entregou resultado (as subtarefas, como os pedidos a bots).
  const tree = useTaskTree(task).data;
  // Os pedidos a bots desta conversa: no histórico, pelo horário; "Responder ao bot" vai ao campo.
  const bots = useBotRequests(task, closed, (text) => update((state) => ({ ...state, message: text })));
  // Parar fica no campo (Esc); com subtarefas ativas, o campo não oferece, e o botão daqui cancela tudo.
  const activeBelow = useActiveSubtasks(task);
  const cancelAll = running && activeBelow;

  const view = (
    <div className="grid h-full min-h-0 min-w-0 flex-1 grid-rows-[max-content_minmax(0,1fr)_max-content]">
      <ConversationHeader
        dense
        lead={<span className="flex items-center gap-1.5"><TaskFace task={task} metadata showName size="sm" status={task.status} /><TaskCli task={task} /></span>}
        title={!compact && (
          <span className="text-fg flex min-w-0 items-center gap-0.5">
            <TaskMenu task={task}><span className="truncate font-medium" title={task.prompt}>{taskName(task)}</span></TaskMenu>
            <RenameTaskButton task={task} />
          </span>
        )}
        status={<>
          {!compact && <code className="min-w-0 truncate font-mono" title={task.cwd}>{basename(task.cwd)}</code>}
          {!compact && <span>{t(`delegate.autonomy.${task.autonomy}`)}</span>}
          {spent && <span className="tabular-nums">{spent}</span>}
          <WaitReason task={task} />
        </>}
        actions={<>
          {!compact && <PluginChat key={task.id} task={task.id}
            insert={(text) => update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") }))}
            submit={closed ? undefined : chat.send} />}
          {cancelAll && (
            <Button
              className={cx(ghost, "text-failed text-xs")}
              {...cancelAllAction.button(() => cancel.mutate(task.id), { confirm: t("task.cancelAllTitle") })}
            >
              <SquareIcon aria-hidden className="size-3.5" /> {t("task.cancelAll")}
            </Button>
          )}
          {task.chat ? <PromoteChatButton task={task} className={cx(ghost, "text-xs")} /> : <span>{t("panel.onBoard")}</span>}
          <Button
            className={cx(ghost, "text-xs")}
            {...openFullAction.button(() => void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s }))}
          >
            <ArrowUpRightIcon aria-hidden className="size-3.5" /> {t("panel.openFull")}
          </Button>
        </>}
        view={details && (
            <Button
              aria-expanded={details.open}
              aria-label={t(details.open ? "chat.hideDetails" : "chat.showDetails")}
              title={t(details.open ? "chat.hideDetails" : "chat.showDetails")}
              {...detailsAction.button(details.toggle)}
              className={ghost}
            >
              <PanelRightIcon aria-hidden className="size-3.5" />
            </Button>
          )}
      />
      <ScrollArea stickToEnd aria-label={t("panel.conversation")} className="relative min-h-0 min-w-0 rounded-none border-0">
        {/* Rola pelo teclado (é parada de tabulação); o clique não mostra o anel de foco (ver index.css). */}
        <ScrollAreaViewport
          className="h-full overscroll-y-contain"
          {...pointerFocusProps}
        >
          <ScrollAreaContent className={cx("mx-auto flex max-w-4xl flex-col gap-4 py-3", compact ? "px-3" : "px-4")}>
            <MessageDraft cwd={task.cwd} update={closed ? undefined : update}>
              <MessageActions key={task.id} task={compact ? undefined : task.id}>
                <Transcript key={task.id} messages={chat.messages} running={running} taskId={task.id} animateNew={eventsQuery.isSuccess} permissionDock roots={taskRoots(task)}
                  face={<TaskFaceLine task={task} />} taskFace={(id) => subtaskFace(tree, id)} extras={bots.extras} />
              </MessageActions>
            </MessageDraft>
          </ScrollAreaContent>
        </ScrollAreaViewport>
        <ScrollAreaScrollbar>
          <ScrollAreaThumb />
        </ScrollAreaScrollbar>
        <ScrollAreaScrollToEnd
          aria-label={t("task.scrollToEnd")}
          className="bg-bg absolute right-6 bottom-3 transition-opacity not-data-visible:pointer-events-none not-data-visible:opacity-0"
        >
          <ArrowDownIcon aria-hidden />
        </ScrollAreaScrollToEnd>
      </ScrollArea>
      <Composer
        task={task}
        text={message}
        setText={(text) => update((state) => ({ ...state, message: text }))}
        history={chat.history}
        lastRequest={chat.lastRequest}
        closed={closed}
        onSend={chat.send}
        messages={chat.messages}
        continuing={bots.continuing}
        onContinuingChange={bots.setContinuing}
      />
    </div>
  );
  if (!details) return view;
  return (
    <div className="relative flex h-full min-h-0 min-w-0">
      {view}
      {details.open && details.render(chat.messages)}
    </div>
  );
}
