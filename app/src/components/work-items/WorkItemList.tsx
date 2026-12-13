import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { toast } from "@ui-sdk/react/toast";
import { ChevronDownIcon } from "lucide-react";
import type { IntegrationProvider, WorkItem } from "@/api";
import { useNow } from "@/hooks/use-now";
import { cx } from "@/lib/cx";
import { workItemQuery } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { commonPrefix, filterList, groupList, parseTags, shortTitle, type ListFilters, type ListGroup } from "@/lib/work-item-list";
import type { SourceTasksSummary, WorkItemsView } from "@/lib/work-items";
import { unseenItems, useWorkWatch } from "@/lib/work-watch";
import { delegateWorkItem } from "../WorkItems";
import { WorkItemRow } from "./WorkItemRow";
import { defineControl } from "@/lib/control-actions";

const clearFiltersAction = defineControl("workItemList.clearFilters", "workItems.clearFilters");


/**
 * Os itens em grupos recolhíveis. ↑/↓, Home e End andam pelos itens abertos e Enter abre o detalhe. Durante
 * uma busca todos os grupos abrem: um resultado escondido pareceria não existir.
 */
export function WorkItemList({ projectId, provider, items, filters, onClearFilters, summaries, columns, view, onView, searching, selected, compact, focusItem, onFocused, onOpen }: {
  projectId: string;
  provider: IntegrationProvider;
  items: readonly WorkItem[];
  filters: ListFilters;
  onClearFilters: () => void;
  summaries: ReadonlyMap<string, SourceTasksSummary>;
  columns: readonly string[] | undefined;
  view: WorkItemsView;
  onView: (patch: Partial<WorkItemsView>) => void;
  searching: boolean;
  selected: string | null;
  /** Coluna estreita, ao lado do item aberto. */
  compact: boolean;
  /** Item que recebe o foco (o que estava aberto no detalhe). */
  focusItem: string | null;
  onFocused: () => void;
  onOpen: (id: string) => void;
}) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const now = useNow(60_000);
  const settings = useUserSettings();
  const nav = useRef<HTMLElement>(null);
  const [delegating, setDelegating] = useState<string | null>(null);
  const blocked = parseTags(settings.workItemBlockedTags);
  const fresh = unseenItems(useWorkWatch().data, provider, projectId);
  // Da lista inteira, para o título não mudar de tamanho ao filtrar.
  const common = commonPrefix(items.map((item) => item.title));
  const shown = filterList(items, filters);
  const groups = groupList(shown, view.grouping, columns, summaries);

  const rows = () => [...(nav.current?.querySelectorAll<HTMLElement>("[data-work-item]") ?? [])];
  useEffect(() => {
    if (!focusItem) return;
    rows().find((row) => row.dataset.workItem === focusItem)?.focus();
    onFocused();
  }, [focusItem, onFocused]);

  // Encolher a lista muda a altura das linhas: o item aberto continua à vista.
  useEffect(() => {
    if (compact && selected) rows().find((row) => row.dataset.workItem === selected)?.scrollIntoView?.({ block: "nearest" });
  }, [compact, selected]);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const row = (event.target as HTMLElement).closest<HTMLElement>("[data-work-item]");
    if (!row || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const list = rows();
    const at = list.indexOf(row);
    const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: list.length - 1 }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    list[next]?.focus();
  };

  const delegate = async (id: string) => {
    setDelegating(id);
    try {
      delegateWorkItem(projectId, await qc.fetchQuery(workItemQuery(projectId, provider, id)));
    } catch (e) {
      toast.error(t("workItems.loadError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      setDelegating(null);
    }
  };

  const groupName = (group: ListGroup) =>
    group.type === "off" ? t("workItems.offBoard")
      : group.type === "run" ? t(`workItems.run.${group.name}`)
        : group.name || t(view.grouping === "kind" ? "workItems.noKind" : "workItems.noColumn");

  if (shown.length === 0) {
    return (
      <div className="text-muted-fg flex flex-col items-start gap-2 p-4 text-sm">
        <p>{t("workItems.emptyFiltered")}</p>
        <Button className="h-auto px-2 py-1 text-xs" {...clearFiltersAction.button(onClearFilters)}>{t("workItems.clearFilters")}</Button>
      </div>
    );
  }
  return (
    <nav ref={nav} aria-label={t("workItems.list")} onKeyDown={onKeyDown} className="pb-2">
      {groups.map((group) => {
        const open = searching || !view.collapsed.includes(group.id);
        return (
          <Collapsible
            key={group.id}
            open={open}
            disabled={searching}
            onOpenChange={(next) => onView({
              collapsed: next ? view.collapsed.filter((id) => id !== group.id) : [...view.collapsed, group.id],
            })}
            render={<section aria-label={groupName(group)} />}
          >
            <h3 className="bg-bg sticky top-0 z-1">
              <CollapsibleTrigger className="text-muted-fg hover:text-fg flex h-8 w-full items-center justify-start gap-1.5 border-transparent bg-transparent px-2 text-xs font-medium shadow-none">
                <ChevronDownIcon aria-hidden className={cx("size-3.5 shrink-0 transition-transform motion-reduce:transition-none", !open && "-rotate-90")} />
                <span className="truncate">{groupName(group)}</span>
                <span className="tabular-nums">{group.items.length}</span>
              </CollapsibleTrigger>
            </h3>
            <CollapsiblePanel>
              <ul>
                {group.items.map((item) => (
                  <WorkItemRow
                    key={item.id}
                    projectId={projectId}
                    provider={provider}
                    item={item}
                    short={settings.workItemShortTitles ? shortTitle(item.title, common) : { title: item.title, context: [] }}
                    parent={item.parent && (settings.workItemShortTitles ? shortTitle(item.parent.title, common).title : item.parent.title)}
                    place={group.type === "named" && view.grouping === "column" ? null : item.column ?? item.state}
                    showAssignees={!view.mine}
                    blockedTags={blocked}
                    now={now}
                    summary={summaries.get(item.id)}
                    selected={selected === item.id}
                    compact={compact}
                    delegating={delegating === item.id}
                    fresh={fresh.has(item.id)}
                    onOpen={() => onOpen(item.id)}
                    onDelegate={() => void delegate(item.id)}
                  />
                ))}
              </ul>
            </CollapsiblePanel>
          </Collapsible>
        );
      })}
    </nav>
  );
}
