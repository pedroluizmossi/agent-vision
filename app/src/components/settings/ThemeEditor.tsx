// O editor de um tema da pessoa. Nada vale até salvar: a prévia ao lado usa as cores do rascunho só nela.
import { useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import {
  ColorPicker, ColorPickerArea, ColorPickerAreaThumb, ColorPickerInput, ColorPickerSlider, ColorPickerSliderThumb, ColorPickerSwatch,
} from "@ui-sdk/react/color-picker";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { CheckIcon } from "lucide-react";
import { cx } from "@/lib/cx";
import { hexColor } from "@/lib/main-surface";
import { MAX_THEME_NAME, themeName, type MyTheme } from "@/lib/my-themes";
import { hexToOklch, oklchToHex } from "@/lib/oklch";
import { ansiVar, CODE_COLORS, codeVar, codeVars, TERMINAL_COLORS, terminalVars, themeStyle, THEME_VARS, type CodeColor, type TerminalColor, type ThemeColors } from "@/lib/package-themes";
import { themeProblems, type ThemePart } from "@/lib/theme-check";
import { APP_PALETTE } from "@/lib/theme-look";
import { currentStyle } from "@/lib/theme-style";
import type { UserSettings } from "@/lib/user-settings";
import { useStyleText } from "./MyThemes";

const NAMES: Record<ThemePart, readonly string[]> = { colors: Object.keys(THEME_VARS), code: CODE_COLORS, terminal: TERMINAL_COLORS };
/** Quantos avisos de contraste aparecem de uma vez. */
const SHOWN_PROBLEMS = 6;

function useColorName() {
  const { t } = useTranslation();
  return (part: ThemePart, name: string) => part === "terminal" && name.startsWith("bright-")
    ? t("settings.themeColor.bright", { color: t(`settings.themeColor.terminal.${name.slice(7)}`) })
    : t(`settings.themeColor.${part}.${name}`);
}

export function ThemeEditor({ theme, settings, onSave, onClose, onRemove }: {
  theme: MyTheme;
  settings: UserSettings;
  onSave: (theme: MyTheme) => void;
  onClose: () => void;
  onRemove?: () => void;
}) {
  const { t, i18n } = useTranslation();
  const number = (value: number) => value.toLocaleString(i18n.resolvedLanguage);
  const nameOf = useColorName();
  const styleText = useStyleText();
  const [draft, setDraft] = useState(theme);
  const [mode, setMode] = useState<0 | 1>(() => (getComputedStyle(document.documentElement).colorScheme === "dark" ? 1 : 0));
  const [chosen, choose] = useState<{ part: ThemePart; name: string }>({ part: "colors", name: "background" });
  const problems = themeProblems(draft);
  const style = theme.style ?? currentStyle(settings);
  const name = themeName(draft.name);

  const paint = (value: string) => {
    const hex = hexColor(value);
    if (!hex) return;
    const { part, name } = chosen;
    setDraft((old) => {
      const colors = old[part]!;
      const pair = colors[name]!;
      // O mesmo tom escrito de novo mantém a cor exata de onde o tema saiu.
      if (oklchToHex(pair[mode]) === hex) return old;
      const next = hexToOklch(hex);
      return { ...old, [part]: { ...colors, [name]: mode === 0 ? [next, pair[1]] : [pair[0], next] } as ThemeColors };
    });
  };
  const toggle = (part: "code" | "terminal", on: boolean) => {
    setDraft((old) => ({ ...old, [part]: on ? theme[part] ?? APP_PALETTE[part] : undefined }));
    if (!on && chosen.part === part) choose({ part: "colors", name: "background" });
  };
  const color = draft[chosen.part]?.[chosen.name]?.[mode] ?? draft.colors.background![mode];

  const group = (part: ThemePart) => draft[part] && (
    <div role="group" aria-label={t(`settings.themePart.${part}`)} className="grid grid-cols-1 gap-1 @sm:grid-cols-2">
      {NAMES[part].map((name) => {
        const on = chosen.part === part && chosen.name === name;
        return (
          <Button key={name} aria-pressed={on} onClick={() => choose({ part, name })}
            className={cx("justify-start gap-2 px-2 text-start text-[13px] font-normal", on && "border-primary ring-primary ring-1")}>
            <span aria-hidden className="border-line size-4 shrink-0 rounded-sm border" style={{ background: draft[part]![name]![mode] }} />
            <span className="truncate">{nameOf(part, name)}</span>
          </Button>
        );
      })}
    </div>
  );
  const option = (label: string, on: boolean, change: (on: boolean) => void, hint?: string) => (
    <label className="flex items-start gap-2 text-sm">
      <Checkbox className="mt-0.5" checked={on} onCheckedChange={(next) => change(next === true)}><CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator></Checkbox>
      <span className="flex min-w-0 flex-col">{label}{hint && <span className="text-muted-fg text-xs">{hint}</span>}</span>
    </label>
  );

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-lg max-h-[calc(100dvh-2rem)] overflow-y-auto">
        <form className="flex flex-col gap-4" onSubmit={(event) => { event.preventDefault(); event.stopPropagation(); if (name) onSave({ ...draft, name }); }}>
          <div className="space-y-1">
            <DialogTitle className="text-lg font-semibold">{t(onRemove ? "settings.themeEditTitle" : "settings.themeCreate")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">{t("settings.themeEditorHint")}</DialogDescription>
          </div>
          <div className="flex flex-wrap items-end gap-4">
            <Field className="min-w-48 flex-1">
              <FieldLabel>{t("settings.themeName")}</FieldLabel>
              <Input value={draft.name} maxLength={MAX_THEME_NAME} onChange={(event) => { const name = event.currentTarget.value; setDraft((old) => ({ ...old, name })); }} autoComplete="off" />
            </Field>
            <RadioGroup aria-label={t("settings.themeEditing")} value={String(mode)} onValueChange={(next) => setMode(next === "1" ? 1 : 0)} className="flex flex-row gap-3 pb-1.5 text-sm">
              {(["settings.light", "settings.dark"] as const).map((label, at) => (
                <label key={label} className="flex items-center gap-1.5"><Radio value={String(at)}><RadioIndicator /></Radio>{t(label)}</label>
              ))}
            </RadioGroup>
          </div>
          <div className="grid gap-5 md:grid-cols-2">
            <div className="@container flex min-w-0 flex-col gap-3">
              {group("colors")}
              {option(t("settings.themeOwnCode"), draft.code != null, (on) => toggle("code", on))}
              {group("code")}
              {option(t("settings.themeOwnTerminal"), draft.terminal != null, (on) => toggle("terminal", on))}
              {group("terminal")}
              {style && option(t("settings.themeKeepStyle"), draft.style != null, (on) => setDraft((old) => ({ ...old, style: on ? style : undefined })), styleText(style))}
            </div>
            <div className="flex min-w-0 flex-col gap-3 md:sticky md:top-0 md:self-start">
              <ColorPicker space="srgb" format="hex" value={oklchToHex(color)} onValueChange={paint}
                aria-label={t("settings.themePicker", { color: nameOf(chosen.part, chosen.name) })} className="flex w-full flex-col gap-2">
                {/* Enter no código da cor a confirma; sem isto, também salvaria o tema e fecharia o editor. */}
                <div className="flex items-center gap-2" onKeyDown={(event) => event.key === "Enter" && event.preventDefault()}>
                  <ColorPickerSwatch className="size-8 shrink-0 rounded-md" />
                  <span className="min-w-0 flex-1 truncate text-sm font-medium">{nameOf(chosen.part, chosen.name)}</span>
                  <ColorPickerInput className="w-28 font-mono" aria-label={t("settings.themeHex")} />
                </div>
              </ColorPicker>
              <ColorPicker format="hex" value={oklchToHex(color)} onValueChange={paint} aria-label={t("settings.themeMap")} className="flex w-full flex-col gap-2">
                <ColorPickerArea className="h-28 w-full"><ColorPickerAreaThumb /></ColorPickerArea>
                <ColorPickerSlider channel="hue" aria-label={t("settings.hue")} className="w-full"><ColorPickerSliderThumb /></ColorPickerSlider>
              </ColorPicker>
              <ThemeSample theme={draft} mode={mode} />
              <section aria-label={t("settings.contrast")} className="text-[13px]">
                {problems.length === 0 ? <p className="text-completed">{t("settings.contrastGood")}</p> : (
                  <>
                    <p className="text-waiting">{t("settings.contrastLow", { count: problems.length })}</p>
                    <ul className="mt-1 flex flex-col">
                      {problems.slice(0, SHOWN_PROBLEMS).map((one) => (
                        <li key={`${one.mode}${one.part}${one.name}${one.face}`}>
                          <button type="button" className="text-muted-fg hover:text-fg w-full cursor-pointer py-0.5 text-start" onClick={() => { choose(one); setMode(one.mode); }}>
                            {t("settings.contrastOf", {
                              mode: t(one.mode === 0 ? "settings.light" : "settings.dark"), color: nameOf(one.part, one.name), face: nameOf("colors", one.face),
                              // Para baixo: 4,46 não pode aparecer como os 4,5 que faltaram.
                              ratio: number(Math.floor(one.ratio * 10) / 10), least: number(one.least),
                            })}
                          </button>
                        </li>
                      ))}
                    </ul>
                  </>
                )}
              </section>
            </div>
          </div>
          <div className="flex flex-wrap justify-end gap-2">
            {onRemove && <Button className="text-failed me-auto" data-agent-confirm={t("settings.themeRemove", { name: theme.name })} onClick={onRemove}>{t("store.remove")}</Button>}
            <DialogClose>{t("store.cancel")}</DialogClose>
            <Button type="submit" disabled={!name} className="bg-primary text-primary-fg border-primary">{t("settings.themeSave")}</Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Um pedaço do app, do código e do terminal com as cores do rascunho. */
function ThemeSample({ theme, mode }: { theme: MyTheme; mode: 0 | 1 }) {
  const { t } = useTranslation();
  const code = (name: CodeColor, text: string) => <span style={{ color: `var(${codeVar(name)})` }}>{text}</span>;
  const ansi = (name: TerminalColor, text: string) => <span style={{ color: `var(${ansiVar(name)})` }}>{text}</span>;
  return (
    <div aria-hidden className="border-line bg-bg text-fg flex flex-col gap-2 rounded-md border p-3 text-[13px]"
      style={{ ...themeStyle(theme.colors), ...codeVars(theme.code ?? APP_PALETTE.code), ...terminalVars(theme.terminal ?? APP_PALETTE.terminal), colorScheme: mode === 0 ? "light" : "dark" } as CSSProperties}>
      <div className="border-line flex items-center justify-between gap-2 rounded-sm border bg-[var(--av-surface)] p-2">
        <span className="flex min-w-0 flex-col"><span className="font-medium">{t("settings.themeSampleTitle")}</span><span className="text-muted-fg text-xs">{t("settings.themeSampleText")}</span></span>
        <span className="shrink-0 rounded-sm bg-[var(--av-preset-primary)] px-2 py-1 text-xs text-[var(--av-preset-primary-foreground)]">{t("settings.themeSampleButton")}</span>
      </div>
      <pre className="bg-muted overflow-hidden rounded-sm p-2 font-mono text-xs">
        {code("comment", "// 2 + 2")}{"\n"}
        {code("keyword", "const")} total = {code("function", "sum")}({code("constant", "40")}, {code("variable", "two")}){"\n"}
        {"<"}{code("tag", "b")}{">"} {code("string", "\"ok\"")}
      </pre>
      <pre className="overflow-hidden font-mono text-xs">
        {ansi("green", "✓")} 12 passed  {ansi("red", "✗")} 1 failed  {ansi("yellow", "!")} 2 skipped{"\n"}
        {ansi("blue", "src")}/{ansi("cyan", "main.ts")} {ansi("magenta", "+3")} {ansi("bright-black", "0.4s")}
      </pre>
    </div>
  );
}
