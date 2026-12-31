import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { InboxIcon } from "lucide-react";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import type { PendingApproval, Project, Task, WorkflowRunItem } from "@/api";
import { AnswerRow, ApprovalRow, FailedRow, WorkflowRow } from "@/components/attention/AnswerRows";
import { AttentionSection } from "@/components/attention/AttentionSection";
import { ReviewSection } from "@/components/attention/ReviewSection";
import { attentionKind, attentionSections } from "@/lib/attention";
import { usePendingApprovals } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { useChats, useChatSubtasks, useProjects, useTasks } from "@/lib/daemon";
import { useWorkflowRuns } from "@/lib/daemon/workflows";
import { useDismissedAttention } from "@/lib/dismissed-attention";
import { count } from "@/lib/format";
import { attentionTaskKey, attentionTaskStamp, isTaskDismissed } from "@/lib/home-tasks";
import { projectOf } from "@/lib/projects";
import { useScope } from "@/lib/workspaces";
import { OPEN_RUNS, WORKFLOW_RUN_META } from "@/lib/workflows";
import { PlainButton } from "@/components/PlainButton";

const NO_RUNS: WorkflowRunItem[] = [];
const NO_TASKS: Task[] = [];
const NO_PROJECTS: Project[] = [];
const NO_APPROVALS: PendingApproval[] = [];

/**
 * Inbox único de "Aguardando você" no cabeçalho, em três partes: o que espera uma resposta (perguntas e pedidos do assistente, dos bots e
 * da orquestração, que se respondem ali mesmo, bloqueios e workflows parados numa confirmação), as falhas e as revisões de worktree,
 * juntas por lote. Os chats (os 30 mais recentes) e o que eles delegaram entram pelos mesmos motivos. A tarefa de um
 * workflow que ainda roda só entra se perguntar: o resto é trabalho de um passo seguinte, e não da pessoa.
 */
