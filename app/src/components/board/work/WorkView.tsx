import { useScope } from "@/lib/workspaces";
// O Trabalho: a Entrada e as tarefas planejadas pelo estado, com a execução dentro do cartão. O estado é
// do daemon: arrastar só pede a ação (`dropAction`), e o cartão muda quando o panorama chega.
import { useEffect, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuContextTrigger, MenuItem } from "@ui-sdk/react/menu";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Progress, ProgressIndicator, ProgressTrack } from "@ui-sdk/react/progress";
import { Resizable, ResizableHandle, ResizablePanel } from "@ui-sdk/react/resizable";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Toggle } from "@ui-sdk/react/toggle";
import { ChevronDownIcon, ChevronRightIcon, PanelBottomIcon, PlusIcon } from "lucide-react";
import type { PlannedWorkItem, Project } from "@/api";
import { useNow } from "@/hooks/use-now";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { cx } from "@/lib/cx";
import { useProjects } from "@/lib/daemon";
import { layoutStorage } from "@/lib/layout";
import { saveWork, useWorkIndex, type WorkIndex } from "@/lib/planned-work";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { isOneOf } from "@/lib/user-settings";
import { useFlip } from "@/lib/use-flip";
import { BoardList, BoardRoot } from "../board-parts";
import type { BoardScreenProps } from "../board-screen";
import { WorkActions, useWorkActions } from "../plan/WorkActions";
import { ColumnTitle } from "./ColumnTitle";
import { Coordinator } from "./Execution";
import type { BringRequest } from "./BringMenu";
import { Inbox, InboxCard, bringTarget, inboxPrefix, type InboxCards } from "./Inbox";
import {
  INBOX, WORK_GROUPINGS, WORK_PERIODS, WORK_VIEW_COLUMNS,
  bringScope, columnOf, dropAction, inboxGroups, landing, listId, parseList, workCards, workLanes,
  type InboxEntry, type WorkColumn, type WorkDrop, type WorkGrouping, type WorkLane, type WorkPeriod,
} from "./model";
import { SprintPanel } from "./SprintPanel";
import { useBring, useInbox } from "./use-inbox";
import { WorkCard } from "./WorkCard";
import { CreatePlannedWorkDialog } from "@/components/PlannedWorkEditor";
import { PlainButton } from "@/components/PlainButton";

/** Preferências da visão, guardadas no navegador (`av.boardWork`). */
interface WorkPrefs {
  collapsed: string[];
  grouping: WorkGrouping;
  period: WorkPeriod;
  /** Faixas abertas ou recolhidas pelo usuário; sem escolha, só as de feature aceita começam recolhidas. */
  lanes: Record<string, boolean>;
  /** Esconde da Entrada o que já teve execução. */
  onlyNew: boolean;
  /** Projeto em que os itens de cada board entram (`bringScope`). */
  targets: Record<string, string>;
}

const DROP_HINT: Partial<Record<WorkColumn, Exclude<WorkDrop, "detail">>> = { open: "import", in_progress: "delegate", accepted: "accept" };
const PANEL = "grid min-h-0 min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] p-0";
const LIST = cx(
  "m-1 flex flex-1 flex-col gap-2 overflow-y-auto overscroll-y-contain rounded-lg p-1",
  "outline-primary -outline-offset-2 data-accepts:outline-2 data-accepts:outline-dashed data-over:bg-primary/10",
  "empty:before:text-muted-fg empty:before:p-2 empty:before:text-xs empty:before:content-[attr(data-empty-label)]",
);

function usePrefs() {
  const [stored, setStored] = usePersistentState<Partial<WorkPrefs> | null>("av.boardWork", null);
  const saved = stored && typeof stored === "object" ? stored : {};
  const prefs: WorkPrefs = {
    collapsed: Array.isArray(saved.collapsed) ? saved.collapsed : [],
    grouping: isOneOf(WORK_GROUPINGS, saved.grouping) ? saved.grouping : "none",
    period: isOneOf(WORK_PERIODS, saved.period) ? saved.period : "7",
    lanes: saved.lanes && typeof saved.lanes === "object" ? saved.lanes : {},
    onlyNew: saved.onlyNew === true,
    targets: saved.targets && typeof saved.targets === "object" ? saved.targets : {},
  };
  return [prefs, (patch: Partial<WorkPrefs>) => setStored({ ...prefs, ...patch })] as const;
}

