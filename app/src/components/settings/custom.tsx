import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { BellIcon, CheckIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { AGENT_LABEL, type AgentKind } from "@/api";
import { AvatarButton } from "@/components/AvatarPicker";
import { CLI_FACE } from "@/lib/agent-faces";
import { KeymapSettings } from "@/components/KeymapSettings";
import { TerminalEffectsField } from "@/components/TerminalEffectsField";
import { useAgents, usePresets } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { notifyTest, requestSystemPermission, systemPermission, type SystemPermission } from "@/lib/notify";
import { coordinatorPreset } from "@/lib/delegate-form";
import {
  ACCENTS, ACCENT_PLACES, CODE_FONTS, DEFAULT_COORDINATOR, DEFAULT_MAIN_SURFACE_COLOR, FIGURE_FONTS, MAIN_SURFACES, MAX_FONT_NAME, PRESETS, TEXT_FONTS, TITLE_FONTS, UI_FONTS,
  fontName, hexColor, isOneOf, surfaceTone, type MainSurface as MainSurfaceOption, type UserSettings,
} from "@/lib/user-settings";

export type CustomProps = {
  settings: UserSettings;
  update: (patch: Partial<UserSettings>) => void;
  disabled: boolean;
  label: string;
  description?: string;
};

/** Rótulo e descrição à esquerda, controle à direita; abaixo de `sm`, empilha. */
export function InlineField({ label, description, disabled, children }: {
  label: string;
  description?: string;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <Field disabled={disabled} className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
      <div className="flex min-w-0 flex-col gap-0.5">
        <FieldLabel>{label}</FieldLabel>
        {description && <FieldDescription>{description}</FieldDescription>}
      </div>
      <div className="flex shrink-0 sm:justify-end">{children}</div>
    </Field>
  );
}

// `null`: nome próprio, igual nos dois idiomas (o id com maiúscula).
const PRESET_LABEL: Record<(typeof PRESETS)[number], string | null> = {
  graphite: "settings.graphite",
  indigo: null,
  slate: "settings.slate",
  sand: "settings.sand",
  paper: "settings.paper",
  mist: "settings.mist",
  dusk: "settings.dusk",
  olive: "settings.olive",
  orchid: "settings.orchid",
  clay: "settings.clay",
  anime: "settings.anime",
  pixel: null,
  studio: "settings.studio",
  metro: "settings.metro",
  gruvbox: "settings.gruvbox",
  catppuccin: "settings.catppuccin",
  nord: "settings.nord",
  rosepine: "settings.rosepine",
  everforest: "settings.everforest",
  kanagawa: "settings.kanagawa",
  tokyonight: "settings.tokyonight",
  glass: "settings.glass",
  glass3d: "settings.glass3d",
  contrast: "settings.highContrast",
};

// Miniatura com as cores do tema: `data-av-preview` aplica os tokens do tema só neste elemento.
function ThemePreview({ preset }: { preset: string }) {
  return (
    <span
      aria-hidden="true"
      data-av-preview={preset}
      className="border-line bg-bg flex h-12 items-end gap-1.5 rounded-sm border p-1.5"
    >
      <span className="border-line flex h-full flex-1 flex-col justify-center gap-1 rounded-xs border bg-[var(--av-surface,var(--ui-background))] px-1.5">
        <span className="bg-fg h-1 w-3/4 rounded-pill" />
        <span className="bg-muted-fg h-1 w-1/2 rounded-pill" />
      </span>
      <span className="size-3 shrink-0 rounded-pill bg-[var(--av-preset-primary)]" />
    </span>
  );
}

function Preset({ settings, update, label }: CustomProps) {
  const { t } = useTranslation();
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <RadioGroup
        value={settings.preset}
        onValueChange={(v) => isOneOf(PRESETS, v) && update({ preset: v })}
        className="grid grid-cols-2 gap-2 sm:grid-cols-4"
      >
        {PRESETS.map((preset) => (
          <label
            key={preset}
            className="border-line flex flex-col gap-2 rounded-md border p-2 text-sm has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary"
          >
            <ThemePreview preset={preset} />
            <span className="flex items-center gap-2">
              <Radio value={preset}>
                <RadioIndicator />
              </Radio>
              {PRESET_LABEL[preset] ? t(PRESET_LABEL[preset]) : preset[0]!.toUpperCase() + preset.slice(1)}
            </span>
          </label>
        ))}
      </RadioGroup>
    </Field>
  );
}

