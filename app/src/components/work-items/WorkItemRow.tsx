import { useNavigate } from "@tanstack/react-router";
import { useProjects } from "@/lib/daemon";
import { useWorkIndex } from "@/lib/planned-work";
import { copyText } from "../menus/ActionMenu";
import { BringItems } from "../board/work/BringMenu";
import { useBring } from "../board/work/use-inbox";
import { inboxEntries, adoptable } from "../board/work/model";
import { useWorkActions } from "../board/plan/WorkActions";
import { useEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContextTrigger, MenuContent, MenuItem, MenuSub, MenuSubContent, MenuSubTrigger, MenuTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { ChevronRightIcon, EllipsisVerticalIcon, ExternalLinkIcon, SendIcon } from "lucide-react";
import type { IntegrationProvider, PlannedWorkItem, WorkItem } from "@/api";
import { cx } from "@/lib/cx";
import { openExternal } from "@/lib/links";
import type { ShortTitle } from "@/lib/work-item-list";
import type { SourceTasksSummary } from "@/lib/work-items";
import { workItemNumber } from "../WorkItems";
import { WorkItemKind } from "./WorkItemKind";
import { WorkItemAge, WorkItemMeta } from "./WorkItemMeta";
import { useStateMenu } from "./WorkItemState";
import { defineControl } from "@/lib/control-actions";

const freshAction = defineControl("workItemRow.fresh", "workWatch.fresh");
const delegateItemAction = defineControl("workItemRow.delegateItem", "workItems.delegateItem");
const copyIdAction = defineControl("workItemRow.copyId", "contextMenu.copyId");
const copyUrlAction = defineControl("workItemRow.copyUrl", "contextMenu.copyUrl");
const openInBrowserAction = defineControl("workItemRow.openInBrowser", "workItems.openInBrowser");


const action = "text-muted-fg hover:text-fg h-auto shrink-0 border-transparent bg-transparent px-1 py-1 shadow-none";

/** Um item da lista. `place` é a coluna ou o estado, quando o grupo não o diz. */
export function WorkItemRow({ projectId, provider, item, short, parent, place, showAssignees, blockedTags, now, summary, selected, compact, delegating, fresh = false, onOpen, onDelegate }: {
  projectId: string;
  provider: IntegrationProvider;
  item: WorkItem;
  short: ShortTitle;
  /** O título do pai, encurtado como o do item. */
  parent: string | null;
  place: string | null;
  showAssignees: boolean;
  blockedTags: readonly string[];
  now: number;
  summary: SourceTasksSummary | undefined;
  selected: boolean;
  /** Coluna estreita: a idade vai para a segunda linha, e as ações só aparecem no mouse ou no foco. */
  compact: boolean;
  delegating: boolean;
  /** Mudou desde que o usuário abriu o item pela última vez (a vigia, `lib/work-watch.ts`). */
  fresh?: boolean;
  onOpen: () => void;
  onDelegate: () => void;
}) {
  const { t } = useTranslation();
  const [menu, setMenu] = useState(false);
  const [states, setStates] = useState(false);
  const state = useStateMenu({ projectId, provider, item, open: menu && states });
  const planning = usePlanning(projectId);
  const side = <WorkItemAge item={item} now={now} />;
  const delegateItemActionProps = delegateItemAction.bind(onDelegate, { disabled: delegating });
  return (
    <Menu open={menu} onOpenChange={setMenu}>
      <MenuContextTrigger render={<li />} disabled={state.pending} className={cx("group relative flex min-w-0 items-start gap-0.5 px-2", selected ? "bg-muted" : "hover:bg-muted/60")}>
        <button
          type="button"
          data-work-item={item.id}
          aria-current={selected || undefined}
          title={item.title}
          {...freshAction.button(onOpen)}
          className="flex min-w-0 flex-1 cursor-pointer items-start gap-2 rounded-md px-1 py-1.5 text-start"
        >
          <WorkItemKind kind={item.kind} className="pt-0.5" />
          <span className="flex min-w-0 flex-1 flex-col gap-0.5">
            <span className="line-clamp-2 text-sm font-medium break-words">
              {fresh && (
                <span data-fresh className="bg-primary me-1.5 inline-block size-2 rounded-pill align-middle">
                  <span className="sr-only">{t("workWatch.fresh")}</span>
                </span>
              )}
              <span className="sr-only">{workItemNumber(item)}</span>{" "}
              {short.title}
            </span>
            <WorkItemMeta
              item={item}
              context={short.context}
              parent={parent}
              place={place}
              showAssignees={showAssignees}
              blockedTags={blockedTags}
              now={now}
              summary={summary}
              side={compact ? side : undefined}
            />
          </span>
          {!compact && <span className="text-muted-fg flex shrink-0 flex-col items-end gap-0.5 pt-0.5 text-xs tabular-nums">{side}</span>}
        </button>
        <span
          className={cx(
            "flex shrink-0 items-center pt-1",
            compact && "bg-muted absolute end-1 top-0.5 rounded-md pt-0",
            compact && !menu && "pointer-events-none opacity-0 group-focus-within:pointer-events-auto group-focus-within:opacity-100 group-hover:pointer-events-auto group-hover:opacity-100",
          )}
        >
          <Button aria-label={t("workItems.delegateItem", { title: item.title })} title={t("workItems.delegate")} {...delegateItemActionProps.button} className={action}>
            <SendIcon aria-hidden className="size-3.5" />
          </Button>
          <MenuTrigger aria-label={t("workItems.actions", { title: item.title })} disabled={state.pending} className={action}>
            <EllipsisVerticalIcon aria-hidden className="size-3.5" />
          </MenuTrigger>
        </span>
      </MenuContextTrigger>
      <MenuContent>
        <MenuItem {...copyIdAction.item(() => void copyText(item.id))}>{t("contextMenu.copyId")}</MenuItem>
        {item.url && <MenuItem {...copyUrlAction.item(() => void copyText(item.url))}>{t("contextMenu.copyUrl")}</MenuItem>}
        {menu && <PlanningItems projectId={projectId} item={item} provider={provider} summary={summary} planning={planning} />}
        <MenuItem {...delegateItemActionProps.item}>
          <SendIcon aria-hidden className="size-3.5" />
          {t("workItems.delegate")}
        </MenuItem>
        {item.url && (
          <MenuItem {...openInBrowserAction.item(() => { openExternal(item.url).catch((e: Error) => toast.error(t("workItems.openError"), { description: e.message })); })}>
            <ExternalLinkIcon aria-hidden className="size-3.5" />
            {t("workItems.openInBrowser")}
          </MenuItem>
        )}
        <MenuSub open={states} onOpenChange={setStates}>
          <MenuSubTrigger>
            <span className="flex-1">{t("workItems.state.button")}</span>
            {item.state && <span className="text-muted-fg text-xs">{item.state}</span>}
            <ChevronRightIcon aria-hidden className="size-3.5" />
          </MenuSubTrigger>
          <MenuSubContent>{state.items}</MenuSubContent>
        </MenuSub>
      </MenuContent>
      {state.dialog}
    </Menu>
  );
}

type DelegateWork = RefObject<((item: PlannedWorkItem) => void) | undefined>;

// Trazer fica na linha, não no menu: o menu fecha (e desmonta estas opções) antes de a importação voltar.
function usePlanning(projectId: string) {
  const navigate = useNavigate();
  const plan = (id: string) => void navigate({ to: "/board/$projectId", params: { projectId }, search: { view: "plan", item: id } });
  const delegate: DelegateWork = useRef(undefined);
  const bring = useBring((saved) => delegate.current?.(saved), (saved) => plan(saved.id));
  return { bring, delegate, plan };
}

function PlanningItems({ projectId, item, provider, summary, planning: { bring, delegate, plan } }: {
  projectId: string; item: WorkItem; provider: IntegrationProvider; summary?: SourceTasksSummary;
  planning: ReturnType<typeof usePlanning>;
}) {
  const index = useWorkIndex();
  const actions = useWorkActions(index, plan);
  useEffect(() => { delegate.current = actions.delegate; });
  const projects = useProjects().data ?? [];
  const entry = inboxEntries([{ projectIds: [projectId], provider, items: [item] }], index)[0];
  if (!entry) return null;
  return <BringItems entry={entry} projects={projects.filter((p) => p.id === projectId)} target={projectId}
    executions={adoptable(entry, summary, index, projects)} busy={bring.busy.has(entry.key)}
    onBring={(source, kind, options) => void bring.bring(source, kind, projectId, options)} />;
}
