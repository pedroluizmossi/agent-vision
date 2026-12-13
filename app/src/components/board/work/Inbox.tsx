import { MenuItem } from "@ui-sdk/react/menu";
import { RowMenu } from "@/components/menus/ActionMenu";
import { copyText } from "@/components/menus/ActionMenu";
// A Entrada: o que está aberto no Azure, no GitHub e nas fontes de plugin e ainda não foi trazido.
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Input, InputClear, InputGroup } from "@ui-sdk/react/input";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Toggle } from "@ui-sdk/react/toggle";
import { ChevronDownIcon, RefreshCwIcon, SearchIcon, TriangleAlertIcon, XIcon } from "lucide-react";
import type { Project } from "@/api";
import { WorkItemAge, WorkItemMeta } from "@/components/work-items/WorkItemMeta";
import { FilterMenu, chip, off, on } from "@/components/work-items/WorkItemFilters";
import { WorkItemKind } from "@/components/work-items/WorkItemKind";
import { workItemNumber } from "@/components/WorkItems";
import { useNow } from "@/hooks/use-now";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import type { WorkIndex } from "@/lib/planned-work";
import { useUserSettings } from "@/lib/settings-context";
import { toolWindows } from "@/lib/tool-windows";
import { commonPrefix, parseTags, shortTitle } from "@/lib/work-item-list";
import { sourceBrand, sourceName } from "@/lib/work-item-sources";
import { selectWorkItem, useWorkItemsView, type SourceTasksSummary } from "@/lib/work-items";
import { BoardCard, BoardList } from "../board-parts";
import { BringItems, BringMenu, type BringRequest } from "./BringMenu";
import { ColumnTitle } from "./ColumnTitle";
import { INBOX, adoptable, bringScope, type InboxEntry, type InboxGroup } from "./model";
import type { Inbox as InboxData, InboxNotice } from "./use-inbox";
import { CARD, ExternalNumber } from "./WorkCard";
import { defineControl } from "@/lib/control-actions";

const groupAction = defineControl("inbox.group", "contextMenu.actions");
const refreshAction = defineControl("inbox.refresh", "boardWork.refresh");
const openAction = defineControl("inbox.open", "contextMenu.actions");
const clearFiltersAction = defineControl("inbox.clearFilters", "workItems.clearFilters");
const boardOpenAction = defineControl("inbox.boardOpen", "board.open");
const copyIdAction = defineControl("inbox.copyId", "contextMenu.copyId");
const copyUrlAction = defineControl("inbox.copyUrl", "contextMenu.copyUrl");


const ghost = "text-muted-fg h-auto border-transparent bg-transparent p-1 shadow-none";

/** O que todo cartão da Entrada precisa, também o que passa por uma coluna ao ser arrastado. */
export interface InboxCards {
  index: WorkIndex;
  projects: Project[];
  runs: ReadonlyMap<string, SourceTasksSummary>;
  busy: ReadonlySet<string>;
  /** Projeto lembrado por board. */
  targets: Record<string, string>;
  /** O prefixo que os títulos da lista repetem. */
  common: string | null;
  onBring: BringRequest;
  onTarget: (entry: InboxEntry, projectId: string) => void;
}

/** O projeto em que o item entra sem perguntar: o único ou o lembrado para aquele board. */
export function bringTarget(entry: InboxEntry, targets: Record<string, string>): string | null {
  const saved = targets[bringScope(entry)];
  return entry.projectIds.length === 1 ? entry.projectIds[0]! : saved && entry.projectIds.includes(saved) ? saved : null;
}

export const inboxPrefix = (entries: readonly InboxEntry[]) => commonPrefix(entries.map((entry) => entry.item.title));