export function WorkView({ projectId, q, itemId, onItem }: BoardScreenProps) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [prefs, update] = usePrefs();
  const { grouping, period } = prefs;
  const projectsQuery = useProjects();
  const scope = useScope();
  const all = (projectsQuery.data ?? []).filter(p => scope.includes(p.id) || p.id === projectId);
  const projects = projectId ? all.filter((project) => project.id === projectId) : all;
  const index = useWorkIndex(true);
  // O período só precisa da hora de vez em quando; os relógios das execuções ficam nelas.
  const now = useNow(60_000);
  // A Entrada tem busca própria; sem ela, vale a do quadro.
  const [inboxText, setInboxText] = useState("");
  const [inboxQ, setInboxQ] = useState("");
  useEffect(() => {
    const id = setTimeout(() => setInboxQ(inboxText.trim()), 300);
    return () => clearTimeout(id);
  }, [inboxText]);
  const inbox = useInbox(projects, index, { q: inboxQ || q, ready: !projectsQuery.isPending });
  const actions = useWorkActions(index);
  const bring = useBring(actions.delegate);
  const settings = useUserSettings();
  const updateSettings = useUpdateUserSettings();
  const [choosing, setChoosing] = useState<{ entry: InboxEntry; run: (projectId: string) => void } | null>(null);
  const [creating, setCreating] = useState(false);
  const [kinds, setKinds] = useState<string[]>([]);
  const flip = useFlip<HTMLDivElement>({ enter: false });

  const cards = workCards(index, { projectId, q, period, now }).filter(item => !!projectId || scope.includes(item.project_id));
  const lanes = workLanes(index, cards, grouping, { projects, projectId, q, inScope: scope.includes });
  const byKey = new Map(lanes.map((lane) => [lane.key, lane]));
  const visible = inbox.entries.filter((entry) =>
    (kinds.length === 0 || (entry.item.kind !== null && kinds.includes(entry.item.kind)))
    && !(prefs.onlyNew && (inbox.runs.get(entry.key)?.count ?? 0) > 0));
  const groups = inboxGroups(visible);
  const allKinds = [...new Set([...inbox.entries.flatMap((entry) => entry.item.kind ?? []), ...kinds])].sort((a, b) => a.localeCompare(b));
  // Durante uma busca todos os grupos abrem: um resultado escondido pareceria não existir.
  const shownGroups = groups.length > 1 && !inbox.term ? groups.filter((group) => !prefs.collapsed.includes(group.id)) : groups;
  const lists: Record<string, string[]> = { [INBOX]: shownGroups.flatMap((group) => group.entries.map((entry) => entry.key)) };
  for (const lane of lanes) {
    for (const column of WORK_VIEW_COLUMNS) lists[listId(lane.key, column)] = lane.items.filter((item) => columnOf(item) === column).map((item) => item.id);
  }
  const totals = Object.fromEntries(WORK_VIEW_COLUMNS.map((column) => [column, cards.filter((item) => columnOf(item) === column).length])) as Record<WorkColumn, number>;
  const entries = new Map(inbox.entries.map((entry) => [entry.key, entry]));
  const dropOf = (key: string, from: string, to: string) =>
    bring.busy.has(key) ? null : dropAction({ item: index.byId.get(key), entry: entries.get(key), lane: byKey.get(parseList(to).lane) }, from, to);
  const move = (key: string, from: string, to: string) => {
    const action = dropOf(key, from, to);
    const item = index.byId.get(key);
    const entry = entries.get(key);
    const lane = byKey.get(parseList(to).lane);
    if (action === "import" && entry) {
      const where = landing(entry, lane);
      // Numa faixa o destino já é o dela; fora, vale o lembrado ou a pergunta.
      if (where.length > 1) request(entry, "task");
      else if (where[0]) void bring.bring(entry, "task", where[0], { parentId: lane?.feature?.id });
    } else if (item && action === "delegate") void actions.delegate(item);
    else if (item && action === "accept") void actions.accept(item);
    else if (item && action === "detail") onItem(item.id);
  };

  const remember = (entry: InboxEntry, id: string) => update({ targets: { ...prefs.targets, [bringScope(entry)]: id } });
  const request: BringRequest = (entry, kind, { projectId: fixed, ...options } = {}) => {
    const run = (id: string) => void bring.bring(entry, kind, id, options);
    const target = fixed ?? bringTarget(entry, prefs.targets);
    if (target) run(target);
    else setChoosing({ entry, run });
  };
  const inboxCards: InboxCards = {
    index, projects, runs: inbox.runs, busy: bring.busy, targets: prefs.targets, common: inboxPrefix(inbox.entries),
    onBring: request, onTarget: remember,
  };
  const isOpen = (lane: WorkLane) => prefs.lanes[lane.key] ?? lane.feature?.status !== "accepted";
  const goTo = (section: string) => {
    // Agrupado, a coluna se repete em cada faixa: vai à primeira que tem cartão nela, abrindo-a se preciso.
    const lane = grouping === "none" ? undefined : lanes.find((lane) => lane.items.some((item) => columnOf(item) === section));
    if (lane && !isOpen(lane)) flushSync(() => update({ lanes: { ...prefs.lanes, [lane.key]: true } }));
    const id = lane ? listId(lane.key, section as WorkColumn) : section;
    const target = document.querySelector<HTMLElement>(`[data-board-section="${id}"]`);
    target?.focus({ preventScroll: true });
    target?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  };

  const toggleColumn = (column: string) =>
    update({ collapsed: prefs.collapsed.includes(column) ? prefs.collapsed.filter((c) => c !== column) : [...prefs.collapsed, column] });
  const shared: Shared = {
    create: all.length ? () => setCreating(true) : undefined,
    index,
    projects: projectId ? [] : all,
    itemId,
    onItem,
    collapsed: prefs.collapsed,
    totals,
    onToggleColumn: toggleColumn,
    renderEntry: (key) => {
      const entry = entries.get(key);
      return entry && <InboxCard key={key} entry={entry} place={entry.item.column ?? entry.item.state} {...inboxCards} />;
    },
  };

  const board = (
    <BoardRoot
      ref={flip}
      aria-label={t("boardWork.label")}
      lists={lists}
      accepts={(key, from, to) => dropOf(key, from, to) !== null}
      onMove={({ key, from, to }) => move(key, from, to)}
      itemLabel={(key) => index.byId.get(key)?.title ?? entries.get(key)?.item.title}
      listLabel={(list) => t(`boardWork.column.${parseList(list).column}`)}
      message={(m) => t(`board.message.${m.type}`, { label: m.label, list: m.list })}
      className="flex min-h-0 flex-1 gap-3 overflow-x-auto px-4 pb-4 md:px-8"
    >
      {(state) => {
        const folded = prefs.collapsed.includes(INBOX);
        const entrance = (
          <Inbox
            inbox={inbox}
            keys={state.lists[INBOX] ?? []}
            groups={groups}
            collapsed={prefs.collapsed}
            onGroup={toggleColumn}
            kinds={kinds}
            allKinds={allKinds}
            onKinds={setKinds}
            onlyNew={prefs.onlyNew}
            onOnlyNew={(onlyNew) => update({ onlyNew })}
            hidden={inbox.entries.length - visible.length}
            cards={inboxCards}
            folded={folded}
            search={inboxText}
            onSearch={setInboxText}
            onItem={onItem}
            onToggle={() => toggleColumn(INBOX)}
          />
        );
        const columns = grouping === "none" ? (
          <Columns
            lists={state.lists}
            lane={lanes[0]!}
            empty={cards.every((item) => item.status === "accepted") && !q ? <EmptyPlan onCreate={all.length > 0 ? () => setCreating(true) : undefined} /> : null}
            {...shared}
          />
        ) : (
          <Lanes
            lists={state.lists}
            lanes={lanes}
            open={isOpen}
            onOpen={(lane, open) => update({ lanes: { ...prefs.lanes, [lane.key]: open } })}
            {...shared}
          />
        );
        if (folded) return <>{entrance}<div className="flex min-h-0 min-w-0 flex-1 gap-3 overflow-x-auto">{columns}</div></>;
        return (
          <Resizable orientation="horizontal" autoSaveId="board-inbox" storage={layoutStorage} aria-label={t("boardWork.split")} className="min-h-0 min-w-0 flex-1 rounded-none border-0">
            <ResizablePanel id="inbox" defaultSize="360px" minSize="240px" maxSize="720px" className={PANEL}>{entrance}</ResizablePanel>
            <ResizableHandle aria-label={t("boardWork.resizeInbox")} />
            <ResizablePanel id="columns" minSize="224px" className={PANEL}>
              <div className="flex min-h-0 min-w-0 gap-3 overflow-x-auto ps-2">{columns}</div>
            </ResizablePanel>
          </Resizable>
        );
      }}
    </BoardRoot>
  );

  const main = (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center gap-2 px-4 py-2 md:px-8">
        <nav aria-label={t("boardWork.summary.label")} className="flex flex-wrap items-center gap-1 text-xs tabular-nums">
          {([["attention", totals.attention, "attention"], ["in_progress", totals.in_progress, "progress"], [INBOX, inbox.entries.length, "inbox"]] as const)
            .filter(([, total]) => total > 0)
            .map(([section, total, key]) => (
              <Button key={section} onClick={() => goTo(section)} className={cx("h-auto border-transparent px-2 py-0.5 text-xs shadow-none", section === "attention" ? "bg-muted font-semibold" : "text-muted-fg bg-transparent")}>
                {t(`boardWork.summary.${key}`, { count: total })}
              </Button>
            ))}
        </nav>
        <div className="ms-auto flex flex-wrap items-center gap-2">
          <Choice label={t("boardWork.period")} value={period} options={WORK_PERIODS.map((value) => ({ value, label: t(`boardWork.period.${value}`) }))}
            onChange={(next) => update({ period: next })} />
          <Choice label={t("board.groupBy")} value={grouping} options={WORK_GROUPINGS.map((value) => ({ value, label: t(`boardWork.grouping.${value}`) }))}
            onChange={(next) => update({ grouping: next })} />
          <Toggle
            pressed={settings.boardSprint}
            onPressedChange={(boardSprint) => updateSettings({ boardSprint })}
            title={t("settings.boardSprintDescription")}
            className="h-auto gap-1.5 px-2 py-1 text-xs"
          >
            <PanelBottomIcon aria-hidden className="size-3.5" />
            {t("boardWork.sprint.title")}
          </Toggle>
        </div>
      </div>
      {board}
    </div>
  );

  return (
    <>
      {settings.boardSprint ? (
        <Resizable
          orientation="vertical"
          autoSaveId="board-sprint"
          storage={layoutStorage}
          aria-label={t("boardWork.sprint.split")}
          className="min-h-0 min-w-0 flex-1 rounded-none border-0"
        >
          <ResizablePanel id="work" minSize={30} className={PANEL}>{main}</ResizablePanel>
          <ResizableHandle aria-label={t("boardWork.sprint.resize")} />
          <ResizablePanel id="sprint" defaultSize={30} minSize={15} className={PANEL}>
            <SprintPanel projectId={projectId} projects={all} index={index} onItem={onItem} onClose={() => updateSettings({ boardSprint: false })} />
          </ResizablePanel>
        </Resizable>
      ) : main}
      <Dialog open={choosing !== null} onOpenChange={(open) => !open && setChoosing(null)}>
        <DialogBackdrop />
        <DialogContent className="modal-confirm">
          <DialogTitle>{t("boardWork.chooseProject")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("boardWork.chooseProjectHint")}</DialogDescription>
          <div className="flex flex-col gap-2">
            {choosing && projects.filter((project) => choosing.entry.projectIds.includes(project.id)).map((project) => (
              <Button key={project.id} onClick={() => {
                const { entry, run } = choosing;
                setChoosing(null);
                remember(entry, project.id);
                run(project.id);
              }}>{project.name}</Button>
            ))}
          </div>
          <DialogClose className="self-end">{t("projects.cancel")}</DialogClose>
        </DialogContent>
      </Dialog>
      <CreatePlannedWorkDialog
        open={creating}
        onOpenChange={setCreating}
        projects={projects}
        onSaved={(item) => {
          void saveWork(client, item);
          onItem(item.id);
        }}
      />
    </>
  );
}