function Accent({ settings, update, label }: CustomProps) {
  const { t } = useTranslation();
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <RadioGroup
        value={settings.accent}
        onValueChange={(v) => isOneOf(ACCENTS, v) && update({ accent: v })}
        className="grid grid-cols-3 gap-2 sm:grid-cols-5"
      >
        {ACCENTS.map((accent) => (
          <label key={accent} className="border-line flex items-center gap-2 rounded-md border px-2 py-1.5 text-sm has-[[data-checked]]:border-primary">
            <Radio value={accent}>
              <RadioIndicator />
            </Radio>
            <span aria-hidden="true" data-av-swatch={accent} className="size-3 shrink-0 rounded-pill" />
            {t(`settings.accent.${accent}`)}
          </label>
        ))}
      </RadioGroup>
    </Field>
  );
}

/** Lugares onde o destaque entra: cada um liga sozinho, e a ordem salva é sempre a de `ACCENT_PLACES`. */
function AccentPlaces({ settings, update, label, description }: CustomProps) {
  const { t } = useTranslation();
  const toggle = (place: (typeof ACCENT_PLACES)[number], on: boolean) => {
    const chosen = new Set(settings.accentPlaces);
    if (on) chosen.add(place);
    else chosen.delete(place);
    update({ accentPlaces: ACCENT_PLACES.filter((p) => chosen.has(p)) });
  };
  return (
    <FieldSet>
      <FieldLegend>{label}</FieldLegend>
      {description && <FieldDescription>{description}</FieldDescription>}
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
        {ACCENT_PLACES.map((place) => (
          <label key={place} className="border-line flex items-center gap-2 rounded-md border px-2 py-1.5 text-sm has-[[data-checked]]:border-primary">
            <Checkbox checked={settings.accentPlaces.includes(place)} onCheckedChange={(on) => toggle(place, on === true)}>
              <CheckboxIndicator>
                <CheckIcon aria-hidden />
              </CheckboxIndicator>
            </Checkbox>
            {t(`settings.accentPlaces.${place}`)}
          </label>
        ))}
      </div>
    </FieldSet>
  );
}

/** Miniatura do entorno (tema global) com o centro na superfície escolhida (`styles/main-surface.css`). */
function MainSurfacePreview({ surface, customColor }: { surface: MainSurfaceOption; customColor: string }) {
  const custom = surface === "custom";
  const color = hexColor(customColor) || DEFAULT_MAIN_SURFACE_COLOR;
  return (
    <span aria-hidden="true" className="border-line bg-bg flex h-11 overflow-hidden rounded-sm border">
      <span className="border-line w-3.5 shrink-0 border-r" />
      <span className="flex flex-1 flex-col">
        <span className="border-line h-2 shrink-0 border-b" />
        <span
          data-av-main-preview={surface === "theme" ? undefined : surface}
          data-av-main-tone={custom ? surfaceTone(color) : undefined}
          style={custom ? ({ "--av-main-bg": color } as CSSProperties) : undefined}
          className="bg-bg flex flex-1 items-center p-1"
        >
          <span className="border-line flex h-full w-full flex-col justify-center gap-0.5 rounded-xs border bg-[var(--av-surface,var(--ui-background))] px-1">
            <span className="bg-fg h-0.5 w-3/4 rounded-pill" />
            <span className="bg-muted-fg h-0.5 w-1/2 rounded-pill" />
          </span>
        </span>
      </span>
    </span>
  );
}

