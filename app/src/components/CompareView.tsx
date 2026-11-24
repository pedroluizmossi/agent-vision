import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "@tanstack/react-router";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { ColumnsIcon } from "lucide-react";
import { useTask, useTaskReview, useTasks } from "@/lib/daemon";
import { mergeFiles } from "@/lib/compare";
import { cost, duration, shortId } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import type { Task } from "@/api";
import { Markdown } from "./Content";
import { AgentChip, StatusBadge } from "./StatusBadge";

/** Duas tarefas lado a lado: quem fez, quanto custou, o resultado e os arquivos que cada uma mudou. */
export function CompareView({ a, b }: { a?: string; b?: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const tasks = (useTasks().data ?? []).filter((task) => !task.parent_id);
  const left = useTask(a ?? "").data ?? null;
  const right = useTask(b ?? "").data ?? null;
  const leftReview = useTaskReview(a ?? "", !!left?.worktree && left.worktree.state !== "discarded", 30_000).data;
  const rightReview = useTaskReview(b ?? "", !!right?.worktree && right.worktree.state !== "discarded", 30_000).data;
  const files = leftReview || rightReview ? mergeFiles(leftReview?.files ?? [], rightReview?.files ?? []) : null;
  const pick = (side: "a" | "b", id: string) =>
    void navigate({ to: "/compare", search: { a: side === "a" ? id : a, b: side === "b" ? id : b } });
  const now = Date.now();

  return (
    <section className="flex min-h-0 flex-col gap-6 overflow-y-auto px-4 py-6 md:px-8">
      <h1 className="flex items-center gap-2 text-xl font-semibold">
        <ColumnsIcon aria-hidden className="text-muted-fg size-5" /> {t("compare.title")}
      </h1>
      <div className="grid gap-4 md:grid-cols-2">
        {([["a", left, a], ["b", right, b]] as const).map(([side, task, id]) => (
          <article key={side} aria-label={t(side === "a" ? "compare.left" : "compare.right")} className="border-line flex min-w-0 flex-col gap-3 rounded-lg border p-4">
            <Select
              value={id ?? null}
              onValueChange={(value) => typeof value === "string" && pick(side, value)}
              items={tasks.map((x) => ({ value: x.id, label: `${taskTitle(x)} · ${shortId(x.id)}` }))}
              placeholder={t("compare.choose")}
            >
              <SelectTrigger aria-label={t(side === "a" ? "compare.left" : "compare.right")} className="w-full justify-between">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {tasks.map((x) => (
                  <SelectItem key={x.id} value={x.id}>{taskTitle(x)} · {shortId(x.id)}</SelectItem>
                ))}
              </SelectContent>
            </Select>
            {task ? <Side task={task} now={now} /> : <p className="text-muted-fg text-sm">{t("compare.empty")}</p>}
          </article>
        ))}
      </div>
      {files && (
        <table className="w-full text-sm">
          <caption className="mb-2 text-left font-medium">{t("compare.files")}</caption>
          <thead className="text-muted-fg text-left text-xs">
            <tr className="border-line border-b">
              <th className="py-2 font-medium">{t("compare.file")}</th>
              <th className="py-2 text-right font-medium">{t("compare.left")}</th>
              <th className="py-2 text-right font-medium">{t("compare.right")}</th>
            </tr>
          </thead>
          <tbody>
            {files.map((file) => (
              <tr key={file.path} className="border-line border-b">
                <td className={cx("py-1.5 font-mono text-xs", file.side !== "both" && "text-muted-fg")}>{file.path}</td>
                <td className="py-1.5 text-right text-xs tabular-nums">{stat(file.left)}</td>
                <td className="py-1.5 text-right text-xs tabular-nums">{stat(file.right)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}

function stat(file?: { additions: number; deletions: number }) {
  if (!file) return "—";
  return (
    <>
      <span className="text-completed">+{file.additions}</span> <span className="text-failed">−{file.deletions}</span>
    </>
  );
}

function Side({ task, now }: { task: Task; now: number }) {
  const { t } = useTranslation();
  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <AgentChip agent={task.agent} />
        <StatusBadge status={task.status} />
        <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="font-mono text-xs">{shortId(task.id)}</Link>
      </div>
      <dl className="grid grid-cols-2 gap-2 text-sm">
        <div><dt className="text-muted-fg text-xs">{t("task.model")}</dt><dd>{task.model ?? t("compare.defaultModel")}</dd></div>
        <div><dt className="text-muted-fg text-xs">{t("compare.duration")}</dt><dd className="tabular-nums">{duration(task, now)}</dd></div>
        <div><dt className="text-muted-fg text-xs">{t("compare.cost")}</dt><dd className="tabular-nums">{cost(task.cost_usd) ?? "—"}</dd></div>
        <div><dt className="text-muted-fg text-xs">{t("compare.turns")}</dt><dd className="tabular-nums">{task.turns}</dd></div>
      </dl>
      <div>
        <h2 className="text-muted-fg mb-1 text-xs">{t("compare.result")}</h2>
        {task.summary ? <Markdown text={task.summary} className="text-sm" /> : <p className="text-muted-fg text-sm">{t("compare.noResult")}</p>}
      </div>
    </>
  );
}
