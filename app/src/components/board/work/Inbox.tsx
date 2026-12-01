// A Entrada: o que está aberto no Azure, no GitHub e nas fontes de plugin e ainda não foi trazido.
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Input, InputClear, InputGroup } from "@ui-sdk/react/input";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { Toggle } from "@ui-sdk/react/toggle";
import { CalendarRangeIcon, RefreshCwIcon, SearchIcon, UserIcon, XIcon } from "lucide-react";
import type { PlannedWorkKind, Project } from "@/api";
import { runCommand } from "@/lib/commands";
import { cx } from "@/lib/cx";
import { toolWindows } from "@/lib/tool-windows";
import { sourceBrand, sourceName } from "@/lib/work-item-sources";
import { selectWorkItem, useWorkItemsView } from "@/lib/work-items";
import { BoardCard, BoardList } from "../board-parts";
import { ColumnTitle } from "./ColumnTitle";
import { INBOX, type InboxEntry } from "./model";
import type { Bring, Inbox as InboxData, InboxNotice } from "./use-inbox";
import { CARD, ExternalNumber } from "./WorkCard";
import { workItemNumber } from "@/components/WorkItems";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent p-1 shadow-none";
const pressable = cx(ghost, "data-pressed:bg-muted data-pressed:text-fg");

