// Abas do painel lateral da tarefa: ícones numa linha só, com o nome apenas na ativa, para caber na largura
// mínima do painel. O sublinhado da ativa encosta na borda do cabeçalho (`DetailsPanel`).
import { InfoIcon, ListTreeIcon, MessagesSquareIcon, type LucideIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";

export type TaskPanelView = "details" | "timeline" | "comms";

const TABS: readonly { view: TaskPanelView; label: string; Icon: LucideIcon }[] = [
  { view: "details", label: "task.details", Icon: InfoIcon },
  { view: "timeline", label: "task.view.timeline", Icon: ListTreeIcon },
  { view: "comms", label: "task.view.comms", Icon: MessagesSquareIcon },
];

export function TaskPanelTabs({ view, onChange }: { view: TaskPanelView; onChange: (view: TaskPanelView) => void }) {
  const { t } = useTranslation();
  return (
    <SegmentedControl
      aria-label={t("task.view")}
      value={view}
      onValueChange={(value) => value && onChange(value as TaskPanelView)}
      className="-my-2 flex min-w-0 gap-1 rounded-none border-0 bg-transparent p-0"
    >
      <SegmentedControlIndicator className="bg-primary top-auto bottom-0 h-0.5 rounded-none border-0" />
      {TABS.map(({ view: value, label, Icon }) => (
        <SegmentedControlItem
          key={value}
          value={value}
          aria-label={t(label)}
          title={t(label)}
          className="h-11 flex-none gap-1.5 rounded-sm px-2 text-xs focus-visible:-outline-offset-2"
        >
          <Icon aria-hidden className="size-3.5 shrink-0" />
          {value === view && <span>{t(label)}</span>}
        </SegmentedControlItem>
      ))}
    </SegmentedControl>
  );
}
