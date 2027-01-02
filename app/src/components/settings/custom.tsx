import { GlassBackdrop } from "./GlassBackdrop";
import { SurfaceColor } from "./SurfaceColor";
import { Match } from "./SettingTools";
import { UpdateChannel } from "./UpdateChannel";
import { UpdateNow } from "./UpdateNow";
import { VoiceModel } from "./VoiceModel";
import { DetailOptions } from "../DetailOptions";
import { createContext, use, useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { BellIcon, CheckIcon, StoreIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { DialogClose } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { ModelPreference, SearchSelect } from "./PreferenceControls";
import { SettingLine } from "./SettingsGroup";
import { AGENT_LABEL, type AgentKind } from "@/api";
import { SkinCompanion } from "@/components/companion/SkinCompanion";
import { AvatarButton } from "@/components/AvatarPicker";
import { CLI_FACE } from "@/lib/agent-faces";
import { AGENT_BRAND } from "@/lib/brands";
import { DEFAULT_MASCOT, mascotOf } from "@/lib/companion";
import { KeymapSettings } from "@/components/KeymapSettings";
import { DndButton } from "@/components/DndButton";
import { useAgents, usePresets } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { MyThemes, StyleOffer } from "./MyThemes";
import { ChartColors, CodeColors, TerminalColors } from "./PaletteChoice";
import { APP_ICON } from "@/lib/app-icon";
import { PackageArtContext, useAllMascots, useNeedArt } from "@/lib/package-art";
import { isPackageItem } from "@/lib/package-id";
import { localized } from "@/lib/packages";
import { validateRootSearch, type StoreType } from "@/router-search";
import { notifyTest, requestSystemPermission, systemPermission, type SystemPermission } from "@/lib/notify";
import { coordinatorPreset } from "@/lib/delegate-form";
import {
  ACCENTS, ACCENT_PLACES, CODE_FONTS, COMPANIONS, DEFAULT_COORDINATOR, DEFAULT_MAIN_SURFACE_COLOR, FIGURE_FONTS, MAIN_SURFACES, MASCOTS, MAX_FONT_NAME, PRESETS, TEXT_FONTS, TITLE_FONTS, UI_FONTS,
  fontName, hexColor, isOneOf, isPresetTheme, surfaceTone, type AppIconChoice as AppIconChoiceId, type CompanionChoice, type Mascot, type MainSurface as MainSurfaceOption, type UserSettings,
} from "@/lib/user-settings";

export type CustomProps = {
  settings: UserSettings;
  update: (patch: Partial<UserSettings>) => void;
  disabled: boolean;
  label: string;
  description?: string;
  meta?: ReactNode;
};

/** Rótulo e descrição à esquerda, controle à direita; sem largura para os dois, empilha (menos controles compactos com `inline`). */
export function InlineField({ label, description, disabled, inline, meta, children }: {
  label: string;
  description?: string;
  disabled?: boolean;
  inline?: boolean;
  meta?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="@container min-w-0">
      <Field disabled={disabled} className={cx(
        "flex justify-between",
        inline ? "flex-row items-center gap-4" : "flex-col gap-2 @md:flex-row @md:items-center @md:gap-6",
      )}>
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <div className="flex min-w-0 items-center gap-1">
            <FieldLabel className="min-w-0 break-words"><Match text={label} /></FieldLabel>
            {meta}
          </div>
          {description && <FieldDescription className="text-[13px]"><Match text={description} /></FieldDescription>}
        </div>
        <div className="flex min-w-0 shrink-0 flex-wrap items-center gap-2 @md:justify-end">{children}</div>
      </Field>
    </div>
  );
}

// `null`: nome próprio, igual nos dois idiomas (o id com maiúscula).
const PRESET_LABEL: Record<(typeof PRESETS)[number], string | null> = {
  carbon: "settings.carbon",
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
  glassobsidian: "settings.glassobsidian",
  glassaurora: "settings.glassaurora",
  contrast: "settings.highContrast",
};

const PRESET_GROUPS: ReadonlyArray<{ id: string; presets: ReadonlyArray<(typeof PRESETS)[number]> }> = [
  { id: "neutrals", presets: ["carbon", "graphite", "indigo", "slate", "sand", "paper"] },
  { id: "glass", presets: ["glass", "glass3d", "glassobsidian", "glassaurora"] },
  { id: "soft", presets: ["mist", "dusk", "olive", "orchid", "clay"] },
  { id: "stylized", presets: ["anime", "pixel", "studio", "metro"] },
  { id: "editors", presets: ["gruvbox", "catppuccin", "nord", "rosepine", "everforest", "kanagawa", "tokyonight"] },
  { id: "accessibility", presets: ["contrast"] },
];

// Miniatura com as cores do tema: `data-av-preview` aplica os tokens do tema só neste elemento.
// Mostra a faixa lateral (`--av-chrome`), o centro (`--ui-background`) e um cartão (`--av-surface`).
function ThemePreview({ preset }: { preset: string }) {
  return (
    <span
      aria-hidden="true"
      data-av-preview={preset}
      className="border-line bg-bg flex h-12 items-end gap-1.5 overflow-hidden rounded-sm border p-1.5"
    >
      <span className="h-full w-2.5 shrink-0 rounded-xs bg-[var(--av-chrome,var(--ui-background))] ring-1 ring-[var(--av-border-subtle,var(--ui-border))]" />
      <span className="border-line flex h-full flex-1 flex-col justify-center gap-1 rounded-xs border bg-[var(--av-surface,var(--ui-background))] px-1.5">
        <span className="bg-fg h-1 w-3/4 rounded-pill" />
        <span className="bg-muted-fg h-1 w-1/2 rounded-pill" />
      </span>
      <span className="size-3 shrink-0 rounded-pill bg-[var(--av-preset-primary)]" />
    </span>
  );
}

function Preset({ settings, update, label }: CustomProps) {
  const { t, i18n } = useTranslation();
  const themes = use(PackageArtContext).choices.theme;
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <Field className="@container min-w-0">
        <FieldLabel><Match text={label} /></FieldLabel>
        <RadioGroup
          value={settings.preset}
          onValueChange={(v) => isPresetTheme(v) && update({ preset: v })}
          className="flex flex-col gap-3"
        >
          {PRESET_GROUPS.map((group) => (
            <div key={group.id} className="flex flex-col gap-1.5">
              <span className="text-muted-fg text-xs font-medium">{t(`settings.presetGroup.${group.id}`)}</span>
              <div className="grid grid-cols-2 gap-2 @md:grid-cols-3 @2xl:grid-cols-4">
                {group.presets.map((preset) => (
                  <PresetCard key={preset} preset={preset} name={PRESET_LABEL[preset] ? t(PRESET_LABEL[preset]) : preset[0]!.toUpperCase() + preset.slice(1)} />
                ))}
              </div>
            </div>
          ))}
          {settings.myThemes.length > 0 && (
            <div className="flex flex-col gap-1.5">
              <span className="text-muted-fg text-xs font-medium">{t("settings.presetGroup.mine")}</span>
              <div className="grid grid-cols-2 gap-2 @md:grid-cols-3 @2xl:grid-cols-4">
                {settings.myThemes.map(({ id, name }) => <PresetCard key={id} preset={id} name={name} />)}
              </div>
            </div>
          )}
          {themes.length > 0 && (
            <div className="flex flex-col gap-1.5">
              <span className="text-muted-fg text-xs font-medium">{t("settings.presetGroup.store")}</span>
              <div className="grid grid-cols-2 gap-2 @md:grid-cols-3 @2xl:grid-cols-4">
                {themes.map(({ id, name }) => <PresetCard key={id} preset={id} name={localized(name, i18n.language)} />)}
              </div>
            </div>
          )}
        </RadioGroup>
      </Field>
      {/* Fora do campo: o editor de tema abre daqui, e os controles dele herdariam o rótulo. */}
      {use(LinksToStore) && <div className="flex flex-wrap items-center gap-2">
        <StoreLink type="look" label={t("store.moreThemes")} />
        <MyThemes settings={settings} update={update} />
      </div>}
      <StyleOffer settings={settings} update={update} />
    </div>
  );
}

const PresetCard = ({ preset, name }: { preset: string; name: string }) => (
  <label className="border-line flex flex-col gap-2 rounded-md border p-2 text-sm has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary">
    <ThemePreview preset={preset} />
    <span className="flex items-center gap-2">
      <Radio value={preset}>
        <RadioIndicator />
      </Radio>
      {name}
    </span>
  </label>
);

/** Se o tema mostra o caminho da loja. A configuração inicial desliga: sair dela no meio perderia os passos seguintes. */
export const LinksToStore = createContext(true);

/** Fecha as Configurações e abre a loja no tipo pedido. */
export const StoreLink = ({ type, label }: { type: StoreType; label: string }) => (
  <DialogClose className="w-fit text-xs no-underline" render={<Link to="/store" search={(s) => ({ ...validateRootSearch(s), type })} />}>
    <StoreIcon aria-hidden className="size-3.5" /> {label}
  </DialogClose>
);

function Accent({ settings, update, label }: CustomProps) {
  const { t } = useTranslation();
  return (
    <Field className="@container min-w-0">
      <FieldLabel><Match text={label} /></FieldLabel>
      <RadioGroup
        value={settings.accent}
        onValueChange={(v) => isOneOf(ACCENTS, v) && update({ accent: v })}
        className="grid grid-cols-2 gap-2 @sm:grid-cols-3 @lg:grid-cols-5"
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
    <FieldSet className="@container min-w-0">
      <FieldLegend><Match text={label} /></FieldLegend>
      {description && <FieldDescription className="text-[13px]"><Match text={description} /></FieldDescription>}
      <div className="grid grid-cols-1 gap-2 @sm:grid-cols-2 @xl:grid-cols-4">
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
  const pickerColor = hexColor(settings.mainSurfaceColor) || DEFAULT_MAIN_SURFACE_COLOR;
  return (
    <div className="@container flex min-w-0 flex-col">
      <Field>
        <FieldLabel><Match text={label} /></FieldLabel>
        {description && <FieldDescription className="text-[13px]"><Match text={description} /></FieldDescription>}
        <RadioGroup
          value={settings.mainSurface}
          onValueChange={(v) => isOneOf(MAIN_SURFACES, v) && update({ mainSurface: v })}
          className="grid grid-cols-2 gap-2 @sm:grid-cols-3 @lg:grid-cols-5"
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
        <SurfaceColor value={pickerColor} onChange={(mainSurfaceColor) => update({ mainSurface: "custom", mainSurfaceColor })} />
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
  titleFont: { role: "title", fonts: TITLE_FONTS },
  figureFont: { role: "figure", fonts: FIGURE_FONTS },
  uiFont: { role: "ui", fonts: UI_FONTS },
  textFont: { role: "text", fonts: TEXT_FONTS },
  codeFont: { role: "code", fonts: CODE_FONTS },
} as const;

type FontSetting = keyof typeof FONT_SETTINGS;

/** O nome de uma fonte, do jeito que a lista a mostra. */
export const fontLabel = (font: AnyFont, t: (key: string) => string) => FONT_LABEL[font] ?? t(`settings.font.${font}`);

function FontChoice({ settings, update, label, description, meta, setting }: CustomProps & { setting: FontSetting }) {
  const { role, fonts } = FONT_SETTINGS[setting];
  const { t } = useTranslation();
  const chosen = settings[setting];
  const name = `${setting}Name` as const;
  const items = fonts.map((font) => ({
    value: font,
    label: fontLabel(font, t),
  }));

  function sample(font: AnyFont) {
    let fontFamily = `var(--av-family-${font})`;
    if (font === "theme") fontFamily = `var(--av-theme-${role === "title" ? "display" : "figure"}, var(--ui-font-sans))`;
    if (font === "ui") fontFamily = "var(--ui-font-sans)";
    if (font === "system" && role === "code") fontFamily = "ui-monospace, monospace";
    if (font === "custom") fontFamily = `var(--av-installed-${role}, var(--av-family-geist))`;
    return <span aria-hidden className="text-muted-fg text-base" style={{ fontFamily }}>Aa 123</span>;
  }

  return (
    <div>
      <InlineField label={label} description={description} meta={meta}>
        <SearchSelect value={chosen} items={items} sample={sample}
          onChange={(next) => isOneOf(fonts, next) && update({ [setting]: next })} />
      </InlineField>
      {chosen === "custom" && <InstalledFont key={settings[name]} settings={settings} update={update} field={name} label={label} />}
    </div>
  );
}

/** O nome da fonte instalada no sistema; vale ao sair do campo, e o que a regra de `fontName` recusa fica de fora. */
function InstalledFont({ settings, update, field, label }: Pick<CustomProps, "settings" | "update" | "label"> & {
  field: `${FontSetting}Name`;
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

/** O modelo padrão de um agent; vazio, vale o da CLI. */
export function DefaultModel({ agent, settings, update, label }: Pick<CustomProps, "settings" | "update"> & { agent: AgentKind; label?: string }) {
  return (
    <ModelPreference agent={agent} label={label} value={settings.defaultModels[agent] ?? ""}
      onChange={(input) => {
        const models = { ...settings.defaultModels };
        if (input.trim()) models[agent] = input.trim();
        else delete models[agent];
        update({ defaultModels: models });
      }} />
  );
}

function DefaultModels({ settings, update, label, description }: CustomProps) {
  return (
    <FieldSet className="@container flex min-w-0 flex-col gap-2">
      <FieldLegend><Match text={label} /></FieldLegend>
      <div className="grid grid-cols-1 gap-3 @md:grid-cols-2">
        {(Object.keys(AGENT_LABEL) as AgentKind[]).map((agent) => (
          <DefaultModel key={agent} agent={agent} settings={settings} update={update} />
        ))}
      </div>
      {description && <FieldDescription><Match text={description} /></FieldDescription>}
    </FieldSet>
  );
}

/** Preset de "Executar feature": a lista vem do daemon; guarda o id, e um id que sumiu continua visível. */
function CoordinatorPreset({ settings, update, disabled, label, description, meta }: CustomProps) {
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
    <InlineField label={label} description={description} disabled={disabled} meta={meta}>
      <SearchSelect value={settings.coordinatorPreset} disabled={disabled}
        items={options.map(([value, text]) => ({ value: value!, label: text! }))}
        onChange={(value) => update({ coordinatorPreset: value })} />
    </InlineField>
  );
}

const NOTIFY_EVENTS = ["notifyCompleted", "notifyFailed", "notifyCancelled", "notifyReview", "notifyApproval"] as const;

function NotifyEvents({ settings, update, disabled, label }: CustomProps) {
  const { t } = useTranslation();
  return (
    <FieldSet disabled={disabled} className="@container flex min-w-0 flex-col gap-2">
      <FieldLegend><Match text={label} /></FieldLegend>
      <div className="grid grid-cols-1 gap-2 @sm:grid-cols-2">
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

function CostAlert({ settings, update, disabled, label, description, meta }: CustomProps) {
  const { t } = useTranslation();
  return (
    <InlineField label={label} description={description} disabled={disabled} meta={meta}>
      <UsdInput value={settings.costAlertUsd} step="0.5" placeholder={t("settings.costAlertOff")}
        onChange={(costAlertUsd) => update({ costAlertUsd })} />
    </InlineField>
  );
}

function WorkItemBlockedTags({ settings, update, label, description, disabled, meta }: CustomProps) {
  return (
    <InlineField label={label} description={description} disabled={disabled} meta={meta}>
      <Input value={settings.workItemBlockedTags} onValueChange={(workItemBlockedTags) => update({ workItemBlockedTags })} />
    </InlineField>
  );
}

function FileAssociations({ settings, update, label, description, disabled, meta }: CustomProps) {
  return (
    <InlineField label={label} description={description} disabled={disabled} meta={meta}>
      <Input value={settings.fileAssociations} placeholder="*.inc: php, Procfile: yaml" onValueChange={(fileAssociations) => update({ fileAssociations })} />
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

function Dnd({ label, description }: CustomProps) {
  return <InlineField label={label} description={description}><DndButton /></InlineField>;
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
            <Button onClick={() => void requestSystemPermission().then(setPermission)} disabled={disabled}>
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
/** A conta do Claude Code das tarefas novas, na linha da página do agent. */
export function ClaudeAccount({ settings, update, label, description }: Pick<CustomProps, "settings" | "update" | "label" | "description">) {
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
    <SettingLine id="claudeAccount" label={label} hint={description} help={t("settings.claudeAccountHelp")}>
      <SearchSelect value={settings.claudeAccount} label={label} disabled={options.length < 2}
        items={options.map(([value, text]) => ({ value: value!, label: text! }))}
        onChange={(value) => update({ claudeAccount: value })} />
    </SettingLine>
  );
}

/** O rosto de uma CLI (`lib/agent-faces.ts`): escolher grava em `cliFaces`; "Usar o padrão" volta à arte padrão. */
export function CliFace({ agent, settings, update }: Pick<CustomProps, "settings" | "update"> & { agent: AgentKind }) {
  const set = (avatar: (typeof CLI_FACE)[AgentKind] | null) => {
    const next = { ...settings.cliFaces };
    if (avatar) next[agent] = avatar;
    else delete next[agent];
    update({ cliFaces: next });
  };
  return <AvatarButton value={settings.cliFaces[agent] ?? CLI_FACE[agent]} onChange={set} name={AGENT_LABEL[agent]} size="md" />;
}

function CliFaces({ settings, update, label, description }: CustomProps) {
  return (
    <FieldSet disabled={!settings.agentFaces} className="@container min-w-0">
      <FieldLegend><Match text={label} /></FieldLegend>
      {description && <FieldDescription className="text-[13px]"><Match text={description} /></FieldDescription>}
      <div className="grid grid-cols-1 gap-2 @sm:grid-cols-2 @lg:grid-cols-3">
        {(Object.keys(AGENT_LABEL) as AgentKind[]).map((agent) => (
          <div key={agent} className="border-line flex items-center gap-2 rounded-md border px-2 py-1.5 text-sm">
            <CliFace agent={agent} settings={settings} update={update} />
            <span className="min-w-0 truncate">{AGENT_LABEL[agent]}</span>
          </div>
        ))}
      </div>
    </FieldSet>
  );
}

function AppIconChoice({ id, name }: { id: AppIconChoiceId; name: string }) {
  useNeedArt(id);
  const url = use(PackageArtContext).icons.get(id) ?? (id === "default" ? APP_ICON : undefined);
  return (
    <label className="border-line flex items-center gap-3 rounded-md border p-2 text-sm has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary">
      <img src={url} alt="" className="size-12 shrink-0 object-contain" />
      <span className="flex min-w-0 items-center gap-1.5">
        <Radio value={id}>
          <RadioIndicator />
        </Radio>
        <span className="truncate">{name}</span>
      </span>
    </label>
  );
}

function AppIconPicker({ settings, update, label, description }: CustomProps) {
  const { t, i18n } = useTranslation();
  const { icon: icons, theme: themes } = use(PackageArtContext).choices;
  // O tema que combina com o ícone é só oferecido: quem escolheu as cores pode querer ficar com elas.
  const match = icons.find((icon) => icon.id === settings.appIcon)?.theme;
  const theme = match && match !== settings.preset ? themes.find(({ id }) => id === match) : undefined;
  return (
    <Field className="@container min-w-0">
      <FieldLabel><Match text={label} /></FieldLabel>
      {description && <FieldDescription className="text-[13px]"><Match text={description} /></FieldDescription>}
      <RadioGroup value={settings.appIcon} onValueChange={(v) => (v === "default" || isPackageItem(v)) && update({ appIcon: v })} className="grid grid-cols-1 gap-2 @sm:grid-cols-2 @3xl:grid-cols-4">
        <AppIconChoice id="default" name={t("settings.appIcon.default")} />
        {icons.map(({ id, name }) => <AppIconChoice key={id} id={id} name={localized(name, i18n.language)} />)}
      </RadioGroup>
      <div className="flex flex-wrap gap-2">
        {theme && <Button onClick={() => update({ preset: match! })}>{t("settings.appIcon.useTheme", { name: localized(theme.name, i18n.language) })}</Button>}
        <StoreLink type="look" label={t("store.moreIcons")} />
      </div>
    </Field>
  );
}

function CompanionPicker({ settings, update, label, description }: CustomProps) {
  const { t, i18n } = useTranslation();
  const mascots = use(PackageArtContext).choices.mascot;
  const all = useAllMascots();
  const choices: [CompanionChoice, string][] = [
    ...COMPANIONS.map((choice): [CompanionChoice, string] => [choice, t(`settings.companion.${choice}`)]),
    ...mascots.map(({ id, name }): [CompanionChoice, string] => [id, localized(name, i18n.language)]),
  ];
  return (
    <Field className="@container min-w-0">
      <FieldLabel><Match text={label} /></FieldLabel>
      {description && <FieldDescription className="text-[13px]"><Match text={description} /></FieldDescription>}
      <RadioGroup
        value={settings.companion}
        onValueChange={(v) => (isOneOf(COMPANIONS, v) || isPackageItem(v)) && update({ companion: v })}
        className="grid grid-cols-2 gap-2 @sm:grid-cols-3"
      >
        {choices.map(([choice, name]) => (
          <label
            key={choice}
            className="border-line flex flex-col gap-1.5 rounded-md border p-2 text-sm has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary"
          >
            <span aria-hidden className="flex h-15 items-end justify-center">
              {choice === "cli" ? (Object.keys(AGENT_LABEL) as AgentKind[]).map((agent) => <SkinCompanion key={agent} skin={settings.liveSkin} mascot={mascotOf("cli", agent, settings.cliMascots)} mood="resting" small />)
                : choice === "shuffle" ? (settings.companionPool.length > 0 ? settings.companionPool : all).slice(0, 4).map((mascot) => <SkinCompanion key={mascot} skin={settings.liveSkin} mascot={mascot} mood="resting" small />)
                : choice !== "off" && <SkinCompanion skin={settings.liveSkin} mascot={choice} mood="resting" />}
            </span>
            <span className="flex min-w-0 items-center gap-1.5">
              <Radio value={choice}>
                <RadioIndicator />
              </Radio>
              <span className="truncate">{name}</span>
            </span>
          </label>
        ))}
      </RadioGroup>
      <StoreLink type="look" label={t("store.moreMascots")} />
    </Field>
  );
}

function CompanionPool({ settings, update, disabled, label, description }: CustomProps) {
  const { t, i18n } = useTranslation();
  const mascots = use(PackageArtContext).choices.mascot;
  const all: [Mascot, string][] = [
    ...MASCOTS.map((id): [Mascot, string] => [id, t(`settings.companion.${id}`)]),
    ...mascots.map(({ id, name }): [Mascot, string] => [id, localized(name, i18n.language)]),
  ];
  const chosen = all.map(([id]) => id).filter((id) => settings.companionPool.length === 0 || settings.companionPool.includes(id));
  const toggle = (id: Mascot, on: boolean) => {
    const next = all.map(([other]) => other).filter((other) => (other === id ? on : chosen.includes(other)));
    // Todos marcados é a lista vazia: o próximo que a pessoa instalar entra sozinho.
    if (next.length > 0) update({ companionPool: next.length === all.length ? [] : next });
  };
  return (
    <FieldSet disabled={disabled} className="@container min-w-0">
      <FieldLegend><Match text={label} /></FieldLegend>
      {description && <FieldDescription className="text-[13px]"><Match text={description} /></FieldDescription>}
      <div className="grid grid-cols-2 gap-2 @lg:grid-cols-4">
        {all.map(([id, name]) => (
          <label key={id} className="border-line flex min-w-0 items-center gap-2 rounded-md border px-2 py-1.5 text-sm has-[[data-checked]]:border-primary">
            {/* O último marcado fica: um sorteio sem ninguém não teria quem mostrar. */}
            <Checkbox checked={chosen.includes(id)} disabled={disabled || (chosen.length === 1 && chosen[0] === id)} onCheckedChange={(on) => toggle(id, on === true)}>
              <CheckboxIndicator>
                <CheckIcon aria-hidden />
              </CheckboxIndicator>
            </Checkbox>
            <span className="truncate">{name}</span>
          </label>
        ))}
      </div>
    </FieldSet>
  );
}

function CliMascotsPicker({ settings, update, label, description }: CustomProps) {
  const { t, i18n } = useTranslation();
  const mascots = use(PackageArtContext).choices.mascot;
  const items: { value: Mascot; label: string }[] = [
    ...MASCOTS.map((value) => ({ value, label: t(`settings.companion.${value}`) })),
    ...mascots.map(({ id, name }) => ({ value: id, label: localized(name, i18n.language) })),
  ];
  return (
    <FieldSet disabled={settings.companion !== "off" && settings.companion !== "cli"} className="@container min-w-0">
      <FieldLegend><Match text={label} /></FieldLegend>
      {description && <FieldDescription className="text-[13px]"><Match text={description} /></FieldDescription>}
      <div className="grid grid-cols-1 gap-2 @lg:grid-cols-2">
        {(Object.keys(AGENT_LABEL) as AgentKind[]).map((agent) => {
          const mascot = mascotOf("cli", agent, settings.cliMascots);
          return (
            <div key={agent} data-brand={AGENT_BRAND[agent]} className="border-line flex items-center gap-3 rounded-md border px-2 py-1.5 text-sm">
              <span aria-hidden className="flex h-15 w-20 shrink-0 items-end justify-center"><SkinCompanion skin={settings.liveSkin} mascot={mascot} mood="resting" /></span>
              <span className="flex min-w-0 flex-1 flex-col gap-1">
                <span className="truncate">{AGENT_LABEL[agent]}</span>
                <SearchSelect value={mascot} label={AGENT_LABEL[agent]} items={items} disabled={settings.companion !== "off" && settings.companion !== "cli"}
                  onChange={(next) => {
                    const { [agent]: _old, ...others } = settings.cliMascots;
                    update({ cliMascots: next === DEFAULT_MASCOT ? others : { ...others, [agent]: next } });
                  }} />
              </span>
            </div>
          );
        })}
      </div>
    </FieldSet>
  );
}

function Keymap({ settings, update }: CustomProps) {
  return <KeymapSettings value={settings.keymap} onChange={(keymap) => update({ keymap })} />;
}

export const CUSTOM_SETTINGS: Record<string, (props: CustomProps) => ReactNode> = {
  detailLayout: DetailOptions,
  preset: Preset,
  codeColors: CodeColors,
  terminalColors: TerminalColors,
  chartColors: ChartColors,
  glassBackdrop: GlassBackdrop,
  accent: Accent,
  accentPlaces: AccentPlaces,
  mainSurface: MainSurface,
  titleFont: TitleFont,
  figureFont: FigureFont,
  uiFont: UiFont,
  textFont: TextFont,
  codeFont: CodeFont,
  defaultModels: DefaultModels,
  coordinatorPreset: CoordinatorPreset,
  notifyEvents: NotifyEvents,
  costAlert: CostAlert,
  workItemBlockedTags: WorkItemBlockedTags,
  notifyTest: NotifyTest,
  fileAssociations: FileAssociations,
  dnd: Dnd,
  updateNow: UpdateNow,
  updateChannel: UpdateChannel,
  notifyPermission: NotifyPermission,
  claudeAccount: ClaudeAccount,
  keymap: Keymap,
  cliFaces: CliFaces,
  companion: CompanionPicker,
  companionPool: CompanionPool,
  cliMascots: CliMascotsPicker,
  voiceModel: VoiceModel,
  appIcon: AppIconPicker,
};