/** Cor da área central (`[data-workbench-main]`): opções prontas ou seletor livre em hex. */
function MainSurface({ settings, update, label, description }: CustomProps) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState(settings.mainSurfaceColor);
  useEffect(() => {
    setDraft(settings.mainSurfaceColor);
  }, [settings.mainSurfaceColor]);
  const validDraft = hexColor(draft);
  const invalid = draft.trim() !== "" && !validDraft;
  const pickerColor = hexColor(settings.mainSurfaceColor) || DEFAULT_MAIN_SURFACE_COLOR;

  const commitHex = () => {
    if (validDraft) update({ mainSurface: "custom", mainSurfaceColor: validDraft });
  };

  return (
    <div className="flex flex-col">
      <Field>
        <FieldLabel>{label}</FieldLabel>
        {description && <FieldDescription>{description}</FieldDescription>}
        <RadioGroup
          value={settings.mainSurface}
          onValueChange={(v) => isOneOf(MAIN_SURFACES, v) && update({ mainSurface: v })}
          className="grid grid-cols-3 gap-2 sm:grid-cols-5"
        >
          {MAIN_SURFACES.map((surface) => (
            <label
              key={surface}
              className="border-line flex flex-col gap-1.5 rounded-md border p-2 text-sm has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary"
            >
              <MainSurfacePreview surface={surface} customColor={pickerColor} />
              <span className="flex min-w-0 items-center gap-1.5">
                <Radio value={surface}>
                  <RadioIndicator />
                </Radio>
                <span className="truncate">{t(`settings.mainSurface.${surface}`)}</span>
              </span>
            </label>
          ))}
        </RadioGroup>
      </Field>
      {settings.mainSurface === "custom" && (
        <div className="mt-2 flex flex-col gap-1">
          <div className="flex items-center gap-2">
            <input
              type="color"
              aria-label={t("settings.mainSurface.picker")}
              value={pickerColor}
              onChange={(event) => {
                const next = hexColor(event.target.value);
                if (next) {
                  setDraft(next);
                  update({ mainSurface: "custom", mainSurfaceColor: next });
                }
              }}
              className="border-line h-9 w-11 shrink-0 cursor-pointer rounded-md border bg-transparent p-0.5"
            />
            <Input
              aria-label={t("settings.mainSurface.hex")}
              placeholder={DEFAULT_MAIN_SURFACE_COLOR}
              value={draft}
              maxLength={7}
              aria-invalid={invalid || undefined}
              className="max-w-36 font-mono"
              onChange={(event) => {
                const next = event.target.value;
                setDraft(next);
                const normalized = hexColor(next);
                if (normalized && next.trim().replace(/^#/, "").length === 6) {
                  update({ mainSurface: "custom", mainSurfaceColor: normalized });
                }
              }}
              onBlur={commitHex}
              onKeyDown={(event) => event.key === "Enter" && commitHex()}
            />
          </div>
          <p className={cx("text-xs", invalid ? "text-failed" : "text-muted-fg")}>
            {t(invalid ? "settings.mainSurface.invalid" : "settings.mainSurface.hint")}
          </p>
        </div>
      )}
    </div>
  );
}

type AnyFont = (typeof FIGURE_FONTS)[number] | (typeof UI_FONTS)[number] | (typeof TEXT_FONTS)[number] | (typeof CODE_FONTS)[number];

/** Nome de cada fonte: nome próprio, igual nos dois idiomas, menos as que não são uma fonte só (`settings.font.*`). */
const FONT_LABEL: Record<AnyFont, string | null> = {
  theme: null,
  geist: "Geist",
  "geist-mono": "Geist Mono",
  jersey: "Jersey 10",
  barlow: "Barlow Semi Condensed",
  overpass: "Overpass",
  dseg: null,
  inter: "Inter",
  roboto: "Roboto",
  "plex-sans": "IBM Plex Sans",
  atkinson: "Atkinson Hyperlegible",
  "source-serif": "Source Serif 4",
  newsreader: "Newsreader",
  literata: "Literata",
  "jetbrains-mono": "JetBrains Mono",
  "plex-mono": "IBM Plex Mono",
  ui: null,
  system: null,
  custom: null,
};

