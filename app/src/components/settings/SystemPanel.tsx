import { Accordion, AccordionHeader, AccordionItem, AccordionPanel, AccordionTrigger } from "@ui-sdk/react/accordion";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { ChevronDownIcon } from "lucide-react";
import type { AgentInfo } from "@/api";
import { ToolsSection } from "@/components/settings/system/SystemAgents";
import { DiagnosticsExport, FormatsSection } from "@/components/settings/system/SystemDiagnostics";
import { LogsSection } from "@/components/settings/system/SystemLogs";
import { AutomationRows, BenchmarkRows, DaemonRows, ServiceRows } from "@/components/settings/system/SystemEnvironment";
import { ConnectionRows, OrchestrationRows, SessionRows } from "@/components/settings/system/SystemLimits";
import { SystemAttention, SystemOverview } from "@/components/settings/system/SystemOverview";
import { PluginRows } from "@/components/settings/system/SystemPlugins";
import { SystemRowContext } from "@/components/settings/system/SystemRow";
import { useFieldHighlight } from "@/hooks/use-field-highlight";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { keys } from "@/lib/daemon/cache";
import { recheckAgentVersion, useAgents, useAgentVersions, useSystemTools } from "@/lib/daemon";
import { count } from "@/lib/format";
import { PLUGINS_KEY, usePlugins } from "@/lib/plugins";
import { problemField, problemGroup, problemGroups, problemTarget, type SystemProblem } from "@/lib/problems";
import { useResourceUsage, usageParts } from "@/lib/services";
import { useSystemProblems } from "@/lib/use-system-problems";
import { SYSTEM_GROUPS, systemField, systemTargetId, type SystemGroup } from "@/lib/system-fields";

export { ToolsSection };

/** O problema de uma CLI de agent se resolve na página dela, em Agents. */
const isHere = (problem: SystemProblem) => {
  const field = systemField(problemField(problem));
  return !!field && !field.agent;
};

/**
 * Como o daemon está rodando: o estado da conexão e um resumo no topo, a lista "Atenção" com os problemas e
 * os grupos por assunto, que abrem sozinhos quando têm problema. `target` (`system:<id>`) vem da busca da
 * central de Configurações: abre o grupo da linha e a destaca.
 */
