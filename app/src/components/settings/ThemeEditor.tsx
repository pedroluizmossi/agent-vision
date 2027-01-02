// O editor de um tema da pessoa: as cores à esquerda, o app em miniatura à direita. Nada vale até salvar. Clicar num pedaço da miniatura
// escolhe a cor dele; é um atalho do mouse, e quem usa o teclado ou um leitor de tela tem a lista.
import { useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import {
  ColorPicker, ColorPickerArea, ColorPickerAreaThumb, ColorPickerInput, ColorPickerSlider, ColorPickerSliderThumb,
} from "@ui-sdk/react/color-picker";
import { Dialog, DialogBackdrop, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { MoonIcon, Redo2Icon, SparklesIcon, SunIcon, TriangleAlertIcon, Undo2Icon, WandSparklesIcon, XIcon } from "lucide-react";
import { cx } from "@/lib/cx";
import { hexColor } from "@/lib/main-surface";
import { MAX_THEME_NAME, themeName, type MyTheme } from "@/lib/my-themes";
import { hexToOklch, oklchToHex } from "@/lib/oklch";
import { CODE_COLORS, TERMINAL_COLORS } from "@/lib/package-themes";
import { deriveColors, fixContrast, themeProblems, withColor, type ThemeMode, type ThemePart, type ThemeProblem } from "@/lib/theme-check";
import { APP_PALETTE } from "@/lib/theme-look";
import { currentStyle } from "@/lib/theme-style";
import type { UserSettings } from "@/lib/user-settings";
import { useStyleText } from "./MyThemes";
import { ThemeSample } from "./ThemeSample";

export interface ThemeSpot {
  part: ThemePart;
  name: string;
}

const GROUPS = [
  { id: "faces", names: ["background", "surface", "muted"] },
  { id: "texts", names: ["foreground", "muted-foreground"] },
  { id: "accent", names: ["primary", "primary-foreground", "ring"] },
  { id: "lines", names: ["border", "input"] },
] as const;
const TABS = ["colors", "code", "terminal"] as const;
/** Mudanças seguidas na mesma cor, como arrastar no mapa, viram um passo só do desfazer. */
const SAME_STEP_MS = 800;
const MAX_STEPS = 100;

function useColorName() {
  const { t } = useTranslation();
  return (part: ThemePart, name: string) => part === "terminal" && name.startsWith("bright-")
    ? t("settings.themeColor.bright", { color: t(`settings.themeColor.terminal.${name.slice(7)}`) })
    : t(`settings.themeColor.${part}.${name}`);
}

/** O rascunho, com desfazer e refazer. */
function useDraft(first: MyTheme) {
  const [{ past, draft, future }, set] = useState({ past: [] as MyTheme[], draft: first, future: [] as MyTheme[] });
  const last = useRef({ key: "", at: 0 });
  const change = (next: MyTheme, key = "") => {
    if (next === draft) return;
    const joined = key !== "" && last.current.key === key && Date.now() - last.current.at < SAME_STEP_MS;
    last.current = { key, at: Date.now() };
    set({ past: joined ? past : [...past, draft].slice(-MAX_STEPS), draft: next, future: [] });
  };
  const undo = () => { last.current.key = ""; if (past.length > 0) set({ past: past.slice(0, -1), draft: past.at(-1)!, future: [draft, ...future] }); };
  const redo = () => { last.current.key = ""; if (future.length > 0) set({ past: [...past, draft], draft: future[0]!, future: future.slice(1) }); };
  return { draft, change, undo, redo, canUndo: past.length > 0, canRedo: future.length > 0 };
}

export function ThemeEditor({ theme, settings, onSave, onClose, onRemove }: {
  theme: MyTheme;
  settings: UserSettings;
  onSave: (theme: MyTheme) => void;
  onClose: () => void;
  onRemove?: () => void;
}) {
  const { t, i18n } = useTranslation();
  const nameOf = useColorName();
  const styleText = useStyleText();
  const { draft, change, undo, redo, canUndo, canRedo } = useDraft(theme);
  const [mode, setMode] = useState<ThemeMode>(() => (getComputedStyle(document.documentElement).colorScheme === "dark" ? 1 : 0));
  const [spot, setSpot] = useState<ThemeSpot>({ part: "colors", name: "background" });
  const [tab, setTab] = useState<ThemePart>("colors");
  const [leaving, setLeaving] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  const problems = themeProblems(draft);
  const style = theme.style ?? currentStyle(settings);
  const name = themeName(draft.name);
  const number = (value: number) => value.toLocaleString(i18n.resolvedLanguage);

  const choose = (next: ThemeSpot) => {
    setSpot(next);
    setTab(next.part);
    // A miniatura pode apontar uma cor que está fora da vista na lista.
    requestAnimationFrame(() => list.current?.querySelector(`[data-spot="${next.part}.${next.name}"]`)?.scrollIntoView?.({ block: "nearest" }));
  };
  const openTab = (part: ThemePart) => {
    setTab(part);
    if (draft[part]) setSpot({ part, name: part === "colors" ? "background" : part === "code" ? "keyword" : "red" });
  };
  const paint = (value: string) => {
    const hex = hexColor(value);
    const now = draft[spot.part]?.[spot.name]?.[mode];
    // O mesmo tom escrito de novo mantém a cor exata de onde o tema saiu.
    if (!hex || !now || oklchToHex(now) === hex) return;
    change(withColor(draft, spot.part, spot.name, mode, hexToOklch(hex)), `${spot.part}.${spot.name}.${mode}`);
  };
  const bring = (part: "code" | "terminal", on: boolean) => {
    change({ ...draft, [part]: on ? theme[part] ?? APP_PALETTE[part] : undefined });
    setSpot(on ? { part, name: part === "code" ? "keyword" : "red" } : { part: "colors", name: "background" });
  };
  const leave = () => (canUndo ? setLeaving(true) : onClose());
  const keys = (event: KeyboardEvent) => {
    // Num campo de texto, o desfazer é o do campo.
    if (!(event.ctrlKey || event.metaKey) || event.target instanceof HTMLInputElement) return;
    const key = event.key.toLowerCase();
    if (key !== "z" && key !== "y") return;
    event.preventDefault();
    if (key === "y" || event.shiftKey) redo();
    else undo();
  };

  const worst = (part: ThemePart, name: string): ThemeProblem | undefined =>
    problems.filter((one) => one.part === part && one.name === name && one.mode === mode).sort((a, b) => a.ratio / a.least - b.ratio / b.least)[0];
  const warning = (one: ThemeProblem) => t("settings.contrastOf", {
    // Para baixo: 4,46 não pode aparecer como os 4,5 que faltaram.
    face: nameOf("colors", one.face), ratio: number(Math.floor(one.ratio * 10) / 10), least: number(one.least),
  });

  const picker = (part: ThemePart, name: string) => {
    const value = oklchToHex(draft[part]![name]![mode]);
    const problem = worst(part, name);
    const label = t("settings.themePicker", { color: nameOf(part, name) });
    return (
      <div className="flex flex-col gap-2 px-2 pb-3">
        <ColorPicker format="hex" value={value} onValueChange={paint} aria-label={label} className="flex w-full flex-col gap-2">
          <ColorPickerArea className="h-32 w-full"><ColorPickerAreaThumb /></ColorPickerArea>
          <ColorPickerSlider channel="hue" aria-label={t("settings.hue")} className="w-full"><ColorPickerSliderThumb /></ColorPickerSlider>
        </ColorPicker>
        {problem && <p className="text-waiting text-xs">{warning(problem)}</p>}
      </div>
    );
  };
  const row = (part: ThemePart, name: string) => {
    const on = spot.part === part && spot.name === name;
    const value = oklchToHex(draft[part]![name]![mode]);
    return (
      <div key={name} data-spot={`${part}.${name}`} className={cx("border-line border-t first:border-t-0", on && "bg-muted")}>
        <div className="flex items-center gap-2 pe-2">
          <button type="button" aria-expanded={on} onClick={() => choose({ part, name })}
            className="flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 px-2 py-1.5 text-start text-[13px]">
            <span aria-hidden className="border-line size-5 shrink-0 rounded-sm border" style={{ background: value }} />
            <span className={cx("truncate", on && "font-medium")}>{nameOf(part, name)}</span>
            {worst(part, name) && <TriangleAlertIcon aria-label={t("settings.contrastHard")} className="text-waiting size-3.5 shrink-0" />}
          </button>
          {on ? (
            // Enter confirma o código da cor; sem isto, também salvaria o tema e fecharia o editor.
            <div onKeyDown={(event) => event.key === "Enter" && event.preventDefault()}>
              <ColorPicker space="srgb" format="hex" value={value} onValueChange={paint} aria-label={t("settings.themeHex")} className="w-24 shrink-0">
                <ColorPickerInput className="h-7 w-full px-2 font-mono text-xs" aria-label={t("settings.themeHex")} />
              </ColorPicker>
            </div>
          ) : <span aria-hidden className="text-muted-fg font-mono text-xs">{value}</span>}
        </div>
        {on && picker(part, name)}
      </div>
    );
  };
  const block = (label: string, children: ReactNode) => (
    <div key={label} role="group" aria-label={label} className="flex flex-col gap-1">
      <span aria-hidden className="text-muted-fg text-xs font-medium">{label}</span>
      <div className="border-line overflow-hidden rounded-md border">{children}</div>
    </div>
  );
  const toggle = (label: string, hint: string, on: boolean, set: (on: boolean) => void) => (
    <label className="flex items-start justify-between gap-3 text-sm">
      <span className="flex min-w-0 flex-col">{label}<span className="text-muted-fg text-xs">{hint}</span></span>
      <Switch className="mt-0.5 shrink-0" checked={on} onCheckedChange={set}><SwitchThumb /></Switch>
    </label>
  );

  return (
    <Dialog open onOpenChange={(open) => !open && leave()}>
      <DialogBackdrop />
      <DialogContent className="modal-xl h-[min(54rem,calc(100dvh-2rem))] overflow-hidden p-0" onKeyDown={keys}>
        <form className="flex h-full min-h-0 flex-col" onSubmit={(event) => { event.preventDefault(); event.stopPropagation(); if (name) onSave({ ...draft, name }); }}>
          <header className="border-line flex flex-wrap items-center gap-2 border-b px-4 py-3">
            <DialogTitle className="text-base font-semibold">{t(onRemove ? "settings.themeEditTitle" : "settings.themeCreate")}</DialogTitle>
            <DialogDescription className="sr-only">{t("settings.themeEditorHint")}</DialogDescription>
            <Input aria-label={t("settings.themeName")} placeholder={t("settings.themeName")} value={draft.name} maxLength={MAX_THEME_NAME} autoComplete="off"
              onChange={(event) => change({ ...draft, name: event.currentTarget.value }, "name")} className="ms-2 w-64 min-w-0 flex-shrink" />
            <span className="ms-auto flex items-center gap-1">
              <Button aria-label={t("settings.style.undo")} title={t("settings.style.undo")} disabled={!canUndo} onClick={undo} className="size-8 p-0"><Undo2Icon aria-hidden className="size-4" /></Button>
              <Button aria-label={t("settings.themeRedo")} title={t("settings.themeRedo")} disabled={!canRedo} onClick={redo} className="size-8 p-0"><Redo2Icon aria-hidden className="size-4" /></Button>
              <Button aria-label={t("settings.themeClose")} title={t("settings.themeClose")} onClick={leave} className="size-8 border-transparent bg-transparent p-0"><XIcon aria-hidden className="size-4" /></Button>
            </span>
          </header>

          <div className="flex min-h-0 flex-1 flex-col overflow-y-auto md:flex-row md:overflow-hidden">
            <div className="border-line flex shrink-0 flex-col gap-3 p-4 md:min-h-0 md:w-88 md:border-e">
              <SegmentedControl aria-label={t("settings.themeParts")} value={tab} onValueChange={(next) => openTab(next as ThemePart)} className="w-full">
                <SegmentedControlIndicator />
                {TABS.map((part) => <SegmentedControlItem key={part} value={part} className="flex-1">{t(`settings.themePart.${part}`)}</SegmentedControlItem>)}
              </SegmentedControl>
              <div ref={list} className="flex min-h-0 flex-1 flex-col gap-4 md:-me-2 md:overflow-y-auto md:pe-2">
                {tab === "colors" && (
                  <>
                    <div className="bg-muted flex flex-col gap-2 rounded-md p-3 text-xs">
                      <span>{t("settings.themeDeriveHint")}</span>
                      <Button className="w-fit text-xs" onClick={() => change(deriveColors(draft, mode))}><SparklesIcon aria-hidden className="size-3.5" /> {t("settings.themeDerive")}</Button>
                    </div>
                    {GROUPS.map(({ id, names }) => block(t(`settings.themeGroup.${id}`), names.map((name) => row("colors", name))))}
                    {style && toggle(t("settings.themeKeepStyle"), styleText(style), draft.style != null, (on) => change({ ...draft, style: on ? style : undefined }))}
                  </>
                )}
                {tab === "code" && (
                  <>
                    {toggle(t("settings.themeOwnCode"), t("settings.themeOwnHint"), draft.code != null, (on) => bring("code", on))}
                    {draft.code && block(t("settings.themePart.code"), CODE_COLORS.map((name) => row("code", name)))}
                  </>
                )}
                {tab === "terminal" && (
                  <>
                    {toggle(t("settings.themeOwnTerminal"), t("settings.themeOwnHint"), draft.terminal != null, (on) => bring("terminal", on))}
                    {draft.terminal && (
                      <>
                        {[TERMINAL_COLORS.slice(0, 8), TERMINAL_COLORS.slice(8)].map((names, bright) => (
                          <div key={bright} role="group" aria-label={t(bright ? "settings.themeBright" : "settings.themeNormal")} className="flex flex-col gap-1">
                            <span aria-hidden className="text-muted-fg text-xs font-medium">{t(bright ? "settings.themeBright" : "settings.themeNormal")}</span>
                            <div className="grid grid-cols-8 gap-1.5">
                              {names.map((name) => {
                                const on = spot.part === "terminal" && spot.name === name;
                                return (
                                  <button key={name} type="button" aria-pressed={on} aria-label={nameOf("terminal", name)} title={nameOf("terminal", name)} onClick={() => choose({ part: "terminal", name })}
                                    className={cx("border-line relative aspect-square cursor-pointer rounded-sm border", on && "outline-primary outline-2 outline-offset-2")}
                                    style={{ background: draft.terminal![name]![mode] }}>
                                    {worst("terminal", name) && <TriangleAlertIcon aria-label={t("settings.contrastHard")} className="text-waiting bg-bg absolute -end-1 -top-1 size-3.5 rounded-sm" />}
                                  </button>
                                );
                              })}
                            </div>
                          </div>
                        ))}
                        {spot.part === "terminal" && <div className="border-line overflow-hidden rounded-md border">{row("terminal", spot.name)}</div>}
                      </>
                    )}
                  </>
                )}
              </div>
            </div>

            <div className="flex min-w-0 flex-1 flex-col gap-3 p-4 md:min-h-0 md:overflow-y-auto">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-muted-fg text-xs">{t("settings.themeSampleHint")}</span>
                <SegmentedControl aria-label={t("settings.themeEditing")} value={String(mode)} onValueChange={(next) => setMode(next === "1" ? 1 : 0)}>
                  <SegmentedControlIndicator />
                  <SegmentedControlItem value="0" className="gap-1.5"><SunIcon aria-hidden className="size-3.5" /> {t("settings.light")}</SegmentedControlItem>
                  <SegmentedControlItem value="1" className="gap-1.5"><MoonIcon aria-hidden className="size-3.5" /> {t("settings.dark")}</SegmentedControlItem>
                </SegmentedControl>
              </div>
              <ThemeSample theme={draft} mode={mode} spot={spot} onPick={choose} />
            </div>
          </div>

          <footer className="border-line flex flex-wrap items-center gap-2 border-t px-4 py-3">
            {leaving ? (
              <>
                <span role="alert" className="me-auto text-sm">{t("settings.themeLeave")}</span>
                <Button autoFocus onClick={() => setLeaving(false)}>{t("settings.themeStay")}</Button>
                <Button className="text-failed" onClick={onClose}>{t("settings.themeDiscard")}</Button>
              </>
            ) : (
              <>
                <section aria-label={t("settings.contrast")} className="me-auto flex min-w-0 flex-wrap items-center gap-2 text-[13px]">
                  {problems.length === 0 ? <span className="text-completed">{t("settings.contrastGood")}</span> : (
                    <>
                      <button type="button" className="text-waiting cursor-pointer text-start" title={t("settings.contrastShow")}
                        onClick={() => { const next = problems.find((one) => one.mode === mode) ?? problems[0]!; setMode(next.mode); choose(next); }}>
                        {t("settings.contrastLow", { count: new Set(problems.map((one) => `${one.part}.${one.name}.${one.mode}`)).size })}
                      </button>
                      <Button className="text-xs" title={t("settings.contrastFixHint")} onClick={() => change(fixContrast(draft))}><WandSparklesIcon aria-hidden className="size-3.5" /> {t("settings.contrastFix")}</Button>
                    </>
                  )}
                </section>
                {onRemove && <Button className="text-failed" data-agent-confirm={t("settings.themeRemove", { name: theme.name })} onClick={onRemove}>{t("store.remove")}</Button>}
                <Button onClick={leave}>{t("store.cancel")}</Button>
                <Button type="submit" disabled={!name} className="bg-primary text-primary-fg border-primary">{t("settings.themeSave")}</Button>
              </>
            )}
          </footer>
        </form>
      </DialogContent>
    </Dialog>
  );
}
