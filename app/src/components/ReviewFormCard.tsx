import { useTranslation } from "react-i18next";
import { CheckCircle2Icon, CircleAlertIcon } from "lucide-react";
import type { ReviewFinding, ReviewForm, ReviewSeverity } from "@/bindings/core";
import { cx } from "@/lib/cx";

const TONE: Record<ReviewSeverity, string> = {
  high: "border-failed/40 bg-failed/10 text-failed",
  medium: "border-waiting/45 bg-waiting/10 text-waiting",
  low: "border-line bg-muted text-muted-fg",
};

/** O resultado de uma revisão em campos: aprovada ou não, os problemas (o mais grave primeiro) e o que o revisor conferiu. */
export function ReviewFormCard({ form }: { form: ReviewForm }) {
  const { t } = useTranslation();
  const Icon = form.approved ? CheckCircle2Icon : CircleAlertIcon;
  return (
    <section aria-label={t("review.form.title")} className="border-line bg-surface space-y-3 rounded-lg border p-3 text-xs">
      <h4 className={cx("flex items-center gap-1.5 font-semibold", form.approved ? "text-completed" : "text-waiting")}>
        <Icon aria-hidden className="size-4 shrink-0" />
        {t(form.approved ? "review.form.approved" : "review.form.changes")}
        {form.findings.length > 0 && (
          <span className="text-muted-fg font-normal">· {t(form.approved ? "review.form.suggestions" : "review.form.problems", { count: form.findings.length })}</span>
        )}
      </h4>
      {form.findings.length > 0 && (
        <FindingList findings={form.findings} />
      )}
      {form.checked.length > 0 && (
        <div className="space-y-1">
          <h5 className="text-muted-fg font-medium">{t("review.form.checked")}</h5>
          <ul className="text-muted-fg list-disc space-y-0.5 ps-4">
            {form.checked.map((item, i) => <li key={i} className="break-words">{item}</li>)}
          </ul>
        </div>
      )}
    </section>
  );
}

/** Os problemas de uma revisão, ou os que um plugin achou no diff. */
export function FindingList({ findings }: { findings: readonly ReviewFinding[] }) {
  const { t } = useTranslation();
  return (
    <ul className="space-y-2">
      {findings.map((finding, i) => (
        <li key={i} className="flex items-start gap-2">
          <span className={cx("rounded-pill mt-px shrink-0 border px-1.5 text-[11px] font-medium", TONE[finding.severity])}>
            {t(`review.form.severity.${finding.severity}`)}
          </span>
          <div className="min-w-0 flex-1 space-y-0.5">
            <p className="text-fg leading-snug break-words">{finding.problem}</p>
            {finding.file && (
              <p className="text-muted-fg font-mono text-[11px] break-all">{finding.file}{finding.line != null && `:${finding.line}`}</p>
            )}
            {finding.fix && <p className="text-muted-fg break-words">{t("review.form.fix", { text: finding.fix })}</p>}
          </div>
        </li>
      ))}
    </ul>
  );
}
