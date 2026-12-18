import { useEffect, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { Progress, ProgressIndicator, ProgressTrack } from "@ui-sdk/react/progress";
import { Link } from "@tanstack/react-router";
import { planQuery, planSummary, planTimeline } from "@/lib/orchestration";
import { WorkLink, WORK_STATUS_TEXT } from "./WorkTrail";
import { NetworkIcon, ArrowRightIcon, GitBranchIcon, ChevronRightIcon } from "lucide-react";
import { AGENT_LABEL, api, type PlanState } from "@/api";
import { useNow } from "@/hooks/use-now";
import { count, dateTime, elapsed, money } from "@/lib/format";
import { AgentChip, StatusBadge } from "./StatusBadge";

/** As suítes que o daemon sabe rodar (`verification::suite` no core). */
export const suites = [
  { value: "python", label: "python -I -B -m unittest discover" },
  { value: "cargo", label: "cargo test --locked" },
  { value: "go", label: "go test ./..." },
  { value: "node", label: "node --test" },
];

function ToolActivity({ tool }: { tool: NonNullable<PlanState["tasks"][number]["tool"]> }) {
  const { t } = useTranslation();
  const now = useNow(1000);
  return <span className="text-muted-fg wrap-anywhere">{t("orch.tool", { name: tool.name, time: elapsed(now - Date.parse(tool.at)) })}</span>;
}

function Executors({ plan, parent }: { plan: PlanState; parent?: string }) {
  const { t } = useTranslation();
  const rows = plan.tasks.filter((r, i) => parent ? r.parent === parent : i === 0);
  if (!rows.length) return null;
  return (
    <ul className={parent ? "ms-2 border-s border-line ps-2" : ""}>
      {rows.map((row) => (
        <li key={row.id}>
          <div className="flex flex-wrap items-center gap-1 py-1">
            <AgentChip agent={row.agent} />
            <span>{plan.items.find((i) => i.execution_id === row.id)?.title ?? row.role}</span>
            <Link to="/tasks/$taskId" params={{ taskId: row.id }} search={s => s} className="text-primary hover:underline">
              <code>{row.id.slice(0, 8)}</code>
            </Link>
            <StatusBadge status={row.status} />
            {row.tool && <ToolActivity tool={row.tool} />}
            {row.review && t("plan.review", { id: row.review.slice(0, 8) })}
            {row.previous && t("plan.replaces", { id: row.previous.slice(0, 8) })}
            <span className="text-muted-fg">{t("plan.turns", { n: count(row.turns) })} · {row.cost == null ? t("plan.unknown") : money(row.cost)}</span>
            {row.branch && <code>{row.branch} {row.commit?.slice(0, 8)}</code>}
          </div>
          <Executors plan={plan} parent={row.id} />
        </li>
      ))}
    </ul>
  );
}

export function PlanPanel({ id, central = false }: { id: string; central?: boolean }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const options = planQuery(id);
  const { queryKey } = options;
  const query = useQuery(central ? { ...options, refetchInterval: false } : options);
  const [expanded, setExpanded] = useState(false);
  const direction = useRef<HTMLInputElement>(null);
  const plan = query.data;
  const [message, setMessage] = useState("");
  const [amount, setAmount] = useState("");
  const [suite, setSuite] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);
  const command = useMutation({
    mutationFn: (body: Parameters<typeof api.planCommand>[1]) => api.planCommand(id, body),
    onSuccess: (state) => {
      client.setQueryData(queryKey, state);
      setMessage(""); setAmount(""); setSuite(null); setConfirm(null);
      void client.invalidateQueries({ queryKey: ["planned-work"] });
    },
    onError: (error) => {
      toast.error(t("plan.error"), { description: error.message });
      void query.refetch();
    },
  });
  const last = useRef<string | null>(null);
  const risk = !!plan?.cap && plan.spent >= plan.cap * 0.8;
  const notice = plan && (["decision", "done", "accept", "blocked", "budget", "repair"].includes(plan.next) ? plan.next : risk ? "risk" : null);
  useEffect(() => {
    if (!central && notice && last.current !== notice && plan) toast.info(plan.lead.title, { description: t(`plan.next.${notice}`) });
    last.current = notice ?? null;
  }, [notice, plan, t, central]);
  if (!plan) return query.isError ? <p className="text-muted-fg text-xs">{t("plan.unavailable")}</p> : null;
  const run = (action: string, value?: string | number) => command.mutate({ version: plan.version, action, value });
  const { tasks, accepted, running, closed: stopped, attention, decisions, recovered } = planSummary(plan);
  const timeline = planTimeline(plan);
  const describe = ({ step, detail }: (typeof timeline)[number]) => {
    if (step) {
      const row = plan.tasks.find(r => r.id === step.agent);
      const item = tasks.find(i => i.id === step.item);
      return t(`orch.step.${step.action}`, { name: item?.title ?? step.item.slice(0, 8), agent: row ? AGENT_LABEL[row.agent] : step.agent.slice(0, 8) });
    }
    const target = tasks.find(i => i.execution_id === detail.target);
    return [t(`plan.log.${detail.action}`), target?.title, typeof detail.value === "number" ? money(detail.value) : detail.value,
      detail.command, detail.ok != null && t(detail.ok ? "plan.passed" : "plan.invalid")].filter(Boolean).join(" · ");
  };
  const priority = (item: PlanState["items"][number]) => item.status === "in_review" ? 2 : item.status === "in_progress" ? 1 : 0;
  const first = [...tasks].sort((a, b) => priority(b) - priority(a)).slice(0, central ? 6 : 3);
  const pending = plan.items.filter(i => i.status === "in_review" && i.blocked !== "pending_merge");
  const stage = (item: PlanState["items"][number]) => {
    const state = plan.stages?.[item.id];
    if (state) return t("orch.stage." + state);
    if (item.status === "in_review" && plan.tasks.some(row => row.id === item.execution_id && row.worktree === "merged")) {
      return t("orch.stage.integrated");
    }
    return t("plannedWork.status." + item.status);
  };
  const leader = plan.tasks[0];
  const busy = command.isPending || query.isError;
  const paused = plan.policy.paused;
  const amountValue = Number(amount.replace(",", "."));
  return (
    <Collapsible open={expanded} onOpenChange={setExpanded} className="rounded-lg border border-line bg-surface text-xs">
      <div className="space-y-2.5 p-3">
        <div className="flex flex-wrap items-center gap-2">
          <CollapsibleTrigger className="group flex min-w-32 flex-1 items-center gap-2 text-start">
            <ChevronRightIcon aria-hidden className="size-4 shrink-0 group-data-open:rotate-90" />
            <strong className="break-words text-sm">{plan.lead.title}</strong>
          </CollapsibleTrigger>
          <span className={risk ? "text-failed" : "text-muted-fg"}>
            {money(plan.spent)}{plan.cap != null && ` / ${money(plan.cap)}`}{plan.unknown && ` · ${t("plan.partial")}`}
          </span>
        </div>
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <span className="inline-flex items-center gap-1 font-medium"><NetworkIcon aria-hidden className="size-4 text-primary" />{t("orch.lead")}</span>
          {leader && <><AgentChip agent={leader.agent} /><StatusBadge status={leader.status} /></>}
          <span className="ms-auto text-muted-fg">{t("orch.running", { n: count(running.length) })}</span>
        </div>
        {tasks.length > 0 && <div className="flex items-center gap-3">
          <Progress className="min-w-12 flex-1" aria-label={t("orch.progress")} value={accepted} max={tasks.length}>
            <ProgressTrack className="h-1.5 rounded-pill bg-muted"><ProgressIndicator className="rounded-pill bg-completed" /></ProgressTrack>
          </Progress>
          <span className="tabular-nums">{t("orch.accepted", { done: count(accepted), total: count(tasks.length) })}</span>
        </div>}
        {!expanded && !stopped && first.length > 0 && <ul className="ms-2 space-y-1.5 border-s border-line ps-3">
          {first.map(item => {
            const owner = plan.tasks.find(r => r.id === item.execution_id);
            return <li className="flex flex-wrap items-center gap-2" key={item.id}>
              <WorkLink item={item} className="min-w-20 flex-1 truncate font-medium hover:underline">{item.title}</WorkLink>
              {owner && <AgentChip agent={owner.agent} />}
              {owner && item.status === "in_progress" ? <StatusBadge status={owner.status} /> : <span className={WORK_STATUS_TEXT[item.status]}>{stage(item)}</span>}
              {owner?.tool && <ToolActivity tool={owner.tool} />}
            </li>;
          })}
        </ul>}
        {!expanded && !stopped && tasks.length > first.length && <p className="ps-5 text-muted-fg">{t("orch.more", { n: count(tasks.length - first.length) })}</p>}
        {tasks.filter(item => recovered.has(item.id)).map(item => <p key={item.id} className="text-completed">{t("orch.recovered", { name: item.title })}</p>)}
        {!expanded && timeline[0] && <p className="flex items-start gap-1.5 text-muted-fg">
          <GitBranchIcon className="size-3.5 shrink-0" aria-hidden /><span className="line-clamp-2 break-words">{describe(timeline[0])}</span>
        </p>}
        <div className="flex flex-wrap items-center gap-2 border-t border-line pt-2">
          <div role="status" className="min-w-36 flex-1 space-y-1">
            {decisions.map(reason => <p key={reason} className={attention ? "text-cancelled" : stopped ? "text-muted-fg" : "text-primary"}>{t("plan.next." + reason)}</p>)}
            {plan.verifying && !decisions.includes("verifying") && <p>{t("plan.next.verifying")}</p>}
            {decisions.includes("decision") && <>
              {pending.map(item => <WorkLink key={item.id} className="block text-primary underline" item={item}>{t("orch.inspect", { name: item.title })}</WorkLink>)}
              {plan.tasks.filter(row => row.asking).map(row => <Link key={row.id} className="block text-primary underline" to="/tasks/$taskId" params={{ taskId: row.id }} search={s => s}>{t("orch.respond", { id: row.id.slice(0, 8) })}</Link>)}
            </>}
            {decisions.includes("accept") && <WorkLink className="text-primary underline" item={plan.lead}>{t("orch.board")}</WorkLink>}
          </div>
          <Button type="button" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>{t(expanded ? "orch.less" : decisions.includes("authorize") ? "orch.choose" : "orch.follow")}</Button>
          {!stopped && <>
            <Button type="button" disabled={busy} onClick={() => run(paused ? "resume" : "pause")}>{t(paused ? "plan.resume" : "plan.pause")}</Button>
            {!paused && <Button type="button" disabled={busy} onClick={() => {
              setExpanded(true);
              requestAnimationFrame(() => direction.current?.focus());
            }}>{t("orch.steer")}</Button>}
          </>}
        </div>
      </div>
      <CollapsiblePanel>
        <div className={`flex flex-col gap-3 overflow-y-auto overscroll-contain border-t border-line p-3 wrap-anywhere ${central ? "" : "max-h-96"}`}>
          <div className="flex flex-wrap gap-3">
            <Link className="inline-flex items-center gap-1 text-primary hover:underline" to="/tasks/$taskId" params={{ taskId: id }} search={s => s}>{t("orch.run")}<ArrowRightIcon aria-hidden className="size-3" /></Link>
            <WorkLink item={plan.lead} className="text-primary hover:underline">{t("orch.board")}</WorkLink>
          </div>
          {plan.lead.note && <p>{plan.lead.note}</p>}
          <div><h4 className="font-medium">{t("plan.team")}</h4><Executors plan={plan} /></div>
          {!stopped && <>
            {plan.required && !decisions.includes("isolation") && <div className="space-y-1">
              <p>{t("plan.trust")}</p>
              <div className="flex flex-wrap gap-1">
                <Select value={suite ?? plan.policy.check} items={suites} onValueChange={setSuite}>
                  <SelectTrigger aria-label={t("plan.suite")}><SelectValue placeholder={t("plan.suite")} /></SelectTrigger>
                  <SelectContent>{suites.map((s) => <SelectItem key={s.value} value={s.value}>{s.label}</SelectItem>)}</SelectContent>
                </Select>
                <Button disabled={busy || plan.verifying || !suite || suite === plan.policy.check} onClick={() => suite && run("check", suite)}>{t("plan.authorize")}</Button>
              </div>
            </div>}
            <Field>
              <FieldLabel>{t("plan.direction")}</FieldLabel>
              <div className="flex gap-1">
                <Input className="min-w-0 flex-1" ref={direction} onKeyDown={e => { if (e.key === "Enter") e.preventDefault(); }} value={message} onValueChange={setMessage} />
                <Button disabled={busy || paused || !message.trim()} onClick={() => run("redirect", message)}>{t("plan.redirect")}</Button>
              </div>
            </Field>
            <Field>
              <FieldLabel>{t("plan.limit")}</FieldLabel>
              <div className="flex gap-1">
                <Input className="min-w-0 flex-1" inputMode="decimal" onKeyDown={e => { if (e.key === "Enter") e.preventDefault(); }} value={amount} onValueChange={setAmount} />
                <Button disabled={busy || !(amountValue > 0 && amountValue < (plan.cap ?? Infinity))} onClick={() => run("budget", amountValue)}>{t("plan.reduce")}</Button>
              </div>
            </Field>
            <div className="flex flex-wrap gap-1.5">
              {confirm === plan.version ? <>
                <Button className="text-failed" disabled={busy} onClick={() => run("cancel")}>{t("plan.confirm")}</Button>
                <Button onClick={() => setConfirm(null)}>{t("plan.back")}</Button>
              </> : <Button disabled={busy} onClick={() => setConfirm(plan.version)}>{t("plan.cancel")}</Button>}
            </div>
          </>}
          {[plan.lead, ...plan.items].map((item) => <div key={item.id}>
            <h4 className="font-medium">{item.title} · {stage(item)}</h4>
            {item.dependencies.length > 0 && <p className="text-muted-fg">{t("assistant.plan.dependencies", { names: item.dependencies.map(key => plan.items.find(i => i.id === key)?.title ?? key.slice(0, 8)).join(", ") })}</p>}
            {item.criteria.map((criterion, i) => <p key={i}>{criterion} · <span className="text-muted-fg">{item.evidence[i] || t("plan.pending")}</span></p>)}
            {item.id !== plan.lead.id && item.note && <p>{item.note}</p>}
          </div>)}
          {!plan.verifying && plan.proof && <p>{t(plan.verified ? "plan.passed" : "plan.invalid")} · <code>{plan.proof.command} {plan.proof.stamp}</code></p>}
          <div>
            <h4 className="font-medium">{t("plan.history")}</h4>
            {timeline.map((entry, i) => <p key={entry.at + i} className="mt-1">
              <span className="text-muted-fg">{dateTime(entry.at)}</span> · {describe(entry)}
            </p>)}
          </div>
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}
