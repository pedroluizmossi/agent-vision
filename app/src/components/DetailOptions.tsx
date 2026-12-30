import { NumericPreference } from "./settings/PreferenceControls";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowDownIcon, ArrowUpIcon, CheckIcon, GripVerticalIcon, Settings2Icon } from "lucide-react";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { DETAIL_PRESETS, detailPreset, detailWidth, type DetailSection } from "@/lib/detail-layout";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { SETTINGS, resetPatch } from "@/lib/settings-registry";
import type { CustomProps } from "./settings/custom";

const labels = {
  environment: "chat.env", links: "taskLinks.title", usage: "chat.contextCost", changes: "chat.changes", servers: "chat.servers",
  tree: "task.tree.label", subagents: "chat.subagents", background: "chat.background", tools: "taskTools.title", mcp: "taskMcp.title", notes: "task.notes",
};

export function DetailOptions({ settings, update, label }: Pick<CustomProps, "settings" | "update" | "label">) {
  const { t } = useTranslation();
  const layout = settings.detailLayout;
  const { order, hidden } = layout;
  const list = useRef<HTMLUListElement>(null);
  function rowAt(y: number) {
    const rows = Array.from(list.current?.children ?? []);
    return rows.findIndex(row => {
      const rect = row.getBoundingClientRect();
      return y >= rect.top && y < rect.bottom;
    });
  }
  const [target, setTarget] = useState<DetailSection>();
  function move(id: DetailSection, index: number) {
    const next = order.filter(item => item !== id);
    next.splice(index, 0, id);
    update({ detailLayout: { ...layout, order: next } });
  }
  return (
    <div className="flex min-w-0 flex-col gap-3 text-sm">
      <h4 className="font-medium">{label}</h4>
      <div className="grid grid-cols-2 gap-1">
        {Object.entries(DETAIL_PRESETS).map(([key, sections]) => {
          const preset = detailPreset(sections);
          return <Button key={key} aria-pressed={order.every((id, i) => id === preset.order[i] && hidden.includes(id) === preset.hidden.includes(id))}
            className="aria-pressed:border-primary aria-pressed:bg-primary/10 h-8 px-1 text-xs"
            onClick={() => update({ detailLayout: preset })}>{t("details." + key)}</Button>;
        })}
      </div>
      <ul ref={list} className="divide-line divide-y">
        {order.map((id, i) => {
          const name = t(labels[id]);
          return (
            <li key={id} className={target === id ? "bg-primary/10 flex items-center" : "flex items-center"}>
              <span aria-hidden className="text-muted-fg touch-none cursor-grab py-2 pe-2 select-none active:cursor-grabbing"
                onPointerDown={e => {
                  if (e.button === 0) e.currentTarget.setPointerCapture(e.pointerId);
                }}
                onPointerMove={e => {
                  if (e.currentTarget.hasPointerCapture(e.pointerId)) setTarget(order[rowAt(e.clientY)]);
                }}
                onPointerUp={e => {
                  const index = rowAt(e.clientY);
                  if (e.currentTarget.hasPointerCapture(e.pointerId) && index >= 0 && index !== i) move(id, index);
                }}
                onLostPointerCapture={() => setTarget(undefined)}>
                <GripVerticalIcon aria-hidden className="size-4" />
              </span>
              <label className="flex flex-1 items-center gap-2">
                <Checkbox checked={!hidden.includes(id)} onCheckedChange={show => update({
                  detailLayout: { ...layout, hidden: show ? hidden.filter(item => item !== id) : [...hidden, id] },
                })}><CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator></Checkbox>
                {name}
              </label>
              {([-1, 1] as const).map(delta => {
                const Icon = delta < 0 ? ArrowUpIcon : ArrowDownIcon;
                return <Button key={delta} disabled={!order[i + delta]} aria-label={t(delta < 0 ? "details.up" : "details.down", { name })}
                  className="text-muted-fg size-7 border-transparent bg-transparent p-0 shadow-none" onClick={() => move(id, i + delta)}>
                  <Icon aria-hidden />
                </Button>;
              })}
            </li>
          );
        })}
      </ul>
      <div className="flex flex-wrap items-center justify-between gap-2">
        {t("details.width")}
        <NumericPreference label={t("details.width")} min={280} max={640} value={settings.detailWidth}
          onChange={(value) => update({ detailWidth: detailWidth(value) })} />
      </div>
    </div>
  );
}

export function DetailMenu() {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  const densities = (["inherit", "comfortable", "compact"] as const)
    .map((value) => ({ value, label: t(value === "inherit" ? "details.inherit" : `settings.${value}`) }));
  return (
    <Popover>
      <PopoverTrigger aria-label={t("details.customize")} title={t("details.customize")}
        className="text-muted-fg size-7 border-transparent bg-transparent p-0 shadow-none"><Settings2Icon aria-hidden /></PopoverTrigger>
      <PopoverContent className="bg-surface flex max-h-[80dvh] w-[min(21rem,95vw)] flex-col gap-3 overflow-y-auto p-4">
        <PopoverTitle>{t("details.customize")}</PopoverTitle>
        <DetailOptions settings={settings} update={update} label={t("details.layout")} />
        <div className="flex items-center justify-between gap-2 text-sm">
          <span>{t("details.density")}</span>
          <Select value={settings.detailDensity} items={densities} onValueChange={(value) => value && update({ detailDensity: value })}>
            <SelectTrigger aria-label={t("details.density")} className="shrink-0 justify-between whitespace-nowrap"><SelectValue /></SelectTrigger>
            <SelectContent>{densities.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
          </Select>
        </div>
        <Button onClick={() => update(resetPatch(SETTINGS.filter(def => def.block === "details")))}>
          {t("details.reset")}
        </Button>
      </PopoverContent>
    </Popover>
  );
}
