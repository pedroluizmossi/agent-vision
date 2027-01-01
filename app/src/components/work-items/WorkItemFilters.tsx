import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Menu, MenuCheckboxItem, MenuContent, MenuGroupLabel, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuTrigger } from "@ui-sdk/react/menu";
import { Toggle } from "@ui-sdk/react/toggle";
import { ChevronDownIcon } from "lucide-react";
import type { WorkItem } from "@/api";
import { cx } from "@/lib/cx";
import { GROUPINGS, NO_FILTERS, type ListFilters } from "@/lib/work-item-list";
import type { WorkItemsGrouping, WorkItemsView } from "@/lib/work-items";

export const chip = "h-7 gap-1 border bg-transparent px-2 text-xs shadow-none";
export const off = "border-line text-muted-fg";
export const on = "border-fg bg-muted text-fg";

/** Busca, filtros e agrupamento da lista. Tipo e tag filtram o que já veio; os outros consultam a fonte. */
export function WorkItemFilters({ query, onQuery, view, onView, hasMine, hasSprint, hasFresh, items, filters, onFilters }: {
  query: string;
  onQuery: (query: string) => void;
  view: WorkItemsView;
  onView: (patch: Partial<WorkItemsView>) => void;
  /** A fonte sabe filtrar pelos itens de quem está logado. */
  hasMine: boolean;
  hasSprint: boolean;
  /** Há itens com mudança ainda não vista. */
  hasFresh: boolean;
  items: readonly WorkItem[];
  filters: ListFilters;
  onFilters: (filters: ListFilters) => void;
}) {
  const { t } = useTranslation();
  // O que está escolhido continua na lista mesmo se nenhum item o tiver mais, senão não haveria como tirar.
  const options = (found: (string | null)[], chosen: string[]) =>
    [...new Set([...found.filter((v): v is string => !!v), ...chosen])].sort((a, b) => a.localeCompare(b));
  const kinds = options(items.map((item) => item.kind), filters.kinds);
  const labels = options(items.flatMap((item) => item.labels), filters.labels);
  return (
    <>
      <Input
        type="search"
        value={query}
        onChange={(e) => onQuery(e.target.value)}
        placeholder={t("workItems.placeholder")}
        aria-label={t("workItems.search")}
        spellCheck={false}
        className="min-w-0 text-sm"
      />
      <div className="flex flex-wrap items-center gap-1">
        {hasMine && (
          <Toggle pressed={view.mine} onPressedChange={(mine) => onView({ mine })} className={cx(chip, view.mine ? on : off)}>
            {t("workItems.mine")}
          </Toggle>
        )}
        {hasSprint && (
          <Toggle pressed={view.sprint} onPressedChange={(sprint) => onView({ sprint })} className={cx(chip, view.sprint ? on : off)}>
            {t("workItems.sprint")}
          </Toggle>
        )}
        {(hasFresh || filters.fresh) && (
          <Toggle pressed={!!filters.fresh} onPressedChange={(fresh) => onFilters({ ...filters, fresh })} className={cx(chip, filters.fresh ? on : off)}>
            {t("workItems.onlyFresh")}
          </Toggle>
        )}
        {kinds.length > 1 && (
          <FilterMenu label={t("workItems.filterKind")} options={kinds} value={filters.kinds} onChange={(next) => onFilters({ ...filters, kinds: next })} />
        )}
        {labels.length > 0 && (
          <FilterMenu label={t("workItems.filterLabel")} options={labels} value={filters.labels} onChange={(next) => onFilters({ ...filters, labels: next })} />
        )}
        {(filters.kinds.length > 0 || filters.labels.length > 0 || filters.fresh) && (
          <Button className="text-muted-fg h-7 border-transparent bg-transparent px-2 text-xs shadow-none" onClick={() => onFilters(NO_FILTERS)}>
            {t("workItems.clearFilters")}
          </Button>
        )}
        <Menu>
          <MenuTrigger className="text-muted-fg ms-auto h-7 gap-1 border-transparent bg-transparent px-2 text-xs shadow-none">
            <span>{t("workItems.grouping")}: {t(`workItems.grouping.${view.grouping}`)}</span>
            <ChevronDownIcon aria-hidden className="size-3.5" />
          </MenuTrigger>
          <MenuContent>
            <MenuRadioGroup value={view.grouping} onValueChange={(next) => onView({ grouping: next as WorkItemsGrouping })}>
              <MenuGroupLabel className="sr-only">{t("workItems.grouping")}</MenuGroupLabel>
              {GROUPINGS.map((grouping) => (
                <MenuRadioItem key={grouping} value={grouping} closeOnSelect>
                  <MenuItemIndicator />
                  {t(`workItems.grouping.${grouping}`)}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuContent>
        </Menu>
      </div>
    </>
  );
}

export function FilterMenu({ label, options, value, onChange }: {
  label: string;
  options: string[];
  value: string[];
  onChange: (value: string[]) => void;
}) {
  const active = value.length > 0;
  return (
    <Menu>
      <MenuTrigger className={cx(chip, "max-w-48", active ? on : off)}>
        <span className="truncate">{active ? `${label}: ${value.join(", ")}` : label}</span>
        <ChevronDownIcon aria-hidden className="size-3.5 shrink-0" />
      </MenuTrigger>
      <MenuContent className="max-h-80 overflow-y-auto">
        {options.map((option) => (
          <MenuCheckboxItem
            key={option}
            value={option}
            checked={value.includes(option)}
            onCheckedChange={(checked) => onChange(checked ? [...value, option] : value.filter((v) => v !== option))}
          >
            <MenuItemIndicator />
            {option}
          </MenuCheckboxItem>
        ))}
      </MenuContent>
    </Menu>
  );
}
