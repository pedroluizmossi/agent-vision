// A escolha das cores do código, do terminal e dos gráficos: as do tema, as do app, uma paleta pronta ou as de outro tema.
import { use, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { APP_CHART, CHART_NAMES, chartColors, type ChartChoice } from "@/lib/chart-palettes";
import { PackageArtContext } from "@/lib/package-art";
import { localized } from "@/lib/packages";
import { ansiVar, codeVar, codeVars, terminalVars, type PackageTheme } from "@/lib/package-themes";
import { PALETTE_NAMES, type PaletteChoice as Choice } from "@/lib/palettes";
import { APP_PALETTE, paletteOf, type PalettePart } from "@/lib/theme-look";
import type { UserSettings } from "@/lib/user-settings";
import { InlineField, type CustomProps } from "./custom";
import { SearchSelect } from "./PreferenceControls";

const FIELD = { code: "codeColors", terminal: "terminalColors" } as const satisfies Record<PalettePart, keyof UserSettings>;
const SHOWN = {
  code: (["keyword", "string", "function", "constant", "tag"] as const).map(codeVar),
  terminal: (["red", "yellow", "green", "cyan", "blue", "magenta"] as const).map(ansiVar),
};

function PaletteChoice({ part, settings, update, label, description, meta }: CustomProps & { part: PalettePart }) {
  const { t, i18n } = useTranslation();
  const store = use(PackageArtContext).choices.theme;
  const field = FIELD[part];
  const themes: PackageTheme[] = [...settings.myThemes, ...store];
  const items: { value: Choice; label: string }[] = [
    { value: "theme", label: t("settings.palette.theme") },
    { value: "app", label: t("settings.palette.app") },
    ...PALETTE_NAMES.map((name) => ({ value: name, label: t(`settings.${name}`) })),
    ...settings.myThemes.filter((theme) => theme[part]).map(({ id, name }) => ({ value: id, label: name })),
    ...store.filter((theme) => theme[part]).map(({ id, name }) => ({ value: id, label: localized(name, i18n.language) })),
  ];
  const sample = (value: Choice) => {
    const colors = paletteOf(part, { ...settings, [field]: value }, themes) ?? APP_PALETTE[part];
    return (
      <span aria-hidden className="flex shrink-0 gap-1" style={(part === "code" ? codeVars(colors) : terminalVars(colors)) as CSSProperties}>
        {SHOWN[part].map((variable) => <span key={variable} className="size-2.5 rounded-pill" style={{ background: `var(${variable})` }} />)}
      </span>
    );
  };
  return (
    <InlineField label={label} {...(description && { description })} meta={meta}>
      <SearchSelect value={settings[field]} items={items} sample={sample} onChange={(next) => update({ [field]: next })} />
    </InlineField>
  );
}

export function ChartColors({ settings, update, label, description, meta }: CustomProps) {
  const { t, i18n } = useTranslation();
  const store = use(PackageArtContext).choices.theme;
  const themes: PackageTheme[] = [...settings.myThemes, ...store];
  const items: { value: ChartChoice; label: string }[] = [
    { value: "app", label: t("settings.palette.app") },
    { value: "theme", label: t("settings.palette.theme") },
    ...CHART_NAMES.map((name) => ({ value: name, label: t(`settings.chart.${name}`) })),
    ...PALETTE_NAMES.map((name) => ({ value: name, label: t(`settings.${name}`) })),
    ...settings.myThemes.filter((theme) => theme.terminal).map(({ id, name }) => ({ value: id, label: name })),
    ...store.filter((theme) => theme.terminal).map(({ id, name }) => ({ value: id, label: localized(name, i18n.language) })),
  ];
  const sample = (value: ChartChoice) => (
    <span aria-hidden className="flex shrink-0 gap-1">
      {(chartColors({ ...settings, chartColors: value }, themes) ?? APP_CHART).map((background, i) => <span key={i} className="size-2.5 rounded-pill" style={{ background }} />)}
    </span>
  );
  return (
    <InlineField label={label} {...(description && { description })} meta={meta}>
      <SearchSelect value={settings.chartColors} items={items} sample={sample} onChange={(next) => update({ chartColors: next })} />
    </InlineField>
  );
}

export const CodeColors = (props: CustomProps) => <PaletteChoice part="code" {...props} />;
export const TerminalColors = (props: CustomProps) => <PaletteChoice part="terminal" {...props} />;
