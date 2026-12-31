// As mudanças que o assistente pediu, acima do campo da conversa dele (ADR 0039): o que espera o clique do
// usuário, com aprovar e recusar, o nível desta conversa e o registro do que já foi feito. Quem decide o que
// pede clique e quem executa é o daemon; aqui só se mostra a lista e se manda a resposta. A orquestração direta (ADR 0076)
// usa o mesmo cartão para o plano dela, sem nível, e acompanha ali a execução, que é ela mesma. A execução de um bot também
// (ADR 0109), quando pediu algo.
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { Link } from "@tanstack/react-router";
import { NetworkIcon, ChevronRightIcon } from "lucide-react";
import type { AssistantAction, AssistantLevel, Task } from "@/api";
import { proposalPhase, conversationLevel, isAssistantConversation, isBotRun, isDirectOrchestration, isPlanProposal, orchestrates, planLeads, useAssistantActions, useAssistantSettings, useDecideAssistantAction, useSetConversationLevel } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { useMinimizedActions } from "@/lib/minimized-actions";
import { PlanPanel } from "./PlanPanel";
import { AssistantRequestCard } from "./AssistantRequestCard";

const STATE_TONE: Record<AssistantAction["state"], string> = {
  pending: "text-primary",
  done: "text-completed",
  failed: "text-failed",
  denied: "text-muted-fg",
  expired: "text-muted-fg",
};
const DEFAULT = "default";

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
  const [minimized, setMinimized] = useMinimizedActions(task.id, pending);
  const waiting = t("assistant.actions.pending", { count: pending.length, formatted: count(pending.length) });
  // Minimizado, a faixa diz o que espera, mas não aprova: ninguém decide sem ver.
  const first = pending[0] && (planTitle(pending[0]) ?? pending[0].summary);
  // Sem altura para tudo, são os pedidos e o plano que rolam: o campo da conversa continua à vista.
  const scrolls = !minimized && pending.length + leads.length > 0;
  // O bot quase sempre acaba sem pedir nada: aí não há o que mostrar.
  if (bot && actions.length === 0) return null;
  return (
    <Collapsible open={!minimized} onOpenChange={(open) => setMinimized(!open)} render={<section aria-label={title} />}
      className={cx("flex flex-col gap-1.5", minimized && "border-primary/45 rounded-lg border px-3 py-1.5",
        scrolls && "-mx-1 min-h-28 shrink! overflow-y-auto overscroll-y-contain px-1 *:shrink-0")}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        {orchestrates(task, actions) && <Link to="/orchestration" search={s => s} className="inline-flex items-center gap-1.5 text-sm font-semibold text-primary hover:underline">
          <NetworkIcon aria-hidden className="size-4" />{t("orch.title")}
        </Link>}
        <h3 className={cx("text-muted-fg text-xs font-medium", pending.length > 0 && "min-w-64 flex-1")}>
          {pending.length === 0 ? title : (
            <CollapsibleTrigger className="group hover:text-fg flex h-auto min-h-6 w-full min-w-0 items-center gap-1.5 rounded-md border-0 bg-transparent px-1.5 py-0 text-start text-xs">
              <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
              <span className="text-primary shrink-0">{waiting}</span>
              {minimized && <span className="text-fg min-w-0 truncate" title={first}>· {first}</span>}
              <span className="ms-auto shrink-0 ps-2 font-normal underline-offset-2 group-hover:underline">{t(minimized ? "assistant.actions.expand" : "assistant.actions.minimize")}</span>
            </CollapsibleTrigger>
          )}
        </h3>
        {/* O nível é da conversa do assistente; na que só o chamou, ele se muda lá. */}
        {isAssistantConversation(task) && <ConversationLevel task={task} />}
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
          {settled.length > 0 && (
            <Collapsible>
              <CollapsibleTrigger className="group text-muted-fg hover:text-fg flex items-center gap-1 text-xs">
                <ChevronRightIcon aria-hidden className="size-3 shrink-0 group-data-open:rotate-90" />
                {t("assistant.actions.history", { count: settled.length, formatted: count(settled.length) })}
              </CollapsibleTrigger>
              <CollapsiblePanel>
                <ul aria-label={t("assistant.actions.historyList")} className="flex flex-col gap-1 pt-1.5 text-xs">
                  {settled.map((action) => (
                    <li key={action.id} className="flex min-w-0 items-baseline gap-2" title={action.result ?? undefined}>
                      <span className={cx("shrink-0 font-medium", STATE_TONE[action.state])}>
                        {t(action.state === "done" && action.decided_by === "level" ? "assistant.state.auto" : `assistant.state.${action.state}`)}
                      </span>
                      <span className="min-w-0 truncate">{action.summary}</span>
                    </li>
                  ))}
                </ul>
              </CollapsiblePanel>
            </Collapsible>
          )}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

/** O nome do plano proposto, sem a frase do pedido em volta. */
function planTitle(action: AssistantAction): string | undefined {
  if (!isPlanProposal(action)) return undefined;
  const { plan } = action.arguments as { plan: { title: string; kind: string }[] };
  return (plan.find((item) => item.kind !== "task") ?? plan[0])?.title;
}

/** O nível só desta conversa: o padrão do daemon, perguntar ou total. */
function ConversationLevel({ task }: { task: Task }) {
  const { t } = useTranslation();
  const fallback = useAssistantSettings().data?.level;
  const own = conversationLevel(task);
  const save = useSetConversationLevel(task.id);
  const items = [
    { value: DEFAULT, label: fallback ? t("assistant.level.default", { level: t(`assistant.level.${fallback}`) }) : t("assistant.level.defaultUnknown") },
    { value: "full", label: t("assistant.level.full") },
    { value: "ask", label: t("assistant.level.ask") },
  ];
  return (
    <Select
      value={own ?? DEFAULT}
      items={items}
      onValueChange={(value) => {
        if (typeof value !== "string") return;
        save.mutate(value === DEFAULT ? null : (value as AssistantLevel), {
          onError: (e) => void toast.error(t("assistant.level.error"), { description: e.message }),
        });
      }}
    >
      <SelectTrigger aria-label={t("assistant.level.label")} title={t("assistant.level.label")} disabled={save.isPending}
        className="text-muted-fg h-6 w-auto min-w-0 gap-1 border-transparent bg-transparent px-1.5 text-xs shadow-none hover:bg-muted">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}
