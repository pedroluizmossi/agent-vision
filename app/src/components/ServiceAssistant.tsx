import { useState } from "react";
import { useTranslation } from "react-i18next";
import { LoaderIcon, SparklesIcon, TriangleAlertIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectLabel, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { api, type AgentKind, type ServiceDraft, type ServiceInput } from "@/api";
import { useAgents, useProjects } from "@/lib/daemon";
import { cost } from "@/lib/format";
import { isRunning, useCancelJob, useJobs, useStartJob } from "@/lib/jobs";
import { useUserSettings } from "@/lib/settings-context";
import { cx } from "@/lib/cx";
import { ModelFields } from "./ModelFields";
import { defineControl } from "@/lib/control-actions";

const applyAction = defineControl("serviceAssistant.apply", "services.assist.apply");
const cancelAction = defineControl("serviceAssistant.cancel", "services.assist.cancel");
const askAction = defineControl("serviceAssistant.ask", "contextMenu.actions");


/** O rascunho que o job devolveu em `result`, se tiver o formato esperado. */
export function assistDraft(result: unknown): ServiceDraft | null {
  if (!result || typeof result !== "object") return null;
  const draft = result as Partial<ServiceDraft>;
  if (!draft.input || typeof draft.input.command !== "string" || !Array.isArray(draft.notes)) return null;
  return draft as ServiceDraft;
}

/**
 * "Configurar com IA" do diálogo de serviço: um job do daemon pergunta a uma CLI de agent, só leitura, como
 * rodar o projeto (`crates/daemon/src/service_assist.rs`). O rascunho só preenche o formulário quando o usuário
 * aplica; quem salva continua sendo o Salvar.
 */
export function ServiceAssistant({ projectId, current, onApply, className }: {
  projectId: string;
  /** O que o formulário já tem, para o modelo melhorar em vez de começar do zero. */
  current: ServiceInput | null;
  onApply: (draft: ServiceDraft) => void;
  className?: string;
}) {
  const { t, i18n } = useTranslation();
  const settings = useUserSettings();
  const project = useProjects().data?.find((candidate) => candidate.id === projectId);
  const agents = (useAgents().data ?? []).filter((agent) => agent.available);
  const preferred = project?.defaults?.agent ?? settings.agent;
  const [selection, setSelection] = useState<{ agent: AgentKind; model?: string | null; effort?: string | null }>();
  const agent = agents.find(({ kind }) => kind === (selection?.agent ?? preferred))?.kind ?? agents[0]?.kind;
  const choices = selection?.agent === agent ? selection : undefined;
  const model = choices?.model !== undefined ? choices.model : (agent && settings.defaultModels[agent]) || null;
  const effort = choices?.effort ?? null;
  const [jobId, setJobId] = useState<string | null>(null);
  const [applied, setApplied] = useState<string | null>(null);
  const start = useStartJob((args: Parameters<typeof api.assistService>[1]) => api.assistService(projectId, args));
  const cancel = useCancelJob();
  const job = useJobs().data?.find((item) => item.id === jobId);
  const running = start.isPending || (!!job && isRunning(job));
  const draft = job?.status === "done" ? assistDraft(job.result) : null;
  const spent = job?.cost_usd != null ? cost(job.cost_usd) : null;

  const ask = () => {
    if (!agent) return;
    setApplied(null);
    start.mutate(
      { agent, model, effort, current, language: i18n.resolvedLanguage ?? "en" },
      { onSuccess: (started) => setJobId(started.id) },
    );
  };

  return (
    // Cabeçalho, corpo e rodapé na mesma altura dos do formulário ao lado.
    <section aria-label={t("services.assist.title")} className={cx("grid min-h-0 min-w-0 grid-rows-[auto_minmax(0,1fr)_auto]", className)}>
      <header className="border-line flex flex-col gap-0.5 border-b px-4 py-3">
        <h3 className="flex items-center gap-1.5 text-lg font-semibold">
          <SparklesIcon aria-hidden className="text-primary size-4" /> {t("services.assist.title")}
        </h3>
        <p className="text-muted-fg text-sm">{t("services.assist.description")}</p>
      </header>
      <div className="flex min-h-0 flex-col gap-4 overflow-y-auto overscroll-y-contain px-4 py-4">
        {!agent ? (
          <p className="text-muted-fg text-sm">{t("services.assist.noAgent")}</p>
        ) : (
          // Uma coluna: a lateral é estreita para agent, modelo e esforço lado a lado.
          <fieldset disabled={running} className="grid min-w-0 grid-cols-1 gap-3 [&_[data-slot=field-description]]:hidden">
            <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
              <Select value={agent} items={agents.map(({ kind, label }) => ({ value: kind, label }))}
                onValueChange={(value) => { if (value && value !== agent) setSelection({ agent: value }); }}>
                <SelectLabel>{t("services.assist.agent")}</SelectLabel>
                <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
                <SelectContent>{agents.map(({ kind, label }) => <SelectItem key={kind} value={kind}>{label}</SelectItem>)}</SelectContent>
              </Select>
            </div>
            <ModelFields agent={agent} enabled model={model} effort={effort}
              onModelChange={(value) => setSelection((previous) => ({
                agent, effort: previous?.agent === agent ? previous.effort : null, model: value,
              }))}
              onEffortChange={(value) => setSelection((previous) => ({
                agent, model: previous?.agent === agent ? previous.model : undefined, effort: value,
              }))} />
          </fieldset>
        )}
        {running && (
          <p role="status" className="text-muted-fg flex items-center gap-1.5 text-sm">
            <LoaderIcon aria-hidden className="size-3.5 animate-spin motion-reduce:animate-none" />
            {t(job?.progress?.label === "read" ? "services.assist.reading" : "services.assist.thinking")}
          </p>
        )}
        {start.isError && <p role="alert" className="text-failed text-sm">{start.error.message}</p>}
        {job && (job.status === "failed" || job.status === "cancelled") && (
          <p role="alert" className="text-failed text-sm">
            {job.status === "cancelled" ? t("services.assist.cancelled") : t("services.assist.failed", { error: job.error ?? "" })}
          </p>
        )}
        {job?.status === "done" && !draft && <p role="alert" className="text-failed text-sm">{t("services.assist.invalid")}</p>}
        {draft && (
          <div className="border-line bg-bg flex flex-col gap-2 rounded-lg border p-3 text-xs">
            <p className="text-sm font-medium">{t("services.assist.proposal", { name: draft.input.name })}</p>
            <code className="bg-muted block break-all rounded px-2 py-1">
              {draft.input.cwd ? `${draft.input.cwd}/ $ ` : "$ "}{draft.input.command}
            </code>
            {draft.input.prepare && (
              <code className="bg-muted block break-all rounded px-2 py-1">{t("services.suggestionPrepare", { command: draft.input.prepare.command })}</code>
            )}
            {Object.keys(draft.input.env).length > 0 && (
              <p className="text-muted-fg break-all">{t("services.assist.env", { names: Object.keys(draft.input.env).join(", ") })}</p>
            )}
            {draft.notes.length > 0 && (
              <ul className="text-muted-fg list-disc ps-4">
                {draft.notes.map((note) => <li key={note}>{note}</li>)}
              </ul>
            )}
            {applied === job?.id ? (
              <p role="status" className="text-cancelled flex items-start gap-1.5">
                <TriangleAlertIcon aria-hidden className="mt-0.5 size-3 shrink-0" /> {t("services.assist.applied")}
              </p>
            ) : (
              <Button className="bg-primary text-primary-fg border-primary h-auto self-start px-2.5 py-1 text-xs"
                {...applyAction.button(() => { onApply(draft); setApplied(job!.id); })}>
                {t("services.assist.apply")}
              </Button>
            )}
          </div>
        )}
      </div>
      <footer className="border-line flex flex-wrap items-center justify-between gap-2 border-t px-4 py-3">
        <span className="text-muted-fg text-xs tabular-nums">{spent && t("services.assist.cost", { cost: spent })}</span>
        {running ? (
          <Button {...cancelAction.button(() => job && cancel.mutate(job.id), { disabled: !job || job.cancel_requested || cancel.isPending })}>
            {t("services.assist.cancel")}
          </Button>
        ) : (
          <Button className="gap-1.5" {...askAction.button(ask, { disabled: !agent })}>
            <SparklesIcon aria-hidden className="size-3.5" /> {t(draft ? "services.assist.again" : "services.assist.ask")}
          </Button>
        )}
      </footer>
    </section>
  );
}