const FONT_SETTINGS = {
  titleFont: { role: "title", fonts: TITLE_FONTS, sample: "Aa Visão", name: null },
  figureFont: { role: "figure", fonts: FIGURE_FONTS, sample: "US$ 70,10", name: null },
  uiFont: { role: "ui", fonts: UI_FONTS, sample: "Aa Visão", name: "uiFontName" },
  textFont: { role: "text", fonts: TEXT_FONTS, sample: "Aa Ação", name: "textFontName" },
  codeFont: { role: "code", fonts: CODE_FONTS, sample: "fn() => {}", name: "codeFontName" },
} as const;

type FontSetting = keyof typeof FONT_SETTINGS;

/**
 * Escolha de fonte com uma amostra de cada uma, escrita nela (`data-av-font-sample`, em `styles/fonts.css`). A
 * amostra é decorativa: o nome da fonte é o que nomeia a opção. Com "Instalada no sistema", um campo pede o nome.
 */
function FontChoice({ settings, update, label, description, setting }: CustomProps & { setting: FontSetting }) {
  const { role, fonts, sample, name } = FONT_SETTINGS[setting];
  const { t } = useTranslation();
  const chosen = settings[setting];
  const optionLabel = (font: AnyFont) =>
    FONT_LABEL[font] ?? t(font === "dseg" ? "settings.font.dseg" : font === "ui" ? "settings.font.ui"
      : font === "system" ? "settings.font.system" : font === "custom" ? "settings.font.custom" : "settings.font.theme");
  return (
    <div className="flex flex-col">
      <Field>
        <FieldLabel>{label}</FieldLabel>
        {description && <FieldDescription>{description}</FieldDescription>}
        <RadioGroup
          value={chosen}
          onValueChange={(v) => isOneOf(fonts as readonly string[], v) && update({ [setting]: v } as Partial<UserSettings>)}
          className="grid grid-cols-2 gap-2 sm:grid-cols-3"
        >
          {fonts.map((font: AnyFont) => (
            <label
              key={font}
              className="border-line flex flex-col gap-1 rounded-md border p-2 text-sm has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary"
            >
              <span aria-hidden="true" data-av-font-sample={font} data-av-font-role={role} className="text-muted-fg truncate text-lg leading-7">
                {sample}
              </span>
              <span className="flex min-w-0 items-center gap-2">
                <Radio value={font}>
                  <RadioIndicator />
                </Radio>
                <span className="truncate">{optionLabel(font)}</span>
              </span>
            </label>
          ))}
        </RadioGroup>
      </Field>
      {name && chosen === "custom" && <InstalledFont settings={settings} update={update} field={name} label={label} />}
    </div>
  );
}

/** O nome da fonte instalada no sistema; vale ao sair do campo, e o que a regra de `fontName` recusa fica de fora. */
function InstalledFont({ settings, update, field, label }: Pick<CustomProps, "settings" | "update" | "label"> & {
  field: "uiFontName" | "textFontName" | "codeFontName";
}) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState(settings[field]);
  const invalid = draft.trim() !== "" && fontName(draft) === "";
  return (
    <div className="mt-2 flex flex-col gap-1">
      <Input
        aria-label={t("settings.font.customName", { setting: label })}
        placeholder={t("settings.font.customPlaceholder")}
        value={draft}
        maxLength={MAX_FONT_NAME}
        aria-invalid={invalid || undefined}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={() => !invalid && update({ [field]: fontName(draft) } as Partial<UserSettings>)}
        onKeyDown={(event) => event.key === "Enter" && !invalid && update({ [field]: fontName(draft) } as Partial<UserSettings>)}
      />
      <p className={cx("text-xs", invalid ? "text-failed" : "text-muted-fg")}>
        {t(invalid ? "settings.font.customInvalid" : "settings.font.customHint")}
      </p>
    </div>
  );
}

