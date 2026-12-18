import { queryOptions } from "@tanstack/react-query";
import { api, type PlanState } from "@/api";

export const planQuery = (id: string) => queryOptions({
  queryKey: ["planned-work", "plan", id],
  queryFn: ({ signal }) => api.planState(id, signal),
  retry: false,
  staleTime: 2_000,
  refetchInterval: q => ["done", "cancelled"].includes(q.state.data?.next ?? "") ? false : 10_000,
});

export function planSummary(plan: PlanState) {
  const tasks = plan.items.filter(item => item.kind === "task");
  const accepted = tasks.filter(item => item.status === "accepted").length;
  const running = plan.tasks.filter(row => row.status === "running");
  const closed = ["done", "cancelled"].includes(plan.next);
  const attention = ["blocked", "decision", "authorize", "isolation", "repair", "budget", "accept"].includes(plan.next);
  const decisions = plan.decisions?.length ? plan.decisions : [plan.next];
  const recovered = new Set(plan.steps?.filter(step =>
    (step.action === "retry" || step.action === "fallback") && tasks.some(item =>
      item.id === step.item && item.execution_id === step.agent && ["in_review", "accepted"].includes(item.status)))
    .map(step => step.item));
  return { tasks, running, accepted, closed, attention, decisions, recovered };
}

export function planTimeline(plan: PlanState) {
  return [
    ...plan.history.map(({ at, detail }) => ({ at, detail, step: null })),
    ...(plan.steps ?? []).map(step => ({ at: step.at, step, detail: null })),
  ].sort((a, b) => Date.parse(b.at) - Date.parse(a.at)).slice(0, 50);
}