export function Inbox({ inbox, keys, bring, projects, folded, search, onSearch, onItem, onToggle }: {
  inbox: InboxData;
  /** As chaves na ordem do quadro, que muda enquanto um cartão é arrastado. */
  keys: readonly string[];
  bring: Bring;
  projects: Project[];
  folded: boolean;
  search: string;
  onSearch: (text: string) => void;
  onItem: (id: string) => void;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const [view, update] = useWorkItemsView();
  const name = t("boardWork.column.inbox");
  const byKey = new Map(inbox.entries.map((entry) => [entry.key, entry]));
  const quiet = inbox.entries.length === 0;
  return (
    <section
      aria-label={name}
      className={cx("border-line flex min-h-0 shrink-0 flex-col rounded-xl border border-dashed", folded ? "w-11" : "w-64")}
    >
      <ColumnTitle column={INBOX} total={inbox.entries.length} folded={folded} onToggle={onToggle}>
        <span className="flex items-center">
          <Toggle pressed={view.mine} onPressedChange={(mine) => update({ mine })} aria-label={t("workItems.mine")} title={t("workItems.mine")} className={pressable}>
            <UserIcon aria-hidden className="size-3.5" />
          </Toggle>
          {inbox.sprint && (
            <Toggle pressed={view.sprint} onPressedChange={(sprint) => update({ sprint })} aria-label={t("workItems.sprint")} title={t("workItems.sprint")} className={pressable}>
              <CalendarRangeIcon aria-hidden className="size-3.5" />
            </Toggle>
          )}
          <Button aria-label={t("boardWork.refresh")} title={t("boardWork.refresh")} disabled={inbox.refreshing} onClick={() => void inbox.refresh()} className={ghost}>
            <RefreshCwIcon aria-hidden className={cx("size-3.5", inbox.refreshing && "animate-spin motion-reduce:animate-none")} />
          </Button>
        </span>
      </ColumnTitle>
      {!folded && !inbox.empty && (
        <InputGroup role="search" className="mx-2 mb-1 h-8">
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
      )}
      {!folded && (
        <div className="text-muted-fg flex flex-col gap-1 px-3 text-xs empty:hidden">
          {inbox.notices.map((notice) => <Notice key={notice.key} notice={notice} />)}
          {inbox.failures.map(({ project, message }) => (
            <p key={project.id} className="line-clamp-2" title={message}>{t("boardWork.sourceError", { source: project.name, message })}</p>
          ))}
          {inbox.empty && (
            <>
              <p>{t("boardWork.noSource")}</p>
              <Button className="h-auto self-start px-2 py-1 text-xs" onClick={() => runCommand("settings", { tab: "integrations" })}>
                {t("workItems.openSettings")}
              </Button>
            </>
          )}
          {inbox.term && <p role="status">{t(inbox.searching ? "workItems.searching" : "boardWork.searchScope")}</p>}
          {inbox.brought.map((item) => (
            <p key={item.id} className="min-w-0">
              {t("boardWork.alreadyBrought")}{" "}
              <button type="button" className="text-fg cursor-pointer text-start underline-offset-2 hover:underline" onClick={() => onItem(item.id)}>{item.title}</button>
            </p>
          ))}
          {!inbox.empty && quiet && !inbox.searching && (
            <p role="status">{t(inbox.loading ? "workItems.searching" : !inbox.term ? "boardWork.inboxEmpty" : inbox.brought.length ? "boardWork.searchNoOther" : "workItems.empty")}</p>
          )}
        </div>
      )}
      <BoardList value={INBOX} aria-label={name} className="m-1 flex min-h-16 flex-1 flex-col gap-2 overflow-y-auto overscroll-y-contain rounded-lg p-1">
        {!folded && keys.map((key) => {
          const entry = byKey.get(key);
          return entry && <InboxCard key={key} entry={entry} bring={bring} projects={projects} />;
        })}
      </BoardList>
    </section>
  );
}

function Notice({ notice }: { notice: InboxNotice }) {
  const { t } = useTranslation();
  const { info } = notice;
  const source = `${sourceName(t, info.provider, info)} · ${info.label}`;
  if (notice.type === "error") {
    return <p className="line-clamp-2" title={notice.message}>{t("boardWork.sourceError", { source, message: notice.message })}</p>;
  }
  return <p>{notice.type === "missing" ? t("workItems.missingCli", { binary: info.binary, repo: info.label }) : t("boardWork.limit", { source })}</p>;
}

export function InboxCard({ entry, bring, projects }: { entry: InboxEntry; bring: Bring; projects: Project[] }) {
  const { t } = useTranslation();
  const { item } = entry;
  const place = item.column ?? item.state;
  // Um item de vários projetos segue a política do primeiro deles, de onde a lista veio.
  const kind = item.plan_kind ?? "task";
  const open = () => {
    selectWorkItem({ projectId: entry.projectIds[0]!, provider: entry.provider, id: item.id });
    toolWindows.show("workItems", { focus: true });
  };
  const names = projects.filter((project) => entry.projectIds.includes(project.id));
  const busy = bring.busy.has(entry.key);
  const take = (as: PlannedWorkKind, label: string) => (
    <BringButton
      label={label}
      hint={t("boardWork.bringTitle", { action: label, title: item.title })}
      candidates={names}
      busy={busy}
      onPick={(projectId) => void bring.bring(entry, as, projectId)}
    />
  );
  return (
    <BoardCard value={entry.key} data-flip-id={entry.key} data-brand={sourceBrand(entry.provider)} className={CARD}>
      <p className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
        <ExternalNumber provider={entry.provider} id={item.id} url={item.url} label={workItemNumber(item)} />
        {place && <span className="ms-auto min-w-0 truncate" title={place}>{place}</span>}
      </p>
      <a
        href="#"
        draggable={false}
        onClick={(e) => {
          e.preventDefault();
          open();
        }}
        title={t("itemsBoard.openItem")}
        className="line-clamp-3 text-sm leading-snug font-medium no-underline after:absolute after:inset-0"
      >
        {item.title}
      </a>
      {projects.length > 1 && <p className="text-muted-fg truncate text-xs">{names.map((project) => project.name).join(", ")}</p>}
      <div className="relative z-1 flex cursor-default flex-wrap gap-1 self-start">
        {take(kind, t(`boardWork.bring.${kind}`))}
        {kind !== "task" && take("task", t("boardWork.bring.orTask"))}
      </div>
    </BoardCard>
  );
}

function BringButton({ label, hint, candidates, busy, onPick }: {
  label: string;
  hint: string;
  candidates: Project[];
  busy: boolean;
  onPick: (projectId: string) => void;
}) {
  const { t } = useTranslation();
  const className = "h-auto px-2 py-0.5 text-xs";
  if (candidates.length === 1) {
    return <Button disabled={busy} title={hint} className={className} onClick={() => onPick(candidates[0]!.id)}>{label}</Button>;
  }
  return (
    <Menu onAction={(value) => typeof value === "string" && onPick(value)}>
      <MenuTrigger disabled={busy} title={hint} className={className}>{label}</MenuTrigger>
      <MenuContent aria-label={t("boardWork.chooseProject")} className="min-w-40">
        {candidates.map((project) => <MenuItem key={project.id} value={project.id}>{project.name}</MenuItem>)}
      </MenuContent>
    </Menu>
  );
}
