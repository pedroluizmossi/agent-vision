// Peças comuns das listas da barra lateral: seção, paginação, datas, marcas e menus de linha.

import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ActionButton } from "@/components/ActionButton";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { ListboxItem } from "@ui-sdk/react/listbox";
import { MenuTrigger } from "@ui-sdk/react/menu";
import { ChevronRightIcon, CornerDownRightIcon, EllipsisIcon, PinIcon, PlusIcon } from "lucide-react";
import type { Project, Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { cx } from "@/lib/cx";
import { setSectionCollapsed, useSidebarState } from "@/lib/sidebar-state";
import { age, count, dateTime, localDay } from "@/lib/format";
import { useUserSettings } from "@/lib/settings-context";
import { LabelList } from "@/components/TaskLabels";

export const SIDEBAR_PAGE = 10;

/**
 * Shows the first items of a long list, growing on demand, and always keeps the selected item and the
 * first `least` items visible.
 */
export function useLimited<T>(items: T[], selectedIndex: number, least = 0) {
  const [limit, setLimit] = useState(SIDEBAR_PAGE);
  // O que não dá para esconder: a primeira página, o item aberto e os `least` primeiros.
  const floor = Math.max(SIDEBAR_PAGE, selectedIndex + 1, least);
  const shown = Math.min(items.length, Math.max(limit, floor));
  return {
    visible: items.slice(0, shown),
    remaining: items.length - shown,
    more: () => setLimit(shown + SIDEBAR_PAGE * 2),
    less: shown > floor ? () => setLimit(SIDEBAR_PAGE) : undefined,
  };
}

export function SidebarDate({ iso }: { iso: string }) {
  const { sidebarDates } = useUserSettings();
  const now = useNow(60_000);
  if (sidebarDates === "hidden") return null;
  return <time className="ms-auto shrink-0 tabular-nums" dateTime={iso} title={dateTime(iso)}>
    {sidebarDates === "full" ? localDay(iso) : age(iso, now)}
  </time>;
}

export function EntryMenu({ name }: { name: string }) {
  const { t } = useTranslation();
  const label = t("sidebar.entryOptions", { name });
  return (
    <MenuTrigger aria-label={label} title={label}
      onKeyDown={(event) => {
        // A lista não deve abrir a opção destacada enquanto o foco está no menu da linha.
        if (["Enter", " ", "ArrowDown", "ArrowUp"].includes(event.key)) event.stopPropagation();
      }}
      className="av-entry-menu text-muted-fg hover:text-fg absolute end-1 top-1 size-6 border-transparent bg-transparent p-0 shadow-none">
      <EllipsisIcon aria-hidden className="size-3.5" />
    </MenuTrigger>
  );
}

const quickAction = "size-6 shrink-0 border-transparent bg-transparent p-0 text-muted-fg shadow-none hover:bg-muted hover:text-fg";

export function ProjectShortcut({ project, chat }: { project: Project; chat?: boolean }) {
  const { t } = useTranslation();
  const name = t(chat ? "sidebar.newChat" : "sidebar.newTask", { name: project.name });
  return <ActionButton id={chat ? "go.newChat" : "project.delegate"} icon={PlusIcon} iconOnly
    target={{ kind: "project", project, cwd: project.path }} className={quickAction} label={name} hint={name} />;
}

export function Section({ title, stateKey, reveal, children, action }: {
  title: string; stateKey: string; reveal: boolean; children: ReactNode; action?: ReactNode;
}) {
  const collapsed = useSidebarState((s) => !!s.collapsed[stateKey]);
  useEffect(() => {
    if (reveal) setSectionCollapsed(stateKey, false);
  }, [reveal, stateKey]);
  return (
    <Collapsible open={!collapsed} onOpenChange={(open) => setSectionCollapsed(stateKey, !open)}>
      <div className="flex min-w-0 items-center gap-1">
        <CollapsibleTrigger title={title} className="group text-muted-fg hover:text-fg flex min-h-6 min-w-0 flex-1 items-center gap-1 px-1 text-left text-xs font-medium">
          <ChevronRightIcon aria-hidden className="size-3 shrink-0 group-data-open:rotate-90" />
          <span className="min-w-0 flex-1 truncate">{title}</span>
        </CollapsibleTrigger>
        {action}
      </div>
      <CollapsiblePanel>
        <div className="space-y-1 pt-0.5">{children}</div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

export function ShowMore({ remaining, more, less }: { remaining: number; more: () => void; less?: () => void }) {
  const { t } = useTranslation();
  if (remaining <= 0 && !less) return null;
  return (
    <div className="flex gap-2">
      {remaining > 0 && (
        <Button onClick={more} className="flex-1 text-xs">
          {t("sidebar.showMore", { count: remaining })}
        </Button>
      )}
      {less && (
        <Button onClick={less} className="flex-1 text-xs">
          {t("sidebar.showLess")}
        </Button>
      )}
    </div>
  );
}

export function PinnedMark({ task }: { task: Task }) {
  const { t } = useTranslation();
  if (!task.pinned) return null;
  return (
    <>
      <PinIcon aria-hidden className="text-primary me-1 inline size-3 align-[-1px]" />
      <span className="sr-only">{t("sidebar.pinned")} </span>
    </>
  );
}

/** As etiquetas e por que a conversa parou (falha, entrega retida), entre o título e os metadados da linha. */
export function RowState({ task }: { task: Task }) {
  const { t } = useTranslation();
  return (
    <>
      <LabelList labels={task.labels} />{" "}
      {task.status === "failed" && task.failure && (
        <span className="text-failed ps-4 text-xs">{t(`failure.${task.failure}.title`)} </span>
      )}
      {task.status === "blocked" && <span className="text-blocked ps-4 text-xs">{t("task.status.blocked")} </span>}
    </>
  );
}

export function SubtaskMark() {
  const { t } = useTranslation();
  return (
    <span className="inline-flex shrink-0 items-center gap-1">
      <CornerDownRightIcon aria-hidden className="size-3" />
      {t("sidebar.subtask")}
    </span>
  );
}

/** Valor da linha que abre e fecha as subtarefas de uma tarefa no `Listbox`. */
export const SUBTASKS_PREFIX = "subtasks:";

/** A linha "↳ N" que abre e fecha o que está aninhado: subtarefas de uma tarefa, subagents de uma sessão. */
export function NestedToggle({ value, name, total, text, open, mark }: {
  value: string;
  name: string;
  total: number;
  text: string;
  open: boolean;
  mark?: ReactNode;
}) {
  return (
    <ListboxItem
      value={value}
      label={name}
      aria-label={name}
      data-open={open ? "" : undefined}
      data-subtasks-toggle=""
      data-flip-id={value}
      className="text-muted-fg data-highlighted:bg-muted hover:text-fg -mt-1 ms-4 flex items-center gap-1.5 rounded-lg px-2 py-0.5 text-left text-xs"
    >
      <ChevronRightIcon aria-hidden className={cx("size-3 shrink-0", open && "rotate-90")} />
      <CornerDownRightIcon aria-hidden className="size-3 shrink-0" />
      <span aria-hidden className="tabular-nums">{count(total)}</span>
      {mark}
      <span aria-hidden className="truncate">{text}</span>
    </ListboxItem>
  );
}
