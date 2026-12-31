import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronRightIcon,
  CircleIcon,
  EyeIcon,
  GitBranchIcon,
  LayersIcon,
  NetworkIcon,
  PencilIcon,
  ShieldCheckIcon,
} from "lucide-react";
import type { AssistantAction, PlannedWorkItem, PlanProposalFields } from "@/api";
import { isOpenProposal, isPlanProposal, proposalItems } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { PlanItemAccept, PlanItemBefore, PlanItemEditor } from "./PlanItemEditor";
import { PlainButton } from "@/components/PlainButton";

type Plan = {
  plan: PlannedWorkItem[];
  referenced: Pick<PlannedWorkItem, "id" | "title">[];
  new_plan: boolean;
  /** Os campos originais de cada item que o usuário editou, pelo id. */
  edited?: Record<string, PlanProposalFields>;
  /** Como cada item estava antes da última revisão do assistente; nulo no item que ele acrescentou. */
  revised?: Record<string, PlanProposalFields | null>;
  /** Os títulos que saíram na revisão. */
  removed?: string[];
  isolated: boolean;
  prompt: string;
  agent_label: string;
  autonomy: string;
  max_active: number;
  supervision?: { retries: number; corrections: number; fallback: { name: string } | null; timeout: number | null };
};

/** Prévia visual da proposta do plano no chat, alinhada à identidade da Central de Orquestração. */
export function AssistantPlanPreview({ action }: { action: AssistantAction }) {
  const { t } = useTranslation();
  const [showPrompt, setShowPrompt] = useState(false);
  if (!isPlanProposal(action)) return null;
  const proposal = action.arguments as Plan;

  const policy = proposal.supervision;
  const names = new Map([...proposal.referenced, ...proposal.plan].map((item) => [item.id, item.title]));
  const name = (id: string) => names.get(id) ?? id;
  const lead = proposal.plan.find((item) => item.kind !== "task");
  const tasks = proposal.plan.filter((item) => item.kind === "task");
  // Num épico as features também aparecem: cada item da proposta é lido e editado aqui.
  const itemsToRender = lead && proposal.plan.length > 1 ? proposal.plan.filter((item) => item !== lead) : proposal.plan;
  // O plano que já existe se edita no backlog; aqui, só a proposta de um novo que ainda espera resposta.
  const editable = isOpenProposal(action);
  const { accepted } = proposalItems(action);
  const controls = (item: PlannedWorkItem) => editable && (
    <>
      <PlanItemEditor action={action} item={item}
        options={[...tasks, ...proposal.referenced].filter((option) => option.id !== item.id)} />
      <PlanItemAccept action={action} item={item} accepted={accepted.has(item.id)} />
    </>
  );
  const changeBadge = (item: PlannedWorkItem) => {
    const revised = proposal.revised?.[item.id];
    const label = proposal.edited?.[item.id] ? "assistant.plan.edited"
      : revised ? "assistant.plan.revised" : revised === null ? "assistant.plan.added" : null;
    return label && (
      <span className="bg-running/12 text-running border-running/30 inline-flex items-center gap-1 rounded-pill border px-1.5 py-0.5 text-[10px] font-medium">
        <PencilIcon aria-hidden className="size-3" />
        {t(label)}
      </span>
    );
  };
  const before = (item: PlannedWorkItem) => {
    const edited = proposal.edited?.[item.id];
    const original = edited ?? proposal.revised?.[item.id];
    return original && <PlanItemBefore action={action} item={item} original={original} edited={!!edited} name={name} />;
  };
  const longPrompt = proposal.prompt.trim().length > 180;

  return (
    <section
      aria-label={t("assistant.plan.title")}
      tabIndex={0}
      className="orch-canvas border-line flex max-h-[28rem] flex-col gap-3 overflow-y-auto rounded-xl border p-3.5 text-xs break-words"
    >
      {/* Cabeçalho hero alinhado à Central de Orquestração */}
      <div className="bg-surface border-line flex flex-col gap-2.5 rounded-xl border p-3">
        <div className="flex flex-wrap items-start justify-between gap-2">
          {/* A base em rem: sem largura para os dois, os botões descem em vez de espremer o título. */}
          <div className="flex min-w-0 flex-[1_1_12rem] items-start gap-2.5">
            <div className="bg-primary/12 text-primary border-primary/25 mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg border">
              <NetworkIcon aria-hidden className="size-4" />
            </div>
            <div className="min-w-0 flex-1 space-y-0.5">
              <p className="text-primary text-[11px] font-semibold tracking-wide uppercase">
                {t(proposal.new_plan ? "assistant.plan.create" : "assistant.plan.resume")}
              </p>
              {lead && <h4 className="text-fg text-sm leading-snug font-semibold">{lead.title}</h4>}
            </div>
          </div>
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            {lead && changeBadge(lead)}
            {tasks.length > 0 && (
              <span data-av-figure className="bg-muted text-fg border-line rounded-pill border px-2 py-0.5 text-[11px] font-semibold tabular-nums">
                {count(tasks.length)} {t("orch.view.list").toLowerCase()}
              </span>
            )}
            {lead && controls(lead)}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
          <span className="bg-muted/60 border-line text-fg rounded-md border px-2 py-0.5 font-medium">
            {proposal.agent_label}
          </span>
          <span className="bg-muted/60 border-line text-muted-fg rounded-md border px-2 py-0.5">
            {t(`task.autonomy.${proposal.autonomy}`)}
          </span>
          <span className="bg-muted/60 border-line text-muted-fg inline-flex items-center gap-1 rounded-md border px-2 py-0.5">
            <GitBranchIcon aria-hidden className="size-3" />
            {t(proposal.isolated ? "assistant.plan.isolated" : "assistant.plan.direct")}
          </span>
          <span className="bg-muted/60 border-line text-muted-fg inline-flex items-center gap-1 rounded-md border px-2 py-0.5">
            <LayersIcon aria-hidden className="size-3" />
            {t("assistant.plan.limits", { active: count(proposal.max_active) })}
          </span>
        </div>

        {/* Critérios do lead, quando houver */}
        {lead && lead.criteria.length > 0 && (
          <ul aria-label={t("plannedWork.criteria")} className="border-line space-y-1 border-t pt-2">
            {lead.criteria.map((criterion, index) => (
              <li key={index} className="text-muted-fg flex items-start gap-1.5 text-[11px]">
                <CircleIcon aria-hidden className="text-primary/60 mt-0.5 size-3 shrink-0" />
                <span>{criterion}</span>
              </li>
            ))}
          </ul>
        )}
        {lead && before(lead)}
      </div>

      {/* Entregas em cartões com barra de acento (mesma linguagem dos nós do Mapa Vivo) */}
      <ol className="relative space-y-2 ps-3.5 before:bg-line before:absolute before:inset-y-2 before:start-1 before:w-px">
        {itemsToRender.map((item, idx) => (
          <li
            key={item.id}
            className="bg-surface border-line relative flex flex-col gap-1.5 rounded-xl border p-3 ps-4"
          >
            <span
              aria-hidden
              className={cx(
                "absolute inset-y-2.5 start-0 w-[3px] rounded-e",
                item.review_required ? "bg-waiting" : "bg-primary/70",
              )}
            />
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-muted-fg inline-flex items-center gap-1.5 text-[11px] font-medium">
                <span className="bg-muted text-fg rounded-pill px-1.5 py-0.25 font-mono text-[10px] tabular-nums">
                  {count(idx + 1)}
                </span>
                <span>{t(`plannedWork.kind.${item.kind}`)}</span>
              </span>
              <div className="flex flex-wrap items-center gap-1.5">
                {changeBadge(item)}
                {item.review_required && (
                  <span className="bg-waiting/15 text-waiting border-waiting/30 inline-flex items-center gap-1 rounded-pill border px-1.5 py-0.5 text-[10px] font-medium">
                    <EyeIcon aria-hidden className="size-3" />
                    {t("assistant.plan.review")}
                  </span>
                )}
                {item.integration_required && (
                  <span className="bg-primary/12 text-primary border-primary/25 inline-flex items-center gap-1 rounded-pill border px-1.5 py-0.5 text-[10px] font-medium">
                    <ShieldCheckIcon aria-hidden className="size-3" />
                    {t("assistant.plan.integration")}
                  </span>
                )}
                {controls(item)}
              </div>
            </div>

            <p className="text-fg text-xs leading-snug font-semibold">{item.title}</p>

            {item.parent_id && item.parent_id !== lead?.id && (
              <p className="text-muted-fg text-[11px]">{t("assistant.plan.parent", { name: name(item.parent_id) })}</p>
            )}
            {item.description && (
              <p className="text-muted-fg text-[11px] leading-relaxed whitespace-pre-wrap">{item.description}</p>
            )}

            {item.criteria.length > 0 && (
              <ul aria-label={t("plannedWork.criteria")} className="space-y-1 pt-0.5">
                {item.criteria.map((criterion, index) => (
                  <li key={index} className="text-fg/90 flex items-start gap-1.5 text-[11px]">
                    <CircleIcon aria-hidden className="text-muted-fg/50 mt-0.5 size-3 shrink-0" />
                    <span>{criterion}</span>
                  </li>
                ))}
              </ul>
            )}

            {item.dependencies.length > 0 && (
              <p className="text-primary pt-0.5 text-[11px] font-medium">
                {t("assistant.plan.dependencies", { names: item.dependencies.map(name).join(", ") })}
              </p>
            )}
            {before(item)}
          </li>
        ))}
      </ol>

      {!!proposal.removed?.length && (
        <p className="text-muted-fg px-0.5 text-[11px]">{t("assistant.plan.removed", { names: proposal.removed.join(", ") })}</p>
      )}

      {/* Instruções do coordenador: recolhível quando grande para não esconder as entregas */}
      {proposal.prompt.trim() && (
        <div className="bg-surface/80 border-line rounded-lg border px-3 py-2 text-[11px]">
          {longPrompt ? (
            <>
              <PlainButton
                aria-expanded={showPrompt}
                onClick={() => setShowPrompt((v) => !v)}
                className="text-muted-fg hover:text-fg flex w-full cursor-pointer items-center gap-1.5 text-start font-medium"
              >
                <ChevronRightIcon aria-hidden className={cx("size-3.5 shrink-0 transition-transform", showPrompt && "rotate-90")} />
                <span className="truncate">{t("orch.lead")}</span>
              </PlainButton>
              <p className={cx("text-muted-fg mt-1 leading-relaxed whitespace-pre-wrap", !showPrompt && "line-clamp-2")}>
                {proposal.prompt}
              </p>
            </>
          ) : (
            <p className="text-muted-fg leading-relaxed whitespace-pre-wrap">{proposal.prompt}</p>
          )}
        </div>
      )}

      {/* Supervisão e aviso de custo */}
      <div className="text-muted-fg flex flex-col gap-1 px-0.5 text-[11px]">
        {policy && (
          <p>
            {t("assistant.plan.supervision", {
              retries: count(policy.retries),
              corrections: count(policy.corrections),
              timeout: policy.timeout ? t("timeout.seconds", { count: policy.timeout }) : t("assistant.plan.unlimited"),
              fallback: policy.fallback?.name ?? t("settings.system.mcpOff"),
            })}
          </p>
        )}
        <p className="text-muted-fg/80">{t("assistant.plan.costWarning")}</p>
      </div>
    </section>
  );
}
