// O que falta de contraste num tema, pelas contas da loja (`scripts/theme.py`, no agent-vision-store). Lá a conferência olha também as
// cores de estado do app e os fundos tingidos com o destaque.
import { contrast } from "@/lib/oklch";
import { CODE_COLORS, TERMINAL_COLORS, type ThemeParts } from "@/lib/package-themes";

export type ThemePart = "colors" | "code" | "terminal";
export interface ThemeProblem {
  part: ThemePart;
  name: string;
  /** O fundo, entre as cores do tema. */
  face: string;
  mode: 0 | 1;
  ratio: number;
  least: number;
}

const FACES = ["background", "surface", "muted"];
/** Tons que os programas usam como fundo ou texto apagado: o preto no escuro e os brancos no claro. */
const FAINT = [["white", "bright-white"], ["black", "bright-black"]] as const;

export function themeProblems({ colors, code, terminal }: ThemeParts): ThemeProblem[] {
  const found: ThemeProblem[] = [];
  for (const mode of [0, 1] as const) {
    const check = (part: ThemePart, name: string, face: string, least: number) => {
      const ratio = contrast(((part === "colors" ? colors : part === "code" ? code : terminal)!)[name]![mode], colors[face]![mode]);
      if (ratio < least) found.push({ part, name, face, mode, ratio, least });
    };
    for (const face of FACES) {
      for (const name of ["foreground", "muted-foreground", "primary"]) check("colors", name, face, 4.5);
      for (const name of ["input", "ring"]) check("colors", name, face, 3);
      if (code) for (const name of CODE_COLORS) check("code", name, face, name === "comment" ? 3 : 4.5);
    }
    check("colors", "primary-foreground", "primary", 4.5);
    if (terminal) for (const name of TERMINAL_COLORS) if (!(FAINT[mode] as readonly string[]).includes(name)) check("terminal", name, "background", 3);
  }
  return found;
}
