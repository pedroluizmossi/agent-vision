// Os grupos da barra de abas, como no navegador: o nome colorido que recolhe o grupo e o editor dele (nome, cor e ações).
import { useTranslation } from "react-i18next";
import { CheckIcon, ChevronRightIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Popover, PopoverContent, PopoverTitle } from "@ui-sdk/react/popover";
import { PlainButton } from "@/components/PlainButton";
import { cx } from "@/lib/cx";
import { count as number } from "@/lib/format";
import { seriesStyle } from "@/lib/usage";
import { useUserSettings } from "@/lib/settings-context";
import type { UserSettings } from "@/lib/user-settings";
import { GROUP_COLORS, canShiftGroup, workbenchTabs, type TabGroup, type WorkbenchTab } from "@/lib/workbench-tabs";

export const groupColor = ({ color }: Pick<TabGroup, "color">) => `var(--av-accent-${color})`;

const MARK = "isolate data-grouped:before:pointer-events-none data-grouped:before:absolute data-grouped:before:-inset-x-px";

const TINT_ACTIVE = "group-data-grouped/tab:data-[selected]:bg-[color-mix(in_oklab,var(--series)_20%,transparent)]!";
const LINE_ACTIVE = "group-data-grouped/tab:data-[selected]:shadow-[inset_0_-2px_0_var(--series)]!";
const LINE_CHIP = "h-8 ps-2 pe-1.5 bg-[color-mix(in_oklab,var(--series)_18%,transparent)] hover:bg-[color-mix(in_oklab,var(--series)_28%,transparent)]";

/**
 * As classes dos grupos no visual escolhido em Aparência. `mark` junta o nome e as abas numa peça só, passando por cima do vão entre
 * elas, e diz "do grupo"; `selected` é a aba ativa dentro dele e `chip`, o nome.
 */
export function groupLook({ tabGroupStyle, tabGroupLine, tabGroupActive }: Pick<UserSettings, "tabGroupStyle" | "tabGroupLine" | "tabGroupActive">) {
  const own = tabGroupActive === "group";
  if (tabGroupStyle === "filled") return {
    mark: cx(MARK, "data-grouped:before:inset-y-0 data-grouped:before:-z-10 data-grouped:before:bg-[color-mix(in_oklab,var(--series)_14%,transparent)]"),
    // Só reforça o fundo do grupo: o fundo opaco das outras ativas a faria parecer fora dele.
    selected: cx(TINT_ACTIVE, own && LINE_ACTIVE),
    chip: "h-8 ps-2 pe-1.5 hover:bg-[color-mix(in_oklab,var(--series)_16%,transparent)]",
  };
  // O canto redondo abriria um vão junto da linha.
  if (tabGroupLine === "top") return {
    mark: cx(MARK, "data-grouped:before:top-0 data-grouped:before:h-0.5 data-grouped:before:bg-series"),
    selected: cx("group-data-grouped/tab:rounded-t-none", own && cx(TINT_ACTIVE, LINE_ACTIVE)),
    chip: cx(LINE_CHIP, "rounded-t-none"),
  };
  return {
    // As duas linhas ficam no mesmo lugar: a da ativa é a própria linha do grupo, mais grossa e na cor escolhida.
    mark: cx(MARK, "data-grouped:before:bottom-0 data-grouped:before:h-0.5 data-grouped:before:bg-series data-grouped:has-data-[selected]:before:h-[3px]",
      !own && "data-grouped:has-data-[selected]:before:bg-primary"),
    selected: cx("group-data-grouped/tab:rounded-b-none group-data-grouped/tab:shadow-none!", own && TINT_ACTIVE),
    chip: cx(LINE_CHIP, "rounded-b-none"),
  };
}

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

/**
 * O nome do grupo na barra, antes das abas dele. Arrastá-lo leva o grupo inteiro, o clique recolhe ou expande; o clique direito abre o
 * editor. `alone`: nenhuma aba dele está à vista.
 */
export function GroupChip({ group, count, alone, onEdit }: { group: TabGroup; count: number; alone: boolean; onEdit: () => void }) {
  const { t } = useTranslation();
  const look = groupLook(useUserSettings());
  const name = t("tabs.group.chip", { name: group.title || t("tabs.group.unnamed"), count });
  return (
    <div data-tab-group={group.id} data-flip-id={`group:${group.id}`} data-grouped="" style={seriesStyle(groupColor(group))} className={cx(
      "relative flex shrink-0 items-center not-first:ms-1 before:start-0! before:rounded-s-sm",
      look.mark,
      alone && "before:end-0! before:rounded-e-sm",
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
        className={cx("text-fg flex max-w-44 cursor-pointer select-none items-center gap-1.5 rounded-sm text-xs font-medium", look.chip)}
      >
        <span aria-hidden className="bg-series size-2 shrink-0 rounded-pill" />
        {group.title && <span className="truncate">{group.title}</span>}
        {group.collapsed && <span aria-hidden className="text-muted-fg tabular-nums">{number(count)}</span>}
        <ChevronRightIcon aria-hidden className={cx("text-muted-fg size-3.5 shrink-0 transition-transform", !group.collapsed && "rotate-90")} />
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
