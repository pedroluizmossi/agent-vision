// O que o assistente pediu e espera o clique do usuário, acima do campo da conversa dele (ADR 0039), com aprovar e recusar, e o
// andamento dos planos. Sem nada disso a área some: o nível e o registro do que já foi feito ficam na linha embaixo do campo
// (`AssistantLine`). Quem decide o que pede clique e quem executa é o daemon; aqui só se mostra a lista e se manda a resposta. A
// orquestração direta (ADR 0076) usa o mesmo cartão para o plano dela e acompanha ali a execução, que é ela mesma. A execução de um
// bot também (ADR 0109), quando pediu algo. Nessas e na conversa que só chamou o assistente, o registro fica aqui.
import { useQueries, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Link } from "@tanstack/react-router";
import { NetworkIcon, ChevronRightIcon } from "lucide-react";
import type { AssistantAction, Task } from "@/api";
import { proposalPhase, isAssistantConversation, isBotRun, isDirectOrchestration, isPlanProposal, orchestrates, planLeads, useAssistantActions, useDecideAssistantAction } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { useMinimizedActions } from "@/lib/minimized-actions";
import { planDecisions, planQuery, planSummary } from "@/lib/orchestration";
import { PlanPanel } from "./PlanPanel";
import { AssistantRequestCard } from "./AssistantRequestCard";
import { SettledActions } from "./AssistantLine";

