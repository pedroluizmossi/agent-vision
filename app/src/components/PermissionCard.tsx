import { useId, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ShieldCheckIcon, ShieldOffIcon, ShieldQuestionIcon, ShieldXIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { ApiError, type PermissionAnswer } from "@/api";
import { cx } from "@/lib/cx";
import { taskDraftScope, useDraftState } from "@/lib/drafts";
import { useAnswerPermission, useLiveLimits } from "@/lib/daemon";
import { count, timeOfDay } from "@/lib/format";
import { decisionKey, languageOf, offeredSuggestions, permissionPreview, suggestionLabel, type PermissionPreview } from "@/lib/permissions";
import { FileList } from "./EditPreview";
import { QUESTION_TOOL, questionsOf } from "@/lib/questions";
import type { PermissionEntry } from "@/lib/transcript";
import { CodeBlock } from "./Content";
import { QuestionAnswers, QuestionCard } from "./QuestionCard";

/** Até onde o motivo de uma negação vai ao agent; o daemon recusa mais que isso. */
const MESSAGE_MAX = 2000;

/**
 * Um pedido de permissão na conversa (ADR 0028). Aberto e respondível, é o cartão com as escolhas; decidido, vira
 * uma linha do histórico com quem decidiu, e a chamada da ferramenta (`children`) segue logo abaixo.
 * `taskId`: a tarefa ainda roda e o pedido pode ser respondido daqui.
 */
export function PermissionBlock({ entry, taskId, attached, docked = false, children }: {
  entry: PermissionEntry;
  taskId?: string;
  /** O pedido está no lugar da chamada da ferramenta (`children`), que já diz o que foi pedido. */
  attached: boolean;
  /** O cartão aberto fica no lugar do campo da conversa; aqui, só a linha que diz isso. */
  docked?: boolean;
  children?: ReactNode;
}) {
  if (!entry.decision && taskId && docked) return <PermissionWaiting entry={entry}>{children}</PermissionWaiting>;
  if (!entry.decision && taskId) return <PermissionCard entry={entry} taskId={taskId} />;
  return (
    <div className="flex flex-col gap-1">
      <PermissionOutcome entry={entry} attached={attached} />
      {children}
    </div>
  );
}

/** O pedido aberto na conversa, quando o cartão está no lugar do campo: uma linha com a ferramenta e a chamada. */
function PermissionWaiting({ entry, children }: { entry: PermissionEntry; children?: ReactNode }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-1">
      <p className="text-waiting flex min-w-0 items-center gap-2 text-xs font-medium">
        <ShieldQuestionIcon aria-hidden className="size-3.5 shrink-0" />
        {entry.tool === QUESTION_TOOL ? t("question.waitingBelow") : t("permission.waitingBelow", { tool: entry.tool })}
      </p>
      {children}
    </div>
  );
}

/** O que foi decidido, por quem e quando. Sem decisão e sem como responder, o pedido ficou sem resposta registrada. */
function PermissionOutcome({ entry, attached }: { entry: PermissionEntry; attached: boolean }) {
  const { t } = useTranslation();
  const decision = entry.decision;
  if (entry.tool === QUESTION_TOOL) return <QuestionOutcome entry={entry} />;
  const Icon = !decision ? ShieldOffIcon : decision.allow ? ShieldCheckIcon : decision.by === "user" ? ShieldXIcon : ShieldOffIcon;
  const freed = decision?.suggestion != null ? entry.suggestions[decision.suggestion] : undefined;
  const freedLabel = freed ? suggestionLabel(freed) : null;
  const preview = attached ? null : permissionPreview(entry.tool, entry.input);
  return (
    <div className="flex flex-col gap-1">
      <p className="text-muted-fg flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 text-xs">
        <Icon aria-hidden className={cx("size-3.5 shrink-0", decision && !decision.allow && decision.by === "user" && "text-failed")} />
        <span className="text-fg/80 font-medium">
          {decision ? t(decisionKey(decision), { tool: entry.tool }) : t("permission.unanswered", { tool: entry.tool })}
        </span>
        {preview && <span className="min-w-0 truncate font-mono">{previewSummary(preview)}</span>}
        {freedLabel && <span>· {t("permission.freed", { what: t(freedLabel.key, freedLabel.values) })}</span>}
        {decision && <time dateTime={decision.ts} className="tabular-nums opacity-80">{timeOfDay(decision.ts)}</time>}
      </p>
      {decision?.message && (
        <p className="text-muted-fg border-line ms-1.5 border-s-2 ps-3 text-xs whitespace-pre-wrap">
          <span className="sr-only">{t("permission.message")}: </span>
          {decision.message}
        </p>
      )}
    </div>
  );
}

