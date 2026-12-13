// O detalhe do item, ao lado de qualquer visão do quadro.
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { XIcon } from "lucide-react";
import { useMediaQuery } from "@/hooks/use-media-query";
import { useProjects } from "@/lib/daemon";
import { useWorkIndex, useWorkOverview, workPath } from "@/lib/planned-work";
import { workRow } from "./work-row";
import { WorkDetails } from "./WorkDetails";
import { defineControl } from "@/lib/control-actions";

const closePanelAction = defineControl("workItemPanel.closePanel", "boardPlan.closePanel");


/** Onde o Esc já tem dono: um diálogo, menu ou lista abertos a partir do painel. */
const OWN_ESCAPE = "dialog, [role=dialog], [role=alertdialog], [role=listbox], [role=menu], [aria-expanded=true]";

export function WorkItemPanel({ itemId, onClose, onItem }: { itemId: string; onClose: () => void; onItem: (id: string) => void }) {
  const { t } = useTranslation();
  const overview = useWorkOverview();
  const index = useWorkIndex();
  const projects = useProjects().data ?? [];
  const wide = useMediaQuery("(min-width: 64rem)");
  const panel = useRef<HTMLElement>(null);
  const item = index.byId.get(itemId);
  const project = projects.find(({ id }) => id === item?.project_id);
  const ancestors = item ? workPath(index, item).slice(0, -1) : [];
  // Em tela estreita o painel cobre a visão: o foco vai para ele.
  useEffect(() => {
    if (!wide) panel.current?.focus();
  }, [wide, itemId]);
  const close = () => {
    onClose();
    const opener = workRow(itemId);
    setTimeout(() => opener?.focus(), 0);
  };
  return (
    <aside
      ref={panel}
      tabIndex={-1}
      aria-label={t("boardPlan.panel")}
      onKeyDown={(event) => {
        const target = event.target as HTMLElement;
        if (event.key !== "Escape" || event.defaultPrevented || !event.currentTarget.contains(target)) return;
        if (target.closest(OWN_ESCAPE)) return;
        event.preventDefault();
        close();
      }}
      className="border-line flex min-h-0 w-full shrink-0 flex-col overflow-y-auto overscroll-contain lg:w-100 lg:border-s"
    >
      <header className="border-line bg-bg sticky top-0 z-10 flex items-center gap-2 border-b px-4 py-2">
        <p className="text-muted-fg min-w-0 flex-1 truncate text-xs">
          {[project?.name, ...ancestors.map(({ title }) => title)].filter(Boolean).join(" · ") || t("boardPlan.panel")}
        </p>
        <Button data-variant="ghost" aria-label={t("boardPlan.closePanel")} {...closePanelAction.button(close)}>
          <XIcon aria-hidden className="size-4" />
        </Button>
      </header>
      {item ? (
        <WorkDetails key={item.id} item={item} index={index} onItem={onItem} />
      ) : overview.isError ? (
        <p role="alert" className="text-failed p-4 text-sm">{overview.error.message}</p>
      ) : (
        <p role="status" className="text-muted-fg p-4 text-sm">{t(overview.isPending ? "plannedWork.loading" : "boardPlan.itemNotFound")}</p>
      )}
    </aside>
  );
}
