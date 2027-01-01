import { NumericPreference } from "./settings/PreferenceControls";
import { useTranslation } from "react-i18next";
import { Settings2Icon } from "lucide-react";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { DETAIL_PRESETS, detailPreset, detailWidth } from "@/lib/detail-layout";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { SETTINGS, resetPatch } from "@/lib/settings-registry";
import { ReorderList } from "./ReorderList";
import type { CustomProps } from "./settings/custom";

const labels = {
  environment: "chat.env", links: "taskLinks.title", usage: "chat.contextCost", changes: "chat.changes", servers: "chat.servers",
  tree: "task.tree.label", subagents: "chat.subagents", background: "chat.background", tools: "taskTools.title", mcp: "taskMcp.title", notes: "task.notes",
};

export function DetailOptions({ settings, update, label }: Pick<CustomProps, "settings" | "update" | "label">) {
  const { t } = useTranslation();
  const layout = settings.detailLayout;
  const { order, hidden } = layout;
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
      <ReorderList order={order} hidden={hidden} nameOf={(id) => t(labels[id])} onChange={(next) => update({ detailLayout: { ...layout, ...next } })} />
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