function TitleFont(props: CustomProps) {
  return <FontChoice {...props} setting="titleFont" />;
}

function FigureFont(props: CustomProps) {
  return <FontChoice {...props} setting="figureFont" />;
}

function UiFont(props: CustomProps) {
  return <FontChoice {...props} setting="uiFont" />;
}

function TextFont(props: CustomProps) {
  return <FontChoice {...props} setting="textFont" />;
}

function CodeFont(props: CustomProps) {
  return <FontChoice {...props} setting="codeFont" />;
}

function TerminalEffects({ settings, update }: CustomProps) {
  return (
    <TerminalEffectsField
      effects={settings.terminalEffects}
      code={settings.terminalShaderCode}
      onEffectsChange={(terminalEffects) => update({ terminalEffects })}
      onCodeChange={(terminalShaderCode) => update({ terminalShaderCode })}
    />
  );
}

function DefaultModels({ settings, update, label, description }: CustomProps) {
  const { t } = useTranslation();
  return (
    <FieldSet className="flex flex-col gap-2">
      <FieldLegend>{label}</FieldLegend>
      <div className="grid gap-2 sm:grid-cols-3">
        {(Object.keys(AGENT_LABEL) as AgentKind[]).map((agent) => (
          <Field key={agent}>
            <FieldLabel>{t("settings.defaultModelFor", { agent: AGENT_LABEL[agent] })}</FieldLabel>
            <Input
              value={settings.defaultModels[agent] ?? ""}
              placeholder={t("settings.defaultModelCli")}
              onChange={(e) => {
                const value = e.currentTarget.value.trim();
                const models = { ...settings.defaultModels };
                if (value) models[agent] = value;
                else delete models[agent];
                update({ defaultModels: models });
              }}
            />
          </Field>
        ))}
      </div>
      {description && <FieldDescription>{description}</FieldDescription>}
    </FieldSet>
  );
}

/** Preset de "Executar feature": a lista vem do daemon; guarda o id, e um id que sumiu continua visível. */
function CoordinatorPreset({ settings, update, disabled, label, description }: CustomProps) {
  const { t } = useTranslation();
  const presets = usePresets().data ?? [];
  const choice = settings.coordinatorPreset;
  const lead = coordinatorPreset(presets, DEFAULT_COORDINATOR);
  const options = [
    ["", t("settings.coordinatorPresetNone")],
    [DEFAULT_COORDINATOR, lead ? t("settings.coordinatorPresetDefault", { name: lead.name }) : t("settings.coordinatorPresetDefaultMissing")],
    ...presets.filter((preset) => preset.id !== lead?.id || preset.id === choice).map((preset) => [preset.id, preset.name]),
  ];
  if (!options.some(([value]) => value === choice)) options.push([choice, t("settings.coordinatorPresetMissing")]);
  return (
    <InlineField label={label} description={description} disabled={disabled}>
      <Select value={settings.coordinatorPreset} onValueChange={(value) => typeof value === "string" && update({ coordinatorPreset: value })}
        items={options.map(([value, text]) => ({ value, label: text }))}>
        <SelectTrigger className="min-w-48 justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          {options.map(([value, text]) => <SelectItem key={value || "none"} value={value}>{text}</SelectItem>)}
        </SelectContent>
      </Select>
    </InlineField>
  );
}

const NOTIFY_EVENTS = ["notifyCompleted", "notifyFailed", "notifyCancelled", "notifyReview", "notifyApproval"] as const;

function NotifyEvents({ settings, update, disabled, label }: CustomProps) {
  const { t } = useTranslation();
  return (
    <FieldSet disabled={disabled} className="flex flex-col gap-2">
      <FieldLegend>{label}</FieldLegend>
      <div className="grid gap-2 sm:grid-cols-2">
        {NOTIFY_EVENTS.map((key) => (
          <label key={key} data-slot="label" className="flex items-center gap-2 text-sm">
            <Checkbox checked={settings[key]} disabled={disabled} onCheckedChange={(v) => update({ [key]: v === true })}>
              <CheckboxIndicator>
                <CheckIcon aria-hidden="true" />
              </CheckboxIndicator>
            </Checkbox>
            {t(`settings.${key}`)}
          </label>
        ))}
      </div>
    </FieldSet>
  );
}

