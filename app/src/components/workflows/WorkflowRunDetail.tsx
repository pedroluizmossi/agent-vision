import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { Link } from "@tanstack/react-router";
import { ChevronDownIcon, GitMergeIcon, PlayIcon, RotateCcwIcon, SquareIcon } from "lucide-react";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { WorkflowRun, WorkflowRunDetail as Detail, WorkflowStepRun } from "@/api";
import { PRIMARY } from "@/components/bots/BotsArea";
import { ReviewFormCard } from "@/components/ReviewFormCard";
import { UserAttachments } from "@/components/transcript/UserMessage";
import { ConfirmCard } from "@/components/workflows/ConfirmCard";
import { RemoteStep, RemoteStepLink, StillThere } from "@/components/workflows/RemoteStep";
import { RunWorkflowDialog } from "@/components/workflows/RunWorkflowDialog";
import { StepOutput } from "@/components/workflows/StepOutput";
import { WorkflowRunStatusBadge, WorkflowStepStatusBadge } from "@/components/workflows/WorkflowStatus";
import { useNow } from "@/hooks/use-now";
import { projectName } from "@/lib/bot-links";
import { costText, useCostDisplay, type CostDisplay } from "@/lib/cost";
import { cx } from "@/lib/cx";
import { remoteAsks } from "@/lib/attention";
import { useBots, useProjects, useRemoteTask, useSchedules, useTask } from "@/lib/daemon";
import { useCancelWorkflowRun, useResumeWorkflowRun, useWorkflowRun, useWorkflows } from "@/lib/daemon/workflows";
import { dateTime, duration, shortId } from "@/lib/format";
import { compact } from "@/lib/usage-format";
import { readWorkflow } from "@/lib/workflow-doc";
import { stepList, type StepList } from "@/lib/workflow-list";
import { causeText } from "@/lib/workflow-text";
import { canResumeRun, groupSteps, isOpenRun, runTitle, runUsage } from "@/lib/workflows";
import { validateRootSearch } from "@/router-search";
import { PlainButton } from "@/components/PlainButton";

const LINK = "text-primary underline-offset-2 hover:underline";

/** Uma execução ao vivo: a confirmação que espera você em cima e, embaixo, cada passo com o estado, o tempo e a resposta. */
export function WorkflowRunDetail({ id, onOpen }: { id: string; onOpen: (id: string) => void }) {
  const { t } = useTranslation();
  const detail = useWorkflowRun(id);
  if (detail.isLoadingError) return <p role="alert" className="text-failed text-sm">{detail.error.message}</p>;
  if (detail.isPending) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("workflows.loading")}</p>;
  return <Loaded detail={detail.data} onOpen={onOpen} />;
}