export function AttentionButton() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const scope = useScope();
  const { includes } = scope;
  const { data: tasks = NO_TASKS } = useTasks(true, scope.param);
  const { data: chats = NO_TASKS } = useChats(true, scope.param);
  const { data: delegated = NO_TASKS } = useChatSubtasks();
  const { data: projects = NO_PROJECTS } = useProjects();
  const { data: openRuns = NO_RUNS } = useWorkflowRuns(OPEN_RUNS);
  const [dismissed, setDismissed] = useDismissedAttention();
  const waiting = openRuns.filter((run) => run.status === "waiting_human" && scope.includes(run.project));
  const { data: pending = NO_APPROVALS } = usePendingApprovals();

  const inScope = useCallback((task: Task) => includes(projectOf(task.origin_dir ?? task.cwd, projects)?.id), [includes, projects]);
  const known = useMemo(
    () => [...new Map([...tasks, ...chats, ...delegated.filter(inScope)].map((task) => [task.id, task])).values()],
    [tasks, chats, delegated, inScope],
  );
  const approvals = useMemo(() => {
    // A tarefa vem na lista como estava quando ela foi lida; a do cache diz se o bot já parou.
    const live = new Map(known.map((task) => [task.id, task]));
    return pending.filter(({ task }) => inScope(task)).map(({ task, actions }) => ({ task: live.get(task.id) ?? task, actions }));
  }, [pending, known, inScope]);
  const candidates = useMemo(() => {
    const running = new Set(openRuns.map((run) => run.id));
    // A falha que já foi reenviada não espera mais nada, como na visão geral.
    const retried = new Set(known.map((task) => task.retry_of));
    // A entrega de quem pediu algo já está à vista na linha do pedido.
    const asking = new Set(approvals.map(({ task }) => task.id));
    return known.filter((task) => {
      const kind = attentionKind(task);
      if (!kind || (kind === "failed" && retried.has(task.id)) || (kind === "review" && asking.has(task.id))) return false;
      return kind === "permission" || kind === "question" || !running.has(task.meta?.[WORKFLOW_RUN_META] ?? "");
    });
  }, [known, openRuns, approvals]);
  const { answer, failed, review } = useMemo(
    () => attentionSections(candidates.filter((task) => !isTaskDismissed(dismissed, task))),
    [candidates, dismissed],
  );
  const hidden = candidates.filter((task) => isTaskDismissed(dismissed, task));

  const answers = waiting.length + approvals.length + answer.length;
  const now = answers + failed.length;
  const total = now + review.length;
  const alarming = failed.length > 0 || answer.some((item) => item.kind === "blocked");
  const label = total > 0 ? t("attention.count", { count: total }) : t("attention.title");
  const summary = [
    answers > 0 && `${t("attention.section.answer")}: ${count(answers)}`,
    failed.length > 0 && `${t("attention.section.failed")}: ${count(failed.length)}`,
    review.length > 0 && `${t("attention.section.review")}: ${count(review.length)}`,
  ].filter(Boolean).join(" · ");

  const close = () => setOpen(false);
  const dismiss = (list: readonly Task[]) =>
    setDismissed({ ...dismissed, ...Object.fromEntries(list.map((task) => [attentionTaskKey(task.id), attentionTaskStamp(task)])) });
  const restore = () => {
    const keys = new Set(hidden.map((task) => attentionTaskKey(task.id)));
    setDismissed(Object.fromEntries(Object.entries(dismissed).filter(([key]) => !keys.has(key))));
  };

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label={label}
        title={summary || label}
        className="text-muted-fg hover:text-fg relative gap-1.5 border-transparent bg-transparent px-2 shadow-none aria-expanded:bg-muted"
      >
        <InboxIcon aria-hidden className={cx("size-4", now > 0 && (alarming ? "text-failed" : "text-waiting"))} />
        {now > 0 && (
          <span className={cx("rounded-pill px-1.5 text-xs font-medium tabular-nums", alarming ? "bg-failed/15 text-failed" : "bg-waiting/15 text-waiting")}>
            {count(now)}
          </span>
        )}
        {review.length > 0 && (
          <span className="bg-muted text-muted-fg rounded-pill px-1.5 text-xs font-medium tabular-nums">{count(review.length)}</span>
        )}
      </PopoverTrigger>
      <PopoverContent className="flex w-[30rem] max-w-[94vw] flex-col gap-2">
        <PopoverTitle className="px-1">{t("attention.title")}</PopoverTitle>
        {total === 0 ? (
          <p className="text-muted-fg px-1 py-2 text-xs">{t("attention.empty")}</p>
        ) : (
          <div className="-mx-1 flex max-h-[70vh] flex-col gap-3 overflow-y-auto px-1">
            {answers > 0 && (
              <AttentionSection title={t("attention.section.answer")} total={answers}>
                {waiting.map((run) => <WorkflowRow key={run.id} run={run} onOpen={close} />)}
                {approvals.map(({ task, actions }) => <ApprovalRow key={`approval-${task.id}`} task={task} actions={actions} onOpen={close} />)}
                {answer.map(({ task, kind }) => <AnswerRow key={task.id} task={task} kind={kind} onOpen={close} onDismiss={() => dismiss([task])} />)}
              </AttentionSection>
            )}
            {failed.length > 0 && (
              <AttentionSection title={t("attention.section.failed")} total={failed.length} onDismissAll={() => dismiss(failed)}>
                {failed.map((task) => <FailedRow key={task.id} task={task} onOpen={close} onDismiss={() => dismiss([task])} />)}
              </AttentionSection>
            )}
            {review.length > 0 && <ReviewSection tasks={review} known={known} open={open} onOpen={close} onDismiss={dismiss} />}
          </div>
        )}
        {hidden.length > 0 && (
          <PlainButton onClick={restore} className="text-muted-fg hover:text-fg cursor-pointer self-start px-1 text-xs hover:underline">
            {t("home.restoreDismissed", { count: hidden.length })}
          </PlainButton>
        )}
      </PopoverContent>
    </Popover>
  );
}
