import { Accordion, AccordionHeader, AccordionItem, AccordionPanel, AccordionTrigger } from "@ui-sdk/react/accordion";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { ChevronDownIcon } from "lucide-react";
import type { AgentInfo } from "@/api";
import { CliLinksBlock } from "@/components/settings/CliLinksBlock";
import { AgentsList, ToolsSection } from "@/components/settings/system/SystemAgents";
import { DiagnosticsExport, FormatsSection } from "@/components/settings/system/SystemDiagnostics";
import { AutomationRows, BenchmarkRows, DaemonRows, ServiceRows } from "@/components/settings/system/SystemEnvironment";
import { ConnectionRows, OrchestrationRows, SessionRows } from "@/components/settings/system/SystemLimits";
import { SystemAttention, SystemOverview } from "@/components/settings/system/SystemOverview";
import { PluginRows } from "@/components/settings/system/SystemPlugins";
import { SystemRowContext } from "@/components/settings/system/SystemRow";
import { cx } from "@/lib/cx";
import { keys } from "@/lib/daemon/cache";
import { recheckAgentVersion, useAgentVersions, useAgents, useHealth, useSystem, useSystemTools } from "@/lib/daemon";
import { count } from "@/lib/format";
import { PLUGIN_USAGE_KEY, PLUGINS_KEY, usePlugins, usePluginUsage } from "@/lib/plugins";
import { useResourceUsage, usageParts } from "@/lib/services";
import { connectionState, problemGroups, systemProblems, type Problem } from "@/lib/system-diagnostics";
import { SYSTEM_GROUPS, systemField, systemTargetId, type SystemGroup } from "@/lib/system-fields";

export { ToolsSection };

/** Quanto tempo a linha achada (busca, "Atenção") fica destacada. */
const HIGHLIGHT_MS = 1600;

/**
 * Como o daemon está rodando: o estado da conexão e um resumo no topo, a lista "Atenção" com os problemas e
 * os grupos por assunto, que abrem sozinhos quando têm problema. `target` (`system:<id>`) vem da busca da
 * central de Configurações: abre o grupo da linha e a destaca.
 */
export function SystemPanel({ active, target }: { active: boolean; target?: string }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const system = useSystem(active);
  const health = useHealth(active);
  const usage = usageParts(t, useResourceUsage(active).data?.daemon);
  const agents = useAgents().data ?? [];
  const tools = useSystemTools(active);
  const plugins = usePlugins(active).data;
  const installed = agents.filter((agent) => agent.available).map((agent) => agent.kind);
  const { versions, errors: versionErrors } = useAgentVersions(installed, active);
  const info = system.data;

  const connection = connectionState(
    { data: system.data, error: system.error ?? undefined, updatedAt: system.dataUpdatedAt },
    { data: health.data, error: health.error ?? undefined, updatedAt: health.dataUpdatedAt },
  );
  const pluginUsage = usePluginUsage().data;
  const problemInput = { system: info, health: health.data, agents, versionErrors, tools: tools.data, plugins, pluginUsage };
  const problems = systemProblems(problemInput);
  const byGroup = useMemo(() => {
    const map = new Map<SystemGroup, Problem[]>();
    for (const problem of problems) map.set(problem.group, [...(map.get(problem.group) ?? []), problem]);
    return map;
  }, [problems]);

  // Grupo com problema abre sozinho, uma vez: quem o fechar não o vê abrir de novo a cada leitura.
  const [open, setOpen] = useState<string[]>([]);
  const opened = useRef(new Set<string>());
  const troubled = problemGroups(problems).join(" ");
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
  useEffect(() => {
    if (!focus) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let row: HTMLElement | null | undefined;
    // A linha pode depender do dado que ainda chega: tenta de novo por alguns instantes.
    const find = (attempt: number) => {
      row = root.current?.querySelector<HTMLElement>(`[data-system-field="${focus}"]`);
      if (!row) {
        if (attempt < 30) timer = setTimeout(() => find(attempt + 1), 100);
        else setFocus(undefined);
        return;
      }
      row.scrollIntoView?.({ block: "center" });
      row.setAttribute("data-highlight", "");
      row.setAttribute("tabindex", "-1");
      row.focus({ preventScroll: true });
      timer = setTimeout(() => setFocus(undefined), HIGHLIGHT_MS);
    };
    const frame = requestAnimationFrame(() => find(0));
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
      row?.removeAttribute("data-highlight");
    };
  }, [focus]);

  const [checking, setChecking] = useState(false);
  const recheck = async () => {
    setChecking(true);
    await Promise.all([
      qc.refetchQueries({ queryKey: ["system"], exact: true }),
      qc.refetchQueries({ queryKey: ["health"], exact: true }),
      qc.refetchQueries({ queryKey: keys.agents }),
      qc.refetchQueries({ queryKey: ["system-tools"] }),
      qc.refetchQueries({ queryKey: PLUGINS_KEY, exact: true }),
      qc.refetchQueries({ queryKey: PLUGIN_USAGE_KEY }),
      qc.refetchQueries({ queryKey: ["resource-usage"] }),
      qc.refetchQueries({ queryKey: ["app-memory-breakdown"] }),
    ]);
    const fresh = qc.getQueryData<AgentInfo[]>(keys.agents) ?? [];
    await Promise.all(fresh.filter((agent) => agent.available).map((agent) => recheckAgentVersion(qc, agent.kind)));
    setChecking(false);
  };

  const content: Record<SystemGroup, () => ReactNode> = {
    clis: () => (
      <div className="flex flex-col gap-4">
        {agents.length > 0 && <AgentsList agents={agents} active={active} />}
        <ToolsSection active={active} />
        <CliLinksBlock />
      </div>
    ),
    daemon: () => info && <DaemonRows info={info} health={health.data} />,
    orchestration: () => info && <OrchestrationRows info={info} />,
    sessions: () => info && <SessionRows info={info} />,
    connections: () => info && <ConnectionRows info={info} />,
    plugins: () => info && <PluginRows info={info} plugins={plugins} />,
    services: () => info && <ServiceRows info={info} health={health.data} />,
    automations: () => info && <AutomationRows info={info} />,
    benchmarks: () => info && <BenchmarkRows info={info} />,
    formats: () => <FormatsSection formats={health.data?.formats ?? info?.formats ?? []} />,
  };

  return (
    <SystemRowContext.Provider value={{ envSet: info?.env_set }}>
      <div ref={root} className="flex flex-col gap-4">
        <p className="text-muted-fg text-xs">{t("settings.system.description")}</p>
        <SystemOverview connection={connection} info={info} health={health.data} usage={usage} checking={checking}
          onRecheck={() => void recheck()}
          tools={info && (
            <DiagnosticsExport input={() => ({ ...problemInput, versions, connection, problems, now: new Date() })} />
          )} />
        <SystemAttention problems={problems} onOpen={(problem) => reveal(problem.field)} />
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
