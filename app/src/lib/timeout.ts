import type { TFunction } from "i18next";

/** Rótulo de um tempo máximo em minutos ("Sem limite", "30 min", "2 h"). */
export function timeoutLabel(minutes: number, t: TFunction): string {
  if (minutes <= 0) return t("timeout.none");
  return minutes % 60 === 0 ? t("timeout.hours", { count: minutes / 60 }) : t("timeout.minutes", { count: minutes });
}
