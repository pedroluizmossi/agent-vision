import { panelsAsText } from "@/lib/agent-panel-text";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { MessageCircleQuestionIcon } from "lucide-react";
import { AGENT_LABEL, isSettled, type Project } from "@/api";
import { useSubmitTask, useTask } from "@/lib/daemon";
import { useRunChoice } from "@/lib/run-choice";
import { useUserSettings } from "@/lib/settings-context";
import { Markdown } from "./Content";
import { StatusBadge } from "./StatusBadge";

/** Pergunta sobre o projeto: uma tarefa só leitura com o agent padrão, com a resposta aqui mesmo. */
export function QuickAsk({ project }: { project: Project }) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const agent = useRunChoice({ cwd: project.path })?.agent ?? settings.agent;
  const [question, setQuestion] = useState("");
  const [taskId, setTaskId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const submit = useSubmitTask();
  const task = useTask(taskId ?? "").data ?? null;

  // O Ctrl+Enter não passa pelo botão desligado: o ref segura a segunda tecla antes de a tela renderizar.
  const busy = useRef(false);
  const ask = async () => {
    if (busy.current || !question.trim()) return;
    busy.current = true;
    setError(null);
    try {
      const created = await submit.mutateAsync({ agent, prompt: question.trim(), cwd: project.path, autonomy: "read_only", role: t("quickAsk.role") });
      setTaskId(created.id);
      setQuestion("");
    } catch (e) {
      setError(e instanceof Error ? e.message : t("quickAsk.error"));
    } finally {
      busy.current = false;
    }
  };

  return (
    <section aria-labelledby="pv-ask" className="flex flex-col gap-2">
      <Field>
        <FieldLabel id="pv-ask" className="flex items-center gap-1.5">
          <MessageCircleQuestionIcon aria-hidden className="text-muted-fg size-4" /> {t("quickAsk.title")}
        </FieldLabel>
        <Textarea rows={2} value={question} onValueChange={setQuestion} submitShortcut="mod+enter" onSubmit={() => void ask()}
          placeholder={t("quickAsk.placeholder")} />
        <FieldDescription>{t("quickAsk.hint", { agent: AGENT_LABEL[agent] })}</FieldDescription>
      </Field>
      <div>
        <Button onClick={() => void ask()} disabled={!question.trim() || submit.isPending}>{t("quickAsk.ask")}</Button>
      </div>
      {error && <p role="alert" className="text-failed text-sm">{error}</p>}
      {task && (
        <div aria-label={t("quickAsk.answer")} className="border-line flex flex-col gap-2 rounded-lg border p-3">
          <div className="flex items-center gap-2 text-sm">
            <StatusBadge status={task.status} />
            <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="text-xs">{t("quickAsk.open")}</Link>
          </div>
          {isSettled(task.status)
            ? (task.summary ? <Markdown text={panelsAsText(task.summary)} className="text-sm" /> : <p className="text-muted-fg text-sm">{t("quickAsk.noAnswer")}</p>)
            : <p className="text-muted-fg text-sm">{t("quickAsk.thinking")}</p>}
        </div>
      )}
    </section>
  );
}
