import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { ColumnsIcon, GitMergeIcon, PlusIcon, TrophyIcon, Trash2Icon, XIcon } from "lucide-react";
import { useDiscardWorktree, useMergeWorktree, useTask, useTaskReview, useTasks } from "@/lib/daemon";
import { MAX_COMPARE, changedLines, elapsedMs, mergeFiles, winners, type Winners } from "@/lib/compare";
import { duration, shortId } from "@/lib/format";
import { costText, taskCost, taskParts, useCostDisplay } from "@/lib/cost";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import { AGENT_LABEL, isSettled, type FileDiff, type Task, type TaskReview } from "@/api";
import { Markdown } from "./Content";
import { AgentChip, StatusBadge } from "./StatusBadge";
import { defineControl } from "@/lib/control-actions";

const addAction = defineControl("compareView.add", "compare.add");
const removeAction = defineControl("compareView.remove", "compare.remove");
const mergeAction = defineControl("compareView.merge", "compare.merge");
const discardOthersAction = defineControl("compareView.discardOthers", "compare.discardOthers");


const LETTERS = "ABCD";
const CRITERIA = [
  ["cost", "compare.cheapest"],
  ["time", "compare.fastest"],
  ["lines", "compare.smallest"],
] as const satisfies readonly (readonly [keyof Winners, string])[];

interface Slot {
  id?: string;
  task: Task | null;
  review?: TaskReview;
}

function useSlot(id: string | undefined): Slot {
  const task = useTask(id ?? "").data ?? null;
  const review = useTaskReview(id ?? "", !!task?.worktree && task.worktree.state !== "discarded", 30_000).data;
  return { id, task, review };
}

