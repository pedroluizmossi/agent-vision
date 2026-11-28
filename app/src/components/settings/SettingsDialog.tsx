import { Fragment, useEffect, useRef, useState, type ComponentType } from "react";
import { useTranslation } from "react-i18next";
import {
  BellIcon,
  BookOpenIcon,
  CableIcon,
  KeyboardIcon,
  KeyRoundIcon,
  ListTodoIcon,
  PaletteIcon,
  PanelLeftIcon,
  PlugIcon,
  PuzzleIcon,
  RotateCcwIcon,
  SearchIcon,
  ServerIcon,
  SettingsIcon,
  SlidersHorizontalIcon,
  TriangleAlertIcon,
  UsersIcon,
  WrenchIcon,
  XIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Tabs, TabsList, TabsPanel, TabsTab, TabsTabIcon } from "@ui-sdk/react/tabs";
import { CUSTOM_SETTINGS, InlineField } from "@/components/settings/custom";
import { SETTINGS_PANELS } from "@/components/settings/panels";
import { useCommand } from "@/lib/commands";
import { cx } from "@/lib/cx";
import {
  SECTION_GROUPS,
  SETTINGS,
  SETTINGS_SECTIONS,
  choiceControl,
  findSetting,
  isModified,
  resetPatch,
  searchSettings,
  type SettingDef,
  type SettingsSection,
} from "@/lib/settings-registry";
import { isOneOf, type UserSettings } from "@/lib/user-settings";

const SECTION_ICON: Record<SettingsSection, ComponentType<{ className?: string; "aria-hidden"?: boolean }>> = {
  general: SlidersHorizontalIcon,
  appearance: PaletteIcon,
  sidebar: PanelLeftIcon,
  shortcuts: KeyboardIcon,
  notifications: BellIcon,
  tasks: ListTodoIcon,
  accounts: UsersIcon,
  connections: CableIcon,
  skills: BookOpenIcon,
  integrations: PlugIcon,
  tokens: KeyRoundIcon,
  plugins: PuzzleIcon,
  maintenance: WrenchIcon,
  system: ServerIcon,
};

const BLOCK_HINT: Partial<Record<string, string>> = { delegate: "settings.taskDefaults" };

type Update = (patch: Partial<UserSettings>) => void;

/**
 * Preferências do app valem e são gravadas na hora (`onChange` no `AppShell`). O que mora no daemon
 * (integrações, webhook, contas...) fica nos painéis, cada um com o próprio Salvar.
 */
export function SettingsDialog({ settings, onChange }: { settings: UserSettings; onChange: Update }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState<SettingsSection>("general");
  const [query, setQuery] = useState("");
  const [focus, setFocus] = useState<string | null>(null);
  const content = useRef<HTMLDivElement>(null);

  useCommand("settings", (payload) => {
    const request = payload as { tab?: unknown; field?: unknown } | undefined;
    const def = typeof request?.field === "string" ? findSetting(request.field) : undefined;
    setQuery("");
    if (def) {
      setTab(def.section);
      setFocus(def.id);
    } else if (isOneOf(SETTINGS_SECTIONS, request?.tab)) {
      setTab(request.tab);
    }
    setOpen(true);
  });

  useEffect(() => {
    if (!open || !focus) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(() => {
      const row = content.current?.querySelector<HTMLElement>(`[data-setting="${focus}"]`);
      if (!row) return;
      row.scrollIntoView?.({ block: "center" });
      row.setAttribute("data-highlight", "");
      timer = setTimeout(() => {
        row.removeAttribute("data-highlight");
        setFocus(null);
      }, 1600);
    });
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  }, [open, focus, tab]);

  const openSection = (section: SettingsSection) => {
    setTab(section);
    setQuery("");
  };
  const searching = query.trim().length > 0;

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) setQuery("");
      setOpen(next);
    }}>
      <DialogTrigger aria-label={t("settings.title")} title={t("settings.title")}>
        <SettingsIcon aria-hidden="true" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="modal-lg h-[min(48rem,calc(100dvh-2rem))] gap-0 overflow-hidden p-0">
        <Tabs
          value={tab}
          onValueChange={(v) => isOneOf(SETTINGS_SECTIONS, v) && openSection(v)}
          orientation="vertical"
          className="flex min-h-0 flex-1"
        >
          <div className="border-line flex w-56 shrink-0 flex-col gap-3 overflow-y-auto border-e p-3">
            <div className="flex flex-col gap-0.5 px-1">
              <DialogTitle className="text-base font-semibold">{t("settings.title")}</DialogTitle>
              <DialogDescription className="text-muted-fg text-xs">{t("settings.description")}</DialogDescription>
            </div>
            <div className="relative">
              <SearchIcon aria-hidden className="text-muted-fg pointer-events-none absolute start-2.5 top-1/2 size-3.5 -translate-y-1/2" />
              <Input
                type="search"
                aria-label={t("settings.search")}
                placeholder={t("settings.searchPlaceholder")}
                value={query}
                onChange={(e) => setQuery(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape" && query) {
                    e.preventDefault();
                    e.stopPropagation();
                    setQuery("");
                  }
                }}
                className="w-full ps-8"
              />
            </div>
            <TabsList aria-label={t("settings.sections")} className="gap-0.5 border-0">
              {SECTION_GROUPS.map((group) => (
                <Fragment key={group.id}>
                  <span aria-hidden="true" className="text-muted-fg px-2 pt-3 pb-1 text-[0.6875rem] font-medium tracking-wide uppercase first:pt-0">
                    {t(`settings.group.${group.id}`)}
                  </span>
                  {group.sections.map((section) => {
                    const Icon = SECTION_ICON[section];
                    return (
                      <TabsTab
                        key={section}
                        value={section}
                        onClick={() => setQuery("")}
                        className={cx(
                          "me-0 h-8 shrink-0 justify-start gap-2 rounded-md border-0 px-2 text-left",
                          "data-selected:bg-muted data-selected:text-fg hover:bg-muted/60",
                          searching && "data-selected:bg-transparent data-selected:text-muted-fg",
                        )}
                      >
                        <TabsTabIcon><Icon aria-hidden className="size-4" /></TabsTabIcon>
                        {t(`settings.tab.${section}`)}
                      </TabsTab>
                    );
                  })}
                </Fragment>
              ))}
            </TabsList>
          </div>

          <div ref={content} className="flex min-w-0 flex-1 flex-col">
            <header className="border-line flex h-14 shrink-0 items-center justify-between gap-4 border-b ps-6 pe-3">
              <h2 className="truncate text-lg font-semibold">
                {searching ? t("settings.searchResults") : t(`settings.tab.${tab}`)}
              </h2>
              <div className="flex shrink-0 items-center gap-1">
                {!searching && <SectionReset section={tab} settings={settings} update={onChange} />}
                <DialogClose
                  aria-label={t("settings.close")}
                  title={t("settings.close")}
                  className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none"
                >
                  <XIcon aria-hidden />
                </DialogClose>
              </div>
            </header>
            {searching ? (
              <SearchResults query={query} settings={settings} update={onChange} onOpen={openSection} />
            ) : (
              SETTINGS_SECTIONS.map((section) => (
                <TabsPanel key={section} value={section} className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain p-6">
                  <SectionView section={section} settings={settings} update={onChange} />
                </TabsPanel>
              ))
            )}
          </div>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
}

