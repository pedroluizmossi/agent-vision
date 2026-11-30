import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { TriangleAlertIcon } from "lucide-react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { AGENT_LABEL } from "@/api";
import { parseCriteria } from "@/lib/delegate-form";
import { timeoutLabel } from "@/lib/timeout";
import type { DelegateForm } from "./use-delegate-form";

/** As opções do pedido. Fechadas não montam nada: os valores moram no formulário e o resumo os mostra. */
export function OptionsSection({ form, children }: { form: DelegateForm; children: ReactNode }) {
  const { t } = useTranslation();
  const { fields, selected, optionsOpen } = form;
  const reviewer = form.isolated && form.presets.find((p) => p.id === fields.reviewWith);
  const criteria = parseCriteria(fields.criteria).length;
  const summary = [
    fields.role.trim(),
    selected?.label ?? AGENT_LABEL[fields.agent],
    fields.account,
    fields.model,
    fields.effort,
    fields.autonomy !== "full" && t(`delegate.autonomy.${fields.autonomy}`),
    t(form.isolated ? "delegate.summary.worktree" : "delegate.summary.folder"),
    reviewer && t("delegate.summary.reviewer", { name: reviewer.name }),
    form.comparing && t("delegate.summary.compare", { agents: fields.alsoTo.filter((a) => a !== fields.agent).map((a) => AGENT_LABEL[a]).join(", ") }),
    fields.schedule && t("delegate.summary.schedule"),
    form.waitable.some((task) => task.id === fields.after) && t("delegate.summary.after"),
    fields.source && `${t("delegate.summary.source")} ${fields.source.id}`,
    criteria > 0 && t("delegate.summary.criteria", { count: criteria }),
    (form.tools.connections || form.tools.skills) && t("delegate.summary.tools"),
    fields.autoRetry > 0 && t("delegate.summary.retry", { count: fields.autoRetry }),
    fields.timeout > 0 && timeoutLabel(fields.timeout, t),
  ].filter(Boolean).join(" · ");
  const warnings = optionsOpen ? [] : [
    fields.autonomy === "full" && t("delegate.summary.full"),
    fields.agent === "omp" && fields.autonomy === "edit" && t("delegate.ompEditHint"),
    form.scheduleInvalid && t("delegate.scheduleInvalid"),
    selected?.available === false && t("delegate.summary.missing", { agent: selected.label }),
  ].filter((text) => typeof text === "string");
  return (
    <Collapsible open={optionsOpen} onOpenChange={form.setOptionsOpen} className="border-line flex shrink-0 flex-col border-t pt-3">
      <CollapsibleTrigger aria-label={t("delegate.options")} aria-describedby="delegate-options-summary"
        className="h-auto w-full justify-between gap-3 border-0 bg-transparent px-0 py-1 text-start shadow-none">
        <span className="flex min-w-0 flex-col">
          <span className="text-sm font-medium">{t("delegate.options")}</span>
          <span id="delegate-options-summary" className="text-muted-fg truncate text-xs font-normal" title={summary}>{summary}</span>
        </span>
      </CollapsibleTrigger>
      {warnings.map((text) => (
        <p key={text} role="status" className="text-cancelled mt-1 flex items-center gap-1.5 text-xs">
          <TriangleAlertIcon aria-hidden className="size-3.5 shrink-0" /> {text}
        </p>
      ))}
      <CollapsiblePanel>{children}</CollapsiblePanel>
    </Collapsible>
  );
}
