import { useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Resizable, ResizableHandle, ResizablePanel } from "@ui-sdk/react/resizable";
import { useMediaQuery } from "@/hooks/use-media-query";
import { cx } from "@/lib/cx";
import { layoutStorage } from "@/lib/layout";
import { LinkOverlay, type LinkMode } from "./LinkOverlay";

const PANEL = "grid min-h-0 min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] p-0";

/** O board de work items à esquerda do quadro de tarefas ou embaixo dele. */
export type ItemsLayout = "side" | "below";

/**
 * O board de work items e o quadro de tarefas lado a lado ou um sobre o outro (em telas estreitas,
 * sempre um sobre o outro), com as linhas entre os itens e as tarefas por cima dos dois. Expandido,
 * o board de work items ocupa a área toda. O destaque do item sob o ponteiro fica aqui, para não
 * redesenhar as colunas a cada cartão que o ponteiro cruza.
 */
export function ItemsSplit({ items, tasks, links, layout, expanded }: {
  items: ReactNode;
  tasks: ReactNode;
  links: LinkMode;
  layout: ItemsLayout;
  expanded: boolean;
}) {
  const { t } = useTranslation();
  const area = useRef<HTMLDivElement>(null);
  const [focus, setFocus] = useState<string | null>(null);
  const wide = useMediaQuery("(min-width: 1024px)");
  if (expanded) {
    return (
      <div data-link-panel="" className={cx(PANEL, "flex-1")}>
        {items}
      </div>
    );
  }
  const side = wide && layout === "side";
  const below = layout === "below";
  const itemsPanel = (
    <ResizablePanel key="items" id="items" defaultSize={below ? 40 : 38} minSize={20} className={PANEL}>
      <div data-link-panel="" className={PANEL}>{items}</div>
    </ResizablePanel>
  );
  const tasksPanel = (
    <ResizablePanel key="tasks" id="tasks" minSize={30} className={PANEL}>
      <div data-link-panel="" className={PANEL}>{tasks}</div>
    </ResizablePanel>
  );
  const handle = <ResizableHandle key="handle" aria-label={t("itemsBoard.resize")} />;
  const saveId = side ? "board-items" : below ? "board-items-below" : "board-items-narrow";
  return (
    <div
      ref={area}
      className="relative flex min-h-0 flex-1"
      onPointerOver={(event) => {
        const card = (event.target as Element).closest<HTMLElement>("[data-work-item], [data-source]");
        setFocus(card?.dataset.workItem ?? card?.dataset.source ?? null);
      }}
      onPointerLeave={() => setFocus(null)}
    >
      <Resizable
        orientation={side ? "horizontal" : "vertical"}
        autoSaveId={saveId}
        storage={layoutStorage}
        aria-label={t("itemsBoard.split")}
        className="min-h-0 min-w-0 flex-1 rounded-none border-0"
      >
        {below ? [tasksPanel, handle, itemsPanel] : [itemsPanel, handle, tasksPanel]}
      </Resizable>
      <LinkOverlay key={saveId} area={area} mode={links} focus={focus} />
    </div>
  );
}
