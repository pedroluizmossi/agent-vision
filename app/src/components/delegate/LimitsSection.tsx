import { memo } from "react";
import { useTranslation } from "react-i18next";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { timeoutLabel } from "@/lib/timeout";
import { TASK_TIMEOUTS } from "@/lib/user-settings";
import { Section } from "./Section";

/** Reenvios automáticos e tempo máximo. */
export const LimitsSection = memo(function LimitsSection({ autoRetry, onAutoRetryChange, timeout, onTimeoutChange }: {
  autoRetry: number;
  onAutoRetryChange: (n: number) => void;
  timeout: number;
  onTimeoutChange: (minutes: number) => void;
}) {
  const { t } = useTranslation();
  return (
    <Section title={t("delegate.section.limits")}>
      <Field>
        <FieldLabel>{t("delegate.autoRetry")}</FieldLabel>
        <SegmentedControl value={String(autoRetry)} onValueChange={(v) => v != null && onAutoRetryChange(Number(v))} className="w-full">
          <SegmentedControlIndicator />
          {[0, 1, 2, 3].map((n) => (
            <SegmentedControlItem key={n} value={String(n)} className="flex-1 px-1">
              {n === 0 ? t("delegate.autoRetryNo") : t("delegate.autoRetryTimes", { count: n })}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <FieldDescription>{t("delegate.autoRetryHint")}</FieldDescription>
      </Field>

      <Field>
        <FieldLabel>{t("delegate.timeout")}</FieldLabel>
        <SegmentedControl value={String(timeout)} onValueChange={(v) => v != null && onTimeoutChange(Number(v))} className="w-full">
          <SegmentedControlIndicator />
          {TASK_TIMEOUTS.map((m) => (
            <SegmentedControlItem key={m} value={m} className="flex-1 px-1">{timeoutLabel(Number(m), t)}</SegmentedControlItem>
          ))}
        </SegmentedControl>
        <FieldDescription>{t("delegate.timeoutHint")}</FieldDescription>
      </Field>
    </Section>
  );
});
