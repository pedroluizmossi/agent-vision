// O app em miniatura com as cores de um rascunho: a lateral, uma conversa com código, o campo e o terminal. Cada pedaço diz de que cor é
// feito, e clicar nele a escolhe.
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { MyTheme } from "@/lib/my-themes";
import { ansiVar, codeVar, codeVars, terminalVars, themeStyle, type CodeColor, type TerminalColor } from "@/lib/package-themes";
import type { ThemeMode, ThemePart } from "@/lib/theme-check";
import { APP_PALETTE } from "@/lib/theme-look";
import type { ThemeSpot } from "./ThemeEditor";

const MARKED = "data-[on]:outline-2 data-[on]:outline-dashed data-[on]:outline-offset-1 data-[on]:outline-[var(--ui-foreground)] hover:outline-1 hover:outline-[var(--ui-muted-foreground)]";

export function ThemeSample({ theme, mode, spot, onPick }: { theme: MyTheme; mode: ThemeMode; spot: ThemeSpot; onPick: (spot: ThemeSpot) => void }) {
  const { t } = useTranslation();
  const own = { colors: true, code: theme.code != null, terminal: theme.terminal != null };
  /** O que um pedaço leva: a cor que ele mostra e, se ela é a escolhida, a marca. Sem as cores próprias, o código e o terminal não têm o que editar. */
  const at = (part: ThemePart, name: string, mark = MARKED) => own[part]
    ? { "data-pick": `${part}.${name}`, "data-on": (spot.part === part && spot.name === name) || undefined, className: `cursor-pointer ${mark}` }
    : { className: "" };
  const box = (name: string, className: string, children?: ReactNode) => { const mark = at("colors", name); return <div {...mark} className={`${mark.className} ${className}`}>{children}</div>; };
  const text = (name: string, className: string, children: ReactNode) => { const mark = at("colors", name); return <span {...mark} className={`${mark.className} ${className}`}>{children}</span>; };
  const code = (name: CodeColor, content: string) => <span {...at("code", name)} style={{ color: `var(${codeVar(name)})` }}>{content}</span>;
  const ansi = (name: TerminalColor, content: string) => <span {...at("terminal", name)} style={{ color: `var(${ansiVar(name)})` }}>{content}</span>;
  const pick = (event: MouseEvent) => {
    const [part, name] = (event.target as HTMLElement).closest<HTMLElement>("[data-pick]")?.dataset.pick?.split(".") ?? [];
    if (part && name) onPick({ part: part as ThemePart, name });
  };
  const line = "border-[var(--ui-border)]";
  const root = at("colors", "background", "data-[on]:outline-2 data-[on]:outline-dashed data-[on]:-outline-offset-4 data-[on]:outline-[var(--ui-foreground)]");
  return (
    <div aria-hidden onClick={pick} {...root}
      style={{ ...themeStyle(theme.colors), ...codeVars(theme.code ?? APP_PALETTE.code), ...terminalVars(theme.terminal ?? APP_PALETTE.terminal), colorScheme: mode === 0 ? "light" : "dark" } as CSSProperties}
      className={`${root.className} ${line} flex flex-1 flex-col overflow-hidden rounded-md border bg-[var(--ui-background)] text-[13px] text-[var(--ui-foreground)] select-none`}>
      <div className={`${line} flex items-center gap-3 border-b px-4 py-2.5`}>
        {text("foreground", "font-semibold", "agent-vision")}
        {text("muted-foreground", "text-xs text-[var(--ui-muted-foreground)]", t("settings.themeSample.project"))}
        {box("primary", "ms-auto rounded-sm bg-[var(--av-preset-primary)] px-3 py-1 text-xs", text("primary-foreground", "font-medium text-[var(--av-preset-primary-foreground)]", t("settings.themeSample.new")))}
      </div>
      <div className="flex min-h-0 flex-1">
        <div className={`${line} hidden w-44 shrink-0 flex-col gap-1 border-e p-3 text-xs sm:flex`}>
          {text("muted-foreground", "mb-1 w-fit text-[var(--ui-muted-foreground)]", t("settings.themeSample.tasks"))}
          {box("muted", "rounded-sm bg-[var(--ui-muted)] px-2 py-1.5", t("settings.themeSample.taskA"))}
          <span className="px-2 py-1.5">{t("settings.themeSample.taskB")}</span>
          {box("border", "my-2 h-2 border-b border-[var(--ui-border)]")}
          {text("primary", "w-fit px-2 text-[var(--av-preset-primary)]", t("settings.themeSample.link"))}
        </div>
        <div className="flex min-w-0 flex-1 flex-col gap-3 p-4">
          {box("surface", `${line} flex flex-col gap-2 rounded-sm border bg-[var(--av-surface)] p-3`, (
            <>
              {text("foreground", "w-fit font-medium", t("settings.themeSample.title"))}
              {text("muted-foreground", "w-fit text-xs text-[var(--ui-muted-foreground)]", t("settings.themeSample.text"))}
              {box("muted", "overflow-hidden rounded-sm bg-[var(--ui-muted)] p-3 font-mono text-[13px] leading-relaxed whitespace-pre", (
                <>
                  {code("comment", "// frete")}{"\n"}
                  {code("keyword", "export function")} {code("function", "total")}({code("variable", "itens")}: {code("function", "Item")}[]) {"{"}{"\n"}
                  {"  "}{code("keyword", "if")} (soma {code("keyword", ">")} {code("constant", "249")}) {code("keyword", "return")} {code("string", "\"grátis\"")};{"\n"}
                  {"  "}{code("keyword", "return")} {"<"}{code("tag", "Frete")} {code("variable", "valor")}={"{"}{code("constant", "19.9")}{"}"} /{">"};{"\n"}
                  {"}"}
                </>
              ))}
            </>
          ))}
          <div className="flex items-center gap-2">
            {box("input", "min-w-0 flex-1 truncate rounded-sm border border-[var(--ui-input)] px-3 py-2 text-xs", text("muted-foreground", "text-[var(--ui-muted-foreground)]", t("settings.themeSample.field")))}
            {box("ring", `${line} rounded-sm border px-3 py-2 text-xs shadow-[0_0_0_2px_var(--av-preset-ring)]`, t("settings.themeSample.focused"))}
          </div>
          <div className={`${line} flex-1 overflow-hidden rounded-sm border p-3 font-mono text-xs leading-relaxed whitespace-pre`}>
            {ansi("green", "➜")} {ansi("cyan", "loja")} {ansi("blue", "git:(")}{ansi("red", "main")}{ansi("blue", ")")} pnpm test{"\n"}
            {ansi("bright-green", "✓")} carrinho {ansi("bright-black", "12 ms")}   {ansi("bright-yellow", "!")} {ansi("yellow", "1 ignorado")}   {ansi("bright-red", "✗")} {ansi("red", "1 falhou")}{"\n"}
            {ansi("magenta", "src/frete.ts")}:{ansi("bright-cyan", "42")} {ansi("bright-blue", "esperado")} {ansi("white", "19.9")} {ansi("bright-magenta", "+2")} {ansi("bright-white", "−1")} {ansi("black", "fim")}{"\n"}
            {ansi("green", "➜")} {ansi("cyan", "loja")} <span className="bg-[var(--av-preset-primary)]"> </span>
          </div>
        </div>
      </div>
    </div>
  );
}
