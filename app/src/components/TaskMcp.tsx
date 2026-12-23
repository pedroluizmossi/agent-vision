import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { PlugIcon, RefreshCwIcon } from "lucide-react";
import { api, type McpState, type Task } from "@/api";
import { cx } from "@/lib/cx";
import { useAgentFeature } from "@/lib/daemon";
import { count } from "@/lib/format";
import { DetailGroup } from "./DetailGroup";

const TONE: Record<McpState, string> = {
  connected: "text-completed", connecting: "text-waiting", failed: "text-failed", needs_login: "text-waiting", disabled: "text-muted-fg",
};

/**
 * Os servidores MCP que a própria CLI carregou, com os que não conectaram na frente (ADR 0059). Só a pedido: perguntar abre
 * a sessão da CLI, se ela estiver fechada, e por isso expandir a seção não pergunta. As ferramentas que o daemon entrega ficam em `TaskTools`.
 */
export function TaskMcp({ task }: { task: Task }) {
  const { t } = useTranslation();
  const has = useAgentFeature();
  const [asked, setAsked] = useState(false);
  const report = useQuery({
    queryKey: ["task-mcp", task.id], queryFn: () => api.taskMcp(task.id), enabled: asked, retry: false, staleTime: Infinity,
    // Com a sessão recém-aberta, a CLI ainda está conectando: pergunta de novo por até um minuto.
    refetchInterval: ({ state }) => state.dataUpdateCount < 30 && state.data?.some((s) => s.state === "connecting") ? 2000 : false,
  });
  if (!task.session_id || !has(task.agent, "mcp_status")) return null;
  const connected = report.data?.filter((server) => server.state === "connected").length ?? 0;
  return (
    <DetailGroup id="mcp" label={t("taskMcp.title")} icon={PlugIcon} initial={false}
      summary={!!report.data?.length && t("taskMcp.connected", { connected: count(connected), total: count(report.data.length) })}>
      {!asked && <p className="text-muted-fg text-xs">{t("taskMcp.hint")}</p>}
      <Button onClick={() => (asked ? void report.refetch() : setAsked(true))} disabled={report.isFetching} className="h-7 gap-1.5 self-start text-xs">
        {asked && <RefreshCwIcon aria-hidden className={cx("size-3.5", report.isFetching && "animate-spin motion-reduce:animate-none")} />}
        {t(asked ? "taskMcp.recheck" : "taskMcp.check")}
      </Button>
      {asked && report.isPending && <p role="status" className="av-shimmer text-muted-fg text-xs">{t("taskMcp.loading")}</p>}
      {report.isError && <p role="alert" className="text-failed text-xs">{report.error.message}</p>}
      {report.data?.length === 0 && <p className="text-muted-fg text-xs">{t("taskMcp.none")}</p>}
      {report.data && report.data.length > 0 && (
        <ul aria-label={t("taskMcp.title")} className="flex flex-col gap-1 text-xs">
          {report.data.map((server) => (
            <li key={server.name} className="flex flex-col">
              <span className="flex gap-2">
                <span className="min-w-0 truncate font-medium">{server.name}</span>
                <span className={cx("ms-auto shrink-0", TONE[server.state])}>{t(`taskMcp.state.${server.state}`)}</span>
                {!!server.tools && <span className="text-muted-fg shrink-0 tabular-nums">{t("taskMcp.tools", { count: server.tools })}</span>}
              </span>
              {server.error && <span className="text-muted-fg wrap-anywhere">{server.error}</span>}
            </li>
          ))}
        </ul>
      )}
    </DetailGroup>
  );
}