type Chunk = { kind: "block"; block?: string; defs: SettingDef[] } | { kind: "panel"; def: SettingDef };

function chunks(defs: readonly SettingDef[]): Chunk[] {
  const out: Chunk[] = [];
  for (const def of defs) {
    const last = out.at(-1);
    if (def.kind === "panel") out.push({ kind: "panel", def });
    else if (last?.kind === "block" && last.block === def.block) last.defs.push(def);
    else out.push({ kind: "block", block: def.block, defs: [def] });
  }
  return out;
}

function SectionReset({ section, settings, update }: { section: SettingsSection; settings: UserSettings; update: Update }) {
  const { t } = useTranslation();
  const defs = SETTINGS.filter((def) => def.section === section);
  if (!defs.some((def) => def.kind !== "panel" && !def.keepOnReset)) return null;
  const modified = defs.filter((def) => isModified(def, settings));
  return (
    <Button
      disabled={modified.length === 0}
      onClick={() => update(resetPatch(modified))}
      className="text-muted-fg h-auto gap-1.5 border-transparent bg-transparent px-2 py-1 text-xs shadow-none"
    >
      <RotateCcwIcon aria-hidden className="size-3.5" />
      <span>{t("settings.resetSection")}</span>
    </Button>
  );
}

function SectionView({ section, settings, update }: { section: SettingsSection; settings: UserSettings; update: Update }) {
  const defs = SETTINGS.filter((def) => def.section === section);
  return (
    <div className="flex flex-col gap-6">
      {chunks(defs).map((chunk) =>
        chunk.kind === "panel" ? (
          <div key={chunk.def.id} data-setting={chunk.def.id} className="flex flex-col gap-3">
            {SETTINGS_PANELS[chunk.def.id]?.()}
          </div>
        ) : (
          <Block key={chunk.defs[0]!.id} block={chunk.block} defs={chunk.defs} settings={settings} update={update} />
        ),
      )}
    </div>
  );
}

function Block({ block, defs, settings, update, title }: {
  block?: string;
  defs: SettingDef[];
  settings: UserSettings;
  update: Update;
  title?: string;
}) {
  const { t } = useTranslation();
  const heading = title ?? (block ? t(`settings.block.${block}`) : undefined);
  const hint = block ? BLOCK_HINT[block] : undefined;
  const id = `settings-block-${block ?? defs[0]!.id}`;
  return (
    <section aria-labelledby={heading ? id : undefined} className="flex flex-col gap-2">
      {heading && (
        <div className="flex flex-col gap-0.5">
          <h3 id={id} className="text-sm font-medium">{heading}</h3>
          {hint && !title && <p className="text-muted-fg text-xs">{t(hint)}</p>}
        </div>
      )}
      <div className="border-line divide-line flex flex-col divide-y rounded-lg border">
        {defs.map((def) => <SettingRow key={def.id} def={def} settings={settings} update={update} />)}
      </div>
    </section>
  );
}