function Loaded({ detail: { run, steps, usage }, onOpen }: { detail: Detail; onOpen: (id: string) => void }) {
  const { t } = useTranslation();
  const open = isOpenRun(run.status);
  const now = useNow(open ? 1_000 : 60_000);
  const projects = useProjects().data;
  const cancel = useCancelWorkflowRun();
  const resume = useResumeWorkflowRun();
  const [cancelling, setCancelling] = useState(false);
  const doc = useMemo(() => readWorkflow(run.source ?? ""), [run.source]);
  const names = new Map(doc.steps.map((step) => [step.id, step.label]));
  const confirms = new Set(doc.steps.filter((step) => step.type === "confirm").map((step) => step.id));
  const title = runTitle(run);
  // O item do laço, pelo nome que o passo dá a ele.
  const nameOf = (step: WorkflowStepRun) => {
    const id = step.step.replace(/\[\d+\]$/, "");
    const name = names.get(id) ?? id;
    return id === step.step ? name : `${name}: ${step.label ?? step.step.slice(id.length)}`;
  };
  const groups = groupSteps(steps);
  // Quem terminou por último traz o resultado: abre já à vista.
  const last = open ? undefined : groups.findLast(({ step }) => step.status === "succeeded" && step.output && !confirms.has(step.step))?.step.step;
  const owners = open ? [] : [...new Set(steps.flatMap((step) => step.worktrees ?? []))];
  const library = useWorkflows().data;
  const saved = library?.find((workflow) => workflow.name === run.workflow);
  const [again, setAgain] = useState(false);
  const mode = useCostDisplay();
  const spent = runUsage(usage);
  const inputs = Object.entries(run.inputs).filter(([, value]) => value !== "");
  const error = cancel.error ?? resume.error;
  return (
    <article aria-label={title} className="flex min-w-0 flex-col gap-4">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="truncate text-base font-semibold">{title}</h2>
          <p className="text-muted-fg flex flex-wrap items-center gap-x-3 gap-y-1 text-xs tabular-nums">
            <WorkflowRunStatusBadge run={run} />
            <span>{projectName(projects, run.project)}</span>
            <span title={dateTime(run.started_at)}>{duration(run, now)}</span>
            {spent && <span title={t("workflows.usageHint")}>{usageText(t, spent, mode)}</span>}
            <RunOrigin run={run} />
            {run.resumed_from && (
              <PlainButton className={LINK} onClick={() => onOpen(run.resumed_from!)}>{t("workflows.resumedFrom", { id: shortId(run.resumed_from) })}</PlainButton>
            )}
          </p>
        </div>
        <div className="flex gap-2">
          {open && (
            <Button className="text-failed" disabled={cancel.isPending} onClick={() => setCancelling(true)}>
              <SquareIcon aria-hidden className="size-4" /> {t("workflows.cancelRun")}
            </Button>
          )}
          {!open && saved && (
            <Button title={t("workflows.againHint")} disabled={saved.errors.length > 0} onClick={() => setAgain(true)}>
              <PlayIcon aria-hidden className="size-4" /> {t("workflows.again")}
            </Button>
          )}
          {canResumeRun(run) && (
            <Button className={PRIMARY} title={t("workflows.resumeHint")} disabled={resume.isPending}
              onClick={() => resume.mutate(run.id, { onSuccess: (next) => onOpen(next.id) })}>
              <RotateCcwIcon aria-hidden className="size-4" /> {t("workflows.resume")}
            </Button>
          )}
        </div>
      </header>
      {run.error && <p className={cx("text-sm wrap-anywhere", run.status === "succeeded" ? "text-cancelled" : "text-failed")}>{run.cause ? causeText(t, run.cause, (id) => names.get(id) ?? id) : run.error}</p>}
      {error && <p role="alert" className="text-failed text-sm">{error.message}</p>}
      {steps.filter((step) => step.ask).map((step) => (
        <ConfirmCard key={`${step.step}:${step.round}`} run={run.id} step={step} name={nameOf(step)} doc={doc}
          reviewed={steps.find((other) => other.step === step.ask?.reviews)} reviewedName={step.ask?.reviews === step.step ? nameOf(step) : names.get(step.ask?.reviews ?? "")} />
      ))}
      {!open && <StillThere steps={steps} nameOf={nameOf} />}
      {owners.map((owner) => <IsolatedWork key={owner} owner={owner} />)}
      {inputs.length > 0 && (
        <dl aria-label={t("workflows.inputs")} className="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1 text-xs">
          {inputs.map(([key, value]) => (
            <div key={key} className="contents">
              <dt className="text-muted-fg">{doc.inputs.find((input) => input.id === key)?.prompt || key}</dt>
              <dd className="max-h-24 overflow-y-auto whitespace-pre-wrap wrap-anywhere">{value}</dd>
            </div>
          ))}
        </dl>
      )}
      {run.attachments && run.attachments.length > 0 && (
        <section aria-label={t("workflows.files")}><UserAttachments taskId={run.id} attachments={run.attachments} className="" /></section>
      )}
      <ol aria-label={t("workflows.timeline")} className="flex flex-col gap-2">
        {groups.map(({ step, items }) => (
          <li key={step.step} className="border-line flex flex-col gap-2 rounded-lg border p-3">
            <StepRow step={step} name={names.get(step.step) ?? step.step} now={now} open={step.step === last} confirm={confirms.has(step.step)}
              list={stepList(doc, step.step, step.output_json)} spent={runUsage(usage, (key) => key === step.step || key.startsWith(`${step.step}[`))} />
            {items.length > 0 && (
              <ol aria-label={t("workflows.items", { name: names.get(step.step) ?? step.step })} className="border-line ms-1 flex flex-col gap-2 border-s ps-3">
                {items.map((item, i) => <li key={item.step}><StepRow step={item} name={item.label ?? t("workflows.item", { n: i + 1 })} now={now} spent={runUsage(usage, (key) => key === item.step)} /></li>)}
              </ol>
            )}
          </li>
        ))}
      </ol>
      {again && saved && <RunWorkflowDialog workflow={saved} again={run} onStarted={onOpen} onClose={() => setAgain(false)} />}
      {cancelling && (
        <AlertDialog open onOpenChange={(next) => !next && setCancelling(false)}>
          <AlertDialogBackdrop />
          <AlertDialogContent className="modal-confirm">
            <AlertDialogTitle className="text-lg font-semibold">{t("workflows.cancelTitle", { name: title })}</AlertDialogTitle>
            <AlertDialogDescription className="text-muted-fg text-sm">{t("workflows.cancelText")}{steps.some((step) => step.remote && step.status === "running") && <> {t("workflows.remote.cancelText")}</>}</AlertDialogDescription>
            <div className="flex justify-end gap-2">
              <AlertDialogClose>{t("workflows.keepRunning")}</AlertDialogClose>
              <AlertDialogClose value="confirm" className="text-failed" data-agent-confirm={t("workflows.cancelTitle", { name: title })} onClick={() => cancel.mutate(run.id)}>
                {t("workflows.cancelConfirm")}
              </AlertDialogClose>
            </div>
          </AlertDialogContent>
        </AlertDialog>
      )}
    </article>
  );
}

