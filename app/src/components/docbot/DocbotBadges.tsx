import { useTranslation } from "react-i18next";
import type { CoverageState, GapState, RequestState, Verdict } from "@/api";
import { cx } from "@/lib/cx";
import { gapTone, requestTone, verdictTone } from "@/lib/docbot";

const BADGE = "inline-flex shrink-0 items-center gap-1.5 text-xs font-medium whitespace-nowrap";

function Dot() {
  return <span aria-hidden className="size-2 rounded-pill bg-current" />;
}

/** Estado do PR de origem: aberto, mesclado, em produção ou fechado sem merge. */
export function RequestStateBadge({ state }: { state: RequestState }) {
  const { t } = useTranslation();
  return <span className={cx(BADGE, requestTone(state))}><Dot />{t(`docbot.requestState.${state}`)}</span>;
}

export function VerdictBadge({ verdict }: { verdict: Verdict | null }) {
  const { t } = useTranslation();
  if (!verdict) return <span className={cx(BADGE, "text-muted-fg")}>{t("docbot.verdict.none")}</span>;
  return <span className={cx(BADGE, verdictTone(verdict))}><Dot />{t(`docbot.verdict.${verdict}`)}</span>;
}

export function CoverageBadge({ state }: { state: CoverageState }) {
  const { t } = useTranslation();
  return <span className={cx(BADGE, verdictTone(state))}><Dot />{t(`docbot.coverage.${state}`)}</span>;
}

export function GapStateBadge({ state }: { state: GapState }) {
  const { t } = useTranslation();
  return <span className={cx(BADGE, gapTone(state))}><Dot />{t(`docbot.gapState.${state}`)}</span>;
}