function SettingRow({ def, settings, update }: { def: SettingDef; settings: UserSettings; update: Update }) {
  const { t } = useTranslation();
  const label = t(def.label);
  const description = def.description ? t(def.description) : undefined;
  const disabled = def.disabledWhen?.(settings) ?? false;
  const stacked = def.kind === "custom" && def.layout === "stacked";
  return (
    <div
      data-setting={def.id}
      className={cx(
        "flex gap-2 px-4 py-3 transition-colors duration-500 data-highlight:bg-primary/10",
        stacked ? "items-start" : "items-center",
      )}
    >
      <div className="min-w-0 flex-1">
        <SettingControl def={def} settings={settings} update={update} label={label} description={description} disabled={disabled} />
      </div>
      <div className="flex w-7 shrink-0 justify-center">
        {isModified(def, settings) && (
          <Button
            aria-label={t("settings.reset", { label })}
            title={t("settings.reset", { label })}
            onClick={() => update(resetPatch([def]))}
            className="text-muted-fg h-auto border-transparent bg-transparent p-1 shadow-none"
          >
            <RotateCcwIcon aria-hidden className="size-3.5" />
          </Button>
        )}
      </div>
    </div>
  );
}

function SettingControl({ def, settings, update, label, description, disabled }: {
  def: SettingDef;
  settings: UserSettings;
  update: Update;
  label: string;
  description?: string;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  if (def.kind === "switch") {
    return (
      <InlineField label={label} description={description} disabled={disabled}>
        <Switch checked={settings[def.key]} disabled={disabled} onCheckedChange={(checked) => update({ [def.key]: checked })}>
          <SwitchThumb />
        </Switch>
      </InlineField>
    );
  }
  if (def.kind === "choice") {
    const options = def.options(t);
    const apply = (value: unknown) => {
      const patch = typeof value === "string" ? def.set(value) : null;
      if (patch) update(patch);
    };
    const warning = def.warning?.(settings);
    return (
      <>
      <InlineField label={label} description={description} disabled={disabled}>
        {choiceControl(def, options.length) === "segmented" ? (
          <SegmentedControl value={def.get(settings)} onValueChange={apply}>
            <SegmentedControlIndicator />
            {options.map(([value, text]) => (
              <SegmentedControlItem key={value} value={value}>{text}</SegmentedControlItem>
            ))}
          </SegmentedControl>
        ) : (
          <Select value={def.get(settings)} onValueChange={apply} items={options.map(([value, text]) => ({ value, label: text }))}>
            <SelectTrigger className="w-44 justify-between">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {options.map(([value, text]) => <SelectItem key={value} value={value}>{text}</SelectItem>)}
            </SelectContent>
          </Select>
        )}
      </InlineField>
      {warning && (
        <p role="note" className="text-cancelled flex items-center gap-1.5 text-xs">
          <TriangleAlertIcon aria-hidden className="size-3.5 shrink-0" />
          {t(warning)}
        </p>
      )}
      </>
    );
  }
  if (def.kind === "custom") {
    const Custom = CUSTOM_SETTINGS[def.id];
    return Custom ? <Custom settings={settings} update={update} disabled={disabled} label={label} description={description} /> : null;
  }
  return null;
}

function SearchResults({ query, settings, update, onOpen }: {
  query: string;
  settings: UserSettings;
  update: Update;
  onOpen: (section: SettingsSection) => void;
}) {
  const { t } = useTranslation();
  const found = searchSettings(query, t);
  if (found.length === 0) {
    return (
      <p role="status" className="text-muted-fg p-6 text-sm">
        {t("settings.searchEmpty", { query: query.trim() })}
      </p>
    );
  }
  return (
    <div role="region" aria-label={t("settings.searchResults")} className="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto overscroll-y-contain p-6">
      {SETTINGS_SECTIONS.map((section) => {
        const defs = found.filter((def) => def.section === section);
        if (defs.length === 0) return null;
        const rows = defs.filter((def) => def.kind !== "panel");
        const panels = defs.filter((def) => def.kind === "panel");
        return (
          <div key={section} className="flex flex-col gap-2">
            {rows.length > 0 && (
              <Block block={`search-${section}`} title={t(`settings.tab.${section}`)} defs={rows} settings={settings} update={update} />
            )}
            {panels.map((def) => (
              <div key={def.id} className="border-line flex items-center justify-between gap-4 rounded-lg border px-4 py-3">
                <div className="flex min-w-0 flex-col gap-0.5">
                  <span className="text-sm font-medium">{t(def.label)}</span>
                  <span className="text-muted-fg line-clamp-2 text-xs">
                    {t("settings.inSection", { section: t(`settings.tab.${section}`) })}
                    {def.description && ` · ${t(def.description)}`}
                  </span>
                </div>
                <Button onClick={() => onOpen(section)} className="shrink-0">
                  {t("settings.openSection", { section: t(`settings.tab.${section}`) })}
                </Button>
              </div>
            ))}
          </div>
        );
      })}
    </div>
  );
}
