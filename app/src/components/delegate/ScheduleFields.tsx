import { useTranslation } from "react-i18next";
import { CheckIcon } from "lucide-react";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import type { Task } from "@/api";
import { defaultScheduleTime, type Schedule } from "@/lib/delegate-form";
import { shortId } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";

const NOW = "now";

/** Quando começa: agora ou num horário (que pode repetir todo dia), e depois de qual tarefa. */
export function ScheduleFields({ schedule, scheduleInvalid, onScheduleChange, waitable, after, onAfterChange }: {
  schedule: Schedule | null;
  scheduleInvalid: boolean;
  onScheduleChange: (schedule: Schedule | null) => void;
  waitable: Task[];
  after: string | null;
  onAfterChange: (id: string | null) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Field>
        <FieldLabel>{t("delegate.when")}</FieldLabel>
        <SegmentedControl
          value={schedule ? "later" : "now"}
          onValueChange={(v) => onScheduleChange(v === "later" ? { at: defaultScheduleTime(), daily: false } : null)}
          className="w-full"
        >
          <SegmentedControlIndicator />
          <SegmentedControlItem value="now" className="flex-1">{t("delegate.whenNow")}</SegmentedControlItem>
          <SegmentedControlItem value="later" className="flex-1">{t("delegate.whenLater")}</SegmentedControlItem>
        </SegmentedControl>
        <FieldDescription className={scheduleInvalid ? "text-failed" : undefined}>
          {scheduleInvalid ? t("delegate.scheduleInvalid") : schedule ? t("delegate.scheduleHint") : t("delegate.whenNowHint")}
        </FieldDescription>
      </Field>
      {schedule && (
        <span className="flex flex-wrap items-center gap-3">
          <Input
            type="datetime-local"
            aria-label={t("delegate.scheduleAt")}
            value={schedule.at}
            onChange={(e) => onScheduleChange({ ...schedule, at: e.currentTarget.value })}
            className="min-w-0 flex-1"
          />
          <label data-slot="label" className="flex items-center gap-2 text-sm">
            <Checkbox checked={schedule.daily} onCheckedChange={(v) => onScheduleChange({ ...schedule, daily: v === true })}>
              <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
            </Checkbox>
            {t("delegate.repeatDaily")}
          </label>
        </span>
      )}

      {waitable.length > 0 && (
        <Field>
          <FieldLabel>{t("delegate.after")}</FieldLabel>
          <Select
            value={after ?? NOW}
            onValueChange={(value) => onAfterChange(typeof value === "string" && value !== NOW ? value : null)}
            items={[{ value: NOW, label: t("delegate.afterNow") }, ...waitable.map((w) => ({ value: w.id, label: taskTitle(w) }))]}
          >
            <SelectTrigger className="w-full justify-between">
              <SelectValue className="truncate" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={NOW}>{t("delegate.afterNow")}</SelectItem>
              {waitable.map((w) => (
                <SelectItem key={w.id} value={w.id} className="flex flex-col items-start gap-0">
                  <span className="max-w-full truncate">{taskTitle(w)}</span>
                  <span className="text-muted-fg text-xs">{t(`task.status.${w.status}`)} · {shortId(w.id)}</span>
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <FieldDescription>{t("delegate.afterHint")}</FieldDescription>
        </Field>
      )}
    </>
  );
}
