import { MenuItem } from "@ui-sdk/react/menu";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { FileDiffIcon, GitMergeIcon, MinusIcon, RefreshCwIcon, RotateCcwIcon, SendIcon } from "lucide-react";
import { AGENT_LABEL, type Task, type WorktreeCheck } from "@/api";
import type { BoardFilter } from "@/lib/board";
import { cx } from "@/lib/cx";
import { useBoardColumn, useMergeWorktree, useRetryTask, useSendMessage, useTasks, useWorktreeChecks } from "@/lib/daemon";
import { basename } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { disputes, mergeBlock, splitReview, type Dispute } from "@/lib/review-queue";
import { useUserSettings } from "@/lib/settings-context";
import { taskName } from "@/lib/task-name";
import { toolWindows } from "@/lib/tool-windows";
import { Confirm, ReviewDialog } from "./ReviewDialog";
import { StatusBadge } from "./StatusBadge";
import { ToolWindowMenu } from "./workbench/ToolWindowMenu";
import { defineControl } from "@/lib/control-actions";

const refreshAction = defineControl("reviewPanel.refresh", "reviewQueue.refresh");
const hideAction = defineControl("reviewPanel.hide", "reviewQueue.hide");
const moreAction = defineControl("reviewPanel.more", "reviewQueue.more");
const mergeIntoAction = defineControl("reviewPanel.mergeInto", "review.mergeInto");
const askFixAction = defineControl("reviewPanel.askFix", "reviewQueue.askFix");
const viewAction = defineControl("reviewPanel.view", "reviewQueue.view");


const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";
const small = "h-auto px-2 py-1 text-xs";
const PAGE = 50;
const MAX_PATHS = 3;
const MAX_DISPUTES = 10;

/**
 * A janela Revisão: o que espera uma decisão do usuário. As listas são as colunas do quadro (estado do
 * daemon), e a conferência do merge vem pronta dele; a janela só junta.
 */
export function ReviewPanel() {
  const { t } = useTranslation();
  const { countSubtasks, reviewFailures } = useUserSettings();
  const roots = countSubtasks ? undefined : true;
  const all: BoardFilter = { period: "all", roots };
  const review = useBoardColumn(all, "review", PAGE);
  const blocked = useBoardColumn(all, "blocked", PAGE);
  const failed = useBoardColumn({ period: reviewFailures === "week" ? "week" : "day", roots }, "failed", PAGE);
  const tasks = useTasks();
  const checks = useWorktreeChecks();
  const [reviewing, setReviewing] = useState<string | null>(null);

  const byTask = useMemo(() => new Map((checks.data ?? []).map((c) => [c.task_id, c])), [checks.data]);
  const contested = useMemo(() => disputes(checks.data ?? []), [checks.data]);
  const { ready, fix } = splitReview(review.data ?? [], byTask);
  const waiting = blocked.data ?? [];
  // Como na Visão geral, a falha que já foi reenviada não espera mais nada.
  const retried = new Set([...(tasks.data ?? []), ...(failed.data ?? [])].map((task) => task.retry_of));
  const failures = reviewFailures === "off" ? [] : (failed.data ?? []).filter((task) => !retried.has(task.id));
  const loading = review.isPending || blocked.isPending || failed.isPending;
  const error = review.error ?? blocked.error ?? failed.error;
  const empty = !loading && !error && ready.length + fix.length + waiting.length + failures.length + contested.length === 0;
  const open = [...ready, ...fix].find((task) => task.id === reviewing);
  const more = review.hasNextPage || blocked.hasNextPage || (reviewFailures !== "off" && failed.hasNextPage);

  const row = (task: Task) => (
    <ReviewRow key={task.id} task={task} item={byTask.get(task.id)} onReview={() => setReviewing(task.id)} />
  );

  return (
    <section aria-label={t("reviewQueue.title")} className="bg-bg flex h-full min-h-0 flex-col">
      <header className="border-line flex min-w-0 items-center gap-1 border-b px-2 py-1">
        <FileDiffIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <h2 className="truncate px-1 text-sm font-medium">{t("reviewQueue.title")}</h2>
        <div className="ms-auto flex shrink-0 items-center gap-1">
          <Button aria-label={t("reviewQueue.refresh")} title={t("reviewQueue.refresh")}
            {...refreshAction.button(() => void checks.refetch(), { disabled: checks.isFetching })} className={ghost}>
            <RefreshCwIcon aria-hidden className="size-3.5" />
          </Button>
          <ToolWindowMenu id="review" />
          <Button aria-label={t("reviewQueue.hide")} title={t("reviewQueue.hide")} {...hideAction.button(() => toolWindows.hide("review"))} className={ghost}>
            <MinusIcon aria-hidden className="size-4" />
          </Button>
        </div>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {loading && <p role="status" className="text-muted-fg px-3 py-4 text-sm">{t("reviewQueue.loading")}</p>}
        {error && <p role="alert" className="text-failed px-3 py-4 text-sm">{error.message}</p>}
        {checks.isError && <p role="alert" className="text-failed px-3 py-2 text-xs">{t("reviewQueue.checksError")}</p>}
        {empty && <p className="text-muted-fg px-3 py-4 text-sm">{t("reviewQueue.empty")}</p>}
        <Group id="review-ready" title={t("reviewQueue.ready")} count={ready.length}>{ready.map(row)}</Group>
        <Group id="review-fix" title={t("reviewQueue.fix")} count={fix.length}>{fix.map(row)}</Group>
        <Group id="review-blocked" title={t("reviewQueue.blocked")} count={waiting.length}>
          {waiting.map((task) => <TaskRow key={task.id} task={task} />)}
        </Group>
        <Group id="review-failed" title={t("reviewQueue.failed")} count={failures.length}>
          {failures.map((task) => <FailedRow key={task.id} task={task} />)}
        </Group>
        <Group id="review-disputes" title={t("reviewQueue.disputes")} count={contested.length}>
          {contested.slice(0, MAX_DISPUTES).map((d) => <DisputeRow key={`${d.repo}\n${d.path}`} dispute={d} />)}
          {contested.length > MAX_DISPUTES && (
            <li className="text-muted-fg px-3 py-1 text-xs">{t("reviewQueue.morePaths", { count: contested.length - MAX_DISPUTES })}</li>
          )}
        </Group>
        {more && (
          <div className="p-2">
            <Button className={cx(small, "w-full")} {...moreAction.button(() => {
              for (const list of [review, blocked, failed]) if (list.hasNextPage) void list.fetchNextPage();
            })}>{t("reviewQueue.more")}</Button>
          </div>
        )}
      </div>
      {open?.worktree && (
        <ReviewDialog task={open} worktree={open.worktree} open onOpenChange={(next) => !next && setReviewing(null)} />
      )}
    </section>
  );
}

