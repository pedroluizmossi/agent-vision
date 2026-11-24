import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { ArrowDownIcon, ArrowUpIcon, TableIcon } from "lucide-react";
import { useTasks } from "@/lib/daemon";
import { cost, dateTime, duration, shortId } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { TABLE_PERIODS, filterTasks, sortTasks, type Sort, type SortKey, type TablePeriod } from "@/lib/task-table";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { AgentChip, StatusBadge } from "./StatusBadge";

const COLUMNS: SortKey[] = ["created", "status", "agent", "duration", "cost"];

/** Todas as tarefas numa tabela ordenável, com "carregar mais" como a lateral. */
export function TaskTable() {
  const { t } = useTranslation();
  const query = useTasks();
  const [sort, setSort] = usePersistentState<Sort>("av.taskTable", { key: "created", dir: "desc" });
  const [withSubtasks, setWithSubtasks] = useState(false);
  const [text, setText] = useState("");
  const [period, setPeriod] = usePersistentState<TablePeriod>("av.taskTable.period", "all");
  const now = Date.now();
  const rows = useMemo(
    () => sortTasks(filterTasks((query.data ?? []).filter((task) => withSubtasks || !task.parent_id), text, period, new Date(now)), sort, now),
    [query.data, sort, withSubtasks, now, text, period],
  );
  const toggle = (key: SortKey) => setSort(sort.key === key ? { key, dir: sort.dir === "asc" ? "desc" : "asc" } : { key, dir: "desc" });

  return (
    <section className="flex min-h-0 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="flex items-center gap-2 text-xl font-semibold">
          <TableIcon aria-hidden className="text-muted-fg size-5" /> {t("table.title")}
        </h1>
        <div className="flex flex-wrap items-center gap-2">
        <Input type="search" aria-label={t("table.search")} placeholder={t("table.search")} value={text}
          onChange={(e) => setText(e.currentTarget.value)} className="w-56" />
        <SegmentedControl aria-label={t("table.period")} value={period} onValueChange={(v) => v && setPeriod(v as TablePeriod)}>
          <SegmentedControlIndicator />
          {TABLE_PERIODS.map((p) => <SegmentedControlItem key={p} value={p}>{t(`table.period.${p}`)}</SegmentedControlItem>)}
        </SegmentedControl>
        <Button aria-pressed={withSubtasks} onClick={() => setWithSubtasks(!withSubtasks)}>{t("table.subtasks")}</Button>
        </div>
      </header>
      <table className="w-full text-sm">
        <caption className="sr-only">{t("table.title")}</caption>
        <thead className="text-muted-fg text-left text-xs">
          <tr className="border-line border-b">
            <th className="py-2 font-medium">{t("table.task")}</th>
            {COLUMNS.map((key) => (
              <th key={key} className="py-2 font-medium" aria-sort={sort.key === key ? (sort.dir === "asc" ? "ascending" : "descending") : "none"}>
                <button type="button" onClick={() => toggle(key)} className="inline-flex items-center gap-1">
                  {t(`table.col.${key}`)}
                  {sort.key === key && (sort.dir === "asc" ? <ArrowUpIcon aria-hidden className="size-3" /> : <ArrowDownIcon aria-hidden className="size-3" />)}
                </button>
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((task) => (
            <tr key={task.id} className="border-line border-b">
              <td className="max-w-80 py-1.5">
                <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="block truncate">{taskTitle(task)}</Link>
                <span className="text-muted-fg font-mono text-xs">{shortId(task.id)}</span>
              </td>
              <td className="text-muted-fg py-1.5 text-xs">{dateTime(task.created_at)}</td>
              <td className="py-1.5"><StatusBadge status={task.status} /></td>
              <td className="py-1.5"><AgentChip agent={task.agent} /></td>
              <td className="py-1.5 tabular-nums">{duration(task, now)}</td>
              <td className="py-1.5 tabular-nums">{cost(task.cost_usd) ?? "—"}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {rows.length === 0 && !query.isPending && <p className="text-muted-fg text-sm">{t("table.empty")}</p>}
      {query.hasNextPage && (
        <div>
          <Button disabled={query.isFetchingNextPage} onClick={() => void query.fetchNextPage()}>{t("table.more")}</Button>
        </div>
      )}
    </section>
  );
}
