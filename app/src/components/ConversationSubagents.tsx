// A seção Subagentes do painel de detalhes: lista os subagentes internos abertos pela própria CLI
// (`Agent`, `Task`, `spawn_agent`, `vibe_spawn`, `task`) ao longo da conversa.
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { BotIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { TaskStatus } from "@/api";
import { count } from "@/lib/format";
import { conversationSubagents, type ConversationSubagent, type SubagentStatus } from "@/lib/subagents";
import { DetailGroup } from "./DetailGroup";
import { StatusDot } from "./StatusBadge";

const DOT_STATUS: Record<SubagentStatus, TaskStatus> = {
  running: "running",
  completed: "completed",
  failed: "failed",
  stopped: "cancelled",
};

function jumpToSubagent(id: string) {
  const escaped = typeof CSS !== "undefined" && typeof CSS.escape === "function"
    ? CSS.escape(id)
    : id.replace(/["\\]/g, "\\$&");
  document.querySelector(`[data-subagent="${escaped}"]`)?.scrollIntoView({ behavior: "smooth", block: "center" });
}

function subagentMeta(item: ConversationSubagent, toolsLabel: string | null): string {
  const parts: string[] = [];
  if (item.agentType && item.agentType !== item.title) parts.push(item.agentType);
  const names = item.names.join(", ");
  if (names && names !== item.title) parts.push(names);
  if (toolsLabel) parts.push(toolsLabel);
  return parts.join(" · ");
}

export function ConversationSubagents({ messages, running = false }: {
  messages: ReadonlyArray<UIMessage>;
  running?: boolean;
}) {
  const { t } = useTranslation();
  const subagents = useMemo(() => conversationSubagents(messages, running), [messages, running]);
  if (subagents.length === 0) return null;

  const active = subagents.filter((item) => item.status === "running").length;
  const summary = active > 0
    ? t("chat.subagentsRunning", { running: count(active), total: count(subagents.length) })
    : count(subagents.length);

  return (
    <DetailGroup id="subagents" icon={BotIcon} label={t("chat.subagents")} summary={summary}>
      <ul aria-label={t("chat.subagentsList")} className="flex flex-col gap-1">
        {subagents.map((item) => {
          const status = DOT_STATUS[item.status];
          const toolsLabel = item.tools > 0 ? t("chat.subagentsTools", { count: item.tools }) : null;
          const meta = subagentMeta(item, toolsLabel);
          const tooltip = [t(`task.status.${status}`), item.title, meta].filter(Boolean).join(" · ");
          return (
            <li key={item.id} className="min-w-0">
              <Button
                aria-label={t("chat.subagentsJump", { name: item.title })}
                title={tooltip}
                onClick={() => jumpToSubagent(item.id)}
                className="hover:bg-muted flex h-auto w-full min-w-0 items-start justify-start gap-2 border-transparent bg-transparent px-1 py-1 text-start text-sm font-normal shadow-none"
              >
                <span className="mt-1.5 shrink-0">
                  <StatusDot status={status} />
                </span>
                <span className="sr-only">{t(`task.status.${status}`)}: </span>
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate">{item.title}</span>
                  {meta && <span className="text-muted-fg truncate text-xs tabular-nums">{meta}</span>}
                </span>
              </Button>
            </li>
          );
        })}
      </ul>
    </DetailGroup>
  );
}
