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
  CheckCircle2Icon,
  CircleIcon,
  ExternalLinkIcon,
  GitBranchIcon,
  NetworkIcon,
  PauseIcon,
  PlayIcon,
  SendIcon,
  ShieldCheckIcon,
} from "lucide-react";
import { AGENT_LABEL, api, type PlanState } from "@/api";
import { useCheckSuites, useTaskReview } from "@/lib/daemon";
import { count, money } from "@/lib/format";
import { planDecisions, planDelivery, planQuery, planSummary } from "@/lib/orchestration";
import { cx } from "@/lib/cx";
import { AgentFace } from "../TaskFace";
import { StatusBadge } from "../StatusBadge";
import { PlanTimelineRail } from "./PlanTimelineRail";
import { itemStageLabel, itemVisualState } from "./SegmentedProgress";
import { LEAD_NODE_ID } from "./PlanTopology";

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
    [t("orch.delivery.executions"), count(d.executions)],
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
  const suites = useCheckSuites();
  const command = usePlanCommand(planId);
  const [message, setMessage] = useState("");
  const [suite, setSuite] = useState<string | null>(null);
  const [confirmCancel, setConfirmCancel] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  const selectedItem = selectedId !== LEAD_NODE_ID ? plan.items.find((i) => i.id === selectedId) : null;
  const { closed: stopped, decisions } = planSummary(plan);
  const needs = planDecisions(plan);
  const paused = plan.policy.paused;
  const busy = command.isPending;
  const delivered = plan.next === "accept" || plan.next === "done";
  const lead = plan.tasks[0];

  const run = (action: string, value?: string | number) => {
    command.mutate(
      { version: plan.version, action, value },
      {
        onSuccess: () => {
          setMessage("");
          setSuite(null);
          setConfirmCancel(false);
        },
      },
    );
  };

  if (selectedItem) {
    const owner = plan.tasks.find((r) => r.id === selectedItem.execution_id);
    const state = itemVisualState(plan, selectedItem);
    const proven = selectedItem.criteria.filter((_, i) => selectedItem.evidence[i]).length;

    return (
      <aside aria-label={selectedItem.title} className="bg-surface border-line flex min-h-0 flex-col gap-4 overflow-y-auto rounded-xl border p-4">
        <div className="space-y-2">
          <button
            type="button"
            onClick={() => onSelect(LEAD_NODE_ID)}
            className="text-muted-fg hover:text-fg inline-flex cursor-pointer items-center gap-1 text-xs"
          >
            <ArrowLeftIcon aria-hidden className="size-3.5" />
            {t("orch.detail.overview")}
          </button>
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
                  <button
                    key={depId}
                    type="button"
                    onClick={() => dep && onSelect(dep.id)}
                    className="border-line bg-muted/40 hover:border-primary text-fg cursor-pointer rounded-md border px-2 py-1 text-[11px] transition-colors"
                  >
                    {dep?.title ?? depId.slice(0, 8)}
                  </button>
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
                  <p className="text-muted-fg line-clamp-3 break-words">{need.question}</p>
                )}
                <p className="text-muted-fg text-[11px]">
                  {need.kind === "review"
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
                  ) : need.kind === "authorize" ? (
                    <Button type="button" onClick={() => inputRef.current?.focus()}>
                      {t("orch.needs.do.authorize")}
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

      {!stopped && (
        <div className="space-y-3 border-b border-line pb-4 text-xs">
          {plan.required && !decisions.includes("isolation") && (
            <div className="space-y-1.5">
              <p className="text-muted-fg">{t("plan.trust")}</p>
              <div className="flex flex-wrap gap-1.5">
                <Select value={suite ?? plan.policy.check} items={suites} onValueChange={setSuite}>
                  <SelectTrigger aria-label={t("plan.suite")}>
                    <SelectValue placeholder={t("plan.suite")} />
                  </SelectTrigger>
                  <SelectContent>
                    {suites.map((s) => (
                      <SelectItem key={s.value} value={s.value}>
                        {s.label}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <Button
                  type="button"
                  disabled={busy || plan.verifying || !suite || suite === plan.policy.check}
                  onClick={() => suite && run("check", suite)}
                >
                  {t("plan.authorize")}
                </Button>
              </div>
            </div>
          )}

          <Field>
            <FieldLabel>{t("plan.direction")}</FieldLabel>
            <div className="flex gap-1.5">
              <Input
                ref={inputRef}
                className="min-w-0 flex-1"
                value={message}
                onValueChange={setMessage}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && message.trim() && !busy && !paused) {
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
