import { PlanAnswer } from "@/components/orchestration/PlanAnswer";
import { ReviewFormCard } from "@/components/ReviewFormCard";
import { useRef, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import {
  AlertTriangleIcon,
  ArrowLeftIcon,
  ArrowRightIcon,
  BotIcon,
  CheckCircle2Icon,
  CircleIcon,
  ExternalLinkIcon,
  FastForwardIcon,
  GitBranchIcon,
  NetworkIcon,
  PauseIcon,
  PlayIcon,
  SendIcon,
  ShieldCheckIcon,
} from "lucide-react";
import { AGENT_LABEL, api, type PlanState } from "@/api";
import { useTaskReview } from "@/lib/daemon";
import { count, money } from "@/lib/format";
import { planDecisions, planDelivery, planQuery, planSummary, useOrchestrationProfiles } from "@/lib/orchestration";
import { cx } from "@/lib/cx";
import { planDraftScope, useDraftState } from "@/lib/drafts";
import { AgentFace } from "../TaskFace";
import { StatusBadge } from "../StatusBadge";
import { PlanTimelineRail } from "./PlanTimelineRail";
import { itemStageLabel, itemVisualState } from "./SegmentedProgress";
import { FINISH_NODE_PREFIX, LEAD_NODE_ID } from "./PlanTopology";
import { PlainButton } from "@/components/PlainButton";

const BADGE_TONE = {
  accepted: "bg-completed/15 text-completed border-completed/30",
  review: "bg-waiting/15 text-waiting border-waiting/30",
  running: "bg-running/15 text-running border-running/30",
  blocked: "bg-failed/15 text-failed border-failed/30",
  open: "bg-muted text-muted-fg border-line",
} as const;

export function usePlanCommand(planId: string) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const { queryKey } = planQuery(planId);
  return useMutation({
    mutationFn: (body: Parameters<typeof api.planCommand>[1]) => api.planCommand(planId, body),
    onSuccess: (state) => {
      client.setQueryData(queryKey, state);
      void client.invalidateQueries({ queryKey: ["planned-work"] });
    },
    onError: (error) => {
      toast.error(t("plan.error"), { description: error.message });
      void client.invalidateQueries({ queryKey });
    },
  });
}

