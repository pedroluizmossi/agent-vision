import { useProjects } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import { useContextDraft } from "./ContextChips";
import { useFileMention } from "./ComposerParts";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { AGENT_LABEL, api, type Task } from "@/api";
import { asQuote } from "@/lib/quote";
import { Markdown } from "./Content";

/**
 * A pergunta paralela (ADR 0059): responde com o contexto da conversa sem entrar nela. A resposta só existe aqui, e fechar
 * o diálogo a descarta.
 */
export function AsideDialog({ task, quote, close }: { task: Task; /** Um trecho da conversa, citado no começo da pergunta. */ quote?: string; close: () => void }) {
  const { t } = useTranslation();
  const [question, setQuestion] = useState(quote ? `${asQuote(quote)}\n\n` : "");
  const field = useRef<HTMLTextAreaElement>(null);
  // Depois da citação, onde a pergunta começa: o foco inicial deixaria o cursor antes dela.
  useEffect(() => { field.current?.setSelectionRange(field.current.value.length, field.current.value.length); }, []);
  const ask = useMutation({ mutationFn: (text: string) => api.askAside(task.id, text) });
  const submit = () => { if (question.trim() && !ask.isPending) ask.mutate(question.trim()); };
  return (
    <Dialog open onOpenChange={(next) => { if (!next) close(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-md flex flex-col gap-3">
        <DialogTitle>{t("aside.title")}</DialogTitle>
        <DialogDescription>{t("aside.hint", { agent: AGENT_LABEL[task.agent] })}</DialogDescription>
        <Field>
          <FieldLabel>{t("aside.question")}</FieldLabel>
          <Textarea ref={field} autoFocus rows={quote ? 6 : 3} value={question} onValueChange={setQuestion} submitShortcut="mod+enter" onSubmit={submit} />
        </Field>
        {ask.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("aside.asking")}</p>}
        {ask.isError && <p role="alert" className="text-failed text-sm">{t("aside.error")}: {ask.error.message}</p>}
        {ask.isSuccess && (
          <section aria-label={t("aside.answer")} className="border-line max-h-80 overflow-auto rounded-lg border p-3">
            <Markdown text={ask.data} className="text-sm" />
          </section>
        )}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("shortcuts.close")}</DialogClose>
          <Button onClick={submit} disabled={!question.trim() || ask.isPending}>{t("aside.ask")}</Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/** Ramificar (ADR 0059): uma conversa nova com o contexto desta, aberta com a mensagem escrita aqui. */
export function ForkDialog({ task, close, opened }: { task: Task; close: () => void; opened: (task: Task) => void }) {
  const { t } = useTranslation();
  const [message, setMessage] = useState("");
  const project = projectOf(task.origin_dir ?? task.cwd, useProjects().data ?? []);
  const context = useContextDraft({ projectId: project?.id, taskId: task.id });
  const mention = useFileMention(project?.id, message, setMessage, undefined, undefined, context);
  const fork = useMutation({ mutationFn: async (text: string) => api.forkTask(task.id, text, await context.resolve()), onSuccess: opened });
  const ready = (message.trim() !== "" || context.hasItems) && !context.over && !fork.isPending;
  // Com o pedido em andamento o diálogo não fecha: o ramo nasce de qualquer jeito, e a tela vai para ele.
  const submit = () => { if (ready) fork.mutate(message.trim()); };
  return (
    <Dialog open onOpenChange={(next) => { if (!next && !fork.isPending) close(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-md flex flex-col gap-3">
        <DialogTitle>{t("fork.title")}</DialogTitle>
        <DialogDescription>{t("fork.hint")}</DialogDescription>
        <Field>
          <span className="flex items-center justify-between gap-2"><FieldLabel>{t("fork.message")}</FieldLabel>{mention.picker}</span>
          {context.chips}
          <Textarea ref={mention.ref} autoFocus rows={4} value={message} onBlur={mention.onBlur} submitShortcut="mod+enter" onSubmit={submit}
            onValueChange={(value) => { mention.detect(value); setMessage(value); }} />
        </Field>
        {fork.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("fork.opening")}</p>}
        {fork.isError && <p role="alert" className="text-failed text-sm">{t("fork.error")}: {fork.error.message}</p>}
        <div className="flex justify-end gap-2">
          <DialogClose disabled={fork.isPending}>{t("task.cancel")}</DialogClose>
          <Button onClick={submit} disabled={!ready}>{t("fork.open")}</Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
