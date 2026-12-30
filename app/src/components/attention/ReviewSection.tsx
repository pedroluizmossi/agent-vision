import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRightIcon } from "lucide-react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { Project, Task, WorktreeCheck } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { Ago } from "@/components/LiveTime";
import { TaskFace } from "@/components/TaskFace";
import { reviewBatches, type ReviewBatch } from "@/lib/attention";
import { cx } from "@/lib/cx";
import { useProjects, useWorktreeChecks } from "@/lib/daemon";
import { count } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { mergeBlock, needsFix } from "@/lib/review-queue";
import { taskName } from "@/lib/task-name";
import { toolWindows } from "@/lib/tool-windows";
import { AttentionSection } from "./AttentionSection";
import { AttentionLine, DismissButton, Dot } from "./AttentionLine";
import { useOpenTask, useTaskProject } from "./AnswerRows";
import { PlainButton } from "@/components/PlainButton";

const NO_PROJECTS: Project[] = [];
/** Até aqui a lista inteira cabe à vista, e os lotes já nascem abertos. */
const OPEN_UP_TO = 5;

type Checks = ReadonlyMap<string, WorktreeCheck>;

/** As worktrees para revisar, juntas por lote. A conferência do merge só é pedida com a caixa aberta. */
export function ReviewSection({ tasks, known, open, onOpen, onDismiss }: {
  tasks: readonly Task[];
  /** Todas as tarefas à mão: dão nome à conversa que delegou o lote. */
  known: readonly Task[];
  open: boolean;
  onOpen: () => void;
  onDismiss: (tasks: readonly Task[]) => void;
}) {
  const { t } = useTranslation();
  const { data: projects = NO_PROJECTS } = useProjects();
  const { data: checked } = useWorktreeChecks(open);
  const checks = useMemo(() => new Map((checked ?? []).map((item) => [item.task_id, item])), [checked]);
  const batches = useMemo(() => reviewBatches(
    tasks,
    (task) => projectOf(task.origin_dir ?? task.cwd, projects)?.id,
    new Map(known.map((task) => [task.id, taskName(task)])),
  ), [tasks, known, projects]);
  return (
    <AttentionSection
      title={t("attention.section.review")}
      total={tasks.length}
      onDismissAll={() => onDismiss(tasks)}
      actions={(
        <PlainButton onClick={() => { onOpen(); toolWindows.show("review", { focus: true }); }}
          className="text-muted-fg hover:text-fg shrink-0 cursor-pointer text-xs hover:underline">
          {t("attention.openReview")}
        </PlainButton>
      )}
    >
      {batches.map((batch) => batch.title === null
        ? <ReviewRow key={batch.key} task={batch.rows[0]!.task} name={batch.rows[0]!.name} checks={checks} project onOpen={onOpen} onDismiss={onDismiss} />
        : <Batch key={batch.key} batch={batch} title={batch.title} expanded={tasks.length <= OPEN_UP_TO} checks={checks} onOpen={onOpen} onDismiss={onDismiss} />)}
    </AttentionSection>
  );
}

function Batch({ batch, title, expanded, checks, onOpen, onDismiss }: {
  batch: ReviewBatch;
  title: string;
  expanded: boolean;
  checks: Checks;
  onOpen: () => void;
  onDismiss: (tasks: readonly Task[]) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(expanded);
  const project = useTaskProject(batch.rows[0]!.task);
  const blocked = batch.rows.filter(({ task }) => needsFix(mergeBlock(checks.get(task.id)))).length;
  return (
    <li>
      <Collapsible open={open} onOpenChange={setOpen}>
        <div className="flex items-center gap-1">
          <CollapsibleTrigger className="hover:bg-muted h-auto min-w-0 flex-1 justify-start gap-2 border-transparent bg-transparent px-2 py-1.5 text-start text-xs shadow-none">
            <ChevronRightIcon aria-hidden className={cx("text-muted-fg size-5 shrink-0 p-0.5", open && "rotate-90")} />
            <span className="min-w-0 flex-1">
              <span title={title} className="text-fg block truncate text-sm font-medium">{title}</span>
              <span className="text-muted-fg mt-0.5 flex min-w-0 items-center gap-1.5 font-normal">
                <span className="shrink-0">{t("attention.batch", { count: batch.rows.length })}</span>
                {project && <><Dot /><span className="truncate">{project.name}</span></>}
                {blocked > 0 && <><Dot /><span className="text-failed shrink-0">{t("attention.batchBlocked", { count: blocked })}</span></>}
              </span>
            </span>
          </CollapsibleTrigger>
          <DismissButton label={t("attention.dismissBatch", { count: batch.rows.length, title })} onDismiss={() => onDismiss(batch.rows.map(({ task }) => task))} />
        </div>
        <CollapsiblePanel>
          <ul aria-label={title} className="border-line ms-4 flex flex-col border-s ps-1">
            {batch.rows.map(({ task, name }) => <ReviewRow key={task.id} task={task} name={name} checks={checks} onOpen={onOpen} onDismiss={onDismiss} />)}
          </ul>
        </CollapsiblePanel>
      </Collapsible>
    </li>
  );
}

function ReviewRow({ task, name, checks, project: showProject, onOpen, onDismiss }: {
  task: Task;
  name: string;
  checks: Checks;
  project?: boolean;
  onOpen: () => void;
  onDismiss: (tasks: readonly Task[]) => void;
}) {
  const { t } = useTranslation();
  const openTask = useOpenTask(onOpen);
  const project = useTaskProject(task);
  const item = checks.get(task.id);
  const block = mergeBlock(item);
  const title = taskName(task);
  return (
    <li>
      <AttentionLine
        icon={<TaskFace task={task} size="xs" className="mt-0.5 shrink-0" />}
        title={name}
        label={t("attention.open", { title })}
        onOpen={() => openTask(task)}
        meta={<>
          <span className="shrink-0"><Ago iso={task.finished_at ?? task.created_at} /></span>
          {showProject && project && <><Dot /><span className="truncate">{project.name}</span></>}
          {item?.check && item.check.files > 0 && (
            <><Dot /><span className="shrink-0 tabular-nums">
              <span className="text-completed">+{count(item.check.additions)}</span> <span className="text-failed">−{count(item.check.deletions)}</span>
            </span></>
          )}
          {block && block !== "detached" && (
            <><Dot /><span className={cx("truncate", needsFix(block) && "text-failed")}>
              {block === "conflicts" ? t("reviewQueue.conflicts", { branch: item!.check!.target_branch ?? "HEAD" }) : t(`attention.check.${block}`)}
            </span></>
          )}
        </>}
      >
        {/* O diálogo da revisão abre por cima: a caixa sai da frente. */}
        <span className="contents" onClick={onOpen}>
          <ActionButton id="task.review" target={{ kind: "task", task }} aria-label={t("home.review", { title })} className="h-auto shrink-0 px-2 py-1 text-xs">
            <span>{t("home.inspect")}</span>
          </ActionButton>
        </span>
        <DismissButton label={t("attention.dismiss", { title })} onDismiss={() => onDismiss([task])} />
      </AttentionLine>
    </li>
  );
}