function DeliverySummary({ plan }: { plan: PlanState }) {
  const { t } = useTranslation();
  const d = planDelivery(plan);
  const lead = plan.tasks[0];
  const review = useTaskReview(lead?.id ?? "", !!lead && plan.next === "accept", 60_000);
  const files = review.data?.files.length;
  const suite = plan.proof ? t(plan.verified ? "plan.passed" : "plan.invalid") : t("orch.delivery.noSuite");
  const cells: [string, string][] = [
    [t("orch.delivery.tasks"), `${count(d.accepted)}/${count(d.tasks.length)}`],
    [t("orch.delivery.executions"), `${count(d.executions)} · ${d.agents.map((a) => AGENT_LABEL[a]).join(", ")}`],
    [t("orch.delivery.corrections"), count(d.corrections + d.returned)],
    [t("orch.delivery.recoveries"), count(d.recoveries)],
    [t("orch.delivery.reviews"), d.reviews ? `${count(d.reviewsApproved)}/${count(d.reviews)}` : "—"],
    [t("orch.delivery.suite"), suite],
    ...(files == null ? [] : [[t("orch.delivery.files"), count(files)] as [string, string]]),
    [t("orch.delivery.cost"), `${money(plan.spent)}${plan.unknown ? ` · ${t("plan.partial")}` : ""}`],
  ];
  return (
    <section aria-label={t("orch.delivery.title")} className="border-completed/30 bg-completed/5 space-y-2.5 rounded-lg border p-3">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-completed flex items-center gap-1.5 text-xs font-semibold">
          <ShieldCheckIcon aria-hidden className="size-4" />
          {t(plan.next === "done" ? "orch.delivery.done" : "orch.delivery.ready")}
        </h3>
        {lead && (
          <Link to="/tasks/$taskId" params={{ taskId: lead.id }} search={(s) => s} className="text-primary text-xs no-underline hover:underline">
            {t("orch.delivery.changes")}
          </Link>
        )}
      </div>
      <dl className="grid grid-cols-2 gap-2 text-xs">
        {cells.map(([label, value]) => (
          <div key={label} className="bg-surface/70 border-line rounded-md border px-2 py-1.5">
            <dt className="text-muted-fg text-[11px]">{label}</dt>
            <dd className="text-fg truncate font-semibold tabular-nums">{value}</dd>
          </div>
        ))}
      </dl>
      {d.tasks.length > 0 && (
        <ul className="space-y-1 text-xs">
          {d.tasks.map((item) => {
            const proven = item.criteria.filter((_, i) => item.evidence[i]).length;
            return (
              <li key={item.id} className="flex flex-wrap items-baseline justify-between gap-2">
                <Link
                  to="/board/$projectId"
                  params={{ projectId: item.project_id }}
                  search={(s) => ({ ...s, view: "plan", item: item.id })}
                  className="text-fg min-w-20 flex-1 truncate font-medium no-underline hover:underline"
                >
                  {item.title}
                </Link>
                <span className="text-muted-fg text-[11px]">
                  {item.criteria.length
                    ? t("orch.delivery.criteria", { done: count(proven), total: count(item.criteria.length) })
                    : t("orch.delivery.noCriteria")}
                </span>
              </li>
            );
          })}
        </ul>
      )}
      <p className="text-muted-fg text-[11px] leading-relaxed">{t("orch.delivery.hint")}</p>
    </section>
  );
}

