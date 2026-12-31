// Os grupos da barra de abas, como no navegador: o nome colorido que recolhe o grupo e o editor dele (nome, cor e ações).
import { useTranslation } from "react-i18next";
import { CheckIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Popover, PopoverContent, PopoverTitle } from "@ui-sdk/react/popover";
import { PlainButton } from "@/components/PlainButton";
import { cx } from "@/lib/cx";
import { count as number } from "@/lib/format";
import { seriesStyle } from "@/lib/usage";
import { GROUP_COLORS, canShiftGroup, workbenchTabs, type TabGroup, type WorkbenchTab } from "@/lib/workbench-tabs";

export const groupColor = ({ color }: Pick<TabGroup, "color">) => `var(--av-accent-${color})`;

/** O nome do grupo com a cor dele, para menus e listas. */
export function GroupName({ group, className }: { group: TabGroup; className?: string }) {
  const { t } = useTranslation();
  return (
    <span className={cx("inline-flex min-w-0 items-center gap-1.5", className)}>
      <span aria-hidden style={seriesStyle(groupColor(group))} className="bg-series size-2.5 shrink-0 rounded-pill" />
      <span className="truncate">{group.title || t("tabs.group.unnamed")}</span>
    </span>
  );
}

/** O nome do grupo na barra, antes das abas dele. Arrastá-lo leva o grupo inteiro, o clique recolhe ou expande; o clique direito abre o editor. */
export function GroupChip({ group, count, onEdit }: { group: TabGroup; count: number; onEdit: () => void }) {
  const { t } = useTranslation();
  const name = t("tabs.group.chip", { name: group.title || t("tabs.group.unnamed"), count });
  return (
    <div data-tab-group={group.id} data-flip-id={`group:${group.id}`} className={cx(
      "flex shrink-0 items-center px-0.5",
      "data-dragging:z-10 data-dragging:rounded-sm data-dragging:bg-[var(--av-surface,var(--ui-background))] data-dragging:shadow-md data-dragging:[&_*]:cursor-grabbing",
    )}>
      <PlainButton
        aria-label={name}
        aria-expanded={!group.collapsed}
        title={`${name}\n${t("tabs.group.hint")}`}
        onClick={() => workbenchTabs.updateGroup(group.id, { collapsed: !group.collapsed })}
        onContextMenu={(event) => {
          event.preventDefault();
          onEdit();
        }}
        style={seriesStyle(groupColor(group))}
        className={cx(
          "text-fg flex h-6 max-w-40 cursor-pointer select-none items-center gap-1.5 rounded-sm border text-xs font-medium",
          "border-[var(--series)] bg-[color-mix(in_oklab,var(--series)_22%,transparent)] hover:bg-[color-mix(in_oklab,var(--series)_34%,transparent)]",
          group.title || group.collapsed ? "px-2" : "px-1.5",
        )}
      >
        {group.title ? <span className="truncate">{group.title}</span> : <span aria-hidden className="bg-series size-2.5 rounded-pill" />}
        {group.collapsed && <span aria-hidden className="text-muted-fg tabular-nums">{number(count)}</span>}
      </PlainButton>
    </div>
  );
}

export function GroupEditor({ group, tabs, onClose, onNavigateHref }: {
  group: TabGroup;
  tabs: readonly WorkbenchTab[];
  onClose: () => void;
  onNavigateHref: (href: string | null) => void;
}) {
  const { t } = useTranslation();
  const row = "w-full justify-start border-transparent bg-transparent px-2 font-normal shadow-none";
  return (
    <Popover open onOpenChange={(open) => { if (!open) onClose(); }}>
      <PopoverContent anchor={`[data-tab-group="${group.id}"]`} align="start" className="flex w-64 flex-col gap-2">
        <PopoverTitle className="sr-only">{t("tabs.group.edit")}</PopoverTitle>
        <Input autoFocus aria-label={t("tabs.group.name")} placeholder={t("tabs.group.name")} maxLength={40} value={group.title}
          onValueChange={(title) => workbenchTabs.updateGroup(group.id, { title })}
          onKeyDown={(event) => { if (event.key === "Enter") onClose(); }} />
        <div role="group" aria-label={t("tabs.group.color")} className="flex justify-between">
          {GROUP_COLORS.map((color) => (
            <PlainButton key={color} aria-label={t(`tabs.group.color.${color}`)} title={t(`tabs.group.color.${color}`)}
              aria-pressed={color === group.color} onClick={() => workbenchTabs.updateGroup(group.id, { color })}
              style={seriesStyle(groupColor({ color }))}
              className="bg-series grid size-6 cursor-pointer place-items-center rounded-pill">
              {color === group.color && <CheckIcon aria-hidden className="size-3.5 text-[var(--av-on-accent)]" />}
            </PlainButton>
          ))}
        </div>
        <div className="border-line flex flex-col border-t pt-1">
          {([["tabs.group.moveLeft", -1], ["tabs.group.moveRight", 1]] as const).map(([label, delta]) => (
            <Button key={label} className={row} disabled={!canShiftGroup(tabs, group.id, delta)}
              onClick={() => workbenchTabs.shiftGroup(group.id, delta)}>{t(label)}</Button>
          ))}
          <Button className={row} onClick={() => { onClose(); workbenchTabs.ungroup(group.id); }}>{t("tabs.group.ungroup")}</Button>
          <Button className={row} onClick={() => { onClose(); onNavigateHref(workbenchTabs.closeGroup(group.id)); }}>{t("tabs.group.close")}</Button>
        </div>
      </PopoverContent>
    </Popover>
  );
}
