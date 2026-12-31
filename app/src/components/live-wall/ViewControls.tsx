import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, SlidersHorizontalIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Input } from "@ui-sdk/react/input";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { TaskStatus } from "@/api";
import {
  ARRANGES, BACKGROUNDS, BUILTIN_VIEWS, CARD_COLORS, CARD_LINES, CARD_SIZES, cardSize, DEFAULT_VIEW, HIGHLIGHTS, sameView, type CardSize,
} from "@/lib/live-view";
import { ReorderList } from "../ReorderList";
import { StatusBadge } from "../StatusBadge";
import type { LiveViewState } from "./use-live-view";

/** Lado a lado, até este tanto de vistas; com mais, ou em pouco espaço, uma lista. */
const SIDE_BY_SIDE = 6;
const LEGEND: TaskStatus[] = ["running", "waiting", "queued", "completed", "failed"];

function Choice<T extends string>({ label, value, options, onChange }: { label: string; value: T | null; options: readonly (readonly [T, string])[]; onChange: (value: T) => void }) {
  return (
    <div className="flex flex-col gap-1">
      <span aria-hidden className="text-muted-fg text-xs font-medium">{label}</span>
      <SegmentedControl aria-label={label} value={value ?? ""} onValueChange={(next) => next && onChange(next as T)} className="w-full text-xs *:flex-1">
        <SegmentedControlIndicator />
        {options.map(([id, name]) => <SegmentedControlItem key={id} value={id} className="px-1.5 whitespace-nowrap">{name}</SegmentedControlItem>)}
      </SegmentedControl>
    </div>
  );
}

const Toggle = ({ checked, onChange, children }: { checked: boolean; onChange: (checked: boolean) => void; children: ReactNode }) => (
  <label className="flex items-center gap-2">
    <Checkbox checked={checked} onCheckedChange={(next) => onChange(next === true)}><CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator></Checkbox>
    {children}
  </label>
);

/** Troca de vista e abre as opções do Canvas. Cada escolha vale na hora, com o Canvas à vista. */
export function ViewControls({ state, roomy }: { state: LiveViewState; roomy: boolean }) {
  const { t } = useTranslation();
  const { active, changed, saved } = state;
  const views = [...Object.keys(BUILTIN_VIEWS).map((id) => ({ value: id, label: t(`live.look.view.${id}`) })), ...saved.map(({ id, name }) => ({ value: id, label: name }))];
  const current = changed ? "" : active ?? "";
  return (
    <div className="border-line bg-bg flex items-center gap-2 rounded-lg border p-1.5 shadow-sm">
      {roomy && views.length <= SIDE_BY_SIDE ? (
        <SegmentedControl aria-label={t("live.look.views")} value={current} onValueChange={(id) => id && state.use(id)} className="text-xs">
          <SegmentedControlIndicator />
          {views.map(({ value, label }) => <SegmentedControlItem key={value} value={value}><span className="max-w-32 truncate">{label}</span></SegmentedControlItem>)}
        </SegmentedControl>
      ) : (
        <Select value={current || null} items={views} onValueChange={(id) => typeof id === "string" && id && state.use(id)}>
          <SelectTrigger aria-label={t("live.look.views")} className="max-w-48 min-w-28 justify-between text-xs"><SelectValue placeholder={t("live.look.custom")} /></SelectTrigger>
          <SelectContent>{views.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
        </Select>
      )}
      <Popover>
        <PopoverTrigger className="text-xs"><SlidersHorizontalIcon aria-hidden className="size-4" /> {t("live.look.title")}</PopoverTrigger>
        <PopoverContent align="end" className="bg-surface flex max-h-[80dvh] w-[min(23rem,95vw)] max-w-none flex-col gap-4 overflow-y-auto p-4 text-sm">
          <PopoverTitle>{t("live.look.title")}</PopoverTitle>
          <Options state={state} />
        </PopoverContent>
      </Popover>
    </div>
  );
}

function Options({ state }: { state: LiveViewState }) {
  const { t } = useTranslation();
  const { view, change } = state;
  const options = <T extends string>(group: string, ids: readonly T[]) => ids.map((id) => [id, t(`live.look.${group}.${id as string}`)] as const);
  return (
    <>
      <Choice label={t("live.look.arrange")} value={view.arrange} options={options("arrange", ARRANGES)} onChange={(arrange) => change({ arrange })} />
      <Choice label={t("live.look.size")} value={cardSize(view)} options={options("size", Object.keys(CARD_SIZES) as CardSize[])} onChange={(size) => change({ hidden: [...CARD_SIZES[size]] })} />
      <section aria-label={t("live.look.fields")} className="flex flex-col gap-1">
        <span aria-hidden className="text-muted-fg text-xs font-medium">{t("live.look.fields")}</span>
        <ReorderList order={view.order} hidden={view.hidden} nameOf={(field) => t(`live.look.field.${field}`)} onChange={change} />
        <Toggle checked={view.messages} onChange={(messages) => change({ messages })}>{t("live.look.messages")}</Toggle>
      </section>
      <Choice label={t("live.look.highlight")} value={view.highlight} options={options("highlight", HIGHLIGHTS)} onChange={(highlight) => change({ highlight })} />
      <Choice label={t("live.look.color")} value={view.color} options={options("color", CARD_COLORS)} onChange={(color) => change({ color })} />
      {view.color === "state" && <div className="-mt-2 flex flex-wrap gap-x-3 gap-y-1">{LEGEND.map((status) => <StatusBadge key={status} status={status} />)}</div>}
      <Choice label={t("live.look.lines")} value={view.lines} options={options("lines", CARD_LINES)} onChange={(lines) => change({ lines })} />
      <Choice label={t("live.look.background")} value={view.background} options={options("background", BACKGROUNDS)} onChange={(background) => change({ background })} />
      <Toggle checked={view.finished} onChange={(finished) => change({ finished })}>{t("live.look.finished")}</Toggle>
      <SaveView state={state} />
      <Button disabled={sameView(view, DEFAULT_VIEW)} onClick={() => state.use("all")}>{t("live.look.reset")}</Button>
    </>
  );
}

function SaveView({ state }: { state: LiveViewState }) {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const mine = state.saved.find((other) => other.id === state.active);
  return (
    <section aria-label={t("live.look.save")} className="border-line flex flex-col gap-2 border-t pt-3">
      <form className="flex gap-2" onSubmit={(event) => {
        event.preventDefault();
        if (!name.trim()) return;
        state.save(name.trim());
        setName("");
      }}>
        <Input aria-label={t("live.look.name")} placeholder={t("live.look.name")} maxLength={40} value={name} onChange={(event) => setName(event.target.value)} className="min-w-0 flex-1" />
        <Button type="submit" disabled={!name.trim()}>{t("live.look.save")}</Button>
      </form>
      {mine && (
        <div className="flex gap-2 text-xs">
          <Button disabled={!state.changed} onClick={state.update} className="min-w-0 flex-1"><span className="truncate">{t("live.look.update", { name: mine.name })}</span></Button>
          <Button onClick={state.remove} aria-label={t("live.look.remove", { name: mine.name })} title={t("live.look.remove", { name: mine.name })}><Trash2Icon aria-hidden className="size-4" /></Button>
        </div>
      )}
    </section>
  );
}
