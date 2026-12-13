import { useState } from "react";
import { useTranslation } from "react-i18next";
import { RefreshCwIcon, WrenchIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { Task } from "@/api";
import { useTaskTools } from "@/lib/connections";
import { cx } from "@/lib/cx";
import { defineControl } from "@/lib/control-actions";

const refreshAction = defineControl("taskTools.refresh", "taskTools.refresh");


/**
 * As ferramentas que o daemon entrega à tarefa agora (pelo MCP dele) e o que ficou de fora, com o motivo:
 * conexão desligada, credencial que falhou, ferramenta de escrita numa tarefa só leitura. Consulta só ao abrir.
 */
export function TaskTools({ task }: { task: Task }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const report = useTaskTools(task.id, open);
  const chosen = [...(task.connections ?? []), ...(task.skills ?? [])];
  const any = chosen.length > 0 || task.code_index || task.ai_memory || (task.plugin_tools?.length ?? 0) > 0 || (task.mcp_servers?.length ?? 0) > 0;
  if (!any) return null;
  const tools = report.data?.tools ?? [];
  const skipped = report.data?.skipped ?? [];
  return (
    <Collapsible open={open} onOpenChange={setOpen} className="flex flex-col gap-1">
      <div className="flex items-center gap-1">
        <CollapsibleTrigger className="flex items-center gap-1.5 text-sm font-medium">
          <WrenchIcon aria-hidden className="text-muted-fg size-4" /> {t("taskTools.title")}
          {chosen.length > 0 && <span className="text-muted-fg text-xs font-normal">({chosen.join(", ")})</span>}
        </CollapsibleTrigger>
        {open && (
          <Button
            aria-label={t("taskTools.refresh")}
            title={t("taskTools.refresh")}
            {...refreshAction.button(() => void report.refetch(), { disabled: report.isFetching })}
            className="ms-auto p-0.5"
          >
            <RefreshCwIcon aria-hidden className={cx("size-3.5", report.isFetching && "animate-spin motion-reduce:animate-none")} />
          </Button>
        )}
      </div>
      <CollapsiblePanel className="flex flex-col gap-2">
        {report.isPending && <p role="status" className="av-shimmer text-muted-fg text-xs">{t("taskTools.loading")}</p>}
        {report.isError && <p role="alert" className="text-failed text-xs">{report.error.message}</p>}
        {report.isSuccess && (
          <>
            {tools.length === 0 ? (
              <p className="text-muted-fg text-xs">{t("taskTools.none")}</p>
            ) : (
              <ul aria-label={t("taskTools.received")} className="flex flex-col gap-0.5 text-xs">
                {tools.map((tool) => (
                  <li key={tool.name} className="flex gap-2">
                    <code className="font-mono break-all">{tool.name}</code>
                    <span className="text-muted-fg ms-auto shrink-0">{tool.source}</span>
                  </li>
                ))}
              </ul>
            )}
            {skipped.length > 0 && (
              <ul aria-label={t("taskTools.skipped")} className="flex flex-col gap-0.5 text-xs">
                {skipped.map((s) => (
                  <li key={`${s.source}/${s.tool ?? ""}`} className="text-failed">
                    <code className="font-mono">{s.tool ?? s.source}</code>: {s.reason}
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </CollapsiblePanel>
    </Collapsible>
  );
}
