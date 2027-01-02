// As cores dos gráficos em vigor, para quem decide entre elas e uma cor de identidade (marca, projeto).
import { use, useMemo } from "react";
import { chartColors } from "@/lib/chart-palettes";
import { PackageArtContext } from "@/lib/package-art";
import { useUserSettings } from "@/lib/settings-context";

/** As seis cores escolhidas, em CSS, ou `null` com as do app. */
export function useChartColors(): string[] | null {
  const settings = useUserSettings();
  const store = use(PackageArtContext).choices.theme;
  return useMemo(() => chartColors(settings, [...settings.myThemes, ...store]), [settings, store]);
}