export function AssistantActions({ task, prepare }: { task: Task; /** Põe um pedido no campo da conversa, para o usuário completar e enviar. */ prepare: (draft?: string) => void }) {
  const { t } = useTranslation();
  const query = useAssistantActions(task.id, true);
  const actions = query.data ?? [];
  const phase = query.isSuccess && proposalPhase(task, actions);
  const decide = useDecideAssistantAction(task.id);
  const pending = actions.filter((action) => action.state === "pending");
  const settled = actions.filter((action) => action.state !== "pending").reverse();
  const leads = planLeads(settled);
  const direct = isDirectOrchestration(task);
  const bot = isBotRun(task);
  const title = t(direct ? "orch.yourPlan" : bot ? "bots.requests.title" : "assistant.actions.title");
  const [minimized, setMinimized] = useMinimizedActions(task.id, pending, leads);
  const collapsible = pending.length + leads.length > 0;
  const waiting = t("assistant.actions.pending", { count: pending.length, formatted: count(pending.length) });
  // Minimizado, a faixa diz o que espera, mas não aprova: ninguém decide sem ver.
  const first = pending[0] && (planTitle(pending[0]) ?? pending[0].summary);
  // Sem altura para tudo, são os pedidos e o plano que rolam: o campo da conversa continua à vista.
  const scrolls = !minimized && pending.length + leads.length > 0;
  const plans = orchestrates(task, actions);
  // Na conversa do assistente o registro fica na linha embaixo do campo.
  const history = settled.length > 0 && !isAssistantConversation(task);
  if (!pending.length && !leads.length && !phase && !plans && !history) return null;
  return (
    <Collapsible open={!minimized} onOpenChange={(open) => setMinimized(!open)} render={<section aria-label={title} />}
      className={cx("flex flex-col gap-1.5", minimized && (pending.length ? "border-primary/45" : "border-line"), minimized && "rounded-lg border px-3 py-1.5",
        scrolls && "-mx-1 min-h-28 shrink! overflow-y-auto overscroll-y-contain px-1 *:shrink-0")}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        {plans && <Link to="/orchestration" search={s => s} className="inline-flex items-center gap-1.5 text-sm font-semibold text-primary hover:underline">
          <NetworkIcon aria-hidden className="size-4" />{t("orch.title")}
        </Link>}
        <h3 className={cx("text-muted-fg text-xs font-medium", collapsible && "min-w-64 flex-1")}>
          {!collapsible ? title : (
            <CollapsibleTrigger className="group hover:text-fg flex h-auto min-h-6 w-full min-w-0 items-center gap-1.5 rounded-md border-0 bg-transparent px-1.5 py-0 text-start text-xs">
              <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
              <span className={cx("shrink-0", pending.length > 0 && "text-primary")}>{pending.length > 0 ? waiting : title}</span>
              {minimized && first && <span className="text-fg min-w-0 truncate" title={first}>· {first}</span>}
              {minimized && !first && <PlanLine id={leads[0]!} />}
              {minimized && <PlanNeeds ids={leads} />}
              <span className="ms-auto shrink-0 ps-2 font-normal underline-offset-2 group-hover:underline">{t(!minimized ? "assistant.actions.minimize" : pending.length > 0 ? "assistant.actions.expand" : "plan.expand")}</span>
            </CollapsibleTrigger>
          )}
        </h3>
      </div>
      {/* Montado mesmo minimizado: o que estava sendo editado na proposta continua lá. */}
      <CollapsiblePanel keepMounted>
        <div className="flex flex-col gap-1.5">
          {phase && phase !== "pending" && !leads.length && <div className="flex flex-wrap items-center gap-2 rounded-md border border-line bg-surface p-2">
            <div role="status" className="min-w-44 flex-1 text-xs">
              <strong className={phase === "missing" ? "text-blocked" : "text-running"}>{t(`orch.phase.${phase}`)}</strong>
              <p className="text-muted-fg">{t(phase === "missing" ? "orch.missingHint" : "orch.preparingHint")}</p>
            </div>
            {phase === "missing" && <Button type="button" onClick={() => prepare(direct ? t("orch.recoverDirect") : undefined)}>{t("orch.prepare")}</Button>}
          </div>}
          {leads.map((id) => <PlanPanel key={id} id={id} own={direct} changes={!direct} />)}
          {pending.length > 0 && (
            <ul aria-label={t("assistant.actions.pendingList")} className="flex flex-col gap-2">
              {pending.map((action) => (
                <AssistantRequestCard key={action.id} action={action} task={task} busy={decide.isPending} prepare={prepare}
                  onAnswer={(approve) => decide.mutate({ action, approve })} />
              ))}
            </ul>
          )}
          {history && (
            <Collapsible>
              <CollapsibleTrigger className="group text-muted-fg hover:text-fg flex items-center gap-1 text-xs">
                <ChevronRightIcon aria-hidden className="size-3 shrink-0 group-data-open:rotate-90" />
                {t("assistant.actions.history", { count: settled.length, formatted: count(settled.length) })}
              </CollapsibleTrigger>
              <CollapsiblePanel>
                <SettledActions actions={settled} className="pt-1.5" />
              </CollapsiblePanel>
            </Collapsible>
          )}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

/** O plano em execução numa linha: o nome e o andamento. */
function PlanLine({ id }: { id: string }) {
  const { t } = useTranslation();
  const plan = useQuery(planQuery(id)).data;
  if (!plan) return null;
  const { tasks, accepted } = planSummary(plan);
  return (
    <>
      <span className="text-fg min-w-0 truncate" title={plan.lead.title}>· {plan.lead.title}</span>
      {tasks.length > 0 && <span className="shrink-0 tabular-nums">· {t("orch.accepted", { done: count(accepted), total: count(tasks.length) })}</span>}
    </>
  );
}

/** Quantas decisões os planos da conversa esperam, somadas: elas não podem sumir com o cartão minimizado, nem atrás de um pedido. */
function PlanNeeds({ ids }: { ids: string[] }) {
  const { t } = useTranslation();
  const plans = useQueries({ queries: ids.map(planQuery) });
  const needs = plans.reduce((sum, { data }) => sum + (data ? planDecisions(data).length : 0), 0);
  return needs > 0 && <span className="text-primary shrink-0">· {t("orch.needs.title")} {count(needs)}</span>;
}

/** O nome do plano proposto, sem a frase do pedido em volta. */
function planTitle(action: AssistantAction): string | undefined {
  if (!isPlanProposal(action)) return undefined;
  const { plan } = action.arguments as { plan: { title: string; kind: string }[] };
  return (plan.find((item) => item.kind !== "task") ?? plan[0])?.title;
}
