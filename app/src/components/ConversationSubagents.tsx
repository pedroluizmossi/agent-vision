// A seção Subagentes do painel de detalhes: os subagentes internos abertos pela própria CLI (`Agent`, `Task`,
// `spawn_agent`, `invoke_subagent`, `vibe_spawn`, `task`) ao longo da conversa, os que rodam e os que terminaram. Na tarefa
// e no chat, a linha abre a conversa dele; numa sessão local, ou sem o histórico dele, leva até a chamada.
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useMutation } from "@tanstack/react-query";
import type { UIMessage } from "@tanstack/ai";
import { BotIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { api } from "@/api";
import { SUBAGENT_DOT, subagentRows, type SubagentRow } from "@/lib/cli-subagents";
import { count } from "@/lib/format";
import { conversationSubagents } from "@/lib/subagents";
import { jumpToSubagent } from "@/lib/transcript-reveal";
import { DetailGroup } from "./DetailGroup";
import { StatusDot } from "./StatusBadge";
import { SubagentButton, useSubagentScope } from "./SubagentScope";

const NONE = new Set<string>();

export function ConversationSubagents({ messages, running = false, alive, stopIn }: {
  messages: ReadonlyArray<UIMessage>;
  running?: boolean;
  /** Os ids dos subagentes em segundo plano agora, quando a CLI informa. */
  alive?: ReadonlySet<string>;
  /** A tarefa em que dá para parar um subagente em segundo plano. */
  stopIn?: string;
}) {
  const { t } = useTranslation();
  const scope = useSubagentScope();
  const own = useMemo(() => (scope ? null : subagentRows(conversationSubagents(messages, running, alive), [])), [scope, messages, running, alive]);
  const stop = useMutation({ mutationFn: (id: string) => api.stopBackground(stopIn!, id) });
  const rows = scope?.rows ?? own ?? [];
  if (rows.length === 0) return null;

  const active = rows.filter((row) => row.status === "running").length;
  const summary = active > 0
    ? t("chat.subagentsRunning", { running: count(active), total: count(rows.length) })
    : count(rows.length);
  // Só o que a CLI lista em segundo plano aceita o pedido de parar.
  const stoppable = (row: SubagentRow) => {
    if (!stopIn) return undefined;
    return [row.subagent?.id, ...(row.call?.sessions ?? [])].find((id) => id !== undefined && (alive ?? NONE).has(id));
  };

  return (
    <DetailGroup id="subagents" icon={BotIcon} label={t("chat.subagents")} summary={summary}>
      <ul aria-label={t("chat.subagentsList")} className="flex flex-col gap-1">
        {rows.map((row) => {
          const id = stoppable(row);
          return (
            <li key={row.key} className="flex min-w-0 items-center gap-2">
              <div className="min-w-0 flex-1">
                {scope && row.subagent ? <SubagentButton row={row} onOpen={scope.open} /> : <JumpButton row={row} />}
              </div>
              {id && (
                <Button
                  aria-label={t("chat.backgroundStop", { name: row.title })}
                  onClick={() => stop.mutate(id)}
                  disabled={stop.isPending && stop.variables === id}
                  className="text-failed h-7 shrink-0 px-2 text-xs"
                >
                  {t("services.stop")}
                </Button>
              )}
            </li>
          );
        })}
      </ul>
      {stop.isError && <p role="alert" className="text-failed text-xs">{stop.error.message}</p>}
    </DetailGroup>
  );
}

function JumpButton({ row }: { row: SubagentRow }) {
  const { t } = useTranslation();
  const status = SUBAGENT_DOT[row.status];
  const tools = row.call?.tools ?? 0;
  const meta = [row.agentType, row.names.join(", "), tools > 0 ? t("chat.subagentsTools", { count: tools }) : null]
    .filter((text) => text && text !== row.title).join(" · ");
  return (
    <Button
      aria-label={t("chat.subagentsJump", { name: row.title })}
      title={[t(`subagent.status.${row.status}`), row.title, meta].filter(Boolean).join(" · ")}
      onClick={() => row.call && jumpToSubagent(row.call.id, row.call.messageId)}
      className="hover:bg-muted flex h-auto w-full min-w-0 items-start justify-start gap-2 border-transparent bg-transparent px-1 py-1 text-start text-sm font-normal shadow-none"
    >
      <span className="mt-1.5 shrink-0">
        <StatusDot status={status} />
      </span>
      <span className="sr-only">{t(`subagent.status.${row.status}`)}: </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate">{row.title}</span>
        {meta && <span className="text-muted-fg truncate text-xs tabular-nums">{meta}</span>}
      </span>
    </Button>
  );
}
