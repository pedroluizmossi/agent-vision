import { useTranslation } from "react-i18next";
import type { AssistantAction, PlannedWorkItem } from "@/api";
import { count, money } from "@/lib/format";

type Plan = {
  plan: PlannedWorkItem[];
  referenced: Pick<PlannedWorkItem, "id" | "title">[];
  new_plan: boolean;
  isolated: boolean;
  prompt: string;
  agent_label: string;
  autonomy: string;
  max_active: number;
  max_cost: number | null;
  preset_cost: number | null;
  supervision?: { retries: number; corrections: number; fallback: { name: string } | null; timeout: number | null };
};

/** A proposta vem do daemon. A prévia não recalcula vínculos nem permissões. */
export function AssistantPlanPreview({ action }: { action: AssistantAction }) {
  const { t } = useTranslation();
  const proposal = action.arguments as Plan | null;
  if (action.tool !== "task_delegate" || !proposal?.plan?.length) return null;
  const policy = proposal.supervision;
  const names = new Map([...proposal.referenced, ...proposal.plan].map((item) => [item.id, item.title]));
  const name = (id: string) => names.get(id) ?? id;
  const limit = (value: number | null) => value === null ? t("assistant.plan.unlimited") : money(value);
  return (
    <section className="ms-6 flex max-h-72 flex-col gap-2 overflow-y-auto break-words rounded-md border border-line bg-surface p-2 text-xs"
      aria-label={t("assistant.plan.title")} tabIndex={0}>
      <h4 className="font-medium">{t(proposal.new_plan ? "assistant.plan.create" : "assistant.plan.resume")}</h4>
      <p className="whitespace-pre-wrap">{proposal.prompt}</p>
      <p className="text-muted-fg">
        {proposal.agent_label} · {t(`task.autonomy.${proposal.autonomy}`)} · {t(proposal.isolated ? "assistant.plan.isolated" : "assistant.plan.direct")}
      </p>
      <p className="text-muted-fg">{t("assistant.plan.limits", {
        active: count(proposal.max_active), tree: limit(proposal.max_cost), task: limit(proposal.preset_cost),
      })}</p>
      {policy && (
        <p className="text-muted-fg">
          {t("assistant.plan.supervision", {
            retries: count(policy.retries), corrections: count(policy.corrections),
            timeout: policy.timeout ? t("settings.system.secondsPlain", { count: policy.timeout }) : t("assistant.plan.unlimited"),
            fallback: policy.fallback?.name ?? t("settings.system.mcpOff"),
          })}
        </p>
      )}
      <p className="text-muted-fg">{t("assistant.plan.costWarning")}</p>
      <ol className="flex flex-col gap-1.5">
        {proposal.plan.map((item) => (
          <li key={item.id} className="border-t border-line pt-1.5">
            <p className="font-medium">{t(`plannedWork.kind.${item.kind}`)} · {item.title}</p>
            {item.parent_id && <p className="text-muted-fg">{t("assistant.plan.parent", { name: name(item.parent_id) })}</p>}
            {item.description && <p className="whitespace-pre-wrap">{item.description}</p>}
            {item.criteria.length > 0 && <ul aria-label={t("plannedWork.criteria")} className="list-disc ps-4">
              {item.criteria.map((criterion, index) => <li key={index}>{criterion}</li>)}
            </ul>}
            {item.dependencies.length > 0 && <p className="text-primary">
              {t("assistant.plan.dependencies", { names: item.dependencies.map(name).join(", ") })}
            </p>}
            {item.review_required && <p>{t("assistant.plan.review")}</p>}
            {item.integration_required && <p>{t("assistant.plan.integration")}</p>}
          </li>
        ))}
      </ol>
    </section>
  );
}
