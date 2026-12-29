import { useTranslation } from "react-i18next";
import { ChevronRightIcon, RefreshCwIcon, WrenchIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { useDetailOpen } from "./DetailGroup";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { Task } from "@/api";
import { useTaskTools } from "@/lib/connections";
import { cx } from "@/lib/cx";
import { bytes } from "@/lib/format";

/**
 * As ferramentas que o daemon entrega à tarefa agora (pelo MCP dele) e o que ficou de fora, com o motivo:
 * conexão desligada, credencial que falhou, ferramenta de escrita numa tarefa só leitura. Consulta só ao abrir.
 */
export function TaskTools({ task }: { task: Task }) {
  const { t } = useTranslation();
  const state = useDetailOpen("tools", false);
  const { open } = state;
  const chosen = [...(task.connections ?? []), ...(task.skills ?? [])];
  const any = chosen.length > 0 || (task.plugin_tools?.length ?? 0) > 0 || (task.mcp_servers?.length ?? 0) > 0;
  const report = useTaskTools(task.id, any && open);
  if (!any) return null;
  const tools = report.data?.tools ?? [];
  const skipped = report.data?.skipped ?? [];
  const sources = report.data?.sources ?? [];
  return (
    <Collapsible {...state}>
      <div className="flex items-center gap-1">
        <CollapsibleTrigger className="group hover:bg-muted flex min-h-7 min-w-0 flex-1 justify-start gap-2 border-0 bg-transparent px-0 text-sm font-medium shadow-none">
          <WrenchIcon aria-hidden className="text-muted-fg size-4" /> {t("taskTools.title")}
          {chosen.length > 0 && <span className="text-muted-fg min-w-0 truncate text-xs font-normal" title={chosen.join(", ")}>({chosen.join(", ")})</span>}
          <ChevronRightIcon aria-hidden className="text-muted-fg ms-auto group-aria-expanded:rotate-90" />
        </CollapsibleTrigger>
        {open && (
          <Button
            aria-label={t("taskTools.refresh")}
            title={t("taskTools.refresh")}
            onClick={() => void report.refetch()} disabled={report.isFetching}
            className="ms-auto p-0.5"
          >
            <RefreshCwIcon aria-hidden className={cx("size-3.5", report.isFetching && "animate-spin motion-reduce:animate-none")} />
          </Button>
        )}
      </div>
      <CollapsiblePanel>
        <div className="flex flex-col gap-2 pt-1">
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
              {sources.length > 0 && (
                <div className="flex flex-col gap-1">
                  <h4 className="text-xs font-medium">{t("taskTools.weight")}</h4>
                  <ul aria-label={t("taskTools.weight")} className="flex flex-col gap-0.5 text-xs">
                    {sources.map((s) => {
                      const direct = (s.loaded_bytes ?? s.bytes) + s.instructions_bytes;
                      const later = s.bytes - (s.loaded_bytes ?? s.bytes);
                      return (
                        <li key={s.source} className="flex gap-2">
                          <span className="min-w-0 break-words">{s.source}</span>
                          <span className="text-muted-fg ms-auto shrink-0 text-end tabular-nums">
                            {bytes(direct)}{later > 0 && ` · ${t("taskTools.later", { size: bytes(later) })}`}
                          </span>
                        </li>
                      );
                    })}
                  </ul>
                  <p className="text-muted-fg text-xs">{t("taskTools.weightHint")}</p>
                </div>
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
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}
