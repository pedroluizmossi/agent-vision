import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { ArrowDownIcon, ArrowUpRightIcon, SquareIcon, SquareKanbanIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import {
  ScrollArea,
  ScrollAreaContent,
  ScrollAreaScrollbar,
  ScrollAreaScrollToEnd,
  ScrollAreaThumb,
  ScrollAreaViewport,
} from "@ui-sdk/react/scroll-area";
import { toast } from "@ui-sdk/react/toast";
import { isTerminal, type Task } from "@/api";
import { cx } from "@/lib/cx";
import { useCancelTask, usePromoteChat, useTaskEvents } from "@/lib/daemon";
import { basename } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { taskChatErrorKey, useTaskChat } from "@/lib/task-chat";
import { AgentChip } from "./StatusBadge";
import { Composer } from "./TaskView";
import { Transcript } from "./Transcript";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/**
 * Conversa de uma tarefa: transcript ao vivo e campo para continuar. `compact` (o bot de ajuda) tira
 * a pasta e a autonomia da barra e aperta as margens.
 */
export function ChatView({ task, compact = false }: { task: Task; compact?: boolean }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const events = useTaskEvents(task.id).data ?? [];
  const chat = useTaskChat(task, events);
  const cancel = useCancelTask();
  const promote = usePromoteChat();
  const [message, setMessage] = useState("");
  const running = !isTerminal(task.status);
  const errorKey = taskChatErrorKey(chat.error);
  const spent = costText(taskParts(task), useCostDisplay());

  return (
    <div className="grid h-full min-h-0 grid-rows-[max-content_minmax(0,1fr)_max-content]">
      <div className="border-line text-muted-fg flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 border-b px-4 py-1.5 text-xs">
        <AgentChip agent={task.agent} />
        {!compact && <code className="min-w-0 truncate font-mono" title={task.cwd}>{basename(task.cwd)}</code>}
        {!compact && <span>{t(`delegate.autonomy.${task.autonomy}`)}</span>}
        {spent && <span className="tabular-nums">{spent}</span>}
        <div className="ms-auto flex items-center gap-1">
          {running && (
            <Button className={cx(ghost, "text-failed text-xs")} onClick={() => cancel.mutate(task.id)}>
              <SquareIcon aria-hidden className="size-3.5" /> {t("panel.stop")}
            </Button>
          )}
          {task.chat ? (
            <Button
              className={cx(ghost, "text-xs")}
              disabled={promote.isPending}
              title={t("panel.promoteHint")}
              onClick={() =>
                promote
                  .mutateAsync(task.id)
                  .then(() => toast.success(t("panel.promoted")))
                  .catch((e: Error) => toast.error(t("panel.promoteError"), { description: e.message }))
              }
            >
              <SquareKanbanIcon aria-hidden className="size-3.5" /> {t("panel.promote")}
            </Button>
          ) : (
            <span>{t("panel.onBoard")}</span>
          )}
          <Button
            className={cx(ghost, "text-xs")}
            onClick={() => void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s })}
          >
            <ArrowUpRightIcon aria-hidden className="size-3.5" /> {t("panel.openFull")}
          </Button>
        </div>
      </div>
      <ScrollArea stickToEnd aria-label={t("panel.conversation")} className="relative min-h-0 min-w-0 rounded-none border-0">
        <ScrollAreaViewport className="h-full overscroll-y-contain">
          <ScrollAreaContent className={cx("mx-auto flex max-w-4xl flex-col gap-4 py-3", compact ? "px-3" : "px-4")}>
            <Transcript messages={chat.messages} running={running} showTechnical={false} />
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
        text={message}
        setText={setMessage}
        inputRef={null}
        disabled={running}
        canContinue={task.session_id != null || running}
        closed={false}
        onSend={(text) => chat.sendMessage(text)}
        error={errorKey ? t(errorKey) : (chat.error?.message ?? null)}
      />
    </div>
  );
}