export function Inbox({ inbox, keys, groups, collapsed, onGroup, kinds, allKinds, onKinds, onlyNew, onOnlyNew, hidden, cards, folded, search, onSearch, onItem, onToggle }: {
  inbox: InboxData;
  /** As chaves na ordem do quadro, que muda enquanto um cartão é arrastado. */
  keys: readonly string[];
  groups: readonly InboxGroup[];
  collapsed: readonly string[];
  onGroup: (id: string) => void;
  kinds: string[];
  allKinds: string[];
  onKinds: (kinds: string[]) => void;
  onlyNew: boolean;
  onOnlyNew: (on: boolean) => void;
  /** Quantos itens os filtros daqui escondem. */
  hidden: number;
  cards: InboxCards;
  folded: boolean;
  search: string;
  onSearch: (text: string) => void;
  onItem: (id: string) => void;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const [view, update] = useWorkItemsView();
  const name = t("boardWork.column.inbox");
  const groupOf = new Map(groups.flatMap((group) => group.entries.map((entry) => [entry.key, group] as const)));
  const byKey = new Map(inbox.entries.map((entry) => [entry.key, entry]));
  const quiet = inbox.entries.length === 0;
  const limits = inbox.notices.filter((notice) => notice.type === "limit");
  const problems = inbox.notices.filter((notice) => notice.type !== "limit");
  const failing = problems.length + inbox.failures.length;
  const groupName = (group: InboxGroup) => group.name === null ? t("workItems.offBoard") : group.name || t("workItems.noColumn");
  const card = (key: string) => {
    const entry = byKey.get(key);
    const group = groupOf.get(key);
    return entry && <InboxCard key={key} entry={entry} place={group?.name == null ? entry.item.column ?? entry.item.state : null} {...cards} />;
  };
  // Grupo recolhido não tem cartão na lista do quadro, só o cabeçalho.
  const shownKeys = new Set(keys);
  const body = groups.length > 1
    ? groups.flatMap((group) => {
        const open = !!inbox.term || !collapsed.includes(group.id);
        return [
          <Button
            key={group.id}
            aria-expanded={open}
            {...groupAction.button(() => onGroup(group.id), { disabled: !!inbox.term })}
            className="text-muted-fg hover:text-fg h-7 w-full shrink-0 justify-start gap-1.5 border-transparent bg-transparent px-1 text-xs font-medium shadow-none"
          >
            <ChevronDownIcon aria-hidden className={cx("size-3.5 shrink-0 transition-transform motion-reduce:transition-none", !open && "-rotate-90")} />
            <span className="truncate">{groupName(group)}</span>
            <span className="tabular-nums">{count(group.entries.length)}</span>
          </Button>,
          ...group.entries.filter((entry) => shownKeys.has(entry.key)).map((entry) => card(entry.key)),
        ];
      })
    : keys.map(card);
  return (
    <section
      aria-label={name}
      data-board-section={INBOX}
      tabIndex={-1}
      className={cx("border-line flex min-h-0 shrink-0 flex-col rounded-xl border border-dashed outline-none", folded ? "w-11" : "h-full w-full min-w-0")}
    >
      <ColumnTitle column={INBOX} total={inbox.entries.length} folded={folded} onToggle={onToggle}>
        <span className="flex items-center">
          {failing > 0 && (
            <Popover>
              <PopoverTrigger aria-label={t("boardWork.problems", { count: failing })} title={t("boardWork.problems", { count: failing })} className={cx(ghost, "text-cancelled gap-1 text-xs")}>
                <TriangleAlertIcon aria-hidden className="size-3.5" />
                <span className="tabular-nums">{count(failing)}</span>
              </PopoverTrigger>
              <PopoverContent className="flex max-h-80 max-w-96 flex-col gap-2 overflow-y-auto text-sm">
                <PopoverTitle className="text-sm font-semibold">{t("boardWork.problems", { count: failing })}</PopoverTitle>
                <ul className="flex flex-col gap-2">
                  {problems.map((notice) => <li key={notice.key} className="break-words"><Notice notice={notice} /></li>)}
                  {inbox.failures.map(({ project, message }) => (
                    <li key={project.id} className="break-words">{t("boardWork.sourceError", { source: project.name, message })}</li>
                  ))}
                </ul>
                <Button className="h-auto self-start px-2 py-1 text-xs" onClick={() => runAction("app.settings", { tab: "integrations" })}>
                  {t("workItems.openSettings")}
                </Button>
              </PopoverContent>
            </Popover>
          )}
          <Button aria-label={t("boardWork.refresh")} title={t("boardWork.refresh")} {...refreshAction.button(() => void inbox.refresh(), { disabled: inbox.refreshing })} className={ghost}>
            <RefreshCwIcon aria-hidden className={cx("size-3.5", inbox.refreshing && "animate-spin motion-reduce:animate-none")} />
          </Button>
        </span>
      </ColumnTitle>
      {!folded && !inbox.empty && (
        <div className="flex flex-col gap-1.5 px-2 pb-1">
          <InputGroup role="search" className="h-8">
            <SearchIcon aria-hidden className="text-muted-fg size-3.5" />
            <Input
              value={search}
              onValueChange={onSearch}
              aria-label={t("boardWork.search")}
              placeholder={t("boardWork.searchPlaceholder")}
              className="min-w-0 flex-1 text-xs"
            />
            {search && (
              <InputClear aria-label={t("board.clearSearch")}>
                <XIcon aria-hidden />
              </InputClear>
            )}
          </InputGroup>
          <div className="flex flex-wrap gap-1">
            <Toggle pressed={view.mine} onPressedChange={(mine) => update({ mine })} className={cx(chip, view.mine ? on : off)}>{t("workItems.mine")}</Toggle>
            {inbox.sprint && (
              <Toggle pressed={view.sprint} onPressedChange={(sprint) => update({ sprint })} className={cx(chip, view.sprint ? on : off)}>{t("workItems.sprint")}</Toggle>
            )}
            <Toggle pressed={onlyNew} onPressedChange={onOnlyNew} title={t("boardWork.onlyNewHint")} className={cx(chip, onlyNew ? on : off)}>{t("boardWork.onlyNew")}</Toggle>
            {allKinds.length > 1 && <FilterMenu label={t("workItems.filterKind")} options={allKinds} value={kinds} onChange={onKinds} />}
          </div>
        </div>
      )}
      {!folded && (
        <div className="text-muted-fg flex flex-col gap-1 px-3 text-xs empty:hidden">
          {limits.map((notice) => <Notice key={notice.key} notice={notice} />)}
          {inbox.runsFailed && <p role="alert" className="text-failed">{t("workItems.tasksError")}</p>}
          {inbox.empty && (
            <>
              <p>{t("boardWork.noSource")}</p>
              <Button className="h-auto self-start px-2 py-1 text-xs" onClick={() => runAction("app.settings", { tab: "integrations" })}>
                {t("workItems.openSettings")}
              </Button>
            </>
          )}
          {inbox.term && <p role="status">{t(inbox.searching ? "workItems.searching" : "boardWork.searchScope")}</p>}
          {inbox.brought.map((item) => (
            <p key={item.id} className="min-w-0">
              {t("boardWork.alreadyBrought")}{" "}
              <button type="button" className="text-fg cursor-pointer text-start underline-offset-2 hover:underline" {...openAction.button(() => onItem(item.id))}>{item.title}</button>
            </p>
          ))}
          {!inbox.empty && quiet && !inbox.searching && (
            <p role="status">{t(inbox.loading ? "workItems.searching" : !inbox.term ? "boardWork.inboxEmpty" : inbox.brought.length ? "boardWork.searchNoOther" : "workItems.empty")}</p>
          )}
          {hidden > 0 && (
            <p className="flex flex-wrap items-center gap-x-2">
              {t("boardWork.hidden", { count: hidden })}
              <Button
                className="text-fg h-auto border-transparent bg-transparent p-0 text-xs underline-offset-2 shadow-none hover:underline"
                {...clearFiltersAction.button(() => {
                  onKinds([]);
                  onOnlyNew(false);
                })}
              >
                {t("workItems.clearFilters")}
              </Button>
            </p>
          )}
        </div>
      )}
      <BoardList value={INBOX} aria-label={name} className="m-1 flex min-h-16 flex-1 flex-col gap-1.5 overflow-y-auto overscroll-y-contain rounded-lg p-1">
        {!folded && body}
      </BoardList>
    </section>
  );
}

function Notice({ notice }: { notice: InboxNotice }) {
  const { t } = useTranslation();
  const { info } = notice;
  const source = `${sourceName(t, info.provider, info)} · ${info.label}`;
  if (notice.type === "error") return <p>{t("boardWork.sourceError", { source, message: notice.message })}</p>;
  return <p>{notice.type === "missing" ? t("workItems.missingCli", { binary: info.binary, repo: info.label }) : t("boardWork.limit", { source })}</p>;
}

export function InboxCard({ entry, place, index, projects, runs, busy, targets, common, onBring, onTarget }: InboxCards & {
  entry: InboxEntry;
  /** A coluna ou o estado, quando o grupo não o diz. */
  place: string | null;
}) {
  const now = useNow(60_000);
  const settings = useUserSettings();
  const [view] = useWorkItemsView();
  const { item } = entry;
  const open = () => {
    selectWorkItem({ projectId: entry.projectIds[0]!, provider: entry.provider, id: item.id });
    toolWindows.show("workItems", { focus: true });
  };
  const short = (title: string) => (settings.workItemShortTitles ? shortTitle(title, common) : { title, context: [] });
  const { title, context } = short(item.title);
  const own = projects.filter((project) => entry.projectIds.includes(project.id));
  const summary = runs.get(entry.key);
  const bring = {
    entry, projects: own, target: bringTarget(entry, targets), busy: busy.has(entry.key), onBring,
    executions: adoptable(entry, summary, index, projects),
    onTarget: (projectId: string) => onTarget(entry, projectId),
  };
  const { t } = useTranslation();
  return (
    <RowMenu items={<>
      <MenuItem {...boardOpenAction.item(open)}>{t("board.open")}</MenuItem>
      <MenuItem {...copyIdAction.item(() => void copyText(item.id))}>{t("contextMenu.copyId")}</MenuItem>
      {item.url && <MenuItem {...copyUrlAction.item(() => void copyText(item.url))}>{t("contextMenu.copyUrl")}</MenuItem>}
      <BringItems {...bring} />
    </>}><BoardCard value={entry.key} data-flip-id={entry.key} data-brand={sourceBrand(entry.provider)} className={CARD}>
      <span className="flex min-w-0 items-start gap-2">
        <WorkItemKind kind={item.kind} className="pt-0.5" />
        <a
          href="#"
          draggable={false}
          onClick={(e) => {
            e.preventDefault();
            open();
          }}
          title={item.title}
          className="line-clamp-2 min-w-0 flex-1 text-sm leading-snug font-medium break-words no-underline after:absolute after:inset-0"
        >
          {title}
        </a>
      </span>
      <WorkItemMeta
        item={item}
        number={<ExternalNumber provider={entry.provider} id={item.id} url={item.url} label={workItemNumber(item)} />}
        context={context}
        parent={item.parent && short(item.parent.title).title}
        place={place}
        showAssignees={!view.mine}
        blockedTags={parseTags(settings.workItemBlockedTags)}
        now={now}
        summary={summary}
        side={<WorkItemAge item={item} now={now} />}
      />
      {/* O projeto só diz algo quando o item não é de todos os que o quadro mostra. */}
      {own.length < projects.length && <p className="text-muted-fg truncate text-xs">{own.map((project) => project.name).join(", ")}</p>}
      <div className="relative z-1 cursor-default self-start">
        <BringMenu {...bring} />
      </div>
    </BoardCard></RowMenu>
  );
}
