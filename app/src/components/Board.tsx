import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Input, InputClear, InputGroup } from "@ui-sdk/react/input";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Toggle } from "@ui-sdk/react/toggle";
import { Toolbar, ToolbarButton, ToolbarSeparator } from "@ui-sdk/react/toolbar";
import {
  BrainIcon,
  CheckCheckIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  ChevronsLeftRightIcon,
  ChevronsRightLeftIcon,
  EllipsisIcon,
  ExternalLinkIcon,
  GitBranchIcon,
  GitMergeIcon,
  MessageSquareIcon,
  MessagesSquareIcon,
  ListChecksIcon,
  RotateCcwIcon,
  Rows3Icon,
  SearchIcon,
  SquareIcon,
  TagIcon,
  TimerIcon,
  Trash2Icon,
  WrenchIcon,
  XIcon,
} from "lucide-react";
import { AGENT_LABEL, isAgentKind, type AgentKind, type Project, type Task, type TaskCounts } from "@/api";
import { useNow } from "@/hooks/use-now";
import { usePersistentState } from "@/hooks/use-persistent-state";
import {
  COLUMNS,
  DROP_HINT,
  PERIODS,
  columnOf,
  currentActivity,
  dropAction,
  type BoardFilter,
  type Column,
  type Period,
} from "@/lib/board";
import {
  BOARD_PAGE,
  useBoardColumn,
  useBoardCounts,
  useLabels,
  useModelName,
  useProjects,
  useTaskActivity,
  useTaskReview,
} from "@/lib/daemon";
import { BULK_ACTIONS, bulkTargets, canMessage, pruneSelection, rangeIds, type BulkAction } from "@/lib/bulk";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Textarea } from "@ui-sdk/react/textarea";
import { cx } from "@/lib/cx";
import { cost, count, duration, relative } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { taskTitle, useBulkActions, useBulkMessage, useTaskActions } from "@/lib/task-actions";
import { BoardCard, BoardList, BoardRoot } from "./board/board-parts";
import { ReviewDialog } from "./ReviewDialog";
import { WorkItemLink } from "./WorkItems";
import { LabelList } from "./TaskLabels";
import { AgentChip, STATUS_BG } from "./StatusBadge";
import { WaitReason } from "./WaitReason";

const ALL = "all";
/** Menos cartões por coluna quando o quadro mostra um projeto por faixa. */
const LANE_PAGE = 10;

const COLUMN_BG: Record<Column, string> = { ...STATUS_BG, review: "bg-primary" };

/** Preferências do quadro guardadas no navegador (`av.board`). */
interface BoardPrefs {
  agent?: AgentKind;
  period: Period;
  grouped: boolean;
  /** Colunas recolhidas. */
  collapsed: Column[];
  /** Faixas de projeto recolhidas, no modo agrupado. */
  closedLanes: string[];
}

const DEFAULT_PREFS: BoardPrefs = { period: "week", grouped: false, collapsed: [], closedLanes: [] };

// O que vem do localStorage pode ser de outra versão ou ter sido editado à mão.
function readPrefs(raw: Partial<BoardPrefs> | null): BoardPrefs {
  const list = <T,>(value: unknown, ok: (v: unknown) => v is T): T[] =>
    Array.isArray(value) ? value.filter(ok) : [];
  return {
    agent: isAgentKind(raw?.agent) ? raw.agent : undefined,
    period: PERIODS.find((p) => p === raw?.period) ?? DEFAULT_PREFS.period,
    grouped: raw?.grouped === true,
    collapsed: list(raw?.collapsed, (v): v is Column => COLUMNS.includes(v as Column)),
    closedLanes: list(raw?.closedLanes, (v): v is string => typeof v === "string"),
  };
}

function useDebounced<T>(value: T, ms: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(value), ms);
    return () => clearTimeout(id);
  }, [value, ms]);
  return debounced;
}

function columnTotal(counts: TaskCounts | undefined, column: Column): number | undefined {
  if (!counts) return undefined;
  if (column === "review") return counts.review;
  if (column === "completed") return counts.completed - counts.review;
  return counts[column];
}

function useColumnLabel() {
  const { t } = useTranslation();
  return (column: Column) => (column === "review" ? t("board.column.review") : t(`task.status.${column}`));
}