function Group({ id, title, count, children }: { id: string; title: string; count: number; children: ReactNode }) {
  if (count === 0) return null;
  return (
    <section aria-labelledby={id} className="border-line border-b last:border-b-0">
      <h3 id={id} className="text-muted-fg flex items-center gap-2 px-3 pt-3 pb-1 text-xs font-medium uppercase">
        {title} <span className="tabular-nums">{count}</span>
      </h3>
      <ul className="pb-1">{children}</ul>
    </section>
  );
}

function TaskLink({ task, children, extra }: { task: Task; children?: ReactNode; extra?: ReactNode }) {
  // Como no resto do app: a preferência "Custo mostrado" (assinatura, equivalente da API) vale aqui também.
  const spent = costText(taskParts(task), useCostDisplay());
  return (
    <TaskMenu task={task} extra={extra}><Link to="/tasks/$taskId" params={{ taskId: task.id }} search={(s) => s} className="hover:bg-muted/60 flex min-w-0 flex-col gap-0.5 rounded-md px-1 py-0.5 no-underline">
      <span className="truncate text-sm">{taskName(task)}</span>
      <span className="text-muted-fg flex min-w-0 flex-wrap items-center gap-x-2 text-xs">
        <span>{AGENT_LABEL[task.agent]}</span>
        <span className="truncate">{basename(task.worktree?.repo ?? task.cwd)}</span>
        {spent && <span className="tabular-nums">{spent}</span>}
        {children}
      </span>
    </Link></TaskMenu>
  );
}

/** Até três caminhos e quantos sobraram. */
function Paths({ label, paths }: { label: string; paths: string[] }) {
  const { t } = useTranslation();
  return (
    <div className="px-1 text-xs">
      <p className="text-failed">{label}</p>
      <ul className="text-muted-fg font-mono">
        {paths.slice(0, MAX_PATHS).map((path) => <li key={path} title={path} className="truncate">{path}</li>)}
      </ul>
      {paths.length > MAX_PATHS && <p className="text-muted-fg">{t("reviewQueue.morePaths", { count: paths.length - MAX_PATHS })}</p>}
    </div>
  );
}

