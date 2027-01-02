import { taskName } from "@/lib/task-name";
import { useEffect, useMemo, useState } from "react";
import { useQueries } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import {
  ActivityIcon,
  AlertTriangleIcon,
  ArrowRightIcon,
  CheckCircle2Icon,
  ClockIcon,
  ExternalLinkIcon,
  EyeIcon,
  LayoutListIcon,
  NetworkIcon,
  OctagonAlertIcon,
  PauseIcon,
  PlayIcon,
  PlusIcon,
  WorkflowIcon,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { AGENT_LABEL, api, type PlanState } from "@/api";
import { useScope } from "@/lib/workspaces";
import { assistantActionsKey, proposalPhase, requestsPlan } from "@/lib/assistant";
import { useChats, useProjects } from "@/lib/daemon";
import { usePlans } from "@/lib/orchestration";
import { count, money } from "@/lib/format";
import { cx } from "@/lib/cx";
import { AgentFace } from "./TaskFace";
import { LEAD_NODE_ID, PlanTopology } from "./orchestration/PlanTopology";
import { PlanInspector, usePlanCommand } from "./orchestration/PlanInspector";
import { OrchestrationProfilesDialog } from "./orchestration/OrchestrationProfilesDialog";
import { itemStageLabel, itemVisualState, SegmentedProgress } from "./orchestration/SegmentedProgress";
import { PlainButton } from "@/components/PlainButton";

const FILTERS = ["open", "attention", "closed"] as const;
type Filter = (typeof FILTERS)[number];
type ViewMode = "map" | "list";

function planStatusMeta(plan: PlanState, t: (key: string) => string) {
  if (plan.next === "done") return { label: t("orch.delivery.done"), tone: "bg-completed/15 text-completed border-completed/30" };
  if (plan.next === "cancelled") return { label: t("plan.next.cancelled"), tone: "bg-muted text-muted-fg border-line" };
  if (plan.policy.paused) return { label: t("plan.next.paused"), tone: "bg-waiting/15 text-waiting border-waiting/35" };
  if (plan.tasks.some((r) => r.status === "running")) return { label: t("plan.next.running"), tone: "bg-running/15 text-running border-running/35" };
  if (plan.next === "accept") return { label: t("orch.delivery.ready"), tone: "bg-completed/15 text-completed border-completed/35" };
  if (["blocked", "repair"].includes(plan.next)) return { label: t(`plan.next.${plan.next}`), tone: "bg-failed/15 text-failed border-failed/35" };
  return { label: t(`plan.next.${plan.next}`), tone: "bg-waiting/15 text-waiting border-waiting/35" };
}

const CARD_ICON = {
  accepted: CheckCircle2Icon,
  review: EyeIcon,
  running: PlayIcon,
  blocked: OctagonAlertIcon,
  open: ClockIcon,
} as const;

const CARD_TONE = {
  accepted: "text-completed border-completed/35",
  review: "text-waiting border-waiting/35",
  running: "text-running border-running/40",
  blocked: "text-failed border-failed/40",
  open: "text-muted-fg border-line",
} as const;

function PlanDeliverablesGrid({
  plan,
  selectedId,
  onSelect,
}: {
  plan: PlanState;
  selectedId: string;
  onSelect: (id: string) => void;
}) {
  const { t } = useTranslation();
  const tasks = plan.items.filter((item) => item.kind === "task");
  return (
    <div className="orch-canvas h-full min-h-[22rem] overflow-y-auto rounded-xl border border-line p-4">
      <ul className="grid gap-2.5 sm:grid-cols-2">
        {tasks.map((item) => {
          const state = itemVisualState(plan, item);
          const owner = plan.tasks.find((r) => r.id === item.execution_id);
          const Icon = CARD_ICON[state];
          const proven = item.criteria.filter((_, i) => item.evidence[i]).length;
          const selected = selectedId === item.id;
          return (
            <li key={item.id}>
              <PlainButton
                onClick={() => onSelect(item.id)}
                aria-pressed={selected}
                className={cx(
                  "bg-surface hover:border-fg/30 flex w-full cursor-pointer flex-col gap-2 rounded-xl border p-3.5 text-start transition-all",
                  selected ? "border-primary ring-primary/40 ring-1" : CARD_TONE[state].split(" ")[1],
                )}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className={cx("inline-flex min-w-0 items-center gap-1.5 text-xs font-medium", CARD_TONE[state].split(" ")[0])}>
                    <Icon aria-hidden className="size-3.5 shrink-0" />
                    <span className="truncate">{itemStageLabel(plan, item, t)}</span>
                  </span>
                  {owner && (
                    <span className="text-muted-fg inline-flex shrink-0 items-center gap-1 text-[11px]" title={AGENT_LABEL[owner.agent]}>
                      <AgentFace agent={owner.agent} size="xs" />
                    </span>
                  )}
                </div>
                <strong className="text-fg text-sm leading-snug font-semibold">{item.title}</strong>
                <div className="text-muted-fg flex items-center justify-between gap-2 text-xs tabular-nums">
                  <span>
                    {item.criteria.length > 0
                      ? t("orch.delivery.criteria", { done: count(proven), total: count(item.criteria.length) })
                      : t("orch.delivery.noCriteria")}
                  </span>
                  {owner?.cost != null && <span>{money(owner.cost)}</span>}
                </div>
              </PlainButton>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function PlanWorkspace({
  planId,
  plan,
  projectName,
}: {
  planId: string;
  plan: PlanState;
  projectName: string;
}) {
  const { t } = useTranslation();
  const [selectedNode, setSelectedNode] = useState<string>(LEAD_NODE_ID);
  const [view, setView] = useState<ViewMode>("map");
  const command = usePlanCommand(planId);

  useEffect(() => {
    setSelectedNode(LEAD_NODE_ID);
  }, [planId]);

  const tasks = plan.items.filter((i) => i.kind === "task");
  const accepted = tasks.filter((i) => i.status === "accepted").length;
  const runningCount = plan.tasks.filter((r) => r.status === "running").length;
  const closed = ["done", "cancelled"].includes(plan.next);
  const paused = plan.policy.paused;
  const lead = plan.tasks[0];
  const badge = planStatusMeta(plan, t);

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
      {/* Cabeçalho hero do plano selecionado */}
      <div className="bg-surface border-line flex flex-col gap-3 rounded-xl border p-4">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-[min(100%,18rem)] flex-1 space-y-1">
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <span className="text-muted-fg font-mono">{projectName}</span>
              <span className={cx("rounded-pill border px-2 py-0.5 text-[11px] font-medium", badge.tone)}>
                {badge.label}
              </span>
              {lead && (
                <span className="text-muted-fg inline-flex items-center gap-1">
                  <AgentFace agent={lead.agent} size="xs" />
                  <span>{AGENT_LABEL[lead.agent]}</span>
                </span>
              )}
            </div>
            <h2 className="text-fg text-lg leading-snug font-semibold tracking-tight">{plan.lead.title}</h2>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {!closed && (
              <Button
                type="button"
                disabled={command.isPending}
                onClick={() => command.mutate({ version: plan.version, action: paused ? "resume" : "pause" })}
                className={paused ? "bg-primary text-primary-fg border-primary" : undefined}
              >
                {paused ? <PlayIcon aria-hidden className="size-3.5" /> : <PauseIcon aria-hidden className="size-3.5" />}
                {t(paused ? "plan.resume" : "plan.pause")}
              </Button>
            )}
            <Button
              render={<Link to="/board/$projectId" params={{ projectId: plan.lead.project_id }} search={(s) => ({ ...s, view: "plan", item: plan.lead.id })} />}
              className="no-underline"
            >
              {t("orch.board")}
              <ExternalLinkIcon aria-hidden className="size-3.5" />
            </Button>
            {lead && (
              <Button render={<Link to="/tasks/$taskId" params={{ taskId: lead.id }} search={(s) => s} />} className="no-underline">
                {t("orch.run")}
                <ArrowRightIcon aria-hidden className="size-3.5" />
              </Button>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-4 border-t border-line pt-3">
          <div className="min-w-44 flex-1 space-y-1.5">
            <div className="flex items-center justify-between text-xs">
              <span className="text-muted-fg">{t("orch.progress")}</span>
              <span data-av-figure className="text-fg font-semibold tabular-nums">
                {count(accepted)} / {count(tasks.length)}
              </span>
            </div>
            <SegmentedProgress
              plan={plan}
              selectedId={selectedNode}
              onSelect={(id) => setSelectedNode((cur) => (cur === id ? LEAD_NODE_ID : id))}
            />
          </div>

          <div className="flex items-center gap-5 border-s border-line ps-4">
            <div>
              <span className="text-muted-fg block text-[11px]">{t("orch.delivery.cost")}</span>
              <span data-av-figure className="text-fg text-base font-semibold tabular-nums">
                {money(plan.spent)}
              </span>
            </div>
            <div>
              <span className="text-muted-fg block text-[11px]">{t("orch.kpi.running")}</span>
              <span data-av-figure className={cx("text-base font-semibold tabular-nums", runningCount > 0 ? "text-running" : "text-fg")}>
                {count(runningCount)}
              </span>
            </div>
          </div>

          <SegmentedControl
            aria-label={t("orch.title")}
            value={view}
            onValueChange={(v) => v && setView(v as ViewMode)}
            className="ms-auto"
          >
            <SegmentedControlIndicator />
            <SegmentedControlItem value="map" className="gap-1.5">
              <WorkflowIcon aria-hidden className="size-3.5" /> {t("orch.view.map")}
            </SegmentedControlItem>
            <SegmentedControlItem value="list" className="gap-1.5">
              <LayoutListIcon aria-hidden className="size-3.5" /> {t("orch.view.list")}
            </SegmentedControlItem>
          </SegmentedControl>
        </div>
      </div>

      {/* Mapa vivo + Inspetor lateral */}
      <div className="grid min-h-0 flex-1 gap-3 xl:grid-cols-[minmax(0,1fr)_21rem] 2xl:grid-cols-[minmax(0,1fr)_23rem]">
        {view === "map" ? (
          <PlanTopology plan={plan} selectedId={selectedNode} onSelect={setSelectedNode} />
        ) : (
          <PlanDeliverablesGrid plan={plan} selectedId={selectedNode} onSelect={setSelectedNode} />
        )}
        {/* Outro plano recomeça: a orientação escrita e a confirmação de cancelar são do plano em que foram feitas. */}
        <PlanInspector key={planId} planId={planId} plan={plan} selectedId={selectedNode} onSelect={setSelectedNode} />
      </div>
    </div>
  );
}

/** Falha de leitura com "Tentar de novo": ocupa a área do plano ou, com dados antigos na tela, vira uma faixa. */
function ReadError({ text, onRetry, strip }: { text: string; onRetry: () => void; strip?: boolean }) {
  const { t } = useTranslation();
  return (
    <div
      role="alert"
      className={cx(
        "border-line flex items-center rounded-xl border",
        strip ? "bg-surface flex-wrap justify-between gap-2 px-3 py-2" : "orch-canvas flex-1 flex-col justify-center gap-3 p-8 text-center",
      )}
    >
      <p className="text-failed inline-flex items-center gap-2 text-sm">
        <AlertTriangleIcon aria-hidden className="size-4 shrink-0" /> {text}
      </p>
      <Button type="button" onClick={onRetry}>{t("orch.retry")}</Button>
    </div>
  );
}

export function Orchestration() {
  const { t } = useTranslation();
  const [filter, setFilter] = useState<Filter>("open");
  const [selectedPlanId, setSelectedPlanId] = useState<string | null>(null);
  const scope = useScope();
  const projects = useProjects().data ?? [];
  const { rows, overview, failed, loading } = usePlans(filter === "closed");
  const chats = (useChats(true, scope.param).data ?? []).filter(requestsPlan);
  const actions = useQueries({
    queries: chats.map((chat) => ({
      queryKey: assistantActionsKey(chat.id),
      queryFn: () => api.assistantActions(chat.id),
      staleTime: 5_000,
    })),
  });
  const proposals = chats.flatMap((chat, i) => {
    const result = actions[i].data;
    const phase = result && proposalPhase(chat, result);
    return phase ? [{ chat, phase }] : [];
  });

  const openCount = rows.filter((r) => !r.closed).length + proposals.length;
  const attentionCount = rows.filter((r) => r.summary?.attention).length + proposals.filter((p) => p.phase !== "preparing").length;
  const activeCount = rows.reduce((sum, r) => sum + (r.summary?.running.length ?? 0), 0);

  const drafts = proposals.filter(({ phase }) => filter === "open" || (filter === "attention" && phase !== "preparing"));
  const shown = useMemo(
    () =>
      rows
        .filter((r) => (filter === "attention" ? r.summary?.attention : r.closed === (filter === "closed")))
        .sort((a, b) => Number(!!b.summary?.attention) - Number(!!a.summary?.attention)),
    [rows, filter],
  );

  const activeRow = useMemo(() => {
    if (!shown.length) return null;
    return shown.find((r) => r.item.execution_id === selectedPlanId) ?? shown[0];
  }, [shown, selectedPlanId]);

  // Sem conseguir ler um plano, não dá para dizer que o filtro está vazio.
  const unread = rows.filter((r) => r.failed && !r.plan);

  const filterCounts: Record<Filter, number | null> = {
    open: openCount,
    attention: attentionCount,
    closed: filter === "closed" ? shown.length : null,
  };

  return (
    <section aria-label={t("orch.title")} className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
      {/* Barra superior da Sala de Comando */}
      <header className="border-line flex flex-wrap items-center justify-between gap-4 border-b px-4 py-3.5 md:px-6">
        <div className="flex items-center gap-3">
          <div className="bg-primary/12 text-primary border-primary/25 flex size-9 items-center justify-center rounded-lg border">
            <NetworkIcon aria-hidden className="size-5" />
          </div>
          <div>
            <h1 className="text-lg leading-tight font-semibold tracking-tight">{t("orch.title")}</h1>
            <p className="text-muted-fg text-xs">
              {t("orch.summary", { plans: count(rows.filter((r) => !r.closed).length), agents: count(activeCount), decisions: count(attentionCount) })}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-3">
          <dl className="hidden items-center gap-2 sm:flex">
            <div className="border-line bg-surface flex items-center gap-2 rounded-lg border px-3 py-1.5">
              <dt className="text-muted-fg text-xs">{t("orch.kpi.plans")}</dt>
              <dd data-av-figure className="text-fg text-sm font-semibold tabular-nums">{count(rows.filter((r) => !r.closed).length)}</dd>
            </div>
            <div className="border-line bg-surface flex items-center gap-2 rounded-lg border px-3 py-1.5">
              <ActivityIcon aria-hidden className={cx("size-3.5", activeCount > 0 ? "text-running animate-pulse" : "text-muted-fg")} />
              <dt className="text-muted-fg text-xs">{t("orch.kpi.running")}</dt>
              <dd data-av-figure className={cx("text-sm font-semibold tabular-nums", activeCount > 0 ? "text-running" : "text-fg")}>{count(activeCount)}</dd>
            </div>
            <div className={cx("flex items-center gap-2 rounded-lg border px-3 py-1.5", attentionCount > 0 ? "border-waiting/45 bg-waiting/10" : "border-line bg-surface")}>
              <AlertTriangleIcon aria-hidden className={cx("size-3.5", attentionCount > 0 ? "text-waiting" : "text-muted-fg")} />
              <dt className="text-muted-fg text-xs">{t("orch.kpi.attention")}</dt>
              <dd data-av-figure className={cx("text-sm font-semibold tabular-nums", attentionCount > 0 ? "text-waiting" : "text-fg")}>{count(attentionCount)}</dd>
            </div>
          </dl>

          <OrchestrationProfilesDialog />

          <Button render={<Link to="/chat" search={(s) => ({ ...s, coordinate: true })} />} className="bg-primary text-primary-fg border-primary no-underline">
            <PlusIcon aria-hidden className="size-4" />
            {t("orch.new")}
          </Button>
        </div>
      </header>

      {/* Corpo Master-Detail em tela cheia */}
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4 lg:flex-row lg:overflow-hidden md:p-5">
        {/* Lista lateral de planos e propostas */}
        <aside className="flex w-full shrink-0 flex-col gap-3 lg:w-80 xl:w-88 lg:overflow-y-auto lg:pe-1">
          <div className="bg-muted/40 border-line grid grid-cols-3 gap-1 rounded-lg border p-1">
            {FILTERS.map((f) => {
              const badge = filterCounts[f];
              return (
                <PlainButton
                  key={f}
                  aria-pressed={filter === f}
                  onClick={() => setFilter(f)}
                  className={cx(
                    "flex cursor-pointer items-center justify-center gap-1.5 rounded-md px-2 py-1.5 text-xs font-medium transition-colors",
                    filter === f ? "bg-surface text-fg shadow-xs" : "text-muted-fg hover:text-fg",
                  )}
                >
                  <span className="truncate">{t(`orch.filter.${f}`)}</span>
                  {badge != null && (
                    <span className={cx("rounded-pill px-1.5 text-[10px] tabular-nums", f === "attention" && badge > 0 ? "bg-waiting/20 text-waiting" : "bg-muted text-muted-fg")}>
                      {count(badge)}
                    </span>
                  )}
                </PlainButton>
              );
            })}
          </div>

          {failed && overview.data && <ReadError strip text={t("orch.error.stale")} onRetry={() => void overview.refetch()} />}

          {drafts.length > 0 && (
            <section className="space-y-2" aria-label={t("orch.requests")}>
              <h2 className="text-muted-fg px-1 text-[11px] font-semibold tracking-wide uppercase">{t("orch.requests")}</h2>
              {drafts.map(({ chat, phase }) => (
                <Link
                  key={chat.id}
                  to="/chat/$taskId"
                  params={{ taskId: chat.id }}
                  search={(s) => s}
                  className="bg-surface border-line hover:border-primary flex flex-col gap-1.5 rounded-xl border p-3 no-underline transition-colors"
                >
                  <strong className="text-fg line-clamp-2 text-xs leading-snug font-semibold">
                    {taskName(chat)}
                  </strong>
                  <div className="flex items-center justify-between gap-2 text-[11px]">
                    <span className={phase === "preparing" ? "text-running" : "text-waiting"}>{t(`orch.phase.${phase}`)}</span>
                    <span className="text-primary font-medium">{t("orch.continue")}</span>
                  </div>
                </Link>
              ))}
            </section>
          )}

          {shown.length > 0 && (
            <ul className="space-y-2">
              {shown.map(({ item, plan, summary, failed: unreadable }) => {
                const selected = activeRow?.item.execution_id === item.execution_id;
                const projectName = projects.find((p) => p.id === item.project_id)?.name ?? item.title;
                const badge = plan ? planStatusMeta(plan, t) : null;
                return (
                  <li key={item.execution_id}>
                    <PlainButton
                      onClick={() => setSelectedPlanId(item.execution_id!)}
                      aria-pressed={selected}
                      className={cx(
                        "bg-surface flex w-full cursor-pointer flex-col gap-2.5 rounded-xl border p-3 text-start transition-all",
                        selected ? "border-primary ring-primary/35 ring-1" : "border-line hover:border-fg/25",
                      )}
                    >
                      <div className="flex items-center justify-between gap-2 text-[11px]">
                        <span className="text-muted-fg truncate font-mono">{projectName}</span>
                        {badge && (
                          <span className={cx("shrink-0 rounded-pill border px-1.5 py-0.5 text-[10px] font-medium", badge.tone)}>
                            {badge.label}
                          </span>
                        )}
                      </div>
                      <strong className="text-fg line-clamp-2 text-sm leading-snug font-semibold">{item.title}</strong>
                      {plan && <SegmentedProgress plan={plan} compact />}
                      <div className="text-muted-fg flex items-center justify-between gap-2 text-xs tabular-nums">
                        <span className={cx(!summary && unreadable && "text-failed")}>
                          {summary
                            ? t("orch.accepted", { done: count(summary.accepted), total: count(summary.tasks.length) })
                            : t(unreadable ? "orch.error.plan" : "orch.loading")}
                        </span>
                        {plan && <span className="text-fg font-medium">{money(plan.spent)}</span>}
                      </div>
                    </PlainButton>
                  </li>
                );
              })}
            </ul>
          )}
        </aside>

        {/* Área principal do plano selecionado */}
        <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
          {activeRow?.plan && activeRow.failed && <ReadError strip text={t("orch.error.stale")} onRetry={activeRow.retry} />}
          {activeRow?.plan ? (
            <PlanWorkspace
              planId={activeRow.item.execution_id!}
              plan={activeRow.plan}
              projectName={projects.find((p) => p.id === activeRow.item.project_id)?.name ?? activeRow.item.title}
            />
          ) : activeRow?.failed ? (
            <ReadError text={t("orch.error.plan")} onRetry={activeRow.retry} />
          ) : activeRow ? (
            <div className="orch-canvas border-line text-muted-fg flex flex-1 items-center justify-center rounded-xl border text-sm">
              {t("orch.loading")}
            </div>
          ) : failed && !overview.data ? (
            <ReadError text={t("orch.error.list")} onRetry={() => void overview.refetch()} />
          ) : !loading && unread.length > 0 ? (
            <ReadError text={t("orch.error.some")} onRetry={() => unread.forEach((r) => r.retry())} />
          ) : (
            <div className="orch-canvas border-line flex flex-1 flex-col items-center justify-center gap-3 rounded-xl border p-8 text-center">
              <div className="bg-primary/10 text-primary border-primary/25 flex size-12 items-center justify-center rounded-2xl border">
                <NetworkIcon aria-hidden className="size-6" />
              </div>
              <div className="max-w-md space-y-1">
                <h2 className="text-fg text-base font-semibold">{t(loading ? "orch.loading" : `orch.empty.${filter}`)}</h2>
                {!loading && <p className="text-muted-fg text-xs leading-relaxed">{t("orch.hint")}</p>}
              </div>
              {!loading && (
                <Button render={<Link to="/chat" search={(s) => ({ ...s, coordinate: true })} />} className="bg-primary text-primary-fg border-primary mt-1 no-underline">
                  <PlusIcon aria-hidden className="size-4" />
                  {t("orch.new")}
                </Button>
              )}
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
