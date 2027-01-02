// Um comando do agent-vision na conversa (ADR 0125): o que o usuário pediu e, ao vivo, a execução que ele abriu ou o que o plugin respondeu.
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { WorkflowIcon } from "lucide-react";
import { WorkflowRunStatusBadge } from "@/components/workflows/WorkflowStatus";
import { runLink } from "@/components/workflows/OriginRuns";
import { useWorkflowRun } from "@/lib/daemon/workflows";
import { commandTitle } from "@/lib/chat-commands";
import type { ChatCommandLine } from "@/lib/transcript";

export function ChatCommandRow({ line }: { line: ChatCommandLine }) {
  const { t } = useTranslation();
  const title = commandTitle(line.command, line.title);
  return (
    <section aria-label={t("chatCommand.label", { command: `/${line.command}` })} className="border-line mt-4 flex flex-col gap-2 rounded-lg border px-3 py-2.5 text-sm">
      <p className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
        <WorkflowIcon aria-hidden className="text-muted-fg size-3.5 shrink-0 self-center" />
        <code className="text-primary bg-transparent font-mono text-xs">/{line.command}</code>
        {line.text && <span className="min-w-0 wrap-anywhere whitespace-pre-wrap">{line.text}</span>}
      </p>
      {line.run && <CommandRun id={line.run} title={title} />}
      {line.output != null && (
        // Texto de um plugin: sem formatação, para não passar por uma resposta do agent.
        <p className={line.failed ? "text-failed wrap-anywhere whitespace-pre-wrap" : "text-muted-fg wrap-anywhere whitespace-pre-wrap"} role={line.failed ? "alert" : undefined}>
          {line.output || t("chatCommand.done", { title })}
        </p>
      )}
    </section>
  );
}

function CommandRun({ id, title }: { id: string; title: string }) {
  const { t } = useTranslation();
  const { data, isError } = useWorkflowRun(id);
  if (isError) return <p className="text-muted-fg text-xs">{t("chatCommand.noRun")}</p>;
  if (!data) return null;
  const { run, steps } = data;
  // O item de um laço (`passo[0]`) conta com o passo dele.
  const own = steps.filter((step) => !step.step.includes("["));
  const done = own.filter((step) => step.status === "succeeded" || step.status === "skipped").length;
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-xs">
      <span className="font-medium">{title}</span>
      <WorkflowRunStatusBadge run={run} />
      <span className="text-muted-fg tabular-nums">{t("chatCommand.steps", { done, count: own.length })}</span>
      <Link {...runLink(id)} className="ms-auto">{t(run.status === "waiting_human" ? "chatCommand.answer" : "chatCommand.open")}</Link>
      {run.error && <p role="alert" className="text-failed w-full wrap-anywhere">{run.error}</p>}
    </div>
  );
}
