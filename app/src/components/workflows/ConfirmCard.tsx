import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, RotateCcwIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import type { WorkflowDecision, WorkflowStepRun } from "@/api";
import { PRIMARY } from "@/components/bots/BotsArea";
import { Markdown } from "@/components/Content";
import { ReviewFormCard } from "@/components/ReviewFormCard";
import { PlainButton } from "@/components/PlainButton";
import { StepListCards } from "@/components/workflows/StepListCards";
import { StepOutput } from "@/components/workflows/StepOutput";
import { useAnswerWorkflow } from "@/lib/daemon/workflows";
import type { WorkflowDoc } from "@/lib/workflow-doc";
import { stepList, withItems } from "@/lib/workflow-list";
import { askText } from "@/lib/workflow-text";

/**
 * A confirmação que a execução espera: a pergunta, a resposta a revisar e a decisão. Refazer só existe quando há um passo
 * revisado, e pede o que mudar: sem isso, o agent só repetiria o que já fez.
 */
export function ConfirmCard({ run, step, name, reviewed, reviewedName, doc }: {
  run: string;
  step: WorkflowStepRun;
  name: string;
  reviewed?: WorkflowStepRun;
  reviewedName?: string;
  /** O workflow da execução: diz se a resposta revisada é uma divisão, e como lê-la. */
  doc: WorkflowDoc;
}) {
  const { t } = useTranslation();
  const answer = useAnswerWorkflow(run);
  const [comment, setComment] = useState("");
  // A divisão como a pessoa a deixou; `null`: igual à do agent.
  const [edited, setEdited] = useState<unknown>(null);
  const original = reviewed && reviewed.step !== step.step ? reviewed.output_json : null;
  const list = stepList(doc, reviewed?.step, edited ?? original);
  const text = comment.trim();
  const send = (decision: WorkflowDecision) =>
    answer.mutate({ step: step.step, decision, comment: decision === "approve" || !text ? undefined : text, edited: decision === "approve" && edited != null ? edited : undefined });
  return (
    <section aria-label={t("workflows.confirm.label", { name })} className="border-waiting/60 bg-waiting/5 flex flex-col gap-3 rounded-lg border p-4">
      <h3 className="text-waiting text-sm font-semibold">{name}</h3>
      <Markdown text={askText(t, step.ask)} className="text-sm" />
      {step.review?.form && <ReviewFormCard form={step.review.form} />}
      {reviewed?.output?.trim() && (
        <div className="flex flex-col gap-1.5">
          <h4 className="text-muted-fg text-xs font-medium">{t("workflows.confirm.reviewing", { name: reviewedName ?? reviewed.step })}</h4>
          {list
            ? <StepListCards list={list} onChange={(items) => setEdited(withItems(edited ?? original, list.path, items))} />
            : <StepOutput step={reviewed} />}
          {edited != null && (
            <p className="text-muted-fg flex flex-wrap items-center gap-x-3 text-xs">
              {t("workflows.parts.changed")}
              <PlainButton className="text-primary underline-offset-2 hover:underline" onClick={() => setEdited(null)}>{t("workflows.parts.undo")}</PlainButton>
            </p>
          )}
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
          <CheckIcon aria-hidden className="size-4" /> {t(edited != null ? "workflows.parts.approve" : "workflows.confirm.approve")}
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
