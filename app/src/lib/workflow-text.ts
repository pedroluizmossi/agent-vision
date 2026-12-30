// O que o motor de workflows manda como dado, dito no idioma da tela. Sem o dado (o erro de quem escreveu o workflow, uma execução
// antiga), vale o texto do daemon.
import type { TFunction } from "i18next";
import type { WorkflowAsk, WorkflowCause, WorkflowNotice } from "@/api";

type Reason = NonNullable<WorkflowAsk["reason"]>;

/** Por que um trabalho revisado espera a pessoa. */
export function reasonText(t: TFunction, reason: Reason): string {
  if (reason.kind === "rejected") return reason.rounds > 0 ? t("workflows.ask.rejected", { count: reason.rounds }) : t("workflows.ask.rejectedOnce");
  return t(`workflows.ask.${reason.kind}`, { detail: "detail" in reason ? reason.detail : "" });
}

export const askText = (t: TFunction, ask: WorkflowAsk | null | undefined): string => (ask?.reason ? reasonText(t, ask.reason) : ask?.message ?? "");

/** Por que um passo ou uma execução acabou assim. `nameOf` troca o id do passo pelo nome dele. */
export function causeText(t: TFunction, cause: WorkflowCause, nameOf: (step: string) => string = (step) => step): string {
  const said = (comment: string | null) => (comment ? t("workflows.cause.comment", { comment }) : "");
  switch (cause.kind) {
    case "task_failed": return t("workflows.cause.task_failed", { detail: cause.detail || t("workflows.cause.noDetail") });
    case "review": return reasonText(t, cause.reason) + cause.found;
    case "rejected": return t("workflows.cause.rejected") + said(cause.comment);
    case "step_rejected": return t("workflows.cause.step_rejected", { step: nameOf(cause.step) }) + said(cause.comment);
    case "with_failures": return t("workflows.cause.with_failures", { names: cause.names.map(nameOf).join(", ") });
    case "waited": return t("workflows.cause.waited", { name: cause.name });
    // O detalhe é o texto do daemon do que falhou dentro: a linha dele já o diz no idioma da tela.
    case "item_failed": return t("workflows.cause.item_failed", { name: cause.name });
    case "step_failed": case "step_cancelled": case "dependency": return t(`workflows.cause.${cause.kind}`, { step: nameOf(cause.step) });
    default: return t(`workflows.cause.${cause.kind}`);
  }
}

/** O corpo da notificação de uma execução. */
export function noticeText(t: TFunction, notice: WorkflowNotice): string {
  if (notice.ask) return [notice.about, reasonText(t, notice.ask)].filter(Boolean).join(": ");
  return notice.cause ? causeText(t, notice.cause) : notice.detail;
}