export function SystemPanel({ active, target }: { active: boolean; target?: string }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const usage = usageParts(t, useResourceUsage(active).data?.daemon);
  const { system: info, health, connection, problems } = useSystemProblems(active);
  const agents = useAgents().data ?? [];
  const tools = useSystemTools(active).data;
  const plugins = usePlugins(active).data;
  const { versions, errors: versionErrors } = useAgentVersions(agents.filter((agent) => agent.available).map((agent) => agent.kind), active);
  const byGroup = useMemo(() => {
    const map = new Map<SystemGroup, SystemProblem[]>();
    for (const problem of problems.filter(isHere)) map.set(problemGroup(problem), [...(map.get(problemGroup(problem)) ?? []), problem]);
    return map;
  }, [problems]);

  // Grupo com problema abre sozinho, uma vez: quem o fechar não o vê abrir de novo a cada leitura.
  const [open, setOpen] = useState<string[]>([]);
  const opened = useRef(new Set<string>());
  const troubled = problemGroups(problems.filter(isHere)).join(" ");
  useEffect(() => {
    const fresh = troubled.split(" ").filter((group) => group && !opened.current.has(group));
    if (fresh.length === 0) return;
    for (const group of fresh) opened.current.add(group);
    setOpen((current) => [...new Set([...current, ...fresh])]);
  }, [troubled]);

  const root = useRef<HTMLDivElement>(null);
  const [focus, setFocus] = useState<string>();
  const reveal = (id: string) => {
    const field = systemField(id);
    if (!field) return;
    setOpen((current) => (current.includes(field.group) ? current : [...current, field.group]));
    setFocus(id);
  };
  useEffect(() => {
    const id = systemTargetId(target);
    if (id) reveal(id);
  }, [target]);
  useFieldHighlight(root, focus, () => setFocus(undefined));

  const [checking, setChecking] = useState(false);
  const recheck = async () => {
    setChecking(true);
    // Primeiro quais CLIs existem. O resto vai junto: o daemon abre cada CLI uma vez para as três consultas que a pedem.
    await qc.refetchQueries({ queryKey: keys.agents });
    const fresh = qc.getQueryData<AgentInfo[]>(keys.agents) ?? [];
    await Promise.all([
      qc.refetchQueries({ queryKey: ["system"], exact: true }),
      qc.refetchQueries({ queryKey: ["health"], exact: true }),
      qc.refetchQueries({ queryKey: keys.problemsCheck }),
      qc.refetchQueries({ queryKey: ["system-tools"] }),
      ...fresh.filter((agent) => agent.available).map((agent) => recheckAgentVersion(qc, agent.kind)),
      qc.refetchQueries({ queryKey: PLUGINS_KEY, exact: true }),
      qc.refetchQueries({ queryKey: ["resource-usage"] }),
      qc.refetchQueries({ queryKey: ["app-memory-breakdown"] }),
    ]);
    setChecking(false);
  };

  const content: Record<SystemGroup, () => ReactNode> = {
    clis: () => <ToolsSection active={active} />,
    daemon: () => info && <DaemonRows info={info} health={health} />,
    orchestration: () => info && <OrchestrationRows info={info} />,
    sessions: () => info && <SessionRows info={info} />,
    connections: () => info && <ConnectionRows info={info} />,
    plugins: () => info && <PluginRows info={info} plugins={plugins} />,
    services: () => info && <ServiceRows info={info} health={health} />,
    automations: () => info && <AutomationRows info={info} />,
    benchmarks: () => info && <BenchmarkRows info={info} />,
    logs: () => info && <LogsSection info={info} active={active && open.includes("logs")} />,
    formats: () => <FormatsSection formats={health?.formats ?? info?.formats ?? []} />,
  };

  return (
    <SystemRowContext.Provider value={{ envSet: info?.env_set }}>
      <div ref={root} className="flex flex-col gap-4">
        <p className="text-muted-fg text-xs">{t("settings.system.description")}</p>
        <SystemOverview connection={connection} info={info} health={health} usage={usage} checking={checking}
          onRecheck={() => void recheck()}
          tools={info && (
            <DiagnosticsExport input={() => ({ system: info, health, agents, tools, plugins, versions, versionErrors, connection, problems, now: new Date() })} />
          )} />
        <SystemAttention problems={problems} onOpen={(problem) =>
          isHere(problem) ? reveal(problemField(problem)) : runAction("app.settings", problemTarget(problem))} />
        {info && (
          <Accordion multiple value={open} onValueChange={(value) => setOpen([...(value as string[])])} className="flex max-w-none flex-col gap-2 border-t-0">
            {SYSTEM_GROUPS.map((group) => {
              const issues = byGroup.get(group)?.length ?? 0;
              return (
                <AccordionItem key={group} value={group} className="border-line rounded-lg border">
                  <AccordionHeader>
                    <AccordionTrigger className="flex w-full items-center gap-2 px-3 py-2 text-start text-sm font-medium">
                      <span className="min-w-0 flex-1">{t(`settings.system.group.${group}`)}</span>
                      {issues > 0 && (
                        <span className={cx("rounded-pill px-1.5 text-xs leading-5",
                          byGroup.get(group)!.some((p) => p.severity === "error") ? "bg-failed/15 text-failed" : "bg-queued/15 text-fg")}>
                          {t("settings.system.groupIssues", { count: issues, value: count(issues) })}
                        </span>
                      )}
                      <ChevronDownIcon aria-hidden className="size-4 shrink-0" />
                    </AccordionTrigger>
                  </AccordionHeader>
                  <AccordionPanel className="text-fg px-3 pb-3">{content[group]()}</AccordionPanel>
                </AccordionItem>
              );
            })}
          </Accordion>
        )}
      </div>
    </SystemRowContext.Provider>
  );
}
