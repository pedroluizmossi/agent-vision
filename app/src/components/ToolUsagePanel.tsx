import { useTranslation } from "react-i18next";
import { AGENT_LABEL, type AgentKind, type ToolUsage, type UsageSource } from "@/api";
import { useToolUsage } from "@/lib/daemon";
import { count } from "@/lib/format";
import { AgentChip } from "./StatusBadge";

const TOP = 8;

/** Ferramentas mais chamadas por agent no período (tarefas e/ou sessões locais), com uma barra relativa à mais usada. */
export function ToolUsagePanel({ days, source = "tasks" }: { days: number; source?: UsageSource }) {
  const { t } = useTranslation();
  const rows = useToolUsage(days, source).data ?? [];
  const byAgent = new Map<AgentKind, ToolUsage[]>();
  for (const row of rows) byAgent.set(row.agent, [...(byAgent.get(row.agent) ?? []), row]);
  if (byAgent.size === 0) return null;
  return (
    <section aria-labelledby="tool-usage" className="flex min-w-0 flex-col gap-2">
      <h2 id="tool-usage" className="text-sm font-semibold">{t("usage.tools.title")}</h2>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(14rem,1fr))] gap-4">
        {[...byAgent.entries()].map(([agent, tools]) => {
          const max = tools[0]?.calls ?? 1;
          return (
            <section key={agent} aria-label={t("usage.tools.agent", { agent: AGENT_LABEL[agent] })} className="border-line flex flex-col gap-2 rounded-lg border p-3">
              <AgentChip agent={agent} />
              <ol className="flex flex-col gap-1.5 text-xs">
                {tools.slice(0, TOP).map((tool) => (
                  <li key={tool.tool} className="flex flex-col gap-0.5">
                    <span className="flex justify-between gap-2">
                      <span className="truncate font-mono">{tool.tool}</span>
                      <span className="text-muted-fg shrink-0 tabular-nums">
                        {t("usage.tools.calls", { count: tool.calls, tasks: count(tool.tasks), unit: t(`usage.tools.unit.${source}`) })}
                      </span>
                    </span>
                    <span aria-hidden className="bg-muted h-1 overflow-hidden rounded-pill">
                      <span className="av-bar bg-primary block h-full" style={{ width: `${(tool.calls / max) * 100}%` }} />
                    </span>
                  </li>
                ))}
              </ol>
            </section>
          );
        })}
      </div>
    </section>
  );
}
