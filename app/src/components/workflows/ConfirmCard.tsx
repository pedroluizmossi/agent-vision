import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, RotateCcwIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import type { TFunction } from "i18next";
import type { WorkflowAsk, WorkflowDecision, WorkflowStepRun } from "@/api";
import { PRIMARY } from "@/components/bots/BotsArea";
import { Markdown } from "@/components/Content";
import { ReviewFormCard } from "@/components/ReviewFormCard";
import { StepOutput } from "@/components/workflows/StepOutput";
import { useAnswerWorkflow } from "@/lib/daemon/workflows";

/** O trabalho revisado diz o motivo no idioma da tela; o passo de confirmação, o texto que a pessoa escreveu nele. */
function askText(t: TFunction, ask: WorkflowAsk | null | undefined): string {
  const reason = ask?.reason;
  if (!reason) return ask?.message ?? "";
  if (reason.kind === "rejected") return reason.rounds > 0 ? t("workflows.ask.rejected", { count: reason.rounds }) : t("workflows.ask.rejectedOnce");
  return t(`workflows.ask.${reason.kind}`, { detail: "detail" in reason ? reason.detail : "" });
}

/**
 * A confirmação que a execução espera: a pergunta, a resposta a revisar e a decisão. Refazer só existe quando há um passo
 * revisado, e pede o que mudar: sem isso, o agent só repetiria o que já fez.
 */
export function ConfirmCard({ run, step, name, reviewed, reviewedName }: {
  run: string;
  step: WorkflowStepRun;
  name: string;
  reviewed?: WorkflowStepRun;
  reviewedName?: string;
}) {
  const { t } = useTranslation();
  const answer = useAnswerWorkflow(run);
  const [comment, setComment] = useState("");
  const text = comment.trim();
  const send = (decision: WorkflowDecision) =>
    answer.mutate({ step: step.step, decision, comment: decision === "approve" || !text ? undefined : text });
  return (
    <section aria-label={t("workflows.confirm.label", { name })} className="border-waiting/60 bg-waiting/5 flex flex-col gap-3 rounded-lg border p-4">
      <h3 className="text-waiting text-sm font-semibold">{name}</h3>
      <Markdown text={askText(t, step.ask)} className="text-sm" />
      {step.review?.form && <ReviewFormCard form={step.review.form} />}
      {reviewed?.output?.trim() && (
        <div className="flex flex-col gap-1.5">
          <h4 className="text-muted-fg text-xs font-medium">{t("workflows.confirm.reviewing", { name: reviewedName ?? reviewed.step })}</h4>
          <StepOutput step={reviewed} />
        </div>
      )}
      <Field>
        <FieldLabel>{t(reviewed ? "workflows.confirm.change" : "workflows.confirm.reason")}</FieldLabel>
        <Textarea rows={2} value={comment} onChange={(e) => setComment(e.currentTarget.value)} />
        <FieldDescription>{t(reviewed ? "workflows.confirm.changeHint" : "workflows.confirm.reasonHint")}</FieldDescription>
      </Field>
      {answer.isError && <p role="alert" className="text-failed text-sm">{answer.error.message}</p>}
      <div className="flex flex-wrap gap-2">
        <Button className={PRIMARY} disabled={answer.isPending} onClick={() => send("approve")}>
          <CheckIcon aria-hidden className="size-4" /> {t("workflows.confirm.approve")}
        </Button>
        {reviewed && (
          <Button disabled={answer.isPending || !text} onClick={() => send("redo")}>
            <RotateCcwIcon aria-hidden className="size-4" /> {t("workflows.confirm.redo")}
          </Button>
        )}
        <Button className="text-failed" disabled={answer.isPending} onClick={() => send("reject")}>
          <XIcon aria-hidden className="size-4" /> {t("workflows.confirm.reject")}
        </Button>
      </div>
    </section>
  );
}