function ReviewRow({ task, item, onReview }: { task: Task; item: WorktreeCheck | undefined; onReview: () => void }) {
  const { t } = useTranslation();
  const merge = useMergeWorktree();
  const send = useSendMessage();
  const [merging, setMerging] = useState(false);
  const [fixing, setFixing] = useState(false);
  const block = mergeBlock(item);
  const check = item?.check;
  const name = taskName(task);
  const branch = check?.target_branch ?? "";
  return (
    <li aria-label={name} className="flex min-w-0 flex-col gap-1 px-2 py-1.5">
      <TaskLink task={task} extra={<>
        {check && block === null && <MenuItem {...mergeIntoAction.item(() => setMerging(true), { disabled: merge.isPending })}>{t("review.mergeInto", { branch })}</MenuItem>}
        {block === "conflicts" && task.session_id && <MenuItem {...askFixAction.item(() => setFixing(true), { disabled: send.isPending })}>{t("reviewQueue.askFix")}</MenuItem>}
      </>}>
        {check && (
          <span className="tabular-nums">
            <span className="text-completed">+{check.additions}</span> <span className="text-failed">−{check.deletions}</span>
          </span>
        )}
      </TaskLink>
      {block === "conflicts" && <Paths label={t("reviewQueue.conflicts", { branch })} paths={check!.conflicts} />}
      {block === "local" && <Paths label={t("reviewQueue.localChanges")} paths={check!.local_changes} />}
      {block === "unreadable" && <p className="text-failed px-1 text-xs">{item!.error}</p>}
      {block === "empty" && <p className="text-muted-fg px-1 text-xs">{t("reviewQueue.noChanges")}</p>}
      {block === "detached" && <p className="text-muted-fg px-1 text-xs">{t("review.detachedHead")}</p>}
      <div className="flex flex-wrap gap-1 px-1">
        {/* Nome em texto escondido: com `aria-label`, o botão com ícone ficaria quadrado. */}
        <Button className={small} {...viewAction.button(onReview)}>
          <FileDiffIcon aria-hidden className="size-3.5" />
          <span aria-hidden>{t("reviewQueue.view")}</span>
          <span className="sr-only">{t("reviewQueue.viewOf", { task: name, interpolation: { escapeValue: false } })}</span>
        </Button>
        {/* Sem a conferência não há branch de destino para confirmar. */}
        {check && block === null && (
          <Confirm open={merging} setOpen={setMerging}
            trigger={<><GitMergeIcon aria-hidden className="size-3.5" /> {t("review.mergeInto", { branch })}</>}
            triggerClassName={small}
            disabled={merge.isPending}
            title={t("review.mergeTitle")}
            description={t("review.mergeDescription", { branch })}
            confirm={t("review.merge")}
            onConfirm={() =>
              merge.mutateAsync(task.id)
                .then(() => toast.success(t("review.merged", { branch })))
                .catch((e: Error) => toast.error(t("review.mergeError"), { description: e.message }))
            }
          />
        )}
        {block === "conflicts" && task.session_id && (
          <Confirm open={fixing} setOpen={setFixing}
            trigger={<><SendIcon aria-hidden className="size-3.5" /> {t("reviewQueue.askFix")}</>}
            triggerClassName={small}
            disabled={send.isPending}
            title={t("reviewQueue.askFixTitle")}
            description={t("reviewQueue.askFixDescription", { agent: AGENT_LABEL[task.agent] })}
            confirm={t("reviewQueue.askFixConfirm")}
            onConfirm={() =>
              send.mutateAsync({ id: task.id, text: t("reviewQueue.askFixMessage", { branch, paths: check!.conflicts.map((p) => `- ${p}`).join("\n"), interpolation: { escapeValue: false } }) })
                .then(() => toast.success(t("reviewQueue.askFixSent")))
                .catch((e: Error) => toast.error(t("reviewQueue.askFixError"), { description: e.message }))
            }
          />
        )}
      </div>
    </li>
  );
}

function TaskRow({ task }: { task: Task }) {
  return (
    <li className="px-2 py-1.5"><TaskLink task={task}><StatusBadge status={task.status} /></TaskLink></li>
  );
}

function FailedRow({ task }: { task: Task }) {
  const { t } = useTranslation();
  const retry = useRetryTask();
  const name = taskName(task);
  return (
    <li aria-label={name} className="flex min-w-0 flex-col gap-1 px-2 py-1.5">
      <TaskLink task={task} />
      {task.summary && <p className="text-muted-fg line-clamp-2 px-1 text-xs">{task.summary}</p>}
      <div className="px-1">
        <Confirm
          trigger={<><RotateCcwIcon aria-hidden className="size-3.5" /> {t("reviewQueue.retry")}</>}
          triggerClassName={small}
          disabled={retry.isPending}
          title={t("reviewQueue.retryTitle")}
          description={t("reviewQueue.retryDescription", { task: name, interpolation: { escapeValue: false } })}
          confirm={t("reviewQueue.retry")}
          onConfirm={() =>
            retry.mutateAsync(task.id).catch((e: Error) => toast.error(t("reviewQueue.retryError"), { description: e.message }))
          }
        />
      </div>
    </li>
  );
}

function DisputeRow({ dispute }: { dispute: Dispute }) {
  const { t } = useTranslation();
  return (
    <li className="flex min-w-0 flex-col gap-0.5 px-3 py-1.5 text-xs">
      <span title={dispute.path} className="truncate font-mono">{dispute.path}</span>
      <span className="text-muted-fg flex flex-wrap gap-x-2">
        <span>{basename(dispute.repo)}</span>
        {dispute.tasks.map((id) => (
          <Link key={id} to="/tasks/$taskId" params={{ taskId: id }} search={(s) => s} className="hover:text-fg underline">
            {t("reviewQueue.disputeTask", { id: id.slice(0, 8) })}
          </Link>
        ))}
      </span>
    </li>
  );
}
