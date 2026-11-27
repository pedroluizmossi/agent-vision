import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { Toggle } from "@ui-sdk/react/toggle";
import {
  CalendarRangeIcon,
  Maximize2Icon,
  PanelBottomIcon,
  PanelLeftIcon,
  RefreshCwIcon,
  SendIcon,
  SplineIcon,
  UserIcon,
  XIcon,
} from "lucide-react";
import type { IntegrationProvider, WorkItem } from "@/api";
import { useProjectWorkItems } from "@/hooks/use-project-work-items";
import { INTEGRATION_BRAND } from "@/lib/brands";
import { runCommand } from "@/lib/commands";
import { cx } from "@/lib/cx";
import { useProjects, useRefreshWorkItems, workItemQuery } from "@/lib/daemon";
import { toolWindows } from "@/lib/tool-windows";
import {
  groupWorkItems,
  orderColumns,
  selectWorkItem,
  sourceKey,
  useWorkItemsView,
  type SourceTasksSummary,
} from "@/lib/work-items";
import { ProviderIcon, SourceTasksBadge, delegateWorkItem, workItemNumber } from "../WorkItems";
import type { ItemsLayout } from "./ItemsSplit";
import type { LinkMode } from "./LinkOverlay";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";
const pressable = cx(ghost, "data-pressed:bg-muted data-pressed:text-fg");
const LINK_MODES: readonly LinkMode[] = ["active", "all", "none"];

/**
 * O board de work items ao lado do quadro: as colunas do board do Azure DevOps (ou o estado das
 * issues do GitHub) com os cartões dos itens. Cada cartão tem `data-work-item`, que o `LinkOverlay`
 * liga às tarefas que saíram dele.
 */