export function Board({ projectId }: { projectId?: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const projects = useProjects().data ?? [];
  const [stored, setStored] = usePersistentState<Partial<BoardPrefs> | null>("av.board", null);
  const prefs = readPrefs(stored);
  const update = (patch: Partial<BoardPrefs>) => setStored({ ...prefs, ...patch });
  const [search, setSearch] = useState("");
  const q = useDebounced(search.trim(), 250);
  // Etiqueta escolhida no filtro ou clicada num cartão. Não fica salva: etiquetas vêm e vão.
  const [label, setLabel] = useState<string | undefined>();
  const labels = useLabels().data ?? [];
  const labelOptions = label && !labels.some((l) => l.label === label) ? [label, ...labels.map((l) => l.label)] : labels.map((l) => l.label);
  const filter: BoardFilter = useMemo(
    () => ({ project: projectId, agent: prefs.agent, q: q || undefined, label, period: prefs.period }),
    [projectId, prefs.agent, prefs.period, q, label],
  );
  const grouped = !projectId && prefs.grouped;
  const selection = useSelection();
  const toggleColumn = (column: Column) =>
    update({
      collapsed: prefs.collapsed.includes(column)
        ? prefs.collapsed.filter((c) => c !== column)
        : [...prefs.collapsed, column],
    });

  return (
    <section className="flex min-h-0 min-w-0 flex-col">
      <header className="border-line flex flex-wrap items-end justify-between gap-3 border-b px-4 py-4 md:px-8">
        <div className="min-w-0">
          <h1 className="text-xl font-semibold">{t("board.title")}</h1>
          <p className="text-muted-fg mt-1 text-sm">{t("board.subtitle")}</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <div role="search" aria-label={t("board.filters")} className="flex flex-wrap items-center gap-2">
            <InputGroup className="w-56">
              <SearchIcon aria-hidden className="text-muted-fg size-4" />
              <Input
                value={search}
                onValueChange={setSearch}
                aria-label={t("board.search")}
                placeholder={t("board.searchPlaceholder")}
                className="min-w-0 flex-1"
              />
              {search && (
                <InputClear aria-label={t("board.clearSearch")}>
                  <XIcon aria-hidden />
                </InputClear>
              )}
            </InputGroup>
            <Select
              value={projectId ?? ALL}
              onValueChange={(value) => {
                if (typeof value !== "string") return;
                if (value === ALL) void navigate({ to: "/board", search: (s) => s });
                else void navigate({ to: "/board/$projectId", params: { projectId: value }, search: (s) => s });
              }}
              items={[{ value: ALL, label: t("board.allProjects") }, ...projects.map((p) => ({ value: p.id, label: p.name }))]}
            >
              <SelectTrigger aria-label={t("board.project")} className="min-w-44 justify-between">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>{t("board.allProjects")}</SelectItem>
                {projects.map((p) => (
                  <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Select
              value={prefs.agent ?? ALL}
              onValueChange={(value) => update({ agent: isAgentKind(value) ? value : undefined })}
              items={[
                { value: ALL, label: t("board.allAgents") },
                ...Object.entries(AGENT_LABEL).map(([value, label]) => ({ value, label })),
              ]}
            >
              <SelectTrigger aria-label={t("board.agent")} className="min-w-36 justify-between">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>{t("board.allAgents")}</SelectItem>
                {Object.entries(AGENT_LABEL).map(([value, label]) => (
                  <SelectItem key={value} value={value}>{label}</SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Select
              value={prefs.period}
              onValueChange={(value) => {
                const period = PERIODS.find((p) => p === value);
                if (period) update({ period });
              }}
              items={PERIODS.map((p) => ({ value: p, label: t(`board.period.${p}`) }))}
            >
              <SelectTrigger aria-label={t("board.period")} className="min-w-36 justify-between">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {PERIODS.map((p) => (
                  <SelectItem key={p} value={p}>{t(`board.period.${p}`)}</SelectItem>
                ))}
              </SelectContent>
            </Select>
            {labelOptions.length > 0 && (
              <Select
                value={label ?? ALL}
                onValueChange={(value) => setLabel(typeof value === "string" && value !== ALL ? value : undefined)}
                items={[{ value: ALL, label: t("board.allLabels") }, ...labelOptions.map((l) => ({ value: l, label: l }))]}
              >
                <SelectTrigger aria-label={t("board.labelFilter")} className="min-w-36 justify-between">
                  <TagIcon aria-hidden className="text-muted-fg size-3.5" />
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={ALL}>{t("board.allLabels")}</SelectItem>
                  {labelOptions.map((l) => (
                    <SelectItem key={l} value={l}>{l}</SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
            {!projectId && (
              <Toggle
                pressed={prefs.grouped}
                onPressedChange={(grouped) => update({ grouped })}
                aria-label={t("board.group")}
                title={t("board.group")}
              >
                <Rows3Icon aria-hidden />
              </Toggle>
            )}
          </div>
          <Button onClick={selection.active ? selection.stop : selection.start}>
            {selection.active ? <CheckIcon aria-hidden /> : <ListChecksIcon aria-hidden />}
            {t(selection.active ? "board.selectDone" : "board.select")}
          </Button>
        </div>
      </header>

      {grouped ? (
        <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4 md:px-8">
          {[...projects.map((p) => ({ id: p.id, name: p.name })), { id: "none", name: t("board.noProject") }].map(
            (lane) => (
              <Lane
                key={lane.id}
                name={lane.name}
                filter={{ ...filter, project: lane.id }}
                open={!prefs.closedLanes.includes(lane.id)}
                onOpenChange={(open) =>
                  update({
                    closedLanes: open
                      ? prefs.closedLanes.filter((id) => id !== lane.id)
                      : [...prefs.closedLanes, lane.id],
                  })
                }
                collapsed={prefs.collapsed}
                onToggleColumn={toggleColumn}
                onLabel={setLabel}
                selection={selection.active ? selection : undefined}
              />
            ),
          )}
        </div>
      ) : (
        <BoardColumns
          filter={filter}
          pageSize={BOARD_PAGE}
          collapsed={prefs.collapsed}
          onToggleColumn={toggleColumn}
          onLabel={setLabel}
          showProject={!projectId}
          selection={selection.active ? selection : undefined}
          className="min-h-0 flex-1 p-4 md:px-8"
        />
      )}
      {selection.active && selection.selected.size > 0 && <BulkBar selection={selection} />}
    </section>
  );
}

/** Um projeto no modo agrupado: resumo no cabeçalho e as colunas só quando aberto. */
function Lane({
  name,
  filter,
  open,
  onOpenChange,
  collapsed,
  onToggleColumn,
  onLabel,
  selection,
}: {
  name: string;
  filter: BoardFilter;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  collapsed: Column[];
  onToggleColumn: (column: Column) => void;
  onLabel: (label: string) => void;
  selection?: Selection;
}) {
  const label = useColumnLabel();
  const counts = useBoardCounts(filter).data;
  const total = counts ? COLUMNS.reduce((sum, c) => sum + (columnTotal(counts, c) ?? 0), 0) : undefined;
  // Projeto sem nada no recorte atual só ocupa espaço.
  if (total === 0) return null;

  return (
    <Collapsible open={open} onOpenChange={onOpenChange} className="border-line rounded-xl border">
      <CollapsibleTrigger className="h-auto w-full justify-start gap-2 border-0 bg-transparent px-3 py-2 text-start">
        {open ? <ChevronDownIcon aria-hidden className="size-4" /> : <ChevronRightIcon aria-hidden className="size-4" />}
        <span className="min-w-0 truncate font-semibold">{name}</span>
        <span className="text-muted-fg ms-auto flex flex-wrap items-center gap-3 text-xs font-normal tabular-nums">
          {COLUMNS.map((column) => {
            const n = columnTotal(counts, column) ?? 0;
            return (
              n > 0 && (
                <span key={column} className="inline-flex items-center gap-1">
                  <span aria-hidden className={cx("size-2 rounded-pill", COLUMN_BG[column])} />
                  <span className="sr-only">{label(column)}:</span>
                  {count(n)}
                </span>
              )
            );
          })}
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel className="border-line border-t">
        {open && (
          <BoardColumns
            filter={filter}
            pageSize={LANE_PAGE}
            collapsed={collapsed}
            onToggleColumn={onToggleColumn}
            onLabel={onLabel}
            showProject={false}
            selection={selection}
            lane
            className="p-2"
          />
        )}
      </CollapsiblePanel>
    </Collapsible>
  );
}

function BoardColumns({
  filter,
  pageSize,
  collapsed,
  onToggleColumn,
  onLabel,
  showProject,
  selection,
  lane = false,
  className,
}: {
  filter: BoardFilter;
  pageSize: number;
  collapsed: Column[];
  onToggleColumn: (column: Column) => void;
  /** Clicar numa etiqueta de um cartão filtra o quadro por ela. */
  onLabel: (label: string) => void;
  showProject: boolean;
  /** Presente só no modo de seleção. */
  selection?: Selection;
  lane?: boolean;
  className?: string;
}) {
  const { t } = useTranslation();
  const label = useColumnLabel();
  const projects = useProjects().data ?? [];
  const actions = useTaskActions();
  const now = useNow();
  const counts = useBoardCounts(filter).data;
  const [reviewing, setReviewing] = useState<Task | null>(null);
  // Uma consulta por coluna, sempre na mesma ordem.
  const queries = {
    queued: useBoardColumn(filter, "queued", pageSize),
    running: useBoardColumn(filter, "running", pageSize),
    review: useBoardColumn(filter, "review", pageSize),
    completed: useBoardColumn(filter, "completed", pageSize),
    failed: useBoardColumn(filter, "failed", pageSize),
    cancelled: useBoardColumn(filter, "cancelled", pageSize),
  } satisfies Record<Column, unknown>;

  const { lists, byId } = useMemo(() => {
    const byId = new Map<string, Task>();
    const lists = {} as Record<Column, string[]>;
    for (const column of COLUMNS) {
      const tasks = queries[column].data ?? [];
      for (const task of tasks) byId.set(task.id, task);
      lists[column] = tasks.map((task) => task.id);
    }
    return { lists, byId };
    // As consultas mudam de identidade a cada render; o que importa são os dados.
  }, COLUMNS.map((column) => queries[column].data));

  const source = useId();
  const register = selection?.register;
  useEffect(() => register?.(source, byId), [register, source, byId]);

  // A versão mais nova da tarefa, que o WebSocket mantém na coluna.
  const reviewed = reviewing && (byId.get(reviewing.id) ?? reviewing);

  return (
    <>
      <BoardRoot
        aria-label={t("board.label")}
        lists={lists}
        accepts={(_key, from, to) => dropAction(from as Column, to as Column) !== null}
        onMove={({ key, from, to }) => {
          const task = byId.get(key);
          const action = dropAction(from as Column, to as Column);
          if (task && action) void actions[action](task);
        }}
        itemLabel={(key) => {
          const task = byId.get(key);
          return task && taskTitle(task);
        }}
        listLabel={(list) => label(list as Column)}
        message={(m) => t(`board.message.${m.type}`, { label: m.label, list: m.list })}
        className={cx("flex gap-3 overflow-x-auto", className)}
      >
        {(state) =>
          COLUMNS.map((column) => {
            const query = queries[column];
            const ids = state.lists[column] ?? [];
            const loaded = lists[column]?.length ?? 0;
            const total = columnTotal(counts, column);
            const hint = DROP_HINT[column];
            const folded = collapsed.includes(column);
            const name = label(column);
            const allSelected = ids.length > 0 && ids.every((id) => selection?.selected.has(id));
            return (
              <section
                key={column}
                aria-label={name}
                data-collapsed={folded ? "" : undefined}
                className={cx(
                  "group/col border-line bg-muted/40 flex min-h-0 flex-col rounded-xl border",
                  folded ? "w-11 flex-none" : "min-w-56 flex-1",
                )}
              >
                <h2
                  className={cx(
                    "flex items-center gap-2 px-2 pt-2 pb-1 text-sm font-semibold",
                    folded && "flex-col",
                  )}
                >
                  <Button
                    aria-expanded={!folded}
                    aria-label={t(folded ? "board.expand" : "board.collapse", { list: name })}
                    title={t(folded ? "board.expand" : "board.collapse", { list: name })}
                    onClick={() => onToggleColumn(column)}
                    className="text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
                  >
                    {folded ? (
                      <ChevronsLeftRightIcon aria-hidden className="size-3.5" />
                    ) : (
                      <ChevronsRightLeftIcon aria-hidden className="size-3.5" />
                    )}
                  </Button>
                  <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", COLUMN_BG[column])} />
                  <span className={cx("truncate", folded && "[writing-mode:vertical-rl]")}>{name}</span>
                  <span
                    className={cx("text-muted-fg text-xs font-normal tabular-nums", !folded && "ms-auto")}
                  >
                    {total != null && total > loaded && !folded
                      ? t("board.countOf", { shown: loaded, total })
                      : count(total ?? loaded)}
                  </span>
                  {selection && !folded && ids.length > 0 && (
                    <Button
                      aria-label={t(allSelected ? "board.deselectColumn" : "board.selectColumn", { list: name })}
                      title={t(allSelected ? "board.deselectColumn" : "board.selectColumn", { list: name })}
                      onClick={() => selection.set(ids, !allSelected)}
                      className={cx(
                        "size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none",
                        allSelected ? "text-primary" : "text-muted-fg",
                      )}
                    >
                      <CheckCheckIcon aria-hidden className="size-3.5" />
                    </Button>
                  )}
                </h2>
                {hint && (
                  <p className="text-primary hidden px-3 text-xs font-medium group-has-data-accepts/col:block">
                    {t(`board.drop.${hint}`)}
                  </p>
                )}
                <BoardList
                  value={column}
                  aria-label={name}
                  data-empty-label={folded ? undefined : t("board.empty")}
                  className={cx(
                    "m-1 flex flex-1 flex-col gap-2 overflow-y-auto overscroll-y-contain rounded-lg p-1",
                    lane ? "max-h-96 min-h-16" : "min-h-24",
                    "outline-primary -outline-offset-2 data-accepts:outline-2 data-accepts:outline-dashed data-over:bg-primary/10",
                    "empty:before:text-muted-fg empty:before:p-2 empty:before:text-xs empty:before:content-[attr(data-empty-label)]",
                  )}
                >
                  {!folded &&
                    ids.map((id) => {
                      const task = byId.get(id);
                      return (
                        task && (
                          <TaskCard
                            key={id}
                            task={task}
                            projects={projects}
                            now={now}
                            showProject={showProject}
                            onReview={() => setReviewing(task)}
                            onLabel={onLabel}
                            selected={selection && selection.selected.has(id)}
                            onSelect={(on, range) => selection?.pick(ids, id, on, range)}
                          />
                        )
                      );
                    })}
                </BoardList>
                {!folded && query.hasNextPage && (
                  <Button
                    onClick={() => void query.fetchNextPage()}
                    disabled={query.isFetchingNextPage}
                    aria-label={t("board.loadMoreIn", { list: name })}
                    className="m-1 mt-0 text-xs"
                  >
                    {t(query.isFetchingNextPage ? "board.loadingMore" : "board.loadMore")}
                  </Button>
                )}
              </section>
            );
          })
        }
      </BoardRoot>
      {reviewed?.worktree && (
        <ReviewDialog
          task={reviewed}
          worktree={reviewed.worktree}
          open
          onOpenChange={(open) => !open && setReviewing(null)}
        />
      )}
    </>
  );
}

function TaskCard({
  task,
  projects,
  now,
  showProject,
  onReview,
  onLabel,
  selected,
  onSelect,
}: {
  task: Task;
  projects: Project[];
  now: number;
  showProject: boolean;
  onReview: () => void;
  onLabel: (label: string) => void;
  /** `undefined` fora do modo de seleção. */
  selected: boolean | undefined;
  onSelect: (on: boolean, range: boolean) => void;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const actions = useTaskActions();
  const title = taskTitle(task);
  const column = columnOf(task);
  const project = showProject ? projectOf(task.cwd, projects) : undefined;
  const running = task.status === "running";
  const stopped = column !== "queued" && column !== "running";
  const modelName = useModelName(task.agent, task.model) ?? task.model;
  const activity = currentActivity(useTaskActivity(task.id, running).data);
  const review = useTaskReview(task.id, column === "review", 30_000).data;
  const worktree = task.worktree;
  const price = cost(task.cost_usd);
  const ran = duration(task, now);
  const open = () => navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s });
  const ActivityIcon = activity?.kind === "tool" ? WrenchIcon : activity?.kind === "thinking" ? BrainIcon : MessageSquareIcon;

  return (
    <BoardCard
      value={task.id}
      data-selected={selected ? "" : undefined}
      className={cx(
        "border-line bg-bg relative flex shrink-0 cursor-grab touch-none flex-col gap-1.5 overflow-hidden rounded-lg border py-2.5 pr-2 pl-4 select-none",
        "hover:border-input data-dragging:border-dashed data-dragging:opacity-40",
        "data-selected:border-primary data-selected:bg-primary/5",
      )}
    >
      <span aria-hidden className={cx("absolute inset-y-0 left-0 w-1", COLUMN_BG[column])} />
      <div className="flex items-start gap-1">
        {selected !== undefined && (
          <Checkbox
            checked={selected}
            aria-label={t("board.selectTask", { title })}
            onCheckedChange={(checked, details) => {
              const event = details.event;
              onSelect(checked === true, !!event && "shiftKey" in event && event.shiftKey);
            }}
            className="relative z-1 mt-0.5 shrink-0"
          >
            <CheckboxIndicator>
              <CheckIcon aria-hidden />
            </CheckboxIndicator>
          </Checkbox>
        )}
        <Link
          to="/tasks/$taskId"
          params={{ taskId: task.id }}
          search={(s) => s}
          draggable={false}
          className={cx(
            "min-w-0 flex-1 text-sm font-medium no-underline after:absolute after:inset-0",
            task.role ? "truncate capitalize" : "line-clamp-2",
          )}
        >
          {title}
        </Link>
        <Menu
          onAction={(value) => {
            if (value === "open") void open();
            else if (value === "review") onReview();
            else if (value === "merge") void actions.merge(task);
            else if (value === "cancel") void actions.cancel(task);
            else if (value === "retry") void actions.retry(task);
          }}
        >
          <MenuTrigger
            aria-label={t("board.actions", { title })}
            className="text-muted-fg relative z-1 size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
          >
            <EllipsisIcon aria-hidden className="size-3.5" />
          </MenuTrigger>
          <MenuContent className="min-w-48">
            <MenuItem value="open">
              <ExternalLinkIcon aria-hidden className="size-3.5" />
              {t("board.open")}
            </MenuItem>
            {worktree && worktree.state !== "discarded" && (
              <MenuItem value="review">
                <GitBranchIcon aria-hidden className="size-3.5" />
                {t("review.open")}
              </MenuItem>
            )}
            {column === "review" && (
              <MenuItem value="merge" data-agent-confirm={t("review.mergeTitle")}>
                <GitMergeIcon aria-hidden className="size-3.5" />
                {t("review.merge")}
              </MenuItem>
            )}
            {stopped ? (
              <MenuItem value="retry">
                <RotateCcwIcon aria-hidden className="size-3.5" />
                {t("task.retry")}
              </MenuItem>
            ) : (
              <MenuItem value="cancel" className="text-failed" data-agent-confirm={t("task.cancelConfirm")}>
                <SquareIcon aria-hidden className="size-3.5" />
                {t("task.cancel")}
              </MenuItem>
            )}
          </MenuContent>
        </Menu>
      </div>

      {task.role && <p className="text-muted-fg line-clamp-2 text-xs leading-snug">{task.prompt}</p>}

      {!!task.labels?.length && (
        <p className="relative z-1 flex min-w-0">
          <LabelList labels={task.labels} onPick={onLabel} />
        </p>
      )}

      <WaitReason task={task} />

      {task.source && (
        <p className="relative z-1 flex min-w-0 text-xs">
          <WorkItemLink source={task.source} />
        </p>
      )}

      {running && (
        <p className="text-running flex min-w-0 items-center gap-1.5 text-xs">
          <ActivityIcon aria-hidden className="size-3 shrink-0 animate-pulse motion-reduce:animate-none" />
          <span className="sr-only">{t(`board.activity.${activity?.kind ?? "starting"}`)}:</span>
          <span className="truncate font-mono" title={activity?.text}>
            {activity ? activity.text || t(`board.activity.${activity.kind}`) : t("board.activity.starting")}
          </span>
        </p>
      )}

      {stopped && task.summary && (
        <p
          className={cx("line-clamp-2 text-xs leading-snug", column === "failed" ? "text-failed" : "text-muted-fg")}
          title={task.summary}
        >
          {task.summary}
        </p>
      )}

      {column === "review" && review && (
        <p className="flex items-center gap-2 text-xs tabular-nums">
          <span>{t("board.files", { count: review.files.length + review.omitted })}</span>
          <span className="text-completed">+{count(review.additions)}</span>
          <span className="text-failed">−{count(review.deletions)}</span>
        </p>
      )}

      <p className="text-muted-fg flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs">
        <AgentChip agent={task.agent} />
        {(modelName || task.effort) && (
          <span className="truncate" title={t("board.model")}>
            {[modelName, task.effort].filter(Boolean).join(" · ")}
          </span>
        )}
        {worktree && worktree.state === "active" && (
          <span className="inline-flex min-w-0 items-center gap-1" title={t("board.worktree")}>
            <GitBranchIcon aria-hidden className="size-3 shrink-0" />
            <span className="truncate font-mono">{worktree.branch}</span>
          </span>
        )}
      </p>
      <p className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
        {project && <span className="truncate">{project.name}</span>}
        {task.turns > 1 && (
          <span className="inline-flex shrink-0 items-center gap-1 tabular-nums" title={t("board.turns", { count: task.turns })}>
            <MessagesSquareIcon aria-hidden className="size-3" />
            <span className="sr-only">{t("board.turns", { count: task.turns })}</span>
            <span aria-hidden>{count(task.turns)}</span>
          </span>
        )}
        {price && <span className="shrink-0 tabular-nums">{price}</span>}
        {stopped && task.started_at && (
          <span className="inline-flex shrink-0 items-center gap-1 tabular-nums" title={t("board.ranFor", { duration: ran })}>
            <TimerIcon aria-hidden className="size-3" />
            <span className="sr-only">{t("board.ranFor", { duration: ran })}</span>
            <span aria-hidden>{ran}</span>
          </span>
        )}
        <span className="ml-auto shrink-0 tabular-nums">
          {stopped ? relative(task.finished_at ?? task.created_at, now) : ran}
        </span>
      </p>
    </BoardCard>
  );
}

interface Selection {
  active: boolean;
  selected: ReadonlySet<string>;
  start: () => void;
  stop: () => void;
  set: (ids: readonly string[], on: boolean) => void;
  /** Marca ou desmarca um cartão; com `range`, o intervalo desde o último marcado na coluna. */
  pick: (column: readonly string[], id: string, on: boolean, range: boolean) => void;
  /** Cada grupo de colunas informa as tarefas que carregou; devolve a limpeza. */
  register: (source: string, tasks: Map<string, Task>) => () => void;
  tasks: () => Task[];
}

const NONE: ReadonlySet<string> = new Set();

/**
 * A seleção do quadro: só ids em memória. As colunas continuam vindo do daemon, e um id que
 * some de todas as colunas carregadas sai da seleção.
 */
function useSelection(): Selection {
  const [active, setActive] = useState(false);
  const [selected, setSelected] = useState(NONE);
  const [sources, setSources] = useState<Record<string, Map<string, Task>>>({});
  const anchor = useRef<string | null>(null);

  const stop = useCallback(() => {
    setActive(false);
    setSelected(NONE);
    anchor.current = null;
  }, []);

  const set = useCallback((ids: readonly string[], on: boolean) => {
    setSelected((current) => {
      const next = new Set(current);
      for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  }, []);

  const register = useCallback((source: string, tasks: Map<string, Task>) => {
    setSources((current) => ({ ...current, [source]: tasks }));
    return () =>
      setSources((current) => {
        const { [source]: _, ...rest } = current;
        return rest;
      });
  }, []);

  const present = useMemo(() => {
    const all = new Map<string, Task>();
    for (const tasks of Object.values(sources)) for (const [id, task] of tasks) all.set(id, task);
    return all;
  }, [sources]);

  useEffect(() => {
    setSelected((current) => pruneSelection(current, new Set(present.keys())));
  }, [present]);

  useEffect(() => {
    if (!active) return;
    const onKey = (event: KeyboardEvent) => {
      // Esc fecha antes o menu ou o diálogo que estiver aberto.
      if (event.key !== "Escape" || event.defaultPrevented) return;
      if (document.querySelector("[role='dialog'], [role='alertdialog'], [role='menu']")) return;
      stop();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [active, stop]);

  return {
    active,
    selected,
    start: () => setActive(true),
    stop,
    set,
    pick: (column, id, on, range) => {
      set(range ? rangeIds(column, anchor.current, id) : [id], on);
      anchor.current = id;
    },
    register,
    tasks: () => [...selected].flatMap((id) => present.get(id) ?? []),
  };
}

const BULK_ICON: Record<BulkAction, typeof SquareIcon> = {
  cancel: SquareIcon,
  retry: RotateCcwIcon,
  merge: GitMergeIcon,
  delete: Trash2Icon,
};

const BULK_CONFIRM: Partial<Record<BulkAction, string>> = {
  cancel: "board.bulk.confirm.cancel",
  merge: "board.bulk.confirm.merge",
  delete: "board.bulk.confirm.delete",
};

/** Mesma mensagem para várias tarefas paradas (ex.: "rode os testes"), cada uma na sua conversa. */
function BulkMessage({ tasks, disabled, onDone }: { tasks: Task[]; disabled: boolean; onDone: (ids: string[]) => void }) {
  const { t } = useTranslation();
  const send = useBulkMessage();
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const n = tasks.filter(canMessage).length;
  const submit = async () => {
    if (!text.trim()) return;
    setSending(true);
    try {
      const result = await send(text, tasks);
      onDone(result.done.map((task) => task.id));
      setText("");
      setOpen(false);
    } finally {
      setSending(false);
    }
  };
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger disabled={disabled || n === 0} render={<ToolbarButton />}>
        <MessageSquareIcon aria-hidden className="size-3.5" />
        {t("board.bulk.message", { n })}
      </PopoverTrigger>
      <PopoverContent className="flex w-80 flex-col gap-2">
        <PopoverTitle className="text-sm font-medium">{t("board.bulk.messageTitle", { count: n })}</PopoverTitle>
        <Textarea
          autoFocus
          rows={3}
          aria-label={t("board.bulk.messageLabel")}
          value={text}
          onValueChange={setText}
          submitShortcut="mod+enter"
          onSubmit={() => void submit()}
          placeholder={t("board.bulk.messagePlaceholder")}
        />
        <Button disabled={sending || !text.trim()} onClick={() => void submit()} className="bg-primary text-primary-fg border-primary">
          {t("board.bulk.messageSend")}
        </Button>
      </PopoverContent>
    </Popover>
  );
}

function BulkBar({ selection }: { selection: Selection }) {
  const { t } = useTranslation();
  const run = useBulkActions();
  const [busy, setBusy] = useState(false);
  const tasks = selection.tasks();

  const act = async (action: BulkAction) => {
    setBusy(true);
    try {
      const result = await run(action, tasks);
      // As que falharam continuam marcadas, para tentar de novo.
      selection.set(result.done.map((task) => task.id), false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Toolbar
      aria-label={t("board.bulk.label")}
      className="border-line bg-bg flex flex-wrap items-center gap-2 border-t px-4 py-2 md:px-8"
    >
      <span role="status" className="me-auto text-sm font-medium tabular-nums">
        {t("board.bulk.selected", { count: selection.selected.size })}
      </span>
      {BULK_ACTIONS.map((action) => {
        const n = bulkTargets(action, tasks).length;
        const Icon = BULK_ICON[action];
        const confirm = BULK_CONFIRM[action];
        return (
          <ToolbarButton
            key={action}
            disabled={busy || n === 0}
            onClick={() => void act(action)}
            data-agent-confirm={confirm && t(confirm)}
            className={cx((action === "cancel" || action === "delete") && "text-failed")}
          >
            <Icon aria-hidden className="size-3.5" />
            {t(`board.bulk.${action}`, { n })}
          </ToolbarButton>
        );
      })}
      <BulkMessage tasks={tasks} disabled={busy} onDone={(ids) => selection.set(ids, false)} />
      <ToolbarSeparator />
      <ToolbarButton onClick={() => selection.set([...selection.selected], false)}>
        <XIcon aria-hidden className="size-3.5" />
        {t("board.bulk.clear")}
      </ToolbarButton>
    </Toolbar>
  );
}