/** O fim das perguntas: as respostas, ou por que ficaram sem resposta. */
function QuestionOutcome({ entry }: { entry: PermissionEntry }) {
  const { t } = useTranslation();
  const decision = entry.decision;
  const key = !decision ? "question.unanswered" : decision.allow ? "question.decision.answered" : `question.decision.${decision.by === "user" ? "skipped" : decision.by}`;
  return (
    <div className="flex flex-col gap-1">
      <p className="text-muted-fg flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 text-xs">
        <ShieldQuestionIcon aria-hidden className="size-3.5 shrink-0" />
        <span className="text-fg/80 font-medium">{t(key)}</span>
        {decision && <time dateTime={decision.ts} className="tabular-nums opacity-80">{timeOfDay(decision.ts)}</time>}
      </p>
      {decision?.answers && <QuestionAnswers answers={decision.answers} />}
      {decision?.message && (
        <p className="text-muted-fg border-line ms-1.5 border-s-2 ps-3 text-xs whitespace-pre-wrap">{decision.message}</p>
      )}
    </div>
  );
}

function previewSummary(preview: PermissionPreview): string {
  switch (preview.kind) {
    case "command":
      return preview.command;
    case "write":
    case "edit":
      return preview.path;
    case "files":
      return preview.files.map((f) => f.path).join(", ");
    case "other":
      return preview.summary;
  }
}

/**
 * O cartão de um pedido aberto: o que o agent quer fazer e as respostas. A decisão de verdade chega pelo barramento.
 * Vai no lugar do campo da conversa (`Composer`), ou na conversa quando não há campo.
 */
export function PermissionCard({ entry, taskId, docked = false }: {
  entry: PermissionEntry;
  taskId: string;
  /** No lugar do campo: o foco vem para o cartão (o campo sumiu) e Esc nega, como no campo Esc parava. */
  docked?: boolean;
}) {
  const questions = entry.tool === QUESTION_TOOL ? questionsOf(entry.input) : null;
  if (questions) return <QuestionCard entry={entry} questions={questions} taskId={taskId} docked={docked} />;
  return <ToolPermissionCard entry={entry} taskId={taskId} docked={docked} />;
}