export function PlanInspector({
  planId,
  plan,
  selectedId,
  onSelect,
}: {
  planId: string;
  plan: PlanState;
  selectedId: string;
  onSelect: (id: string) => void;
}) {
  const { t } = useTranslation();
  const command = usePlanCommand(planId);
  const profiles = useOrchestrationProfiles().data ?? [];
  const [message, setMessage] = useDraftState(planDraftScope(planId), "direction", "");
  const [confirmCancel, setConfirmCancel] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  const selectedFinish = selectedId.startsWith(FINISH_NODE_PREFIX)
    ? (plan.finish_runs ?? []).find((r) => r.stage_id === selectedId.slice(FINISH_NODE_PREFIX.length))
    : null;
  const selectedItem =
    selectedId !== LEAD_NODE_ID && !selectedFinish ? plan.items.find((i) => i.id === selectedId) : null;
  const { closed: stopped } = planSummary(plan);
  const needs = planDecisions(plan);
  const paused = plan.policy.paused;
  const busy = command.isPending;
  const delivered = plan.next === "accept" || plan.next === "done";
  const lead = plan.tasks[0];
  const finishRuns = plan.finish_runs ?? [];

  const run = (action: string, value?: string | number) => {
    // A promessa, e não o `onSuccess` do `mutate`: a resposta que chega com a tela fora ainda esvazia o rascunho.
    command.mutateAsync({ version: plan.version, action, value }).then(
      () => {
        // Só o envio esvazia a orientação; retomar ou pausar deixa o que está sendo escrito.
        if (action === "redirect") setMessage((now) => (now === value ? "" : now));
        setConfirmCancel(false);
      },
      // O aviso do erro é do `usePlanCommand`.
      () => {},
    );
  };

  if (selectedFinish) {
    return (
      <aside aria-label={selectedFinish.label} className="bg-surface border-line flex min-h-0 flex-col gap-4 overflow-y-auto rounded-xl border p-4 text-xs">
        <div className="space-y-2">
          <PlainButton
            onClick={() => onSelect(LEAD_NODE_ID)}
            className="text-muted-fg hover:text-fg inline-flex cursor-pointer items-center gap-1 text-xs"
          >
            <ArrowLeftIcon aria-hidden className="size-3.5" />
            {t("orch.detail.overview")}
          </PlainButton>
          <div className="flex flex-wrap items-start justify-between gap-2">
            <h3 className="text-fg flex items-center gap-1.5 text-sm font-semibold">
              <BotIcon aria-hidden className="text-primary size-4" />
              {selectedFinish.label}
            </h3>
            <span className="bg-muted text-muted-fg border-line rounded-pill border px-2 py-0.5 text-[11px] font-medium">
              {t(`orch.stageRun.${selectedFinish.status}`)}
            </span>
          </div>
        </div>
        {selectedFinish.error && <p className="text-failed">{selectedFinish.error}</p>}
        <div className="flex flex-wrap gap-2">
          {selectedFinish.status !== "running" && selectedFinish.status !== "done" && (
            <Button
              type="button"
              disabled={busy}
              onClick={() => run("run_stage", selectedFinish.stage_id)}
              className="bg-primary text-primary-fg border-primary"
            >
              <PlayIcon aria-hidden className="size-3.5" />
              {t("orch.stageRun.run")}
            </Button>
          )}
          {selectedFinish.status !== "done" && selectedFinish.status !== "skipped" && (
            <Button type="button" disabled={busy} onClick={() => run("skip_stage", selectedFinish.stage_id)}>
              <FastForwardIcon aria-hidden className="size-3.5" />
              {t("orch.stageRun.skip")}
            </Button>
          )}
          {selectedFinish.task_id && (
            <Button render={<Link to="/tasks/$taskId" params={{ taskId: selectedFinish.task_id }} search={(s) => s} />} className="no-underline">
              {t("orch.detail.openTask")}
              <ArrowRightIcon aria-hidden className="size-3.5" />
            </Button>
          )}
        </div>
      </aside>
    );
  }

  if (selectedItem) {
    const owner = plan.tasks.find((r) => r.id === selectedItem.execution_id);
    const state = itemVisualState(plan, selectedItem);
    const proven = selectedItem.criteria.filter((_, i) => selectedItem.evidence[i]).length;

    return (
      <aside aria-label={selectedItem.title} className="bg-surface border-line flex min-h-0 flex-col gap-4 overflow-y-auto rounded-xl border p-4">
        <div className="space-y-2">
          <PlainButton
            onClick={() => onSelect(LEAD_NODE_ID)}
            className="text-muted-fg hover:text-fg inline-flex cursor-pointer items-center gap-1 text-xs"
          >
            <ArrowLeftIcon aria-hidden className="size-3.5" />
            {t("orch.detail.overview")}
          </PlainButton>
          <div className="flex flex-wrap items-start justify-between gap-2">
            <h3 className="text-fg text-sm leading-snug font-semibold">{selectedItem.title}</h3>
            <span className={cx("rounded-pill border px-2 py-0.5 text-[11px] font-medium", BADGE_TONE[state])}>
              {itemStageLabel(plan, selectedItem, t)}
            </span>
          </div>
        </div>

        {owner && (
          <div className="bg-muted/40 border-line space-y-2 rounded-lg border p-3 text-xs">
            <div className="flex items-center justify-between gap-2">
              <span className="inline-flex items-center gap-1.5 font-medium">
                <AgentFace agent={owner.agent} size="xs" />
                {AGENT_LABEL[owner.agent]}
              </span>
              <StatusBadge status={owner.status} />
            </div>
            <div className="text-muted-fg flex flex-wrap items-center gap-x-3 gap-y-1 tabular-nums">
              <span>{t("plan.turns", { n: count(owner.turns) })}</span>
              <span>{owner.cost == null ? t("plan.unknown") : money(owner.cost)}</span>
              {owner.branch && (
                <span className="inline-flex items-center gap-1 font-mono text-[11px]">
                  <GitBranchIcon aria-hidden className="size-3" />
                  {owner.branch}
                </span>
              )}
            </div>
          </div>
        )}

        <div className="flex flex-wrap gap-2">
          {owner && (
            <Button
              render={<Link to="/tasks/$taskId" params={{ taskId: owner.id }} search={(s) => s} />}
              className="bg-primary text-primary-fg border-primary no-underline"
            >
              {t("orch.detail.openTask")}
              <ArrowRightIcon aria-hidden className="size-3.5" />
            </Button>
          )}
          <Button
            render={<Link to="/board/$projectId" params={{ projectId: selectedItem.project_id }} search={(s) => ({ ...s, view: "plan", item: selectedItem.id })} />}
            className="no-underline"
          >
            {t("orch.board")}
            <ExternalLinkIcon aria-hidden className="size-3.5" />
          </Button>
        </div>

        {plan.reviews?.[selectedItem.id] && (
          <div className="space-y-1.5">
            <ReviewFormCard form={plan.reviews[selectedItem.id]!.form} />
            <Link to="/tasks/$taskId" params={{ taskId: plan.reviews[selectedItem.id]!.reviewer }} search={(s) => s} className="text-primary text-xs">
              {t("review.form.open")}
            </Link>
          </div>
        )}

        {selectedItem.note && (
          <div className="space-y-1 text-xs">
            <h4 className="text-muted-fg font-medium">{t("orch.detail.note")}</h4>
            <p className="text-fg bg-muted/30 border-line rounded-md border p-2.5 leading-relaxed whitespace-pre-wrap break-words">
              {selectedItem.note}
            </p>
          </div>
        )}

        {selectedItem.dependencies.length > 0 && (
          <div className="space-y-1.5 text-xs">
            <h4 className="text-muted-fg font-medium">{t("orch.detail.dependencies")}</h4>
            <div className="flex flex-wrap gap-1.5">
              {selectedItem.dependencies.map((depId) => {
                const dep = plan.items.find((i) => i.id === depId);
                return (
                  <PlainButton
                    key={depId}
                    onClick={() => dep && onSelect(dep.id)}
                    className="border-line bg-muted/40 hover:border-primary text-fg cursor-pointer rounded-md border px-2 py-1 text-[11px] transition-colors"
                  >
                    {dep?.title ?? depId.slice(0, 8)}
                  </PlainButton>
                );
              })}
            </div>
          </div>
        )}

        {selectedItem.criteria.length > 0 && (
          <div className="space-y-2 text-xs">
            <div className="flex items-center justify-between gap-2">
              <h4 className="text-muted-fg font-medium">{t("orch.detail.criteria")}</h4>
              <span className="text-muted-fg tabular-nums">
                {count(proven)}/{count(selectedItem.criteria.length)}
              </span>
            </div>
            <ul className="space-y-1.5">
              {selectedItem.criteria.map((criterion, idx) => {
                const ev = selectedItem.evidence[idx];
                return (
                  <li key={idx} className="border-line bg-muted/20 flex items-start gap-2 rounded-md border p-2">
                    {ev ? (
                      <CheckCircle2Icon aria-hidden className="text-completed mt-0.5 size-3.5 shrink-0" />
                    ) : (
                      <CircleIcon aria-hidden className="text-muted-fg/50 mt-0.5 size-3.5 shrink-0" />
                    )}
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <p className="text-fg leading-snug">{criterion}</p>
                      <p className="text-muted-fg text-[11px] break-words">{ev || t("plan.pending")}</p>
                    </div>
                  </li>
                );
              })}
            </ul>
          </div>
        )}
      </aside>
    );
  }

  return (
    <aside aria-label={t("orch.lead")} className="bg-surface border-line flex min-h-0 flex-col gap-4 overflow-y-auto rounded-xl border p-4">
      <div className="flex items-center justify-between gap-2">
        <span className="text-primary inline-flex items-center gap-1.5 text-xs font-semibold tracking-wide uppercase">
          <NetworkIcon aria-hidden className="size-4" />
          {t("orch.lead")}
        </span>
        {lead && <StatusBadge status={lead.status} />}
      </div>

      {needs.length > 0 && (
        <section aria-label={t("orch.needs.title")} className="border-waiting/45 bg-waiting/10 space-y-2.5 rounded-lg border p-3 text-xs">
          <h3 className="text-waiting flex items-center gap-1.5 font-semibold">
            <AlertTriangleIcon aria-hidden className="size-4" />
            {t("orch.needs.title")}
            <span className="bg-waiting/20 rounded-pill px-1.5 py-0.5 text-[11px] tabular-nums">{count(needs.length)}</span>
          </h3>
          <ul className="space-y-2.5">
            {needs.map((need) => (
              <li key={need.key} className="space-y-1.5">
                <p className="text-fg font-medium">
                  {need.kind === "answer"
                    ? t(need.lead ? "orch.needs.answerLead" : "orch.needs.answer", { id: need.task.slice(0, 8) })
                    : need.kind === "review"
                      ? t("orch.needs.review", { name: need.item.title })
                      : t(`plan.next.${need.kind}`)}
                </p>
                {need.kind === "answer" && need.question && (
                  <p className="text-muted-fg line-clamp-6 break-words whitespace-pre-line">{need.question}</p>
                )}
                {need.kind === "answer" && <PlanAnswer plan={plan} need={need} />}
                <p className="text-muted-fg text-[11px]">
                  {need.kind === "answer" && need.lead
                    ? t("orch.needs.then.answerLead")
                    : need.kind === "review"
                    ? need.unlocks.length
                      ? t("orch.needs.unlocks", { names: need.unlocks.join(", ") })
                      : t("orch.needs.then.review")
                    : t(`orch.needs.then.${need.kind}`)}
                </p>
                <div>
                  {need.kind === "answer" ? (
                    <Button render={<Link to="/tasks/$taskId" params={{ taskId: need.task }} search={(s) => s} />} className="no-underline">
                      {t("orch.needs.do.answer")}
                    </Button>
                  ) : need.kind === "review" ? (
                    <Button
                      render={<Link to="/board/$projectId" params={{ projectId: need.item.project_id }} search={(s) => ({ ...s, view: "plan", item: need.item.id })} />}
                      className="no-underline"
                    >
                      {t("orch.needs.do.review")}
                    </Button>
                  ) : need.kind === "accept" ? (
                    <Button
                      render={<Link to="/board/$projectId" params={{ projectId: plan.lead.project_id }} search={(s) => ({ ...s, view: "plan", item: plan.lead.id })} />}
                      className="bg-primary text-primary-fg border-primary no-underline"
                    >
                      {t("orch.needs.do.accept")}
                    </Button>
                  ) : (
                    lead && (
                      <Button render={<Link to="/tasks/$taskId" params={{ taskId: lead.id }} search={(s) => s} />} className="no-underline">
                        {t("orch.run")}
                      </Button>
                    )
                  )}
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}

      {delivered && <DeliverySummary plan={plan} />}

      {!stopped && profiles.length > 0 && (
        <div className="space-y-1.5 text-xs">
          <span className="text-muted-fg block font-medium">{t("orch.profiles.active")}</span>
          <Select
            value={plan.profile?.id ?? "standard"}
            items={profiles.map((p) => ({ value: p.id, label: p.name }))}
            onValueChange={(id) => id && id !== plan.profile?.id && run("profile", id)}
          >
            <SelectTrigger aria-label={t("orch.profiles.active")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {profiles.map((p) => (
                <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      )}

      {finishRuns.length > 0 && (
        <section aria-label={t("orch.profiles.onFinish")} className="border-line bg-muted/20 space-y-2 rounded-lg border p-3 text-xs">
          <h3 className="text-fg flex items-center gap-1.5 font-semibold">
            <BotIcon aria-hidden className="text-primary size-3.5" />
            {t("orch.profiles.onFinish")}
          </h3>
          <ul className="space-y-2">
            {finishRuns.map((st) => (
              <li key={st.stage_id} className="bg-surface border-line flex flex-wrap items-center justify-between gap-2 rounded-lg border p-2">
                <div className="min-w-0 flex-1">
                  <p className="text-fg truncate font-medium">{st.label}</p>
                  <p className="text-muted-fg text-[11px]">{t(`orch.stageRun.${st.status}`)}</p>
                </div>
                <div className="flex shrink-0 items-center gap-1">
                  {st.status !== "running" && st.status !== "done" && (
                    <Button type="button" disabled={busy} onClick={() => run("run_stage", st.stage_id)} className="h-7 px-2 text-[11px]">
                      <PlayIcon aria-hidden className="size-3" />
                      {t("orch.stageRun.run")}
                    </Button>
                  )}
                  {st.task_id && (
                    <Button render={<Link to="/tasks/$taskId" params={{ taskId: st.task_id }} search={(s) => s} />} className="h-7 px-2 text-[11px] no-underline">
                      <ArrowRightIcon aria-hidden className="size-3" />
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}

      {!stopped && (
        <div className="space-y-3 border-b border-line pb-4 text-xs">
          <Field>
            <FieldLabel>{t("plan.direction")}</FieldLabel>
            <div className="flex gap-1.5">
              <Input
                ref={inputRef}
                className="min-w-0 flex-1"
                value={message}
                onValueChange={setMessage}
                onKeyDown={(e) => {
                  // O Enter que confirma uma composição (IME) é do método de entrada, não um envio.
                  if (e.key === "Enter" && !e.nativeEvent.isComposing && message.trim() && !busy && !paused) {
                    e.preventDefault();
                    run("redirect", message);
                  }
                }}
              />
              <Button
                type="button"
                disabled={busy || paused || !message.trim()}
                onClick={() => run("redirect", message)}
                aria-label={t("plan.redirect")}
              >
                <SendIcon aria-hidden className="size-3.5" />
              </Button>
            </div>
          </Field>

          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              disabled={busy}
              onClick={() => run(paused ? "resume" : "pause")}
              className={paused ? "bg-primary text-primary-fg border-primary" : undefined}
            >
              {paused ? <PlayIcon aria-hidden className="size-3.5" /> : <PauseIcon aria-hidden className="size-3.5" />}
              {t(paused ? "plan.resume" : "plan.pause")}
            </Button>
            {confirmCancel ? (
              <>
                <Button type="button" className="text-failed" disabled={busy} onClick={() => run("cancel")}>
                  {t("plan.confirm")}
                </Button>
                <Button type="button" onClick={() => setConfirmCancel(false)}>
                  {t("plan.back")}
                </Button>
              </>
            ) : (
              <Button type="button" disabled={busy} onClick={() => setConfirmCancel(true)} className="text-muted-fg">
                {t("plan.cancel")}
              </Button>
            )}
          </div>
        </div>
      )}

      {!plan.verifying && plan.proof && (
        <div className="bg-muted/30 border-line rounded-lg border px-2.5 py-2 text-xs">
          <p className={plan.verified ? "text-completed font-medium" : "text-failed font-medium"}>
            {t(plan.verified ? "plan.passed" : "plan.invalid")}
          </p>
          <code className="text-muted-fg mt-0.5 block truncate text-[11px]">
            {plan.proof.command} {plan.proof.stamp}
          </code>
        </div>
      )}

      <div className="space-y-2.5">
        <h3 className="text-muted-fg text-xs font-semibold tracking-wide uppercase">{t("plan.history")}</h3>
        <PlanTimelineRail plan={plan} />
      </div>
    </aside>
  );
}
