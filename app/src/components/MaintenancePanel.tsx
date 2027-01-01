import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { CheckIcon, Trash2Icon } from "lucide-react";
import { api, type PruneReport } from "@/api";
import { bytes } from "@/lib/format";
import { HistoryRetentionPanel } from "./HistoryRetentionPanel";
import { WorktreesPanel } from "./WorktreesPanel";
import { ConfigBundlePanel } from "./ConfigBundlePanel";

const AGES = [7, 30, 90, 180] as const;

/** O que uma contagem usou: apagar repete os mesmos valores, e não os que estiverem na tela. */
interface Count {
  days: number;
  includeReview: boolean;
}

/** Limpeza de tarefas antigas: primeiro conta, depois apaga o que foi contado. */
export function MaintenancePanel() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const [days, setDays] = useState<number>(30);
  const [includeReview, setIncludeReview] = useState(false);
  const [preview, setPreview] = useState<(PruneReport & Count) | null>(null);
  const [done, setDone] = useState<PruneReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = async ({ days, includeReview }: Count, dryRun: boolean) => {
    setBusy(true);
    setError(null);
    try {
      const report = await api.prune(days, includeReview, dryRun);
      if (dryRun) {
        setPreview({ ...report, days, includeReview });
        setDone(null);
      } else {
        setDone(report);
        setPreview(null);
        await qc.invalidateQueries();
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : "");
    } finally {
      setBusy(false);
    }
  };
  const reset = () => {
    setPreview(null);
    setDone(null);
  };

  return (
    <>
      <p className="text-muted-fg text-sm">{t("maintenance.description")}</p>
      <Field>
        <FieldLabel>{t("maintenance.age")}</FieldLabel>
        <SegmentedControl value={String(days)} onValueChange={(v) => {
          if (!v) return;
          setDays(Number(v));
          reset();
        }} className="w-full [&>button]:flex-1">
          <SegmentedControlIndicator />
          {AGES.map((age) => (
            <SegmentedControlItem key={age} value={String(age)}>{t("maintenance.days", { count: age })}</SegmentedControlItem>
          ))}
        </SegmentedControl>
        <FieldDescription>{t("maintenance.ageDescription")}</FieldDescription>
      </Field>
      <label data-slot="label" className="flex items-center gap-2 text-sm">
        <Checkbox checked={includeReview} onCheckedChange={(checked) => {
          setIncludeReview(checked === true);
          reset();
        }}>
          <CheckboxIndicator>
            <CheckIcon aria-hidden="true" />
          </CheckboxIndicator>
        </Checkbox>
        {t("maintenance.includeReview")}
      </label>
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={() => void run({ days, includeReview }, true)} disabled={busy}>{t("maintenance.count")}</Button>
        {preview && preview.tasks > 0 && (
          // Apaga o que a contagem acabou de mostrar: um passo deste formulário, não uma ação do catálogo.
          <Button
            className="text-failed"
            onClick={() => void run(preview, false)}
            disabled={busy}
            data-agent-confirm={t("maintenance.confirm", { count: preview.tasks })}
          >
            <Trash2Icon aria-hidden /> {t("maintenance.delete", { count: preview.tasks })}
          </Button>
        )}
      </div>
      <div role="status" className="text-sm">
        {/* As opções podem ter mudado durante a contagem: o resultado diz de quais ele é. */}
        {preview && `${t(preview.includeReview ? "maintenance.countedWithReview" : "maintenance.counted", { count: preview.days })} ${preview.tasks === 0
          ? t("maintenance.nothing")
          : t("maintenance.preview", { count: preview.tasks, subtasks: preview.subtasks })}`}
        {done && t("maintenance.done", { count: done.tasks, subtasks: done.subtasks })}
        {done && done.skipped > 0 && ` ${t("maintenance.skipped", { count: done.skipped })}`}
        {done && done.freed_bytes > 0 && ` ${t("maintenance.freed", { size: bytes(done.freed_bytes) })}`}
      </div>
      {error !== null && <p role="alert" className="text-failed text-sm">{error || t("maintenance.error")}</p>}
      <HistoryRetentionPanel />
      <WorktreesPanel />
      <ConfigBundlePanel />
    </>
  );
}