function ToolPermissionCard({ entry, taskId, docked }: { entry: PermissionEntry; taskId: string; docked: boolean }) {
  const { t } = useTranslation();
  const titleId = useId();
  const answer = useAnswerPermission();
  const { permissionTimeoutSecs } = useLiveLimits();
  // O motivo escrito fica no rascunho da tarefa: ir a outra conversa desmonta o cartão, e o pedido continua aberto.
  const [message, setMessage] = useDraftState(taskDraftScope(taskId), `permission:${entry.requestId}`, "");
  const [asked, setAsked] = useState(false);
  const writing = asked || message !== "";
  // `sent`: o daemon aceitou e a decisão está a caminho; `taken`: outra janela respondeu antes.
  const [state, setState] = useState<"open" | "sent" | "taken">("open");
  const [error, setError] = useState<string | null>(null);
  const preview = permissionPreview(entry.tool, entry.input);
  const offered = offeredSuggestions(entry.suggestions);
  const deadline = permissionTimeoutSecs ? new Date(Date.parse(entry.ts) + permissionTimeoutSecs * 1000) : null;
  const reason = message.trim();
  const closed = state !== "open" || answer.isPending;
  // Uma resposta por vez: o `isPending` só chega no próximo render, e dois cliques seguidos mandariam duas.
  const busy = useRef(false);

  const send = (body: PermissionAnswer) => {
    if (busy.current) return;
    busy.current = true;
    setError(null);
    return answer
      .mutateAsync({ id: taskId, requestId: entry.requestId, answer: body })
      .then(() => setState("sent"))
      .catch((e: unknown) => {
        busy.current = false;
        // Um 409 depois da resposta desta janela não vira "outra janela respondeu".
        if (e instanceof ApiError && e.code === "permission_not_open") setState((s) => (s === "sent" ? s : "taken"));
        else setError(e instanceof Error ? e.message : String(e));
      });
  };

  return (
    <section
      aria-labelledby={titleId}
      data-permission={entry.requestId}
      className="border-waiting/60 bg-waiting/5 flex flex-col gap-3 rounded-lg border p-4"
      onKeyDown={docked ? (e) => {
        // Esc nega; no campo do motivo, Esc só sai dele (o motivo escrito vai junto no botão).
        if (e.key !== "Escape" || e.defaultPrevented || closed || e.target instanceof HTMLTextAreaElement) return;
        e.preventDefault();
        void send({ decision: "deny" });
      } : undefined}
    >
      <header className="text-waiting flex items-center gap-2 text-sm font-semibold">
        <ShieldQuestionIcon aria-hidden className="size-4 shrink-0" />
        <h3 id={titleId}>{t("permission.title", { tool: entry.tool })}</h3>
      </header>
      {entry.description && <p className="text-sm">{entry.description}</p>}
      <PreviewView preview={preview} tool={entry.tool} />

      <div className="flex flex-wrap items-center gap-2">
        <Button data-variant="solid" autoFocus={docked} onClick={() => send({ decision: "allow" })} disabled={closed}>
          {t("permission.allow")}
        </Button>
        {offered.map(({ index, label }) => (
          <Button key={index} onClick={() => send({ decision: "allow", suggestion: index })} disabled={closed}>
            {t(label.key, label.values)}
          </Button>
        ))}
        <Button
          className="text-failed"
          onClick={() => send(reason ? { decision: "deny", message: reason } : { decision: "deny" })} disabled={closed}
          title={docked && !reason ? t("permission.denyEsc") : undefined}
        >
          {t(reason ? "permission.denyWithMessage" : "permission.deny")}
        </Button>
        {!writing && (
          <Button data-variant="ghost" className="text-muted-fg" onClick={() => setAsked(true)} disabled={closed}>
            {t("permission.writeMessage")}
          </Button>
        )}
      </div>
      {writing && (
        <Field>
          <FieldLabel>{t("permission.message")}</FieldLabel>
          <Textarea
            rows={2}
            // Só quando se acabou de pedir o campo: o motivo que voltou não tira o foco de quem chegou.
            autoFocus={asked}
            value={message}
            maxLength={MESSAGE_MAX}
            disabled={closed}
            // Quem mexe no motivo que voltou também pediu o campo: apagá-lo inteiro não o tira da tela.
            onValueChange={(text) => { setAsked(true); setMessage(text); }}
          />
          <FieldDescription>{t("permission.messageHint")}</FieldDescription>
        </Field>
      )}

      <p role="status" className={cx("text-xs", error ? "text-failed" : "text-muted-fg")}>
        {error
          ? t("permission.error", { error })
          : state === "sent"
            ? t("permission.sent")
            : state === "taken"
              ? t("permission.taken")
              : deadline
                ? t("permission.deadline", { time: timeOfDay(deadline.toISOString()) })
                : t("permission.sessionOnly")}
      </p>
    </section>
  );
}

function PreviewView({ preview, tool }: { preview: PermissionPreview; tool: string }) {
  const { t } = useTranslation();
  switch (preview.kind) {
    case "command":
      return (
        <div className="flex flex-col gap-1.5">
          {preview.description && <p className="text-muted-fg text-sm">{preview.description}</p>}
          <CodeBlock label={t("permission.command")} value={preview.command} language="bash" />
        </div>
      );
    case "write":
      return (
        <div className="flex flex-col gap-1.5">
          <p className="text-sm">{t("permission.write")} <code className="font-mono text-xs break-all">{preview.path}</code></p>
          <CodeBlock label={t("permission.content", { path: preview.path })} value={preview.content} language={languageOf(preview.path)} />
          {preview.cut && <p className="text-muted-fg text-xs">{t("permission.cut", { total: count(preview.lines) })}</p>}
        </div>
      );
    case "edit":
      return (
        <div className="flex flex-col gap-1.5">
          <p className="text-sm">
            {t("permission.edit", { count: preview.edits })} <code className="font-mono text-xs break-all">{preview.path}</code>
          </p>
          <CodeBlock label={t("permission.changes", { path: preview.path })} value={preview.diff} language="diff" />
          {preview.cut && <p className="text-muted-fg text-xs">{t("permission.cutDiff")}</p>}
        </div>
      );
    case "files":
      return <FileList files={preview.files} />;
    case "other":
      return (
        <div className="flex flex-col gap-1.5">
          {preview.summary && <p className="min-w-0 truncate font-mono text-xs" title={preview.summary}>{preview.summary}</p>}
          <CodeBlock label={t("transcript.toolInput", { name: tool })} value={preview.json} language="json" />
        </div>
      );
  }
}