/**
 * Valor em dólar opcional: o campo guarda o texto digitado, e só um número acima de zero vira a
 * configuração. Assim "0" e "0." no meio da digitação de "0.5" não apagam o campo.
 */
function UsdInput({ value, onChange, step, placeholder }: {
  value: number | null;
  onChange: (value: number | null) => void;
  step: string;
  placeholder: string;
}) {
  const [text, setText] = useState(value != null ? String(value) : "");
  const parsed = Number.parseFloat(text);
  const current = Number.isFinite(parsed) && parsed > 0 ? parsed : null;
  return (
    <Input
      type="number"
      min={0}
      step={step}
      inputMode="decimal"
      value={current === value ? text : value != null ? String(value) : ""}
      placeholder={placeholder}
      onChange={(e) => {
        const raw = e.currentTarget.value;
        setText(raw);
        const next = Number.parseFloat(raw);
        onChange(Number.isFinite(next) && next > 0 ? next : null);
      }}
      className="w-32"
    />
  );
}

function CostAlert({ settings, update, disabled, label, description }: CustomProps) {
  const { t } = useTranslation();
  return (
    <InlineField label={label} description={description} disabled={disabled}>
      <UsdInput value={settings.costAlertUsd} step="0.5" placeholder={t("settings.costAlertOff")}
        onChange={(costAlertUsd) => update({ costAlertUsd })} />
    </InlineField>
  );
}

function ForecastBudget({ settings, update, disabled, label, description }: CustomProps) {
  const { t } = useTranslation();
  return (
    <InlineField label={label} description={description} disabled={disabled}>
      <UsdInput value={settings.forecastBudgetUsd} step="10" placeholder={t("settings.forecastBudgetOff")}
        onChange={(forecastBudgetUsd) => update({ forecastBudgetUsd })} />
    </InlineField>
  );
}

function WorkItemBlockedTags({ settings, update, label, description, disabled }: CustomProps) {
  return (
    <InlineField label={label} description={description} disabled={disabled}>
      <Input value={settings.workItemBlockedTags} onValueChange={(workItemBlockedTags) => update({ workItemBlockedTags })} />
    </InlineField>
  );
}

function NotifyTest({ settings, label, description }: CustomProps) {
  const { t } = useTranslation();
  return (
    <InlineField label={label} description={description}>
      <Button onClick={() => notifyTest(settings)} className="shrink-0">
        <BellIcon aria-hidden="true" />
        {t("settings.notifyTest")}
      </Button>
    </InlineField>
  );
}

/** Permissão do sistema para os avisos: o estado e, enquanto ninguém respondeu, o pedido por clique. */
function NotifyPermission({ settings, disabled, label, description }: CustomProps) {
  const { t } = useTranslation();
  const [permission, setPermission] = useState<SystemPermission>(systemPermission);
  // O plugin do Tauri lê a permissão de forma assíncrona ao carregar: confere de novo logo depois.
  useEffect(() => {
    const timer = setTimeout(() => setPermission(systemPermission()), 300);
    return () => clearTimeout(timer);
  }, []);
  const tone = permission === "granted" ? "text-completed" : permission === "denied" ? "text-failed" : "text-muted-fg";
  return (
    <>
      <InlineField label={label} description={description} disabled={disabled}>
        <div className="flex flex-wrap items-center justify-end gap-2">
          <span role="status" className={cx("text-xs", tone)}>{t(`settings.notifyPermission.${permission}`)}</span>
          {permission === "default" && (
            <Button disabled={disabled} onClick={() => void requestSystemPermission().then(setPermission)}>
              <BellIcon aria-hidden="true" />
              {t("settings.notifyPermissionAsk")}
            </Button>
          )}
        </div>
      </InlineField>
      {permission === "denied" && settings.notifyChannel !== "app" && (
        <p className="text-muted-fg mt-2 text-xs">{t("settings.notifyPermissionDenied")}</p>
      )}
    </>
  );
}