/** Até quatro tarefas lado a lado: quem fez, quanto custou, o resultado, os arquivos de cada uma e qual mesclar. */
export function CompareView({ ids }: { ids: string[] }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const tasks = (useTasks().data ?? []).filter((task) => !task.parent_id);
  const [blanks, setBlanks] = useState(() => Math.max(0, 2 - ids.length));
  const columns: (string | undefined)[] = [...ids, ...Array<undefined>(blanks).fill(undefined)].slice(0, MAX_COMPARE);
  // Sempre quatro chamadas, na mesma ordem: as colunas vazias consultam com id "" (desligado).
  const slots = [useSlot(columns[0]), useSlot(columns[1]), useSlot(columns[2]), useSlot(columns[3])].slice(0, columns.length);
  const names = slots.map((_, i) => t("compare.column", { letter: LETTERS[i] }));
  const now = Date.now();
  const costMode = useCostDisplay();

  const go = (next: string[]) => void navigate({ to: "/compare", search: next.length ? { ids: next.join(",") } : {} });
  const pick = (index: number, id: string) => {
    if (index < ids.length) go(ids.map((x, i) => (i === index ? id : x)).filter((x, i) => i === index || x !== id));
    else {
      setBlanks((n) => Math.max(0, n - 1));
      go([...ids.filter((x) => x !== id), id]);
    }
  };
  const remove = (index: number) => {
    if (index < ids.length) go(ids.filter((_, i) => i !== index));
    else setBlanks((n) => Math.max(0, n - 1));
  };

  const reviews = slots.map((slot) => slot.review?.files);
  const files = reviews.some(Boolean) ? mergeFiles(reviews) : null;
  const won = winners(
    slots.flatMap((slot) =>
      slot.task
        ? [{ id: slot.task.id, cost: taskCost(slot.task, costMode), ms: elapsedMs(slot.task), lines: slot.review ? changedLines(slot.review.files) : null }]
        : [],
    ),
  );
  const nameOf = (id: string) => {
    const i = slots.findIndex((slot) => slot.task?.id === id);
    return `${names[i]} · ${AGENT_LABEL[slots[i].task!.agent]}`;
  };
  const highlights = CRITERIA.filter(([key]) => won[key].length > 0);

  const merged = slots.find((slot) => slot.task?.worktree?.state === "merged")?.task;
  const leftovers = slots.flatMap((slot) =>
    slot.task?.worktree?.state === "active" && isSettled(slot.task.status) ? [slot.task] : [],
  );

  return (
    <section className="flex min-h-0 flex-col gap-6 overflow-y-auto px-4 py-6 md:px-8">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="flex items-center gap-2 text-xl font-semibold">
          <ColumnsIcon aria-hidden className="text-muted-fg size-5" /> {t("compare.title")}
        </h1>
        <Button {...addAction.button(() => setBlanks((n) => n + 1), { disabled: columns.length >= MAX_COMPARE })}>
          <PlusIcon aria-hidden /> {t("compare.add")}
        </Button>
      </div>
      {highlights.length > 0 && (
        <section aria-label={t("compare.highlights")} className="border-line bg-muted rounded-lg border px-4 py-3 text-sm">
          <dl className="flex flex-wrap gap-x-8 gap-y-2">
            {highlights.map(([key, label]) => (
              <div key={key} className="flex items-center gap-2">
                <TrophyIcon aria-hidden className="text-completed size-4" />
                <dt className="text-muted-fg">{t(label)}</dt>
                <dd className="font-medium">
                  {won[key].length > 1 ? t("compare.tie", { names: won[key].map(nameOf).join(", ") }) : nameOf(won[key][0])}
                </dd>
              </div>
            ))}
          </dl>
        </section>
      )}
      {merged && leftovers.length > 0 && (
        <div role="status" className="border-line flex flex-wrap items-center justify-between gap-3 rounded-lg border px-4 py-3 text-sm">
          <span>{t("compare.mergedBanner", { name: nameOf(merged.id) })}</span>
          <DiscardOthers tasks={leftovers} />
        </div>
      )}
      <div className="grid auto-cols-[minmax(17rem,1fr)] grid-flow-col gap-4 overflow-x-auto pb-2">
        {slots.map((slot, i) => {
          const taken = new Set(columns.filter((id, j) => id && j !== i));
          const options = tasks.filter((x) => !taken.has(x.id));
          return (
            <article key={slot.id ?? `blank-${i}`} aria-label={names[i]} className="border-line flex min-w-0 flex-col gap-3 rounded-lg border p-4">
              <div className="flex items-center gap-2">
                <Select
                  value={slot.id ?? null}
                  onValueChange={(value) => typeof value === "string" && pick(i, value)}
                  items={options.map((x) => ({ value: x.id, label: `${taskTitle(x)} · ${shortId(x.id)}` }))}
                  placeholder={t("compare.choose")}
                >
                  <SelectTrigger aria-label={names[i]} className="min-w-0 flex-1 justify-between">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {options.map((x) => (
                      <SelectItem key={x.id} value={x.id}>{taskTitle(x)} · {shortId(x.id)}</SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                {columns.length > 1 && (
                  <Button aria-label={t("compare.remove", { name: names[i] })} {...removeAction.button(() => remove(i))}>
                    <XIcon aria-hidden />
                  </Button>
                )}
              </div>
              {slot.task ? (
                <Side task={slot.task} name={names[i]} now={now} wins={CRITERIA.filter(([key]) => won[key].includes(slot.task!.id))} />
              ) : (
                <p className="text-muted-fg text-sm">{t("compare.empty")}</p>
              )}
            </article>
          );
        })}
      </div>
      {files && (
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <caption className="mb-2 text-left font-medium">{t("compare.files")}</caption>
            <thead className="text-muted-fg text-left text-xs">
              <tr className="border-line border-b">
                <th className="py-2 font-medium">{t("compare.file")}</th>
                {names.map((name) => (
                  <th key={name} className="py-2 pl-4 text-right font-medium whitespace-nowrap">{name}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {files.map((file) => (
                <tr key={file.path} className="border-line border-b">
                  <td className={cx("py-1.5 font-mono text-xs", file.touched < slots.length && "text-muted-fg")}>{file.path}</td>
                  {file.diffs.map((diff, i) => (
                    <td key={names[i]} className="py-1.5 pl-4 text-right text-xs whitespace-nowrap tabular-nums">{stat(diff)}</td>
                  ))}
                </tr>
              ))}
            </tbody>
            <tfoot>
              <tr>
                <th scope="row" className="text-muted-fg py-1.5 text-left text-xs font-medium">{t("compare.total")}</th>
                {reviews.map((list, i) => (
                  <td key={names[i]} className="py-1.5 pl-4 text-right text-xs font-medium whitespace-nowrap tabular-nums">{stat(list && total(list))}</td>
                ))}
              </tr>
            </tfoot>
          </table>
        </div>
      )}
    </section>
  );
}

function total(files: FileDiff[]) {
  return files.reduce((sum, f) => ({ additions: sum.additions + f.additions, deletions: sum.deletions + f.deletions }), { additions: 0, deletions: 0 });
}

function stat(file?: { additions: number; deletions: number }) {
  if (!file) return "—";
  return (
    <>
      <span className="text-completed">+{file.additions}</span> <span className="text-failed">−{file.deletions}</span>
    </>
  );
}

function Side({ task, name, now, wins }: { task: Task; name: string; now: number; wins: readonly (typeof CRITERIA)[number][] }) {
  const costMode = useCostDisplay();
  const { t } = useTranslation();
  const state = task.worktree?.state;
  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <AgentChip agent={task.agent} />
        <StatusBadge status={task.status} />
        <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="font-mono text-xs">{shortId(task.id)}</Link>
        {task.status === "failed" && task.failure && (
          <span className="text-failed text-xs">{t(`failure.${task.failure}.title`)}</span>
        )}
        {(state === "merged" || state === "discarded") && (
          <span className={cx("text-xs font-medium", state === "merged" ? "text-completed" : "text-muted-fg")}>{t(`compare.state.${state}`)}</span>
        )}
      </div>
      {wins.length > 0 && (
        <ul aria-label={t("compare.highlights")} className="flex flex-wrap gap-1.5">
          {wins.map(([key, label]) => (
            <li key={key} className="border-completed text-completed flex items-center gap-1 rounded-pill border px-2 py-0.5 text-xs">
              <TrophyIcon aria-hidden className="size-3" /> {t(label)}
            </li>
          ))}
        </ul>
      )}
      <dl className="grid grid-cols-2 gap-2 text-sm">
        <div><dt className="text-muted-fg text-xs">{t("task.model")}</dt><dd>{task.model ?? t("compare.defaultModel")}</dd></div>
        <div><dt className="text-muted-fg text-xs">{t("compare.duration")}</dt><dd className="tabular-nums">{duration(task, now)}</dd></div>
        <div><dt className="text-muted-fg text-xs">{t("compare.cost")}</dt><dd className="tabular-nums">{costText(taskParts(task), costMode) ?? "—"}</dd></div>
        <div><dt className="text-muted-fg text-xs">{t("compare.turns")}</dt><dd className="tabular-nums">{task.turns}</dd></div>
      </dl>
      {task.status === "review" && <MergeButton task={task} name={name} />}
      <div>
        <h2 className="text-muted-fg mb-1 text-xs">{t("compare.result")}</h2>
        {task.summary ? <Markdown text={task.summary} className="text-sm" /> : <p className="text-muted-fg text-sm">{t("compare.noResult")}</p>}
      </div>
    </>
  );
}

function MergeButton({ task, name }: { task: Task; name: string }) {
  const { t } = useTranslation();
  const merge = useMergeWorktree();
  const run = async () => {
    try {
      await merge.mutateAsync(task.id);
      toast.success(t("compare.merged", { name }));
    } catch (e) {
      toast.error(t("compare.mergeError"), { description: e instanceof Error ? e.message : undefined });
    }
  };
  return (
    <AlertDialog>
      <AlertDialogTrigger disabled={merge.isPending} className="self-start">
        <GitMergeIcon aria-hidden /> {t("compare.merge")}
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <div className="space-y-1">
          <AlertDialogTitle className="text-lg font-semibold">{t("compare.mergeTitle", { name })}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">{t("compare.mergeDescription")}</AlertDialogDescription>
        </div>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" data-variant="solid" {...mergeAction.button(() => void run())}>
            {t("compare.merge")}
          </AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function DiscardOthers({ tasks }: { tasks: Task[] }) {
  const { t } = useTranslation();
  const discard = useDiscardWorktree();
  const run = async () => {
    const results = await Promise.allSettled(tasks.map((task) => discard.mutateAsync(task.id)));
    const done = results.filter((r) => r.status === "fulfilled").length;
    const failed = results.find((r): r is PromiseRejectedResult => r.status === "rejected");
    if (done > 0) toast.success(t("compare.discarded", { count: done }));
    if (failed) toast.error(t("compare.discardError"), { description: failed.reason instanceof Error ? failed.reason.message : undefined });
  };
  return (
    <AlertDialog>
      <AlertDialogTrigger disabled={discard.isPending} className="text-failed">
        <Trash2Icon aria-hidden /> {t("compare.discardOthers")}
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <div className="space-y-1">
          <AlertDialogTitle className="text-lg font-semibold">{t("compare.discardOthersTitle")}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">{t("compare.discardOthersDescription", { count: tasks.length })}</AlertDialogDescription>
        </div>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed" {...discardOthersAction.button(() => void run())}>
            {t("compare.discardOthers")}
          </AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
