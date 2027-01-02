import { useScope } from "@/lib/workspaces";
import { useUserSettings } from "@/lib/settings-context";
import { TaskMenu } from "./menus/TaskMenu";
import { memo, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Toggle, ToggleGroup } from "@ui-sdk/react/toggle";
import { ArrowDownIcon, ArrowUpIcon, BotMessageSquareIcon, DownloadIcon, FilterXIcon, MonitorIcon, TableIcon, TagIcon } from "lucide-react";
import { AGENT_LABEL, type RemoteTask, type Task } from "@/api";
import { useBots, useProjects, useRemoteTasks, useTasksAndChats } from "@/lib/daemon";
import { taskOf } from "@/lib/remote-tasks";
import { dateTime, duration, elapsed, money, shortId } from "@/lib/format";
import { costText, isApprox, taskParts, useCostDisplay, type CostDisplay } from "@/lib/cost";
import { taskTitle } from "@/lib/task-actions";
import {
  ANY_BOT, EMPTY_FILTERS, NO_PROJECT, TABLE_AGENTS, TABLE_PERIODS, TABLE_STATUSES,
  botOptions, filterTable, hasFilters, labelOptions, modelOptions, sortTasks, tableCsv, tableCsvName, tableTotals,
  type Sort, type SortKey, type TableFilters, type TablePeriod,
} from "@/lib/task-table";
import { defaultCsvSeparator, saveCsv } from "@/lib/usage-csv";
import { useNow } from "@/hooks/use-now";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { BrandDot, STATUS_BG, StatusBadge } from "./StatusBadge";
import { EntityAvatar } from "./EntityAvatar";
import { ChatMark, TaskCli, TaskMark } from "./TaskFace";
import { AGENT_BRAND } from "@/lib/brands";
import { conversationRoute } from "@/lib/chats";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { PlainButton } from "@/components/PlainButton";
import { DeletionPending, RemoteStatus } from "./remote/RemoteStatus";

const COLUMNS: SortKey[] = ["created", "status", "agent", "duration", "cost"];
const ALL = "__all";

interface Props {
  filters?: TableFilters;
  /** `replace`: troca a entrada atual do histórico em vez de criar outra (usado ao digitar). */
  onFiltersChange?: (filters: TableFilters, replace: boolean) => void;
}

