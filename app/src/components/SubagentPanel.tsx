// Os detalhes de um subagente da CLI: a conversa dele ao lado da conversa da tarefa, ou na tela inteira. É leitura do
// histórico, relida enquanto ele trabalha; não há campo para falar com ele.
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Maximize2Icon, Minimize2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Task } from "@/api";
import { useStickToBottom } from "@/hooks/use-stick-to-bottom";
import { SUBAGENT_DOT, useCliSubagentConversation, type SubagentRow } from "@/lib/cli-subagents";
import { taskRoots } from "./ChangedFiles";
import { DetailsPanel } from "./ConversationDetails";
import { TaskFileLinks } from "./FileLinks";
import { StatusDot } from "./StatusBadge";
import { SubagentTime } from "./SubagentScope";
import { Transcript } from "./Transcript";

export function SubagentPanel({ task, row, onClose, overlay = false }: {
  task: Task;
  row: SubagentRow;
  onClose: () => void;
  /** Sempre por cima da conversa: onde não cabe um painel ao lado. */
  overlay?: boolean;
}) {
  const { t } = useTranslation();
  const subagent = row.subagent!;
  const conversation = useCliSubagentConversation(task.id, subagent);
  const [expanded, setExpanded] = useState(false);
  const full = overlay || expanded;
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  const content = useCallback((node: HTMLElement | null) => {
    if (node?.parentElement) node.parentElement.tabIndex = -1;
    setScroller(node?.parentElement ?? null);
  }, []);
  useStickToBottom(scroller, conversation.data);
  const aside = scroller?.closest("aside");
  // O foco entra com o painel: a linha que o abriu pode ter saído da tela.
  useEffect(() => { scroller?.focus({ preventScroll: true }); }, [scroller]);
  // Cobrindo a tela, o que fica embaixo sai do Tab e dos leitores de tela.
  useEffect(() => {
    if (!full || !aside?.parentElement) return;
    const covered = [...aside.parentElement.children].filter((el) => el !== aside && !el.hasAttribute("inert"));
    for (const el of covered) el.setAttribute("inert", "");
    return () => { for (const el of covered) el.removeAttribute("inert"); };
  }, [full, aside]);
  const status = SUBAGENT_DOT[row.status];
  const meta = [row.agentType, ...row.names, subagent.model].filter((text) => text && text !== row.title).join(" · ");
  const expandLabel = t(expanded ? "subagent.collapse" : "subagent.expand");
  return (
    <DetailsPanel
      label={t("subagent.details", { name: row.title })}
      closeLabel={t("subagent.close")}
      onClose={onClose}
      width={full ? "absolute! inset-0 w-full" : "w-[min(36rem,100%)] lg:w-[28rem] xl:w-[36rem]"}
      selector={
        <div className="flex min-w-0 items-center gap-2">
          <StatusDot status={status} />
          <div className="min-w-0 flex-1">
            <h2 className="truncate text-sm font-medium" title={row.title}>{row.title}</h2>
            <p className="text-muted-fg flex min-w-0 gap-1.5 text-xs">
              <span className="shrink-0">{t(`subagent.status.${row.status}`)}</span>
              <SubagentTime row={row} className="shrink-0 tabular-nums" />
              {meta && <span className="truncate font-mono">{meta}</span>}
            </p>
          </div>
          {!overlay && (
            <Button
              aria-label={expandLabel}
              title={expandLabel}
              onClick={() => setExpanded(!expanded)}
              className="text-muted-fg size-7 border-transparent bg-transparent p-0 shadow-none"
            >
              {expanded ? <Minimize2Icon aria-hidden /> : <Maximize2Icon aria-hidden />}
            </Button>
          )}
        </div>
      }
    >
      <div ref={content} className="mx-auto w-full max-w-4xl px-4 py-4">
        {conversation.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("session.conversationLoading")}</p>}
        {conversation.isError && !conversation.data && (
          <div className="flex flex-wrap items-center gap-3">
            <p role="alert" className="text-failed text-sm">{t("subagent.error")}</p>
            <Button onClick={() => void conversation.refetch()} disabled={conversation.isFetching}>{t("session.retry")}</Button>
          </div>
        )}
        {conversation.data && (conversation.data.length > 0 ? (
          <TaskFileLinks task={task}>
            <Transcript key={subagent.id} messages={conversation.data} running={row.status === "running"} roots={taskRoots(task)} />
          </TaskFileLinks>
        ) : <p className="text-muted-fg text-sm">{t("session.empty")}</p>)}
      </div>
    </DetailsPanel>
  );
}