/** Um passo (ou item de um laço). A confirmação não tem resposta a abrir: o estado dela já diz se foi aprovada. */
function StepRow({ step, name, now, open = false, confirm = false, list, spent }: {
  step: WorkflowStepRun;
  name: string;
  now: number;
  open?: boolean;
  confirm?: boolean;
  /** A resposta lida como divisão do trabalho, se ela é uma. */
  list?: StepList | null;
  spent?: ReturnType<typeof runUsage>;
}) {
  const { t } = useTranslation();
  const mode = useCostDisplay();
  const { remote } = step;
  const there = useRemoteTask(remote?.task).data;
  const asking = step.status === "running" && !!there && remoteAsks(there);
  // A pergunta da tarefa remota se responde aqui mesmo; a de quem revisa é numa conversa daqui.
  const question = step.question !== remote?.task ? step.question : null;
  const [expanded, setExpanded] = useState(open);
  const [autoOpened, setAutoOpened] = useState(open);
  if (open && !autoOpened) {
    setAutoOpened(true);
    setExpanded(true);
  }
  const notes = confirm ? [] : [
    step.started_at && step.status !== "skipped" ? duration(step, now) : null,
    spent ? usageText(t, spent, mode) : null,
    step.edited ? t("workflows.parts.byYou") : null,
    step.attempt > 0 ? t("workflows.attempt", { n: step.attempt + 1 }) : null,
    step.corrections > 0 ? t("workflows.corrections", { count: step.corrections }) : null,
    step.round > 0 ? t("workflows.redone", { count: step.round }) : null,
    step.review && step.status === "running" && step.review.phase !== "asking" ? t(`workflows.review.${step.review.phase}`) : null,
    step.review && step.review.rounds > 0 ? t("workflows.review.rounds", { count: step.review.rounds }) : null,
    step.resumed_from ? t("workflows.reused") : null,
  ].filter(Boolean);
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="min-w-0 truncate text-sm font-medium" title={step.step}>{name}</span>
        <WorkflowStepStatusBadge step={step} confirm={confirm} asking={asking} />
        <span className="text-muted-fg text-xs tabular-nums">{notes.join(" · ")}</span>
        {(step.review?.task || step.task || (remote?.task && there !== null)) && (
          <span className="ms-auto flex gap-3">
            {step.review?.task && (
              <Link to="/tasks/$taskId" params={{ taskId: step.review.task }} search={(s) => validateRootSearch(s)} aria-label={t("workflows.review.openOf", { name })}
                className={cx(LINK, "text-xs")}>
                {t("workflows.review.open")}
              </Link>
            )}
            {step.task && (
              <Link to="/tasks/$taskId" params={{ taskId: step.task }} search={(s) => validateRootSearch(s)} aria-label={t("workflows.openTaskOf", { name })}
                className={cx(LINK, "text-xs")}>
                {t("workflows.openTask")}
              </Link>
            )}
            {remote && there !== null && <RemoteStepLink remote={remote} label={t("workflows.remote.openOf", { name, machine: remote.machine_name })}>{t("workflows.remote.open")}</RemoteStepLink>}
          </span>
        )}
      </div>
      {remote && <RemoteStep step={step} remote={remote} name={name} there={there} />}
      {step.waiting && (step.status === "pending" || step.status === "running") && <p className="text-muted-fg text-xs wrap-anywhere">{t("workflows.remote.waiting", { reason: step.waiting })}</p>}
      {question && step.status === "running" && (
        <p className="text-waiting flex flex-wrap items-center gap-x-2 text-xs">
          {t("workflows.question")}
          <Link to="/tasks/$taskId" params={{ taskId: question }} search={(s) => validateRootSearch(s)} aria-label={t("workflows.questionOf", { name })} className={LINK}>
            {t("workflows.questionOpen")}
          </Link>
        </p>
      )}
      {step.error && <p className={cx("text-xs wrap-anywhere", step.status === "failed" ? "text-failed" : "text-muted-fg")}>{step.cause ? causeText(t, step.cause) : step.error}</p>}
      {!step.ask && step.review?.form && (expanded || !step.review.form.approved) && <ReviewFormCard form={step.review.form} />}
      {!confirm && !step.ask && step.output?.trim() && (
        <Collapsible open={expanded} onOpenChange={setExpanded}>
          <CollapsibleTrigger aria-label={t("workflows.answerOf", { name })} className="group text-muted-fg hover:text-fg h-auto w-fit gap-1 border-transparent bg-transparent p-0 text-xs shadow-none">
            <span>{t(step.truncated ? "workflows.answerCut" : "workflows.answer")}</span>
            <ChevronDownIcon aria-hidden className="size-3.5 transition-transform group-aria-expanded:rotate-180 motion-reduce:transition-none" />
          </CollapsibleTrigger>
          <CollapsiblePanel><div className="pt-1.5"><StepOutput step={step} list={list} /></div></CollapsiblePanel>
        </Collapsible>
      )}
    </div>
  );
}

