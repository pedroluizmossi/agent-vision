// Os temas da pessoa, embaixo da escolha do tema: criar, editar, trazer um arquivo e exportar. E a oferta do estilo que o tema em uso sugere.
import { use, useRef, useState, type ChangeEvent } from "react";
import { useTranslation } from "react-i18next";
import { DownloadIcon, PaletteIcon, PencilIcon, UploadIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { MAX_MY_THEMES, newThemeId, parseThemeFile, themeName, type MyTheme } from "@/lib/my-themes";
import { PackageArtContext } from "@/lib/package-art";
import { currentTheme, exportTheme } from "@/lib/theme-look";
import { readStyle, stylePatch, STYLE_KEYS, type StyleKey } from "@/lib/theme-style";
import { DEFAULT_SETTINGS, type UserSettings } from "@/lib/user-settings";
import { fontLabel, type CustomProps } from "./custom";
import { ThemeEditor } from "./ThemeEditor";

type Props = Pick<CustomProps, "settings" | "update">;
/** Acima disto, não é um tema: o maior tem uns 4 KiB. */
const MAX_FILE = 64 * 1024;

function useAllThemes(settings: UserSettings) {
  const store = use(PackageArtContext).choices.theme;
  return [...settings.myThemes, ...store];
}

export function MyThemes({ settings, update }: Props) {
  const { t } = useTranslation();
  const themes = useAllThemes(settings);
  const file = useRef<HTMLInputElement>(null);
  const [editing, setEditing] = useState<MyTheme>();
  const mine = settings.myThemes.find(({ id }) => id === settings.preset);
  const full = settings.myThemes.length >= MAX_MY_THEMES;

  const save = (theme: MyTheme) => {
    const known = settings.myThemes.some(({ id }) => id === theme.id);
    update({ myThemes: known ? settings.myThemes.map((one) => (one.id === theme.id ? theme : one)) : [...settings.myThemes, theme], preset: theme.id });
    setEditing(undefined);
  };
  const remove = (gone: MyTheme) => {
    update({
      myThemes: settings.myThemes.filter(({ id }) => id !== gone.id),
      ...(settings.preset === gone.id && { preset: DEFAULT_SETTINGS.preset }),
      ...(settings.codeColors === gone.id && { codeColors: DEFAULT_SETTINGS.codeColors }),
      ...(settings.terminalColors === gone.id && { terminalColors: DEFAULT_SETTINGS.terminalColors }),
      ...(settings.chartColors === gone.id && { chartColors: DEFAULT_SETTINGS.chartColors }),
    });
    setEditing(undefined);
  };
  const open = async (event: ChangeEvent<HTMLInputElement>) => {
    const chosen = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!chosen) return;
    const theme = chosen.size <= MAX_FILE ? parseThemeFile(await chosen.text()) : null;
    if (!theme) return void toast.error(t("settings.themeFileBad"), { description: t("settings.themeFileBadHint") });
    setEditing({ ...theme, style: readStyle(theme.style), id: newThemeId(), name: themeName(chosen.name.replace(/\.json$/i, "")) || t("settings.themeNew") });
  };

  return (
    <>
      <Button className="text-xs" disabled={full} title={full ? t("settings.themeFull", { max: MAX_MY_THEMES }) : undefined}
        onClick={() => setEditing({ ...currentTheme(settings, themes), id: newThemeId(), name: t("settings.themeNew") })}>
        <PaletteIcon aria-hidden className="size-3.5" /> {t("settings.themeCreate")}
      </Button>
      {mine && <Button className="text-xs" onClick={() => setEditing(mine)}><PencilIcon aria-hidden className="size-3.5" /> {t("settings.themeEdit", { name: mine.name })}</Button>}
      <Button className="text-xs" disabled={full} onClick={() => file.current?.click()}><UploadIcon aria-hidden className="size-3.5" /> {t("settings.themeOpen")}</Button>
      <input ref={file} type="file" hidden accept="application/json,.json" aria-label={t("settings.themeOpen")} onChange={(event) => void open(event)} />
      <Button className="text-xs" title={t("store.exportThemeHint")} onClick={() => exportTheme(mine ?? currentTheme(settings, themes))}><DownloadIcon aria-hidden className="size-3.5" /> {t("store.exportTheme")}</Button>
      {editing && <ThemeEditor key={editing.id} theme={editing} settings={settings} onSave={save} onClose={() => setEditing(undefined)}
        {...(settings.myThemes.some(({ id }) => id === editing.id) && { onRemove: () => remove(editing) })} />}
    </>
  );
}

/** O estilo em palavras: "forma plana, fonte dos títulos Barlow". */
export function useStyleText() {
  const { t, i18n } = useTranslation();
  const list = new Intl.ListFormat(i18n.resolvedLanguage, { style: "long", type: "conjunction" });
  const value = (key: StyleKey, chosen: string) => {
    if (key.endsWith("-font")) return fontLabel(chosen as Parameters<typeof fontLabel>[0], t);
    if (key === "density") return t(`settings.${chosen}`);
    if (key === "radius") return t(chosen === "none" ? "settings.none" : chosen === "sm" ? "settings.small" : "settings.medium");
    return t(`settings.${key}.${chosen}`);
  };
  const title: Record<StyleKey, string> = {
    shape: "settings.shape", radius: "settings.radius", density: "settings.density", panes: "settings.panes",
    "title-font": "settings.titleFont", "figure-font": "settings.figureFont", "ui-font": "settings.uiFont", "text-font": "settings.textFont", "code-font": "settings.codeFont",
  };
  return (style: unknown) => list.format(Object.entries(readStyle(style) ?? {}).map(([key, chosen]) => `${t(title[key as StyleKey])}: ${value(key as StyleKey, chosen!)}`));
}

/** O tema só sugere o estilo: quem escolheu as fontes e os cantos pode querer ficar com eles. */
export function StyleOffer({ settings, update }: Props) {
  const { t } = useTranslation();
  const text = useStyleText();
  const style = useAllThemes(settings).find(({ id }) => id === settings.preset)?.style;
  // O que valia antes de usar o estilo, para desfazer enquanto a tela está aberta.
  const [before, setBefore] = useState<{ preset: string; patch: Partial<UserSettings> }>();
  const patch = stylePatch(settings, style);
  const undo = before?.preset === settings.preset ? before.patch : undefined;
  const changes = Object.keys(patch).length > 0;
  if (!changes && !undo) return null;
  const pending = Object.fromEntries(Object.entries(STYLE_KEYS).filter(([, field]) => field in patch).map(([key]) => [key, style?.[key]]));
  return (
    <div className="border-line mt-1 flex flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-2 text-[13px]">
      <span className="min-w-0 flex-1">{changes ? t("settings.style.suggests", { style: text(pending) }) : t("settings.style.inUse")}</span>
      {changes
        ? <Button onClick={() => { setBefore({ preset: settings.preset, patch: Object.fromEntries(Object.keys(patch).map((key) => [key, settings[key as keyof UserSettings]])) }); update(patch); }}>{t("settings.style.use")}</Button>
        : <Button onClick={() => { setBefore(undefined); update(undo!); }}>{t("settings.style.undo")}</Button>}
    </div>
  );
}
