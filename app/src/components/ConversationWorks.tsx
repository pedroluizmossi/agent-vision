// O andamento do que esta conversa chamou: as tarefas que delegou e as execuções de workflow que pediu, acima do campo.
import { useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ArrowUpRightIcon, ChevronRightIcon, ListChecksIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { isIdle, type Project, type Task, type WorkflowRunDetail, type WorkflowRunItem, type WorkflowStepRun } from "@/api";
import { isAssistantConversation, planLeads, showsAssistantActions, useAssistantActions } from "@/lib/assistant";
import { panelsAsText } from "@/lib/agent-panel-text";
import { conversationRoute } from "@/lib/chats";
import { useProjects, useTaskEvents, useTaskTree } from "@/lib/daemon";
import { useWorkflowRun, useWorkflowRuns } from "@/lib/daemon/workflows";
import { useDismissedAttention } from "@/lib/dismissed-attention";
import { duration } from "@/lib/format";
import { homeTitle, waitsPermission } from "@/lib/home-tasks";
import { projectOf } from "@/lib/projects";
import { createTranscript, updateTranscript } from "@/lib/transcript";
import { planOf, visiblePlan } from "@/lib/plan";
import { cx } from "@/lib/cx";
import { causeText } from "@/lib/workflow-text";
import { readWorkflow } from "@/lib/workflow-doc";
import { groupSteps, runTitle } from "@/lib/workflows";
import { useNow } from "@/hooks/use-now";
import { NowLine } from "./NowLine";
import { StatusBadge } from "./StatusBadge";
import { FOLD_DONE, FoldDone, StepBox, StepLine, useScrollToNow, type StepState } from "./StepBox";
import { runLink } from "./workflows/OriginRuns";
import { WorkflowRunStatusBadge, WorkflowStepStatusBadge } from "./workflows/WorkflowStatus";
import { conversationWorks, type ConversationRunWork, type ConversationWork } from "@/lib/conversation-works";

/** Os trabalhos desta conversa, numa caixa acima do campo. Sem trabalho, não desenha nada. */
export function ConversationWorks({ task, open, onOpenChange, onDismissed, onPresenceChange }: {
  task: Task;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onDismissed?: () => void;
  /** Diz ao `Composer` se a caixa está na tela: só com trabalho aberto ela cobre o plano. */
  onPresenceChange?: (present: boolean) => void;
}) {
  const { t } = useTranslation();
  const tree = useTaskTree(task).data;
  const assistant = isAssistantConversation(task);
  const runs = useWorkflowRuns({ origin: task.id, limit: 20 }, assistant).data;
  const actions = useAssistantActions(task.id, showsAssistantActions(task));
  const actionsLoading = showsAssistantActions(task) && actions.isLoading;
  const [dismissed, setDismissed] = useDismissedAttention();
  const projects = useProjects().data;
  const input = useMemo(() => ({
    task,
    tree: actionsLoading ? [] : tree,
    runs,
    leads: actionsLoading ? [] : planLeads(actions.data ?? []),
    dismissed,
  }), [task, tree, runs, actionsLoading, actions.data, dismissed]);
  // O prazo da falha anda de minuto em minuto; aberta a caixa, o tempo do que roda anda de segundo em segundo.
  const coarse = useNow(60_000);
  const base = useMemo(() => conversationWorks({ ...input, now: coarse }), [input, coarse]);
  const live = open && base.some((work) => work.group !== "failed");
  const now = useNow(live ? 1000 : 60_000);
  const works = useMemo(() => (live ? conversationWorks({ ...input, now }) : base), [input, live, now, base]);
  const present = works.length > 0;
  useLayoutEffect(() => { onPresenceChange?.(present); }, [present, onPresenceChange]);
  // A escolha vale até aquele trabalho sair; `null`: todos fechados; sem escolha, o primeiro abre.
  const [selected, setSelected] = useState<{ task: string; id: string | null | undefined }>({ task: task.id, id: undefined });
  const picked = selected.task === task.id ? selected.id : undefined;
  const openWork = picked === null ? undefined : works.find((work) => work.id === picked) ?? works[0];
  const choose = (id: string | null) => setSelected({ task: task.id, id });
  const rootRef = useRef<HTMLElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const skipRestore = useRef(false);
  const counts = useMemo(() => ({
    running: works.filter((work) => work.group === "running").length,
    waiting: works.filter((work) => work.group === "waiting").length,
    failed: works.filter((work) => work.group === "failed").length,
  }), [works]);
  const firstRun = works.find((work): work is ConversationRunWork => work.kind === "run");
  const attention = [
    counts.waiting ? t("works.waiting", { count: counts.waiting }) : null,
    counts.failed ? t("works.failed", { count: counts.failed }) : null,
  ].filter(Boolean).join(" · ");

  const restoreFocus = () => {
    if (skipRestore.current) return;
    requestAnimationFrame(() => {
      const root = rootRef.current;
      const target = root?.querySelector<HTMLElement>('[data-work-trigger][aria-expanded="true"]')
        ?? root?.querySelector<HTMLElement>("[data-work-trigger]")
        ?? root?.querySelector<HTMLElement>("[data-step-trigger]");
      if (target) target.focus();
      else onDismissed?.();
    });
  };
  const dismiss = (work: ConversationWork, focusField: boolean) => {
    if (work.group !== "failed") return;
    skipRestore.current = true;
    setDismissed({ ...dismissed, [work.key]: work.stamp });
    if (focusField) onDismissed?.();
    requestAnimationFrame(() => { skipRestore.current = false; });
  };

  if (works.length === 0) return null;
  return (
    <StepBox box="works" label={t("works.title")} rootRef={rootRef} open={open} onOpenChange={onOpenChange}
      action={<span role="status" className="sr-only">{attention}</span>}
      trigger={<span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-1.5 gap-y-0.5">
        <ListChecksIcon aria-hidden className="size-3.5 shrink-0" />
        <span className="text-fg/80 min-w-0 max-w-full truncate font-medium">{t("works.title")}</span>
        {counts.running > 0 && <span className="shrink-0">· {t("works.running", { count: counts.running })}</span>}
        {counts.waiting > 0 && <span className="text-waiting shrink-0">· {t("works.waiting", { count: counts.waiting })}</span>}
        {counts.failed > 0 && <span className="text-failed shrink-0">· {t("works.failed", { count: counts.failed })}</span>}
        {!open && firstRun && <CollapsedStep run={firstRun.run} />}
        <span aria-hidden className="ms-auto shrink-0 ps-2 underline-offset-2 group-hover:underline">{t(open ? "assistant.actions.minimize" : "plan.expand")}</span>
      </span>}>
      <div ref={scrollRef} className="max-h-[min(14rem,30vh)] overflow-y-auto overscroll-y-contain py-1">
        <ul className="flex flex-col">
          {works.map((work) => (
            <WorkRow key={work.id} work={work} now={now} projects={projects} scrollRef={scrollRef}
              open={openWork?.id === work.id}
              onOpenChange={(next) => choose(next ? work.id : null)}
              onDismiss={(focusField) => dismiss(work, focusField)}
              onShortcut={() => dismiss(work, false)}
              onFocusLost={restoreFocus} />
          ))}
        </ul>
      </div>
    </StepBox>
  );
}

/** Um trabalho: a linha que abre e fecha e, aberto, os passos, a atividade ou a falha. */
function WorkRow({ work, now, projects, scrollRef, open, onOpenChange, onDismiss, onShortcut, onFocusLost }: {
  work: ConversationWork;
  now: number;
  projects: Project[] | undefined;
  scrollRef: RefObject<HTMLDivElement | null>;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onDismiss: (focusField: boolean) => void;
  onShortcut: () => void;
  onFocusLost: () => void;
}) {
  const { t } = useTranslation();
  const row = useRef<HTMLLIElement>(null);
  // O trabalho que some sozinho só leva o foco se ele estava nesta linha.
  useLayoutEffect(() => () => {
    if (row.current?.contains(document.activeElement)) onFocusLost();
  }, []);
  const title = work.kind === "task" ? homeTitle(work.task) : runTitle(work.run);
  const project = work.kind === "task"
    ? projectOf(work.task.origin_dir ?? work.task.cwd, projects ?? [])?.name
    : projects?.find((one) => one.id === work.run.project)?.name;
  const time = work.kind === "task"
    ? work.task.status !== "queued" && work.task.started_at ? duration(work.task, now) : null
    : work.run.started_at ? duration(work.run, now) : null;
  const progress = work.kind === "run"
    ? t("workflows.progress", { done: work.run.progress.done + work.run.progress.failed, total: work.run.progress.total })
    : null;
  const openLabel = t("works.open", { title });
  return (
    <li ref={row} data-work-id={work.id}>
      <Collapsible open={open} onOpenChange={onOpenChange}>
        <div className="flex items-start">
          <CollapsibleTrigger data-work-trigger=""
            className="group hover:bg-muted/60 flex h-auto min-w-0 flex-1 items-start gap-2 border-0 bg-transparent px-3 py-1.5 text-start text-xs">
            <ChevronRightIcon aria-hidden className="text-muted-fg mt-0.5 size-3.5 shrink-0 group-data-open:rotate-90" />
            <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-1.5 gap-y-0.5">
              <span className="text-fg min-w-0 max-w-full truncate font-medium" title={title}>{title}</span>
              {project && <><Dot /><span className="text-muted-fg min-w-0 truncate">{project}</span></>}
              <Dot />
              <span className="shrink-0">{work.kind === "task" ? <StatusBadge status={work.task.status} /> : <WorkflowRunStatusBadge run={work.run} />}</span>
              {progress && <><Dot /><span className="text-muted-fg shrink-0 tabular-nums">{progress}</span></>}
              {time && <><Dot /><span className="text-muted-fg shrink-0 tabular-nums">{time}</span></>}
            </span>
          </CollapsibleTrigger>
          {work.kind === "task" ? (
            <Link to={conversationRoute(work.task)} params={{ taskId: work.task.id }} search={(s) => s}
              aria-label={openLabel} title={openLabel} onClick={onShortcut}
              className="text-muted-fg hover:text-primary mt-1 grid size-6 shrink-0 place-items-center rounded-md no-underline">
              <ArrowUpRightIcon aria-hidden className="size-3.5" />
            </Link>
          ) : (
            <Link {...runLink(work.run.id)} aria-label={openLabel} title={openLabel} onClick={onShortcut}
              className="text-muted-fg hover:text-primary mt-1 grid size-6 shrink-0 place-items-center rounded-md no-underline">
              <ArrowUpRightIcon aria-hidden className="size-3.5" />
            </Link>
          )}
          {work.group === "failed" && (
            <Button aria-label={t("works.dismiss", { title })} title={t("works.dismiss", { title })}
              onClick={() => onDismiss(true)}
              className="text-muted-fg hover:text-fg mt-1 mr-1.5 size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none">
              <XIcon aria-hidden className="size-3.5" />
            </Button>
          )}
        </div>
        <CollapsiblePanel>
          {open && (work.kind === "run" ? <RunBody run={work.run} scrollRef={scrollRef} /> : <TaskBody task={work.task} scrollRef={scrollRef} />)}
        </CollapsiblePanel>
      </Collapsible>
    </li>
  );
}

function Dot() {
  return <span aria-hidden className="text-muted-fg shrink-0">·</span>;
}

/** Recolhida, a caixa mostra o passo atual do primeiro workflow da lista. */
function CollapsedStep({ run }: { run: WorkflowRunItem }) {
  const detail = useWorkflowRun(run.id).data;
  if (!detail) return null;
  const doc = readWorkflow(detail.run.source ?? run.source ?? "");
  const names = new Map(doc.steps.map((step) => [step.id, step.label]));
  const current = detail.steps.find((step) => step.status === "running");
  if (!current) return null;
  const base = current.step.replace(/\[\d+\]$/, "");
  const name = names.get(base) ?? names.get(current.step) ?? base;
  return <span className="text-muted-fg min-w-0 truncate">· {name}</span>;
}

const stepState = (step: Pick<WorkflowStepRun, "status" | "ask" | "question">): StepState => {
  if (step.ask || (step.question && step.status === "running")) return "waiting";
  if (step.status === "succeeded") return "completed";
  if (step.status === "running") return "in_progress";
  if (step.status === "failed") return "failed";
  if (step.status === "skipped") return "skipped";
  if (step.status === "cancelled") return "cancelled";
  return "pending";
};

/** O estado de um passo, ou do laço inteiro quando ele tem itens. */
const runStepState = (step: WorkflowStepRun, items: readonly WorkflowStepRun[]): StepState => {
  if (items.length === 0) return stepState(step);
  const ended = items.filter((item) => item.status !== "pending" && item.status !== "running").length;
  if (items.some((item) => item.ask || (item.question && item.status === "running"))) return "waiting";
  if (items.some((item) => item.status === "failed")) return "failed";
  if (items.some((item) => item.status === "running")) return "in_progress";
  return ended === items.length ? "completed" : "pending";
};

/** O corpo de uma execução aberta: os passos, as confirmações e as perguntas que esperam você. */
function RunBody({ run, scrollRef }: { run: WorkflowRunItem; scrollRef: RefObject<HTMLDivElement | null> }) {
  const { t } = useTranslation();
  const detail = useWorkflowRun(run.id);
  if (detail.isLoadingError) {
    return (
      <p className="text-muted-fg flex flex-wrap items-center gap-2 px-3 pb-2.5 ps-8 text-xs">
        {t("works.stepsError")}
        <Link {...runLink(run.id)} aria-label={t("works.open", { title: runTitle(run) })}
          className="text-primary inline-flex underline-offset-2 hover:underline">
          <ArrowUpRightIcon aria-hidden className="size-3.5" />
        </Link>
      </p>
    );
  }
  if (detail.isPending) {
    return <p role="status" className="av-shimmer text-muted-fg px-3 pb-2.5 ps-8 text-xs">{t("workflows.loading")}</p>;
  }
  return <LoadedRun run={run} detail={detail.data} scrollRef={scrollRef} />;
}

function LoadedRun({ run, detail, scrollRef }: {
  run: WorkflowRunItem;
  detail: WorkflowRunDetail;
  scrollRef: RefObject<HTMLDivElement | null>;
}) {
  const { t } = useTranslation();
  const doc = useMemo(() => readWorkflow(detail.run.source ?? run.source ?? ""), [detail.run.source, run.source]);
  const names = new Map(doc.steps.map((step) => [step.id, step.label]));
  const confirms = new Set(doc.steps.filter((step) => step.type === "confirm").map((step) => step.id));
  const nameOf = (id: string) => names.get(id.replace(/\[\d+\]$/, "")) ?? names.get(id) ?? id;
  const groups = groupSteps(detail.steps);
  const entries = groups.map(({ step, items }) => ({
    step, items, name: nameOf(step.step), confirm: confirms.has(step.step), state: runStepState(step, items),
  }));
  const [showDone, setShowDone] = useState(false);
  const leading = entries.findIndex((entry) => entry.state !== "completed");
  const folded = leading >= FOLD_DONE ? leading : 0;
  const waiting = entries.findIndex((entry) => entry.state === "waiting");
  const active = entries.findIndex((entry) => entry.state === "in_progress");
  useScrollToNow(scrollRef, (waiting >= 0 ? waiting : active) * 2 + (waiting >= 0 ? 1 : 0));
  return (
    <div className="flex flex-col gap-1 px-3 pb-2.5 ps-8">
      {detail.run.error && (
        <p className="text-failed text-xs wrap-anywhere">
          {detail.run.cause ? causeText(t, detail.run.cause, nameOf) : detail.run.error}
        </p>
      )}
      <ol className="flex flex-col gap-1">
        {folded > 0 && <FoldDone count={folded} open={showDone} onToggle={() => setShowDone(!showDone)} />}
        {entries.map((entry, i) => {
          if (i < folded && !showDone) return null;
          const { step, items } = entry;
          return (
            <li key={step.step} className="flex flex-col gap-1">
              <RunStepLine step={step} items={items} name={entry.name} confirm={entry.confirm} state={entry.state} />
              {[step, ...items].map((one) => (
                <StepExtras key={`${one.step}:${one.round}`} step={one} run={detail.run.id} nameOf={nameOf} />
              ))}
            </li>
          );
        })}
      </ol>
    </div>
  );
}

function RunStepLine({ step, items, name, confirm, state }: {
  step: WorkflowStepRun;
  items: readonly WorkflowStepRun[];
  name: string;
  confirm: boolean;
  state: StepState;
}) {
  const { t } = useTranslation();
  if (items.length === 0) {
    const trailing = state === "pending" || state === "completed" ? undefined : <WorkflowStepStatusBadge step={step} confirm={confirm} />;
    return <StepLine as="div" status={state} trailing={trailing && <span className="ms-auto shrink-0">{trailing}</span>}>{name}</StepLine>;
  }
  const ended = items.filter((item) => item.status !== "pending" && item.status !== "running").length;
  const waiting = items.find((item) => item.ask || (item.question && item.status === "running"));
  return (
    <StepLine as="div" status={state} trailing={
      <span className="text-muted-fg ms-auto flex shrink-0 items-center gap-2 tabular-nums">
        {waiting && <WorkflowStepStatusBadge step={{ status: waiting.status, ask: waiting.ask ?? { message: "" } }} />}
        <span aria-label={t("workflows.items", { name })}>{ended}/{items.length}</span>
      </span>
    }>{name}</StepLine>
  );
}

/** A confirmação ou a pergunta que o passo espera, e o erro que o fez falhar. */
function StepExtras({ step, run, nameOf }: {
  step: WorkflowStepRun;
  run: string;
  nameOf: (id: string) => string;
}) {
  const { t } = useTranslation();
  return (
    <>
      {step.ask && (
        <div className="border-waiting/60 bg-waiting/5 flex flex-col gap-1.5 rounded-md border p-2 text-xs">
          <p className="line-clamp-3 break-words whitespace-pre-line">{step.ask.message}</p>
          <Button className="self-start" render={<Link {...runLink(run)} />}>{t("works.review")}</Button>
        </div>
      )}
      {step.question && step.status === "running" && (
        <div className="border-waiting/60 bg-waiting/5 flex flex-col gap-1.5 rounded-md border p-2 text-xs">
          <p className="text-waiting">{t("workflows.question")}</p>
          <Button className="self-start" render={<Link {...runLink(run)} />}>{t("works.answer")}</Button>
        </div>
      )}
      {step.error && (
        <p className={cx("text-xs wrap-anywhere", step.status === "failed" ? "text-failed" : "text-muted-fg")}>
          {step.cause ? causeText(t, step.cause, nameOf) : step.error}
        </p>
      )}
    </>
  );
}

/** O corpo de uma tarefa aberta: o plano, a última atividade, a permissão ou a falha. */
function TaskBody({ task, scrollRef }: { task: Task; scrollRef: RefObject<HTMLDivElement | null> }) {
  const { t } = useTranslation();
  const events = useTaskEvents(task.id).data;
  const running = !isIdle(task.status);
  // Um montador por tarefa, como o da conversa: só os eventos novos são processados.
  const transcript = useMemo(() => createTranscript(), [task.id]);
  const messages = useMemo(
    () => updateTranscript(transcript, task, events ?? []),
    [transcript, task.prompt, task.created_at, events],
  );
  const plan = useMemo(() => planOf(messages, { task }), [messages, task]);
  const shown = visiblePlan(plan, task, running);
  useScrollToNow(scrollRef, shown ? shown.items.findIndex((item) => item.status === "in_progress") : -1);
  const answer = waitsPermission(task)
    ? <Button className="text-xs" render={<Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => s} />}>{t("works.answer")}</Button>
    : null;
  const summary = task.status === "failed" && task.summary ? panelsAsText(task.summary).trim() : "";
  const failure = task.status === "failed" && (
    <div className="flex flex-col gap-1">
      <StatusBadge status={task.status} />
      {summary && <p className="text-muted-fg line-clamp-3 text-xs break-words whitespace-pre-line">{summary}</p>}
    </div>
  );
  if (shown) {
    const ended = shown.phase === "ended";
    return (
      <>
        <ol aria-label={t("plan.list")} className="flex flex-col gap-1 px-3 pb-2.5 ps-8">
          {shown.items.map((item, i) => (
            <StepLine key={`${i}:${item.text}`} status={ended && item.status !== "completed" ? "unmarked" : item.status}>{item.text}</StepLine>
          ))}
        </ol>
        {failure && <div className="px-3 pb-2.5 ps-8">{failure}</div>}
        {answer && <div className="px-3 pb-2.5 ps-8">{answer}</div>}
      </>
    );
  }
  if (answer) return <div className="px-3 pb-2.5 ps-8">{answer}</div>;
  if (failure) return <div className="px-3 pb-2.5 ps-8">{failure}</div>;
  if (task.status === "running" || task.status === "waiting") {
    return <div className="px-3 pb-2.5 ps-8"><NowLine task={task} lines /></div>;
  }
  if (task.status === "queued" || task.status === "blocked") {
    return <div className="px-3 pb-2.5 ps-8"><StatusBadge status={task.status} /></div>;
  }
  return null;
}