export function WorkItemsBoard({
  projectId: boardProject,
  links,
  onLinksChange,
  layout,
  onLayoutChange,
  expanded,
  onExpandedChange,
  onClose,
}: {
  /** Projeto do quadro; sem ele (todos os projetos), vale o escolhido aqui. */
  projectId?: string;
  links: LinkMode;
  onLinksChange: (mode: LinkMode) => void;
  layout: ItemsLayout;
  onLayoutChange: (layout: ItemsLayout) => void;
  expanded: boolean;
  onExpandedChange: (expanded: boolean) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const [view, update] = useWorkItemsView();
  const known = (id: string | null | undefined) => (id && projects.some((p) => p.id === id) ? id : null);
  const projectId = known(boardProject) ?? known(view.projectId) ?? projects[0]?.id ?? null;
  const { sources, source, provider, filters, ready, items, list, summaries } = useProjectWorkItems(projectId, view);
  const refresh = useRefreshWorkItems();
  const qc = useQueryClient();
  const [delegating, setDelegating] = useState<string | null>(null);

  const delegate = async (id: string) => {
    if (!projectId) return;
    setDelegating(id);
    try {
      delegateWorkItem(projectId, await qc.fetchQuery(workItemQuery(projectId, provider, id)));
    } catch (e) {
      toast.error(t("workItems.loadError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      setDelegating(null);
    }
  };
  const openItem = (id: string) => {
    if (!projectId) return;
    selectWorkItem({ projectId, provider, id });
    toolWindows.show("workItems", { focus: true });
  };

  const title = t(`itemsBoard.title.${provider}`);
  return (
    <section
      aria-label={title}
      data-brand={source && INTEGRATION_BRAND[source.provider]}
      className="flex h-full min-h-0 min-w-0 flex-col"
    >
      <header className="border-line flex min-w-0 flex-wrap items-center gap-1 border-b px-3 py-1.5">
        <ProviderIcon provider={provider} className="size-4" />
        <h2 className="truncate px-1 text-sm font-medium">{title}</h2>
        {source && <span className="text-muted-fg truncate text-xs">{source.label}</span>}
        <div className="ms-auto flex shrink-0 items-center gap-1">
          {!boardProject && projects.length > 1 && (
            <Select
              value={projectId}
              onValueChange={(value) => typeof value === "string" && update({ projectId: value, provider: null })}
              items={projects.map((p) => ({ value: p.id, label: p.name }))}
            >
              <SelectTrigger aria-label={t("workItems.project")} className="h-auto min-w-32 justify-between py-1 text-xs">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {projects.map((p) => (
                  <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
          {(sources.data?.length ?? 0) > 1 && (
            <Select
              value={provider}
              onValueChange={(value) =>
                (value === "github" || value === "azure_devops") && update({ provider: value as IntegrationProvider })
              }
              items={sources.data!.map((s) => ({ value: s.provider, label: t(`workItems.provider.${s.provider}`) }))}
            >
              <SelectTrigger aria-label={t("workItems.source")} className="h-auto min-w-28 justify-between py-1 text-xs">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {sources.data!.map((s) => (
                  <SelectItem key={s.provider} value={s.provider}>{t(`workItems.provider.${s.provider}`)}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
          {ready && (
            <>
              <Toggle
                pressed={view.mine}
                onPressedChange={(mine) => update({ mine })}
                aria-label={t("workItems.mine")}
                title={t("workItems.mine")}
                className={pressable}
              >
                <UserIcon aria-hidden className="size-4" />
              </Toggle>
              {source?.sprint && (
                <Toggle
                  pressed={view.sprint}
                  onPressedChange={(sprint) => update({ sprint })}
                  aria-label={t("workItems.sprint")}
                  title={t("workItems.sprint")}
                  className={pressable}
                >
                  <CalendarRangeIcon aria-hidden className="size-4" />
                </Toggle>
              )}
            </>
          )}
          {!expanded && (
          <Select
            value={links}
            onValueChange={(value) => {
              const mode = LINK_MODES.find((m) => m === value);
              if (mode) onLinksChange(mode);
            }}
            items={LINK_MODES.map((m) => ({ value: m, label: t(`itemsBoard.links.${m}`) }))}
          >
            <SelectTrigger aria-label={t("itemsBoard.links")} title={t("itemsBoard.linksHint")} className="h-auto min-w-36 justify-between py-1 text-xs">
              <SplineIcon aria-hidden className="text-muted-fg size-3.5" />
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {LINK_MODES.map((m) => (
                <SelectItem key={m} value={m}>{t(`itemsBoard.links.${m}`)}</SelectItem>
              ))}
            </SelectContent>
          </Select>
          )}
          <Button
            aria-label={t("workItems.refresh")}
            title={t("workItems.refresh")}
            disabled={!ready || refresh.isPending}
            onClick={() =>
              projectId &&
              refresh.mutate(
                { projectId, provider, q: "", filters },
                { onError: (e) => toast.error(t("workItems.loadError"), { description: e.message }) },
              )
            }
            className={ghost}
          >
            <RefreshCwIcon aria-hidden className={cx("size-4", refresh.isPending && "animate-spin motion-reduce:animate-none")} />
          </Button>
          <Button
            aria-label={t(layout === "side" ? "itemsBoard.moveBelow" : "itemsBoard.moveSide")}
            title={t(layout === "side" ? "itemsBoard.moveBelow" : "itemsBoard.moveSide")}
            onClick={() => onLayoutChange(layout === "side" ? "below" : "side")}
            className={ghost}
          >
            {layout === "side" ? <PanelBottomIcon aria-hidden className="size-4" /> : <PanelLeftIcon aria-hidden className="size-4" />}
          </Button>
          <Toggle
            pressed={expanded}
            onPressedChange={onExpandedChange}
            aria-label={t("itemsBoard.expand")}
            title={t("itemsBoard.expandHint")}
            className={pressable}
          >
            <Maximize2Icon aria-hidden className="size-4" />
          </Toggle>
          <Button aria-label={t("itemsBoard.close")} title={t("itemsBoard.close")} onClick={onClose} className={ghost}>
            <XIcon aria-hidden className="size-4" />
          </Button>
        </div>
      </header>

      {projects.length === 0 ? (
        <p className="text-muted-fg p-4 text-sm">{t("workItems.noProjects")}</p>
      ) : sources.isPending ? null : !source ? (
        <div className="text-muted-fg flex flex-col items-start gap-2 p-4 text-sm">
          <p>{t("workItems.noSource", { project: projects.find((p) => p.id === projectId)?.name ?? "" })}</p>
          <Button className="h-auto px-2 py-1 text-xs" onClick={() => runCommand("settings", { tab: "integrations" })}>
            {t("workItems.openSettings")}
          </Button>
        </div>
      ) : !source.available ? (
        <p className="text-muted-fg p-4 text-sm">{t("workItems.missingCli", { binary: source.binary, repo: source.label })}</p>
      ) : items.isError ? (
        <p role="alert" className="text-failed p-4 text-sm">{items.error.message}</p>
      ) : items.isPending ? (
        <p role="status" className="text-muted-fg p-4 text-sm">{t("workItems.searching")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg p-4 text-sm">{t("workItems.empty")}</p>
      ) : (
        <div className="flex min-h-0 flex-1 gap-3 overflow-x-auto p-3">
          {orderColumns(groupWorkItems(list)).map((column) => {
            const name = column.name || t("workItems.noColumn");
            return (
              <section key={column.name} aria-label={name} className="bg-muted/40 flex min-h-0 w-60 shrink-0 flex-col rounded-lg">
                <h3 className="flex items-center gap-2 px-3 pt-2.5 pb-1 text-sm font-medium">
                  <span className="truncate">{name}</span>
                  <span className="text-muted-fg ms-auto text-xs font-normal tabular-nums">{column.items.length}</span>
                </h3>
                <ul className="m-1 flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto overscroll-y-contain p-1">
                  {column.items.map((item) => (
                    <ItemCard
                      key={item.id}
                      item={item}
                      summary={summaries.get(item.id)}
                      delegating={delegating === item.id}
                      onOpen={() => openItem(item.id)}
                      onDelegate={() => void delegate(item.id)}
                    />
                  ))}
                </ul>
              </section>
            );
          })}
        </div>
      )}
    </section>
  );
}

function ItemCard({ item, summary, delegating, onOpen, onDelegate }: {
  item: WorkItem;
  summary: SourceTasksSummary | undefined;
  delegating: boolean;
  onOpen: () => void;
  onDelegate: () => void;
}) {
  const { t } = useTranslation();
  const active = (summary?.active ?? 0) > 0;
  return (
    <li
      data-work-item={sourceKey(item.provider, item.id)}
      data-active={active ? "" : undefined}
      className={cx(
        "group border-line bg-bg relative flex shrink-0 flex-col gap-1 rounded-lg border py-2 ps-3 pe-1.5",
        "before:bg-brand before:absolute before:inset-y-2 before:start-0 before:w-0.5 before:rounded-pill",
        "data-active:border-running/60",
      )}
    >
      <div className="flex min-w-0 items-start gap-1">
        <button
          type="button"
          onClick={onOpen}
          title={t("itemsBoard.openItem")}
          className="flex min-w-0 flex-1 cursor-pointer flex-col items-start gap-0.5 text-start"
        >
          <span className="text-muted-fg text-xs tabular-nums">{workItemNumber(item)}</span>
          <span className="line-clamp-3 text-sm font-medium">{item.title}</span>
        </button>
        <Button
          aria-label={t("workItems.delegateItem", { title: item.title })}
          title={t("workItems.delegate")}
          disabled={delegating}
          onClick={onDelegate}
          className={cx(ghost, "shrink-0 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 focus-visible:opacity-100")}
        >
          <SendIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
      {(item.assignees.length > 0 || summary) && (
        <div className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
          <span className="min-w-0 flex-1 truncate">{item.assignees.join(", ")}</span>
          {summary && <SourceTasksBadge summary={summary} />}
        </div>
      )}
    </li>
  );
}