/** Conta do Claude Code com que o Delegar começa. A lista vem do daemon; uma conta que sumiu continua visível. */
function ClaudeAccount({ settings, update, disabled, label, description }: CustomProps) {
  const { t } = useTranslation();
  const accounts = useAgents().data?.find((a) => a.kind === "claude_code")?.accounts ?? [];
  const [primary, ...others] = accounts;
  const options: [string, string][] = [
    ["", primary ? t("settings.claudeAccountDaemon", { name: primary.label || primary.name }) : t("settings.claudeAccountDaemonOnly")],
    ...others.map((a): [string, string] => [a.name, a.label || a.name]),
  ];
  if (!options.some(([value]) => value === settings.claudeAccount)) {
    options.push([settings.claudeAccount, t("settings.claudeAccountMissing", { name: settings.claudeAccount })]);
  }
  return (
    <InlineField label={label} description={description} disabled={disabled || options.length < 2}>
      <Select value={settings.claudeAccount} disabled={disabled || options.length < 2}
        onValueChange={(value) => typeof value === "string" && update({ claudeAccount: value })}
        items={options.map(([value, text]) => ({ value, label: text }))}>
        <SelectTrigger className="min-w-48 justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          {options.map(([value, text]) => <SelectItem key={value || "daemon"} value={value}>{text}</SelectItem>)}
        </SelectContent>
      </Select>
    </InlineField>
  );
}

/** O rosto de cada CLI (`lib/agent-faces.ts`): escolher grava em `cliFaces`; "Usar o padrão" volta à arte padrão. */
function CliFaces({ settings, update, label, description }: CustomProps) {
  const set = (agent: AgentKind, avatar: (typeof CLI_FACE)[AgentKind] | null) => {
    const next = { ...settings.cliFaces };
    if (avatar) next[agent] = avatar;
    else delete next[agent];
    update({ cliFaces: next });
  };
  return (
    <FieldSet disabled={!settings.agentFaces}>
      <FieldLegend>{label}</FieldLegend>
      {description && <FieldDescription>{description}</FieldDescription>}
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
        {(Object.keys(AGENT_LABEL) as AgentKind[]).map((agent) => (
          <div key={agent} className="border-line flex items-center gap-2 rounded-md border px-2 py-1.5 text-sm">
            <AvatarButton value={settings.cliFaces[agent] ?? CLI_FACE[agent]} onChange={(avatar) => set(agent, avatar)}
              name={AGENT_LABEL[agent]} size="md" />
            <span className="min-w-0 truncate">{AGENT_LABEL[agent]}</span>
          </div>
        ))}
      </div>
    </FieldSet>
  );
}

function Keymap({ settings, update }: CustomProps) {
  return <KeymapSettings value={settings.keymap} onChange={(keymap) => update({ keymap })} />;
}

export const CUSTOM_SETTINGS: Record<string, (props: CustomProps) => ReactNode> = {
  preset: Preset,
  accent: Accent,
  accentPlaces: AccentPlaces,
  mainSurface: MainSurface,
  titleFont: TitleFont,
  figureFont: FigureFont,
  uiFont: UiFont,
  textFont: TextFont,
  codeFont: CodeFont,
  terminalEffects: TerminalEffects,
  defaultModels: DefaultModels,
  coordinatorPreset: CoordinatorPreset,
  notifyEvents: NotifyEvents,
  costAlert: CostAlert,
  forecastBudget: ForecastBudget,
  workItemBlockedTags: WorkItemBlockedTags,
  notifyTest: NotifyTest,
  notifyPermission: NotifyPermission,
  claudeAccount: ClaudeAccount,
  keymap: Keymap,
  cliFaces: CliFaces,
};
