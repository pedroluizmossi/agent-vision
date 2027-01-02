// O estilo que um tema sugere: opções que já existem nas Configurações, com nomes próprios no `theme.json`. O tema só sugere, e a pessoa
// decide. Os valores são fechados, e ficam de fora os que dependem da máquina (fonte instalada) ou do próprio tema.
import {
  CODE_FONTS, DENSITIES, FIGURE_FONTS, PANES, RADII, SHAPES, TEXT_FONTS, TITLE_FONTS, UI_FONTS, DEFAULT_SETTINGS, type UserSettings,
} from "@/lib/user-settings";

export const STYLE_KEYS = {
  shape: "shape",
  radius: "radius",
  density: "density",
  panes: "panes",
  "title-font": "titleFont",
  "figure-font": "figureFont",
  "ui-font": "uiFont",
  "text-font": "textFont",
  "code-font": "codeFont",
} as const satisfies Record<string, keyof UserSettings>;
export type StyleKey = keyof typeof STYLE_KEYS;
export type ThemeStyle = Readonly<Partial<Record<StyleKey, string>>>;

const ALL: Record<StyleKey, readonly string[]> = {
  shape: SHAPES, radius: RADII, density: DENSITIES, panes: PANES,
  "title-font": TITLE_FONTS, "figure-font": FIGURE_FONTS, "ui-font": UI_FONTS, "text-font": TEXT_FONTS, "code-font": CODE_FONTS,
};
const OPEN = ["theme", "system", "custom"];
/** O que um tema pode sugerir em cada opção. `theme-style.test.ts` confere que o core aceita os mesmos. */
export const styleValues = (key: StyleKey): readonly string[] => ALL[key].filter((value) => !OPEN.includes(value));

/** Só o que esta versão conhece; `undefined` sem nada. */
export function readStyle(value: unknown): ThemeStyle | undefined {
  if (!value || typeof value !== "object") return undefined;
  const known = (Object.keys(STYLE_KEYS) as StyleKey[]).flatMap((key) => {
    const chosen = (value as Record<string, unknown>)[key];
    return typeof chosen === "string" && styleValues(key).includes(chosen) ? [[key, chosen] as const] : [];
  });
  return known.length > 0 ? Object.fromEntries(known) : undefined;
}

/** O que muda nas preferências para usar o estilo; vazio quando já está tudo igual. */
export function stylePatch(settings: UserSettings, style: unknown): Partial<UserSettings> {
  return Object.fromEntries(Object.entries(readStyle(style) ?? {}).map(([key, value]) => [STYLE_KEYS[key as StyleKey], value]).filter(([key, value]) => settings[key as keyof UserSettings] !== value));
}

/** O estilo que a pessoa escolheu: sem o que é padrão do app e sem o que um tema não pode sugerir. */
export const currentStyle = (settings: UserSettings): ThemeStyle | undefined =>
  readStyle(Object.fromEntries(Object.entries(STYLE_KEYS).filter(([, field]) => settings[field] !== DEFAULT_SETTINGS[field]).map(([key, field]) => [key, settings[field]])));