/** Todas as tarefas numa tabela ordenável e filtrável, com "carregar mais" como a lateral. */
export function TaskTable({ filters = EMPTY_FILTERS, onFiltersChange = () => {} }: Props) {
  const { t, i18n } = useTranslation();
  const scope = useScope();
  const query = useTasksAndChats(scope.param);
  const { includes } = scope;
  const registered = useProjects().data;
  const projects = useMemo(() => (registered ?? []).filter(p => includes(p.id)), [registered, includes]);
  // As linhas deslizam ao reordenar (pela coluna escolhida ou por uma tarefa que muda).
  const flip = useFlip<HTMLTableSectionElement>({ enter: false });
  const [sort, setSort] = usePersistentState<Sort>("av.taskTable", { key: "created", dir: "desc" });
  const [withSubtasks, setWithSubtasks] = useState(useUserSettings().countSubtasks);
  const [text, setText] = useState(filters.text);
  useEffect(() => setText(filters.text), [filters.text]);
  // Anda de 10 em 10 s: a duração de quem roda não fica parada, e digitar no filtro não refaz as linhas.
  const now = useNow(10_000);
  const loaded = useMemo(
    () => (query.data ?? []).filter((task) => withSubtasks || !task.parent_id),
    [query.data, withSubtasks],
  );
  const costMode = useCostDisplay();
  const remotes = useRemoteTasks().data;
  const remoteById = useMemo(() => new Map(remotes?.map((remote) => [remote.id, remote])), [remotes]);
  const rows = useMemo(() => {
    const day = new Date(now);
    // A pasta de outra máquina pode ter o mesmo caminho de um projeto daqui: filtrar por projeto deixa as de lá de fora.
    const away = filters.project ? [] : filterTable((remotes ?? []).map(taskOf), filters, [], day);
    return sortTasks([...filterTable(loaded, filters, projects, day), ...away], sort, now, costMode);
  }, [loaded, remotes, filters, projects, sort, now, costMode]);
  const totals = tableTotals(rows, now, costMode);
  const models = modelOptions(loaded, filters.model);
  const labels = labelOptions(loaded, filters.label);
  const botChoices = botOptions(loaded, filters.bot);
  // Os rostos só quando há tarefa de bot na lista: sem elas, o filtro nem aparece.
  const botFaces = useBots(botChoices.length > 0).data;
  const update = (patch: Partial<TableFilters>, replace = false) => onFiltersChange({ ...filters, ...patch }, replace);
  const toggle = (key: SortKey) => setSort(sort.key === key ? { key, dir: sort.dir === "asc" ? "desc" : "asc" } : { key, dir: "desc" });

  const exportCsv = () => {
    const csv = tableCsv(rows, {
      separator: defaultCsvSeparator(i18n.resolvedLanguage),
      now,
      headers: {
        task: t("table.task"), id: t("table.csv.id"), created: t("table.col.created"), status: t("table.col.status"),
        agent: t("table.col.agent"), duration: t("table.csv.duration"), cost: t("table.csv.cost"),
      },
      title: taskTitle,
      status: (s) => t(`task.status.${s}`),
      agent: (a) => AGENT_LABEL[a] ?? "",
      costMode,
    });
    saveCsv(csv, tableCsvName(new Date(now)));
  };

  return (
    <section className="flex min-h-0 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="flex items-center gap-2 text-xl font-semibold">
          <TableIcon aria-hidden className="text-muted-fg size-5" /> {t("table.title")}
        </h1>
        <div className="flex flex-wrap items-center gap-2">
          <Button aria-pressed={withSubtasks} onClick={() => setWithSubtasks(!withSubtasks)}>{t("table.subtasks")}</Button>
          <Button onClick={exportCsv} disabled={rows.length === 0}>
            <DownloadIcon aria-hidden className="size-4" /> {t("table.export")}
          </Button>
        </div>
      </header>

      <div role="group" aria-label={t("table.filters")} className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <Input type="search" aria-label={t("table.search")} placeholder={t("table.search")} value={text}
            onChange={(e) => {
              setText(e.currentTarget.value);
              update({ text: e.currentTarget.value }, true);
            }} className="w-56" />
          <SegmentedControl aria-label={t("table.period")} value={filters.period}
            onValueChange={(v) => {
              const period = TABLE_PERIODS.find((p) => p === v);
              if (period) update({ period: period as TablePeriod });
            }}>
            <SegmentedControlIndicator />
            {TABLE_PERIODS.map((p) => <SegmentedControlItem key={p} value={p}>{t(`table.period.${p}`)}</SegmentedControlItem>)}
          </SegmentedControl>
          <Select
            value={filters.project ?? ALL}
            onValueChange={(v) => update({ project: typeof v === "string" && v !== ALL ? v : undefined })}
            items={[
              { value: ALL, label: t("table.allProjects") },
              ...projects.map((p) => ({ value: p.id, label: p.name })),
              { value: NO_PROJECT, label: t("table.noProject") },
            ]}
          >
            <SelectTrigger aria-label={t("table.filter.project")} className="min-w-40 justify-between"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL}>{t("table.allProjects")}</SelectItem>
              {projects.map((p) => <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>)}
              <SelectItem value={NO_PROJECT}>{t("table.noProject")}</SelectItem>
            </SelectContent>
          </Select>
          <Select
            value={filters.model ?? ALL}
            onValueChange={(v) => update({ model: typeof v === "string" && v !== ALL ? v : undefined })}
            items={[{ value: ALL, label: t("table.allModels") }, ...models.map((m) => ({ value: m, label: m }))]}
          >
            <SelectTrigger aria-label={t("table.filter.model")} className="min-w-36 justify-between"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL}>{t("table.allModels")}</SelectItem>
              {models.map((m) => <SelectItem key={m} value={m}>{m}</SelectItem>)}
            </SelectContent>
          </Select>
          {labels.length > 0 && (
            <Select
              value={filters.label ?? ALL}
              onValueChange={(v) => update({ label: typeof v === "string" && v !== ALL ? v : undefined })}
              items={[{ value: ALL, label: t("table.allLabels") }, ...labels.map((l) => ({ value: l, label: l }))]}
            >
              <SelectTrigger aria-label={t("table.filter.label")} className="min-w-36 justify-between">
                <TagIcon aria-hidden className="text-muted-fg size-3.5" />
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>{t("table.allLabels")}</SelectItem>
                {labels.map((l) => <SelectItem key={l} value={l}>{l}</SelectItem>)}
              </SelectContent>
            </Select>
          )}
          {/* Com o filtro na URL (`?bot=any`, da ajuda dos bots), o seletor aparece mesmo sem tarefa de bot carregada. */}
          {(botChoices.length > 0 || !!filters.bot) && (
            <Select
              value={filters.bot ?? ALL}
              onValueChange={(v) => update({ bot: typeof v === "string" && v !== ALL ? v : undefined })}
              items={[
                { value: ALL, label: t("botFollow.filter.all") },
                { value: ANY_BOT, label: t("botFollow.filter.anyBot") },
                ...botChoices.map((b) => ({ value: b.id, label: botFaces?.find((f) => f.id === b.id)?.name ?? b.name })),
              ]}
            >
              <SelectTrigger aria-label={t("botFollow.filter")} className="min-w-36 justify-between">
                <BotMessageSquareIcon aria-hidden className="text-muted-fg size-3.5" />
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>{t("botFollow.filter.all")}</SelectItem>
                <SelectItem value={ANY_BOT}>{t("botFollow.filter.anyBot")}</SelectItem>
                {botChoices.map((b) => {
                  const face = botFaces?.find((f) => f.id === b.id);
                  return (
                    <SelectItem key={b.id} value={b.id}>
                      <span className="flex items-center gap-2"><EntityAvatar avatar={face?.avatar} name={face?.name ?? b.name} size="xs" /> {face?.name ?? b.name}</span>
                    </SelectItem>
                  );
                })}
              </SelectContent>
            </Select>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <ToggleGroup multiple aria-label={t("table.filter.status")} value={filters.status}
            onValueChange={(v: string[]) => update({ status: TABLE_STATUSES.filter((s) => v.includes(s)) })}
            className="flex flex-wrap gap-1">
            {TABLE_STATUSES.map((s) => (
              <Toggle key={s} value={s} className="inline-flex items-center gap-1.5 text-xs">
                <span aria-hidden className={cx("size-2 rounded-pill", STATUS_BG[s])} />
                {t(`task.status.${s}`)}
              </Toggle>
            ))}
          </ToggleGroup>
          <ToggleGroup multiple aria-label={t("table.filter.agent")} value={filters.agent}
            onValueChange={(v: string[]) => update({ agent: TABLE_AGENTS.filter((a) => v.includes(a)) })}
            className="flex flex-wrap gap-1">
            {TABLE_AGENTS.map((a) => (
              <Toggle key={a} value={a} className="inline-flex items-center gap-1.5 text-xs">
                <BrandDot brand={AGENT_BRAND[a]} />
                {AGENT_LABEL[a]}
              </Toggle>
            ))}
          </ToggleGroup>
          <span className="text-muted-fg ml-auto text-xs tabular-nums" aria-live="polite">
            {t("table.count", { shown: rows.length, count: loaded.length + remoteById.size })}
          </span>
          {rows.length > 0 && (
            <span className="text-muted-fg text-xs tabular-nums" title={t("table.totalsHint")}>
              {t("table.totals", {
                cost: `${rows.some((task) => isApprox(taskParts(task), costMode)) ? "~" : ""}${money(totals.cost)}`,
                time: elapsed(totals.seconds * 1000),
              })}
            </span>
          )}
          <Button onClick={() => onFiltersChange(EMPTY_FILTERS, false)} disabled={!hasFilters(filters)}>
            <FilterXIcon aria-hidden className="size-4" /> {t("table.clear")}
          </Button>
        </div>
        {hasFilters(filters) && query.hasNextPage && <p className="text-muted-fg text-xs">{t("table.partial")}</p>}
      </div>

      <table className="w-full text-sm">
        <caption className="sr-only">{t("table.title")}</caption>
        <thead className="text-muted-fg text-left text-xs">
          <tr className="border-line border-b">
            <th className="py-2 font-medium">{t("table.task")}</th>
            {COLUMNS.map((key) => (
              <th key={key} className="py-2 font-medium" aria-sort={sort.key === key ? (sort.dir === "asc" ? "ascending" : "descending") : "none"}>
                <PlainButton onClick={() => toggle(key)} className="inline-flex items-center gap-1">
                  {t(`table.col.${key}`)}
                  {sort.key === key && (sort.dir === "asc" ? <ArrowUpIcon aria-hidden className="size-3" /> : <ArrowDownIcon aria-hidden className="size-3" />)}
                </PlainButton>
              </th>
            ))}
          </tr>
        </thead>
        <tbody ref={flip}>
          {rows.map((task) => (
            // A que já acabou não muda com o relógio.
            <Row key={task.id} task={task} remote={remoteById.get(task.id)} now={task.finished_at ? 0 : now} costMode={costMode} />
          ))}
        </tbody>
      </table>
      {query.isLoadingError ? <p role="alert" className="text-failed text-sm">{query.error.message}</p>
        : query.isPending ? <p role="status" className="av-shimmer text-muted-fg text-sm">{t("table.loading")}</p>
          : rows.length === 0 && <p className="text-muted-fg text-sm">{t(hasFilters(filters) ? "table.noMatch" : "table.empty")}</p>}
      {query.hasNextPage && (
        <div>
          <Button onClick={() => void query.fetchNextPage()} disabled={query.isFetchingNextPage}>{t("table.more")}</Button>
        </div>
      )}
    </section>
  );
}