function Choice<T extends string>({ label, value, options, onChange }: {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <Select value={value} items={options} onValueChange={(next) => {
      const option = options.find((o) => o.value === next);
      if (option) onChange(option.value);
    }}>
      <SelectTrigger aria-label={label} title={label} className="h-auto min-w-36 justify-between py-1 text-xs"><SelectValue /></SelectTrigger>
      <SelectContent>
        {options.map((option) => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}

interface Shared {
  create?: () => void;
  index: WorkIndex;
  /** Vazio quando o quadro é de um projeto só: o nome não ajuda. */
  projects: Project[];
  itemId?: string;
  onItem: (id: string | null) => void;
  collapsed: string[];
  totals: Record<WorkColumn, number>;
  onToggleColumn: (column: string) => void;
  /** O cartão da Entrada que passa por uma coluna enquanto é arrastado. */
  renderEntry: (key: string) => ReactNode;
}

type Lists = Readonly<Record<string, readonly string[]>>;

function Cards({ create, lists, lane, column, folded, quiet = false, index, projects, itemId, onItem, renderEntry, className }: Pick<Shared, "create" | "index" | "projects" | "itemId" | "onItem" | "renderEntry"> & {
  lists: Lists;
  lane: WorkLane;
  column: WorkColumn;
  folded: boolean;
  /** Sem o "Nada aqui": outra coisa já explica o vazio. */
  quiet?: boolean;
  className?: string;
}) {
  const { t } = useTranslation();
  const id = listId(lane.key, column);
  const list = (
    <BoardList
      value={id}
      aria-label={t(`boardWork.column.${column}`)}
      data-board-column={column}
      data-empty-label={folded || quiet ? undefined : t("board.empty")}
      className={cx(LIST, className)}
    >
      {!folded && (lists[id] ?? []).map((key) => {
        const item: PlannedWorkItem | undefined = index.byId.get(key);
        return item ? (
          <WorkCard key={key} item={item} index={index} project={projects.find((p) => p.id === item.project_id)} current={itemId === key} onItem={onItem} />
        ) : renderEntry(key);
      })}
    </BoardList>
  );
  if (!create || folded || lists[id]?.length) return list;
  return <Menu>
    <MenuContextTrigger className="contents" aria-label={t(`boardWork.column.${column}`)}>{list}</MenuContextTrigger>
    <MenuContent>
      <MenuItem onSelect={create}>{t("plannedWork.create")}</MenuItem>
    </MenuContent>
  </Menu>;
}

function DropHint({ column }: { column: WorkColumn }) {
  const { t } = useTranslation();
  const hint = DROP_HINT[column];
  return hint && <p className="text-primary hidden px-3 text-xs font-medium group-has-data-accepts/col:block">{t(`boardWork.drop.${hint}`)}</p>;
}

/** Sem nada a fazer no plano, o próximo passo em vez de "Nada aqui". */
function EmptyPlan({ onCreate }: { onCreate?: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col items-start gap-2 px-3 py-1 text-sm">
      <p className="text-muted-fg">{t("boardWork.emptyPlan")}</p>
      {onCreate && (
        <Button className="h-auto px-2 py-1 text-xs" onClick={onCreate}>
          <PlusIcon aria-hidden className="size-3.5" />
          {t("plannedWork.create")}
        </Button>
      )}
    </div>
  );
}

function Columns({ lists, lane, totals, collapsed, onToggleColumn, empty, ...rest }: Shared & { lists: Lists; lane: WorkLane; empty: ReactNode }) {
  const { t } = useTranslation();
  return WORK_VIEW_COLUMNS.map((column) => {
    const folded = collapsed.includes(column);
    // Coluna vazia cede espaço e volta a crescer quando pode receber o cartão arrastado.
    const narrow = column !== "open" && totals[column] === 0;
    return (
      <section
        key={column}
        aria-label={t(`boardWork.column.${column}`)}
        data-board-section={column}
        tabIndex={-1}
        className={cx(
          "group/col border-line bg-muted/40 flex min-h-0 flex-col rounded-xl border outline-none",
          folded ? "w-11 flex-none" : narrow ? "flex-[0_0_10rem] has-data-accepts:flex-[1_1_14rem]" : "min-w-56 flex-1",
        )}
      >
        <ColumnTitle column={column} total={totals[column]} folded={folded} onToggle={() => onToggleColumn(column)} />
        <DropHint column={column} />
        {column === "open" && !folded && empty}
        <Cards lists={lists} lane={lane} column={column} folded={folded} quiet={column === "open" && !!empty} {...rest} className="min-h-24" />
      </section>
    );
  });
}

/** As faixas, com um cabeçalho de colunas só, fixo no topo. */
function Lanes({ lists, lanes, open, onOpen, totals, collapsed, onToggleColumn, ...rest }: Shared & {
  lists: Lists;
  lanes: WorkLane[];
  open: (lane: WorkLane) => boolean;
  onOpen: (lane: WorkLane, open: boolean) => void;
}) {
  const { t } = useTranslation();
  const grid = { gridTemplateColumns: WORK_VIEW_COLUMNS.map((column) => (collapsed.includes(column) ? "2.75rem" : "minmax(12rem, 1fr)")).join(" ") };
  return (
    <div className="min-h-0 min-w-72 flex-1 overflow-auto">
      <div className="flex min-w-fit flex-col gap-3">
        <div className="border-line bg-bg sticky top-0 z-2 grid gap-2 border-b px-2" style={grid}>
          {WORK_VIEW_COLUMNS.map((column) => (
            <ColumnTitle key={column} column={column} total={totals[column]} folded={collapsed.includes(column)} onToggle={() => onToggleColumn(column)} />
          ))}
        </div>
        {lanes.length === 0 && <p className="text-muted-fg text-sm">{t("boardWork.noLanes")}</p>}
        {lanes.map((lane) => {
          const name = lane.feature?.title ?? lane.project?.name ?? t("boardWork.noFeature");
          const shown = open(lane);
          const Icon = shown ? ChevronDownIcon : ChevronRightIcon;
          const { feature } = lane;
          return (
            <section key={lane.key} aria-label={name} className="border-line rounded-xl border">
              <header className="flex flex-wrap items-center gap-x-3 gap-y-1 px-2 py-1.5">
                <Button
                  aria-expanded={shown}
                  aria-label={t(shown ? "board.collapse" : "board.expand", { list: name })}
                  onClick={() => onOpen(lane, !shown)}
                  className="text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
                >
                  <Icon aria-hidden className="size-4" />
                </Button>
                <h3 className="min-w-0 truncate text-sm font-semibold">
                  {feature ? (
                    <PlainButton className="cursor-pointer hover:underline" onClick={() => rest.onItem(feature.id)}>{name}</PlainButton>
                  ) : name}
                </h3>
                {lane.total > 0 && (
                  <>
                    <Progress value={lane.accepted} max={lane.total} aria-label={t("boardWork.progressOf", { name })} className="w-20">
                      <ProgressTrack className="bg-muted h-1 overflow-hidden rounded-pill">
                        <ProgressIndicator className="bg-completed h-full rounded-pill" />
                      </ProgressTrack>
                    </Progress>
                    <span className="text-muted-fg text-xs tabular-nums">{t("boardWork.progress", { accepted: lane.accepted, total: lane.total })}</span>
                  </>
                )}
                {feature && (
                  <div className="ms-auto flex flex-wrap items-center gap-3">
                    {feature.execution_id && <Coordinator id={feature.execution_id} />}
                    {/* A feature que espera o usuário tem cartão na faixa, com as ações nele. */}
                    {columnOf(feature) !== "attention" && <WorkActions item={feature} index={rest.index} />}
                  </div>
                )}
              </header>
              {shown && (
                <div className="border-line grid gap-2 border-t p-2" style={grid}>
                  {WORK_VIEW_COLUMNS.map((column) => (
                    <div key={column} data-board-section={listId(lane.key, column)} tabIndex={-1} className="group/col bg-muted/40 flex min-w-0 flex-col rounded-lg outline-none">
                      <DropHint column={column} />
                      <Cards lists={lists} lane={lane} column={column} folded={collapsed.includes(column)} {...rest} className="max-h-96 min-h-16" />
                    </div>
                  ))}
                </div>
              )}
            </section>
          );
        })}
      </div>
    </div>
  );
}
