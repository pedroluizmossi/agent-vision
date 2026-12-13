import { useTranslation } from "react-i18next";
import { FileTextIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { BotPending } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { GapStateBadge, RequestStateBadge } from "@/components/docbot/DocbotBadges";
import { useBotPending, useProjects } from "@/lib/daemon";
import { DOC_REQUEST_KEY } from "@/lib/daemon/bots";
import { citationLabel, projectName, pullLabel } from "@/lib/docbot";
import { useLastError } from "@/lib/mutation-state";

/**
 * Pendências do bot, agrupadas por pedido na ordem do daemon (em produção sem docs, depois mesclado, depois
 * aberto). Cada grupo abre o parecer do pedido.
 */
export function PendingList({ botId, onOpen }: { botId: string; onOpen: (requestId: string) => void }) {
  const { t } = useTranslation();
  const pending = useBotPending(botId);
  if (pending.isError) return <p role="alert" className="text-failed text-sm">{pending.error.message}</p>;
  if (!pending.data) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>;
  if (pending.data.length === 0) return <p className="text-muted-fg text-sm">{t("docbot.pending.empty")}</p>;
  return (
    <ul aria-label={t("docbot.pending.list")} className="flex flex-col gap-3">
      {pending.data.map((group) => <PendingGroup key={group.request.id} group={group} onOpen={onOpen} />)}
    </ul>
  );
}

function PendingGroup({ group, onOpen }: { group: BotPending; onOpen: (requestId: string) => void }) {
  const { t } = useTranslation();
  const projects = useProjects().data;
  const { request, gaps } = group;
  // Marcar como em produção é a ação do pedido, a mesma do parecer; a recusa aparece aqui.
  const released = useLastError([...DOC_REQUEST_KEY, "released"], (variables) => variables === request.id);
  const label = pullLabel(request.pull);
  return (
    <li aria-label={label} className="border-line flex flex-col gap-2 rounded-lg border p-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="font-mono text-sm font-medium">{label}</span>
        <RequestStateBadge state={request.state} />
        <span className="text-muted-fg text-xs">{t("docbot.pending.count", { count: gaps.length })}</span>
        <span className="ml-auto flex flex-wrap items-center gap-1">
          <ActionButton id="docRequest.markReleased" target={{ kind: "doc-request", request }} />
          <Button onClick={() => onOpen(request.id)}>
            <FileTextIcon aria-hidden className="size-4" /> <span>{t("docbot.pending.open")}</span>
          </Button>
        </span>
      </div>
      {request.title && <p className="text-muted-fg truncate text-xs" title={request.title}>{request.title}</p>}
      {request.state === "released" && <p className="text-failed text-xs">{t("docbot.pending.releasedWarning")}</p>}
      <ul className="divide-line flex flex-col divide-y text-sm">
        {gaps.map((gap) => (
          <li key={gap.id} className="flex flex-wrap items-center gap-x-3 gap-y-0.5 py-1.5">
            <span className="font-medium">{projectName(projects, gap.target_project)}</span>
            <code className="text-muted-fg min-w-0 truncate font-mono text-xs" title={gap.path}>
              {citationLabel({ path: gap.path, start_line: gap.start_line, end_line: gap.end_line })}
            </code>
            <span className="min-w-0 truncate" title={gap.subject}>{gap.subject}</span>
            <span className="ml-auto"><GapStateBadge state={gap.state} /></span>
          </li>
        ))}
      </ul>
      {released && <p role="alert" className="text-failed text-xs">{released.message}</p>}
    </li>
  );
}
