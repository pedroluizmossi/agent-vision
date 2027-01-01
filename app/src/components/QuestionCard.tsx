// As perguntas que o agent faz pelo `AskUserQuestion` (ADR 0030), com as opções e um campo para outra resposta.
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, MessageCircleQuestionIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { ApiError, type PermissionAnswer } from "@/api";
import { cx } from "@/lib/cx";
import { taskDraftScope, useDraftState } from "@/lib/drafts";
import { useAnswerPermission, useLiveLimits } from "@/lib/daemon";
import { timeOfDay } from "@/lib/format";
import { answerOf, type Question } from "@/lib/questions";
import type { PermissionEntry } from "@/lib/transcript";

/** Até onde a resposta escrita vai; o daemon recusa mais que isso. */
const ANSWER_MAX = 2000;

const OPTION = "border-line flex items-start gap-2 rounded-md border p-2 text-sm has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary";

type Draft = { picked: string[]; other: string };
const NO_ANSWERS: Record<string, Draft> = {};

/**
 * O cartão de perguntas aberto: cada pergunta com as opções (uma ou várias) e "Outra resposta". Enviar só com todas
 * respondidas; Pular avisa o agent que você preferiu não responder. A decisão de verdade chega pelo barramento.
 */
export function QuestionCard({ entry, questions, taskId, docked = false }: {
  entry: PermissionEntry;
  questions: Question[];
  taskId: string;
  /** No lugar do campo da conversa: o foco que estava nele vem para o cartão, e Esc pula. */
  docked?: boolean;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  const answer = useAnswerPermission();
  const { permissionTimeoutSecs } = useLiveLimits();
  // No rascunho da tarefa: ir a outra conversa desmonta o cartão, e o pedido continua aberto na volta.
  const [drafts, setDrafts] = useDraftState(taskDraftScope(taskId), `question:${entry.requestId}`, NO_ANSWERS);
  const [state, setState] = useState<"open" | "sent" | "taken">("open");
  const [error, setError] = useState<string | null>(null);
  const busy = useRef(false);
  const card = useRef<HTMLElement>(null);
  // O campo que sumiu deixa o foco no body, onde Esc não chega ao cartão. Quem digita em outro lugar fica com o foco.
  useEffect(() => {
    if (docked && (!document.activeElement || document.activeElement === document.body)) card.current?.focus({ preventScroll: true });
  }, [docked]);
  const deadline = permissionTimeoutSecs ? new Date(Date.parse(entry.ts) + permissionTimeoutSecs * 1000) : null;
  const closed = state !== "open" || answer.isPending;
  const draftOf = (q: Question): Draft => drafts[q.question] ?? { picked: [], other: "" };
  const answers = Object.fromEntries(questions.map((q) => [q.question, answerOf(q, draftOf(q).picked, draftOf(q).other)]));
  const complete = questions.every((q) => answers[q.question]);
  const change = (q: Question, next: Partial<Draft>) => setDrafts((all) => ({ ...all, [q.question]: { ...draftOf(q), ...next } }));

  const send = (body: PermissionAnswer) => {
    if (busy.current) return;
    busy.current = true;
    setError(null);
    return answer
      .mutateAsync({ id: taskId, requestId: entry.requestId, answer: body })
      .then(() => setState("sent"))
      .catch((e: unknown) => {
        busy.current = false;
        if (e instanceof ApiError && e.code === "permission_not_open") setState((s) => (s === "sent" ? s : "taken"));
        else setError(e instanceof Error ? e.message : String(e));
      });
  };

  return (
    <section
      ref={card}
      tabIndex={docked ? -1 : undefined}
      aria-labelledby={titleId}
      data-permission={entry.requestId}
      className="border-waiting/60 bg-waiting/5 flex flex-col gap-4 rounded-lg border p-4 outline-none"
      onKeyDown={docked ? (e) => {
        if (e.key !== "Escape" || e.defaultPrevented || closed || e.target instanceof HTMLInputElement) return;
        e.preventDefault();
        void send({ decision: "deny" });
      } : undefined}
    >
      <header className="text-waiting flex items-center gap-2 text-sm font-semibold">
        <MessageCircleQuestionIcon aria-hidden className="size-4 shrink-0" />
        <h3 id={titleId}>{t("question.heading", { count: questions.length })}</h3>
      </header>

      {questions.map((q, i) => {
        const draft = draftOf(q);
        return (
          <fieldset key={q.question} className="flex flex-col gap-2" disabled={closed}>
            <legend className="mb-2 flex flex-wrap items-center gap-2 text-sm font-medium">
              {q.header && <span className="bg-muted text-muted-fg rounded-pill px-2 py-0.5 text-xs font-normal">{q.header}</span>}
              {q.question}
            </legend>
            {q.multiSelect ? (
              <div className="grid gap-2 sm:grid-cols-2">
                {q.options.map((o) => (
                  <label key={o.label} className={OPTION}>
                    <Checkbox
                      className="mt-0.5"
                      checked={draft.picked.includes(o.label)}
                      onCheckedChange={(on) => change(q, { picked: on === true ? [...draft.picked, o.label] : draft.picked.filter((p) => p !== o.label) })}
                    >
                      <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
                    </Checkbox>
                    <OptionText label={o.label} description={o.description} />
                  </label>
                ))}
              </div>
            ) : (
              <RadioGroup
                aria-label={q.question}
                value={draft.picked[0] ?? null}
                onValueChange={(v) => typeof v === "string" && change(q, { picked: [v], other: "" })}
                className="grid gap-2 sm:grid-cols-2"
              >
                {q.options.map((o) => (
                  <label key={o.label} className={OPTION}>
                    <Radio value={o.label} aria-label={o.label} className="mt-0.5"><RadioIndicator /></Radio>
                    <OptionText label={o.label} description={o.description} />
                  </label>
                ))}
              </RadioGroup>
            )}
            <Field>
              <FieldLabel className="text-muted-fg text-xs">{t("question.other")}</FieldLabel>
              <Input
                value={draft.other}
                maxLength={ANSWER_MAX}
                autoFocus={docked && i === 0 && q.options.length === 0}
                placeholder={t(q.multiSelect ? "question.otherMany" : "question.otherOne")}
                // Numa escolha só, escrever troca a opção marcada pelo texto.
                onValueChange={(other) => change(q, q.multiSelect || !other.trim() ? { other } : { other, picked: [] })}
              />
            </Field>
          </fieldset>
        );
      })}

      <div className="flex flex-wrap items-center gap-2">
        <Button data-variant="solid" onClick={() => send({ decision: "allow", answers })} disabled={closed || !complete}>
          {t("question.send")}
        </Button>
        <Button data-variant="ghost" className="text-muted-fg" onClick={() => send({ decision: "deny" })} disabled={closed}
          title={docked ? t("question.skipEsc") : undefined}>
          {t("question.skip")}
        </Button>
      </div>

      <p role="status" className={cx("text-xs", error ? "text-failed" : "text-muted-fg")}>
        {error
          ? t("permission.error", { error })
          : state === "sent"
            ? t("permission.sent")
            : state === "taken"
              ? t("permission.taken")
              : !complete
                ? t("question.pending")
                : deadline
                  ? t("question.deadline", { time: timeOfDay(deadline.toISOString()) })
                  : null}
      </p>
    </section>
  );
}

function OptionText({ label, description }: { label: string; description?: string }) {
  return (
    <span className="flex min-w-0 flex-col gap-0.5">
      <span className="font-medium">{label}</span>
      {description && <span className="text-muted-fg text-xs">{description}</span>}
    </span>
  );
}

/** As respostas dadas, depois da decisão: cada pergunta e o que foi escolhido. */
export function QuestionAnswers({ answers }: { answers: Record<string, string> }) {
  const { t } = useTranslation();
  return (
    <dl className="border-line ms-1.5 flex flex-col gap-1 border-s-2 ps-3 text-xs" aria-label={t("question.answers")}>
      {Object.entries(answers).map(([question, value]) => (
        <div key={question} className="flex flex-wrap gap-x-1.5">
          <dt className="text-muted-fg">{question}</dt>
          <dd className="text-fg/80 font-medium">{value}</dd>
        </div>
      ))}
    </dl>
  );
}
