import { useState } from "react";
import { useQueries } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { NetworkIcon, PlusIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useScope } from "@/lib/workspaces";
import { assistantActionsKey, proposalPhase, requestsPlan } from "@/lib/assistant";
import { api } from "@/api";
import { useChats, useProjects } from "@/lib/daemon";
import { useWorkOverview } from "@/lib/planned-work";
import { planQuery, planSummary } from "@/lib/orchestration";
import { count } from "@/lib/format";
import { PlanPanel } from "./PlanPanel";
import { WorkLink } from "./WorkTrail";

const filters = ["open", "attention", "closed"] as const;

export function Orchestration() {
  const { t } = useTranslation();
  const [filter, setFilter] = useState<typeof filters[number]>("open");
  const scope = useScope();
  const projects = useProjects().data ?? [];
  const overview = useWorkOverview();
  const chats = (useChats(true, scope.param).data ?? []).filter(requestsPlan);
  const actions = useQueries({ queries: chats.map(chat => ({
    queryKey: assistantActionsKey(chat.id), queryFn: () => api.assistantActions(chat.id), staleTime: 5_000,
  })) });
  const proposals = chats.flatMap((chat, i) => {
    const result = actions[i].data;
    const phase = result && proposalPhase(chat, result);
    return phase ? [{ chat, phase }] : [];
  });
  const drafts = proposals.filter(({ phase }) => filter === "open" || (filter === "attention" && phase !== "preparing"));
  const leads = (overview.data?.items ?? []).filter(i => i.kind !== "task" && i.execution_id && scope.includes(i.project_id));
  const queried = leads.filter(i => filter === "closed" || i.status !== "accepted");
  const states = useQueries({ queries: queried.map(i => planQuery(i.execution_id!)) });
  const rows = queried.map((item, i) => {
    const plan = states[i].data;
    const summary = plan && planSummary(plan);
    return { item, summary, closed: summary?.closed ?? item.status === "accepted" };
  });
  const attention = rows.filter(r => r.summary?.attention).length + proposals.filter(p => p.phase !== "preparing").length;
  const active = rows.reduce((sum, r) => sum + (r.summary?.running.length ?? 0), 0);
  const shown = rows.filter(r => filter === "attention" ? r.summary?.attention : r.closed === (filter === "closed"))
    .sort((a, b) => Number(!!b.summary?.attention) - Number(!!a.summary?.attention));
  const loading = overview.isPending || states.some(q => q.isPending);
  return (
    <section aria-label={t("orch.title")} className="min-h-0 min-w-0 flex-1 overflow-auto">
      <div className="mx-auto flex max-w-5xl flex-col gap-4 p-4 md:p-6">
        <header className="flex flex-wrap items-center gap-3">
          <NetworkIcon aria-hidden className="size-7 text-primary" />
          <div className="min-w-44 flex-1">
            <h1 className="text-xl font-semibold tracking-tight">{t("orch.title")}</h1>
            <p className="text-muted-fg">{t("orch.summary", { plans: count(rows.filter(r => !r.closed).length), agents: count(active), decisions: count(attention) })}</p>
          </div>
          <Button render={<Link to="/chat" search={s => ({ ...s, coordinate: true })} />} className="bg-primary text-primary-fg no-underline">
            <PlusIcon aria-hidden />{t("orch.new")}
          </Button>
        </header>
        <div className="flex flex-wrap gap-1 border-b border-line pb-2">
          {filters.map(f => <Button key={f} aria-pressed={filter === f} onClick={() => setFilter(f)}
            className="border-transparent bg-transparent shadow-none aria-pressed:bg-muted">{t(`orch.filter.${f}`)}</Button>)}
        </div>
        {overview.isError && <Button onClick={() => void overview.refetch()}>{t("orch.retry")}</Button>}
        {drafts.length > 0 && <section className="space-y-2" aria-label={t("orch.requests")}>
          <h2 className="font-semibold">{t("orch.requests")}</h2>
          {drafts.map(({ chat, phase }) => (
            <Link key={chat.id} to="/chat/$taskId" params={{ taskId: chat.id }} search={s => s}
              className="flex flex-wrap items-center gap-2 rounded-lg border border-line bg-surface p-3 no-underline hover:border-primary">
              <div className="min-w-40 flex-1">
                <strong className="line-clamp-2 break-words text-fg">{chat.title || chat.prompt.split("\n")[0]}</strong>
                <p className={phase === "preparing" ? "text-running" : "text-blocked"}>{t(`orch.phase.${phase}`)}</p>
              </div>
              <span className="text-primary underline">{t("orch.continue")}</span>
            </Link>
          ))}
        </section>}
        {!shown.length && !drafts.length && !overview.isError && <div className="mx-auto max-w-md py-8 text-center">
          <h2 className="font-medium">{t(loading ? "orch.loading" : `orch.empty.${filter}`)}</h2>
          {!loading && filter === "open" && <p className="mt-2 text-muted-fg">{t("orch.hint")}</p>}
        </div>}
        {shown.map(({ item }) => (
          <article key={item.execution_id} className="space-y-1.5">
            <div className="flex items-center justify-between gap-2 text-xs text-muted-fg">
              <span className="truncate">{projects.find(p => p.id === item.project_id)?.name ?? item.title}</span>
              <WorkLink item={item} className="shrink-0 text-primary hover:underline">{t("orch.board")}</WorkLink>
            </div>
            <PlanPanel id={item.execution_id!} central />
          </article>
        ))}
      </div>
    </section>
  );
}
