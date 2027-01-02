import { useTranslation } from "react-i18next";
import type { TaskStatus, WorkflowDiagnostic, WorkflowRun, WorkflowRunStatus, WorkflowStepRun } from "@/api";
import { STATUS_TEXT, StatusDot } from "@/components/StatusBadge";
import { cx } from "@/lib/cx";
import { runStatus } from "@/lib/workflows";
import { PlainButton } from "@/components/PlainButton";

// A execução e os passos usam as cores e as formas dos estados das tarefas, com o texto do workflow.
export const RUN_LOOK: Record<WorkflowRunStatus, TaskStatus> = {
  running: "running",
  waiting_human: "waiting",
  succeeded: "completed",
  failed: "failed",
  cancelled: "cancelled",
};
const STEP_LOOK: Record<WorkflowStepRun["status"], TaskStatus> = {
  pending: "queued",
  running: "running",
  succeeded: "completed",
  failed: "failed",
  skipped: "queued",
  cancelled: "cancelled",
};

function Status({ look, label }: { look: TaskStatus; label: string }) {
  return (
    <span className={cx("inline-flex items-center gap-1.5 text-xs font-medium whitespace-nowrap", STATUS_TEXT[look])}>
      <StatusDot status={look} /> {label}
    </span>
  );
}

export function WorkflowRunStatusBadge({ run }: { run: Pick<WorkflowRun, "status" | "waiting_since"> }) {
  const { t } = useTranslation();
  const status = runStatus(run);
  return <Status look={RUN_LOOK[status]} label={t(`workflows.status.${status}`)} />;
}

/** O estado de um passo; o da confirmação diz se ela espera você ou o que você respondeu. */
export function WorkflowStepStatusBadge({ step, confirm = false, asking = false }: {
  step: Pick<WorkflowStepRun, "status" | "ask" | "question">;
  confirm?: boolean;
  /** A tarefa do passo em outra máquina espera você. */
  asking?: boolean;
}) {
  const { t } = useTranslation();
  if (asking || step.ask || (step.question && step.status === "running")) return <Status look="waiting" label={t("workflows.step.waiting_human")} />;
  const answered = confirm && (step.status === "succeeded" || step.status === "failed");
  return <Status look={STEP_LOOK[step.status]} label={t(answered ? `workflows.confirm.${step.status}` : `workflows.step.${step.status}`)} />;
}

const SEVERITY = { error: "text-failed", warning: "text-cancelled", hint: "text-muted-fg" } as const;

/** Os problemas que o daemon achou no texto: a linha, o que é e como consertar. Com `onOpen`, cada um leva à linha. */
export function WorkflowProblems({ problems, limit = problems.length, onOpen }: {
  problems: readonly WorkflowDiagnostic[];
  limit?: number;
  onOpen?: (problem: WorkflowDiagnostic) => void;
}) {
  const { t } = useTranslation();
  if (problems.length === 0) return null;
  const text = (problem: WorkflowDiagnostic) => (
    <>
      {problem.line > 0 && <><span className="tabular-nums">{t("workflows.line", { line: problem.line })}</span>{" "}</>}
      <span className={SEVERITY[problem.severity]}>{problem.message}</span>
      {problem.fix && <>{" "}<span className="text-muted-fg">{problem.fix}</span></>}
    </>
  );
  return (
    <ul aria-label={t("workflows.problems")} className="flex flex-col gap-1 text-xs">
      {problems.slice(0, limit).map((problem, i) => (
        <li key={`${problem.path}:${problem.code}:${i}`} className="wrap-anywhere">
          {onOpen ? <PlainButton className="hover:bg-muted w-full rounded-sm px-1 text-start" onClick={() => onOpen(problem)}>{text(problem)}</PlainButton> : text(problem)}
        </li>
      ))}
      {problems.length > limit && <li className="text-muted-fg">{t("workflows.moreProblems", { count: problems.length - limit })}</li>}
    </ul>
  );
}