/** O gasto e os tokens numa linha; sem custo conhecido, só os tokens. */
function usageText(t: TFunction, { cost, tokens }: NonNullable<ReturnType<typeof runUsage>>, mode: CostDisplay): string {
  return [costText(cost, mode), tokens > 0 ? t("workflows.tokens", { count: tokens, value: compact(tokens) }) : null].filter(Boolean).join(" · ");
}

/** Quem pediu a execução; o agendamento, o bot e a conversa do assistente, com o link. */
function RunOrigin({ run }: { run: WorkflowRun }) {
  const { t } = useTranslation();
  const bots = useBots(run.origin === "bot").data;
  const schedules = useSchedules(run.origin === "schedule").data;
  // O assistente roda em nome do usuário: a conversa que pediu é só o id.
  if (run.origin === "user" && run.origin_id) {
    return <Link to="/chat/$taskId" params={{ taskId: run.origin_id }} search={(s) => validateRootSearch(s)} className={LINK}>{t("workflows.origin.conversation")}</Link>;
  }
  if (!run.origin || run.origin === "user") return null;
  const bot = bots?.find((b) => b.id === run.origin_id);
  if (bot) return <Link to="/bots/$botId" params={{ botId: bot.id }} search={(s) => validateRootSearch(s)} className={LINK}>{t("workflows.origin.botNamed", { name: bot.name })}</Link>;
  const schedule = schedules?.find((s) => s.id === run.origin_id);
  if (schedule) return <Link to="/schedules" search={(s) => validateRootSearch(s)} className={LINK}>{t("workflows.origin.scheduleNamed", { name: schedule.name })}</Link>;
  return <span>{t(`workflows.origin.${run.origin}`)}</span>;
}

/** O trabalho isolado que a execução deixou para revisar: mesclar é na tarefa dona da worktree. */
function IsolatedWork({ owner }: { owner: string }) {
  const { t } = useTranslation();
  const task = useTask(owner).data;
  if (task?.status !== "review") return null;
  return (
    <p className="border-line flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3 text-sm">
      <span className="flex items-center gap-2"><GitMergeIcon aria-hidden className="text-review size-4 shrink-0" /> {t("workflows.isolatedWork")}</span>
      <Button className={cx(PRIMARY, "no-underline")} render={<Link to="/tasks/$taskId" params={{ taskId: owner }} search={(s) => validateRootSearch(s)} />}>
        {t("workflows.review")}
      </Button>
    </p>
  );
}