const Row = memo(function Row({ task, remote, now, costMode }: { task: Task; remote?: RemoteTask; now: number; costMode: CostDisplay }) {
  const { t } = useTranslation();
  // O título segue uma preferência que `taskTitle` lê por fora do React.
  useUserSettings();
  return (
    <tr data-flip-id={task.id} className="border-line hover:bg-muted/40 border-b transition-colors">
      <td className="max-w-80 py-1.5">
        {remote ? (
          <Link to="/machines/$machineId/tasks/$remoteId" params={{ machineId: remote.machine_id, remoteId: remote.id }} className="flex min-w-0 items-center gap-1.5"><span className="truncate">{taskTitle(task)}</span></Link>
        ) : <TaskMenu task={task}><Link to={conversationRoute(task)} params={{ taskId: task.id }} className="flex min-w-0 items-center gap-1.5"><ChatMark task={task} /><span className="truncate">{taskTitle(task)}</span></Link></TaskMenu>}
        {remote
          ? <span className="text-muted-fg flex min-w-0 items-center gap-1 text-xs"><MonitorIcon aria-hidden className="size-3 shrink-0" /><span className="truncate">{remote.machine_name} · {remote.project_name}</span></span>
          : <span className="text-muted-fg flex items-center gap-1.5 font-mono text-xs">{shortId(task.id)}</span>}
      </td>
      <td className="text-muted-fg py-1.5 text-xs">{dateTime(task.created_at)}</td>
      <td className="py-1.5">
        {remote ? <RemoteStatus remote={remote} /> : <StatusBadge status={task.status} />}
        {remote?.delivery === "rejected" && <span className="text-failed block max-w-80 truncate text-xs" title={remote.error}>{remote.error}</span>}
        {remote && <DeletionPending remote={remote} />}
        {task.status === "failed" && task.failure && (
          <span className="text-failed block text-xs">{t(`failure.${task.failure}.title`)}</span>
        )}
      </td>
      <td className="py-1.5">
        {task.agent ? <span className="inline-flex items-center gap-1.5">
          <TaskMark task={task} metadata />
          <TaskCli task={task} />
        </span> : <span className="text-muted-fg text-xs">{t("remote.defaultAgent")}</span>}
      </td>
      <td className="py-1.5 tabular-nums">{duration(task, now)}</td>
      <td className="py-1.5 tabular-nums">{costText(taskParts(task), costMode) ?? "—"}</td>
    </tr>
  );
});
