// Os temas que a pessoa fez. Ficam nas preferências (`myThemes`), iguais em todas as janelas, no formato do `theme.json` da loja.
import { isTheme, type ThemeParts } from "@/lib/package-themes";

export type MyThemeId = `my:${string}`;
export interface MyTheme extends ThemeParts {
  id: MyThemeId;
  name: string;
}

export const MAX_MY_THEMES = 20;
export const MAX_THEME_NAME = 40;

export const isMyTheme = (value: unknown): value is MyThemeId => typeof value === "string" && /^my:[a-z0-9]{1,16}$/.test(value);
export const newThemeId = (): MyThemeId => `my:${crypto.randomUUID().replaceAll("-", "").slice(0, 12)}`;
export const themeName = (value: unknown) => (typeof value === "string" ? value.trim().replace(/\s+/g, " ").slice(0, MAX_THEME_NAME) : "");

/** Os temas gravados que esta versão entende. Um estragado fica de fora, e os outros seguem. */
export function readMyThemes(value: unknown): MyTheme[] {
  if (!Array.isArray(value)) return [];
  const found = new Map<string, MyTheme>();
  for (const one of value as (Partial<MyTheme> | null)[]) {
    const [id, name] = [one?.id, themeName(one?.name)];
    if (isMyTheme(id) && name && isTheme(one)) found.set(id, { ...one, id, name });
  }
  return [...found.values()].slice(0, MAX_MY_THEMES);
}

/** Um `theme.json` lido de um arquivo; `null` se não for um tema. */
export function parseThemeFile(text: string): ThemeParts | null {
  try {
    const value: unknown = JSON.parse(text);
    return isTheme(value) ? { colors: value.colors, ...(value.code && { code: value.code }), ...(value.terminal && { terminal: value.terminal }), ...(value.style && { style: value.style }) } : null;
  } catch {
    return null;
  }
}
