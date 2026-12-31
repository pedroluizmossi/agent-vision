import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PlusIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import type { WorkflowInfo } from "@/api";
import { AreaPage, PRIMARY } from "@/components/bots/BotsArea";
import { NewWorkflowDialog } from "@/components/workflows/NewWorkflowDialog";
import { RunWorkflowDialog } from "@/components/workflows/RunWorkflowDialog";
import { WorkflowCard } from "@/components/workflows/WorkflowCard";
import { WorkflowRuns } from "@/components/workflows/WorkflowRuns";
import { useDialogAction } from "@/lib/actions";
import { useWorkflowRuns, useWorkflows } from "@/lib/daemon/workflows";
import { isOpenRun, runStatus, workflowTitle } from "@/lib/workflows";

export type WorkflowTab = "library" | "runs";

/**
 * `#/workflows`: a biblioteca (criar, editar, rodar) e as execuções, ao vivo. A aba e a execução aberta ficam na URL, para
 * o Aguardando você e uma tarefa levarem direto à execução.
 */
export function WorkflowsScreen({ tab, run, onNavigate }: {
  tab: WorkflowTab;
  run?: string;
  onNavigate: (next: { tab: WorkflowTab; run?: string }) => void;
}) {
  const { t } = useTranslation();
  const workflows = useWorkflows();
  const runs = useWorkflowRuns();
  const [creating, setCreating] = useState<{ from?: WorkflowInfo } | null>(null);
  const [running, setRunning] = useState<WorkflowInfo | null>(null);
  useDialogAction("workflows.new", () => setCreating({}));
  const list = [...(workflows.data ?? [])].sort((a, b) => workflowTitle(a).localeCompare(workflowTitle(b)));
  const open = (runs.data ?? []).filter((r) => isOpenRun(r.status));
  const waiting = open.some((r) => runStatus(r) === "waiting_human");

  return (
    <AreaPage
      title={t("nav.workflows")}
      subtitle={t("workflows.subtitle")}
      actions={(
        <Button className={PRIMARY} onClick={() => setCreating({})}>
          <PlusIcon aria-hidden className="size-4" /> <span>{t("workflows.new")}</span>
        </Button>
      )}
    >
      <Tabs value={tab} onValueChange={(value) => (value === "library" || value === "runs") && onNavigate({ tab: value })} className="flex flex-col gap-4">
        <TabsList aria-label={t("nav.workflows")} className="shrink-0">
          <TabsTab value="library">{t("workflows.tab.library")}</TabsTab>
          <TabsTab value="runs">
            {t("workflows.tab.runs")}
            {open.length > 0 && <span className={waiting ? "text-waiting ms-1.5 tabular-nums" : "text-running ms-1.5 tabular-nums"}>{open.length}</span>}
          </TabsTab>
        </TabsList>
        <TabsPanel value="library">
          {workflows.isLoadingError ? (
            <p role="alert" className="text-failed text-sm">{workflows.error.message}</p>
          ) : workflows.isPending ? (
            <p role="status" className="av-shimmer text-muted-fg text-sm">{t("workflows.loading")}</p>
          ) : list.length === 0 ? (
            <p className="text-muted-fg text-sm">{t("workflows.empty")}</p>
          ) : (
            <ul aria-label={t("workflows.tab.library")} className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(min(20rem,100%),1fr))]">
              {list.map((workflow) => (
                <WorkflowCard
                  key={workflow.name}
                  workflow={workflow}
                  last={runs.data?.find((r) => r.workflow === workflow.name)}
                  onRun={() => setRunning(workflow)}
                  onDuplicate={() => setCreating({ from: workflow })}
                  onOpenRun={(id) => onNavigate({ tab: "runs", run: id })}
                />
              ))}
            </ul>
          )}
        </TabsPanel>
        <TabsPanel value="runs">
          <WorkflowRuns runs={runs} selected={run} onSelect={(id) => onNavigate({ tab: "runs", run: id })} />
        </TabsPanel>
      </Tabs>
      {creating && <NewWorkflowDialog from={creating.from} taken={list.map((w) => w.name)} onClose={() => setCreating(null)} />}
      {running && (
        <RunWorkflowDialog
          workflow={running}
          project={runs.data?.find((r) => r.workflow === running.name)?.project}
          onStarted={(id) => onNavigate({ tab: "runs", run: id })}
          onClose={() => setRunning(null)}
        />
      )}
    </AreaPage>
  );
}
