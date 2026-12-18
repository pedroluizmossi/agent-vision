import { AgentFace } from "@/components/TaskFace";
import { AGENT_LABEL } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { changedKeys, changeLabels, previousValues } from "@/lib/settings-profiles";
import { SettingsProfiles } from "./SettingsProfiles";
import { FavoriteButton, Match, SettingTools } from "./SettingTools";
import { Fragment, useEffect, useRef, useState, type ComponentType } from "react";
import { useNativeIntegrations } from "@/lib/plugins";
import { useTranslation } from "react-i18next";
import {
  PanelRightIcon, BotIcon, ShieldCheckIcon, MessagesSquareIcon, CodeXmlIcon, SquareTerminalIcon, BoxesIcon, CalendarDaysIcon, ActivityIcon, NotebookTextIcon, NetworkIcon, FileSearchIcon, ChartColumnIcon, WebhookIcon, WalletIcon,
  BellIcon, ChevronRightIcon, HistoryIcon, LayersIcon, ListFilterIcon, StarIcon, Undo2Icon,
  BookCheckIcon,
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
import { Tabs, TabsList, TabsPanel, TabsTab, TabsTabIcon } from "@ui-sdk/react/tabs";
import { SettingRow } from "@/components/settings/SettingRow";
import { SETTINGS_PANELS } from "@/components/settings/panels";
import { useDialogAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import {
  SECTION_GROUPS,
  SETTINGS,
  SETTINGS_SECTIONS,
  findSetting,
  isModified,
  resetPatch,
  searchSettings,
  type SettingDef,
  type SettingsSection,
} from "@/lib/settings-registry";
import { isOneOf, type UserSettings } from "@/lib/user-settings";
import { fieldLabel, searchSystemFields, systemTarget, type SystemField } from "@/lib/system-fields";

const SECTION_ICON: Record<SettingsSection, ComponentType<{ className?: string; "aria-hidden"?: boolean }>> = {
  details: PanelRightIcon,
  models: BotIcon,
  autonomy: ShieldCheckIcon,
  conversation: MessagesSquareIcon,
  editor: CodeXmlIcon,
  terminal: SquareTerminalIcon,
  services: BoxesIcon,
  planning: CalendarDaysIcon,
  monitoring: ActivityIcon,
  journal: NotebookTextIcon,
  comms: NetworkIcon,
  codeIndex: FileSearchIcon,
  benchmarks: ChartColumnIcon,
  webhook: WebhookIcon,
  cost: WalletIcon,
  general: SlidersHorizontalIcon,
  appearance: PaletteIcon,
  sidebar: PanelLeftIcon,
  shortcuts: KeyboardIcon,
  notifications: BellIcon,
  tasks: ListTodoIcon,
  accounts: UsersIcon,
  bots: BookCheckIcon,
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
  const native = useNativeIntegrations(open);
  const [view, setView] = useState<string>("general");
  const [expanded, setExpanded] = useState<string>();
  const [query, setQuery] = useState("");
  const [target, setTarget] = useState<string>();
  const [focus, setFocus] = useState<string | null>(null);
  const content = useRef<HTMLDivElement>(null);
  const [saved, setSaved] = usePersistentState<string[]>("av.settings.favorites", []);
  const favorites = Array.isArray(saved) ? saved.filter((id) => findSetting(id)) : [];
  const toggle = (id: string) => setSaved(favorites.includes(id) ? favorites.filter((key) => key !== id) : [...favorites, id]);
  const [history, setHistory] = useState<{ labels: string[]; before: Partial<UserSettings> }[]>([]);
  const update: Update = (patch) => {
    const keys = changedKeys(settings, patch);
    if (!keys.length) return;
    const entry = { labels: changeLabels(keys), before: previousValues(settings, keys) };
    setHistory((items) => [entry, ...items].slice(0, 50));
    onChange(patch);
  };
  const undo = () => {
    if (!history[0]) return;
    onChange(history[0].before);
    setHistory((items) => items.slice(1));
  };
  const [section, block] = view.split("/");
  const tab = isOneOf(SETTINGS_SECTIONS, section) ? section : undefined;
  const group = SECTION_GROUPS.find((g) => tab && g.sections.some((key) => key === tab));
  const searching = !!query.trim();
  const title = searching ? t("settings.searchResults") : block ? t(`settings.block.${block}`) : t(`settings.tab.${section}`);
  const results = searching ? searchSettings(query, t)
    : view === "favorites" ? SETTINGS.filter((def) => favorites.includes(def.id))
    : view === "modified" ? SETTINGS.filter((def) => isModified(def, settings))
    : [];

  const found = results.filter((def) => native || def.section !== "codeIndex");
  // As linhas da aba Sistema (só leitura) entram na busca pelo registro delas, com a variável `AV_*`.
  const systemFound = searching ? searchSystemFields(query, t) : [];

  function navigate(value: string, field?: string) {
    setQuery("");
    setTarget(field);
    setFocus(field ?? null);
    setExpanded(value.split("/")[0]);
    setView(value);
  }

  useDialogAction("app.settings", (payload) => {
    const request = payload as { tab?: unknown; field?: unknown } | undefined;
    const def = typeof request?.field === "string" ? findSetting(request.field) : undefined;
    navigate(def?.section ?? (isOneOf(SETTINGS_SECTIONS, request?.tab) ? request.tab : view), def?.id);
    setOpen(true);
  });

  useEffect(() => {
    if (!open) return;
    content.current?.parentElement?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')?.scrollIntoView?.({ block: "nearest" });
    if (!focus) return;
    let row: HTMLElement | null | undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(() => {
      row = content.current?.querySelector<HTMLElement>(`[data-setting="${focus}"]`);
      if (!row) return;
      row.scrollIntoView?.({ block: "center" });
      row.setAttribute("data-highlight", "");
      timer = setTimeout(() => setFocus(null), 1600);
    });
    return () => {
      row?.removeAttribute("data-highlight");
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  }, [open, focus, view]);

  const navClass = cx("me-0 h-8 shrink-0 gap-2 rounded-md border-0 px-2 text-left",
    "data-selected:bg-muted data-selected:text-fg hover:bg-muted/60",
    searching && "data-selected:bg-transparent data-selected:text-muted-fg");

  return (
    <Dialog open={open} onOpenChange={(next) => {
      setOpen(next);
      setTarget(undefined);
      setQuery("");
      setFocus(null);
    }}>
      <DialogTrigger aria-label={t("settings.title")} title={t("settings.title")}>
        <SettingsIcon aria-hidden="true" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="h-[min(54rem,calc(100dvh-2rem))] min-h-[min(26rem,90dvh)] w-[min(76rem,calc(100vw-2rem))] min-w-[min(48rem,95vw)] max-w-[calc(100vw-1rem)] resize gap-0 overflow-hidden p-0">
        <Tabs value={view} onValueChange={(v) => typeof v === "string" && navigate(v)}
          orientation="vertical" className="flex min-h-0 flex-1 overflow-clip max-sm:flex-col">
          <div className="border-line flex w-64 shrink-0 flex-col gap-3 border-e p-3 max-sm:h-[42%] max-sm:w-full max-sm:border-b">
            <DialogTitle className="px-1 text-base font-semibold">{t("settings.title")}</DialogTitle>
            <DialogDescription className="sr-only">{t("settings.description")}</DialogDescription>
            <div className="relative">
              <SearchIcon aria-hidden className="text-muted-fg pointer-events-none absolute start-2.5 top-1/2 size-3.5 -translate-y-1/2" />
              <Input type="search" aria-label={t("settings.search")} placeholder={t("settings.searchPlaceholder")}
                value={query} onChange={(e) => { setFocus(null); setQuery(e.currentTarget.value); }}
                onKeyDown={(e) => {
                  if (e.key === "Escape" && query) {
                    e.preventDefault();
                    e.stopPropagation();
                    setQuery("");
                  }
                }} className="w-full ps-8" />
            </div>
            <TabsList aria-label={t("settings.sections")} className="min-h-0 flex-1 gap-2 overflow-hidden border-0">
              <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto">
                {SECTION_GROUPS.map((group) => (
                  <Fragment key={group.id}>
                    <span aria-hidden="true" className="text-muted-fg px-2 pt-3 pb-1 text-[0.6875rem] font-medium tracking-wide uppercase">
                      {t(`settings.group.${group.id}`)}
                    </span>
                    {group.sections.map((key) => {
                      if (key === "codeIndex" && !native) return null;
                      const Icon = SECTION_ICON[key];
                      const blocks = subsections.get(key)!;
                      return (
                        <Fragment key={key}>
                          <TabsTab value={key} className={cx(navClass, "justify-start")} onClick={() => {
                            setQuery("");
                            if (view === key) setExpanded(expanded === key ? undefined : key);
                          }}>
                            <TabsTabIcon><Icon aria-hidden className="size-4" /></TabsTabIcon>
                            {t(`settings.tab.${key}`)}
                            {blocks.length > 1 && <ChevronRightIcon aria-hidden className={cx("ms-auto size-3.5", expanded === key && "rotate-90")} />}
                          </TabsTab>
                          {expanded === key && blocks.length > 1 && blocks.map((id) => (
                            <TabsTab key={id} value={`${key}/${id}`} onClick={() => setQuery("")}
                              className={cx(navClass, "justify-start text-muted-fg h-7 ps-8 text-xs")}>
                              {t(`settings.block.${id}`)}
                            </TabsTab>
                          ))}
                        </Fragment>
                      );
                    })}
                  </Fragment>
                ))}
              </div>
              <div className="border-line grid shrink-0 grid-cols-4 gap-1 border-t pt-2">
                {quickViews.map(([key, Icon]) => (
                  <TabsTab key={key} value={key} aria-label={t(`settings.tab.${key}`)} title={t(`settings.tab.${key}`)}
                    className={cx(navClass, "w-full justify-center")} onClick={() => setQuery("")}>
                    <Icon aria-hidden className="size-4" />
                  </TabsTab>
                ))}
              </div>
            </TabsList>
          </div>
          <div ref={content} className="flex min-h-0 min-w-0 flex-1 flex-col">
            <header className="border-line flex shrink-0 items-center justify-between gap-2 border-b py-3 ps-5 pe-3">
              <div className="min-w-0">
                {!searching && group && (
                  <div className="text-muted-fg truncate text-xs">
                    {t(`settings.group.${group.id}`)}{block && ` / ${t(`settings.tab.${tab}`)}`}
                  </div>
                )}
                <h2 className="truncate text-lg font-semibold">{title}</h2>
              </div>
              <div className="flex shrink-0 items-center gap-1">
                {!searching && tab && !block && <SectionReset section={tab} settings={settings} update={update} />}
                {history.length > 0 && (view !== "history" || searching) && (
                  <Button aria-label={t("settings.undo")} title={t("settings.undo")} onClick={undo}>
                    <Undo2Icon aria-hidden />
                  </Button>
                )}
                <DialogClose aria-label={t("settings.close")} title={t("settings.close")}
                  className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none">
                  <XIcon aria-hidden />
                </DialogClose>
              </div>
            </header>
            <SettingTools.Provider value={{ favorites, toggle, query }}>
              <TabsPanel key={view} value={view} className="min-h-0 flex-1 scroll-pt-20 overflow-y-auto overscroll-y-contain p-5 max-sm:p-3">
                {searching || view === "favorites" || view === "modified" ? (
                  <SearchResults found={found} system={systemFound} title={title} query={query} settings={settings} update={update}
                    onOpen={(def) => navigate(def.section, def.id)} onOpenSystem={(field) => navigate("system", systemTarget(field.id))} />
                ) : view === "profiles" ? (
                  <SettingsProfiles settings={settings} update={update} />
                ) : view === "history" ? (
                  <div className="flex flex-col gap-3 text-sm">
                    <p className="text-muted-fg">{t("settings.historyHint")}</p>
                    {history.length === 0 && <p>{t("settings.emptyHistory")}</p>}
                    {history.map((item, index) => (
                      <div key={history.length - index} className="border-line flex items-center justify-between gap-3 border-b pb-3">
                        <span>{item.labels.map((key) => t(key)).join(", ")}</span>
                        {index === 0 && <Button onClick={undo}>{t("settings.undo")}</Button>}
                      </div>
                    ))}
                  </div>
                ) : tab && <SectionView target={target} section={tab} block={block} settings={settings} update={update} />}
              </TabsPanel>
            </SettingTools.Provider>
          </div>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
}

const quickViews = [
  ["favorites", StarIcon], ["modified", ListFilterIcon], ["profiles", LayersIcon], ["history", HistoryIcon],
] as const;

const subsections = new Map(SETTINGS_SECTIONS.map((section) => [
  section, [...new Set(SETTINGS.flatMap((def) => def.section === section && def.block ? [def.block] : []))],
]));

type Chunk = { kind: "block"; block?: string; defs: SettingDef[] } | { kind: "panel"; def: Extract<SettingDef, { kind: "panel" }> };

function chunks(defs: readonly SettingDef[]): Chunk[] {
  const out: Chunk[] = [];
  for (const def of defs) {
    const group = out.find((item) => item.kind === "block" && item.block === def.block);
    if (def.kind === "panel") out.push({ kind: "panel", def });
    else if (group?.kind === "block") group.defs.push(def);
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
      onClick={() => update(resetPatch(modified))} disabled={modified.length === 0}
      className="text-muted-fg h-auto gap-1.5 border-transparent bg-transparent px-2 py-1 text-xs shadow-none"
    >
      <RotateCcwIcon aria-hidden className="size-3.5" />
      <span>{t("settings.resetSection")}</span>
    </Button>
  );
}

function SectionView({ section, block, settings, update, target }: { target?: string; block?: string; section: SettingsSection; settings: UserSettings; update: Update }) {
  const { t } = useTranslation();
  const defs = SETTINGS.filter((def) => def.section === section && (!block || def.block === block)
    && (def.id === target || !def.disabledWhen?.(settings)));
  return (
    <div className="flex flex-col gap-5">
      {defs.some((def) => def.kind !== "panel") && (
        <p className="text-muted-fg text-xs">{t("settings.autoSave")}</p>
      )}
      {(section === "appearance" || section === "conversation") && (
        <div className="bg-muted border-line sticky top-0 z-10 flex items-center gap-3 rounded-lg border p-3 shadow-sm">
          <AgentFace agent={settings.agent} size="md" />
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2 text-xs">
              <strong className="text-primary [font-family:var(--av-font-display)]">{AGENT_LABEL[settings.agent]}</strong>
              <span className="text-muted-fg">{t("settings.preview")}</span>
            </div>
            <p key={settings.textAnimation} className="av-text-enter av-markdown text-sm">{t("settings.sample")}</p>
          </div>
          <code className="bg-bg rounded-md px-2 py-1 font-mono text-[length:var(--av-code-font-size)] max-md:hidden">pnpm test</code>
        </div>
      )}
      {chunks(defs).map((chunk) =>
        chunk.kind === "panel" ? (
          <div key={chunk.def.id} data-setting={chunk.def.id} className="flex flex-col gap-3 rounded-lg data-highlight:bg-primary/10">
            <div className="text-muted-fg flex items-center gap-2 text-xs">
              <FavoriteButton def={chunk.def} />
              {chunk.def.manualSave ? t("settings.manualSave") : t("settings.favoritePanel")}
            </div>
            {SETTINGS_PANELS[chunk.def.id]?.({ target })}
          </div>
        ) : (
          <Block key={chunk.defs[0]!.id} hideHeading={!!block || (!!chunk.block && t(`settings.tab.${section}`) === t(`settings.block.${chunk.block}`))} block={chunk.block} defs={chunk.defs} settings={settings} update={update} />
        ),
      )}
    </div>
  );
}

function Block({ block, defs, settings, update, title, hideHeading }: {
  hideHeading?: boolean;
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
          <h3 id={id} className={hideHeading ? "sr-only" : "text-sm font-medium"}><Match text={heading} /></h3>
          {hint && !title && <p className="text-muted-fg text-xs">{t(hint)}</p>}
        </div>
      )}
      <div className="border-line divide-line flex flex-col divide-y rounded-lg border">
        {defs.map((def) => <SettingRow key={def.id} def={def} settings={settings} update={update} />)}
      </div>
    </section>
  );
}

function SearchResults({ found, system, title, query, settings, update, onOpen, onOpenSystem }: {
  found: SettingDef[];
  system: SystemField[];
  title: string;
  query: string;
  settings: UserSettings;
  update: Update;
  onOpen: (def: SettingDef) => void;
  onOpenSystem: (field: SystemField) => void;
}) {
  const { t } = useTranslation();

  if (found.length === 0 && system.length === 0) {
    return (
      <p role="status" className="text-muted-fg p-6 text-sm">
        {query.trim() ? t("settings.searchEmpty", { query: query.trim() }) : t("settings.emptyList")}
      </p>
    );
  }
  return (
    <div role="region" aria-label={title} className="flex flex-col gap-6">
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
                  <span className="text-sm font-medium"><Match text={t(def.label)} /></span>
                  <span className="text-muted-fg line-clamp-2 text-xs">
                    {t("settings.inSection", { section: t(`settings.tab.${section}`) })}
                    {def.description && <> · <Match text={t(def.description)} /></>}
                  </span>
                </div>
                <FavoriteButton def={def} />
                <Button onClick={() => onOpen(def)} className="shrink-0">
                  {t("settings.openSection", { section: t(`settings.tab.${section}`) })}
                </Button>
              </div>
            ))}
          </div>
        );
      })}
      {system.length > 0 && (
        <section aria-labelledby="settings-search-system" className="flex flex-col gap-2">
          <h3 id="settings-search-system" className="text-sm font-medium">{t("settings.tab.system")}</h3>
          <ul aria-labelledby="settings-search-system" className="border-line divide-line flex flex-col divide-y rounded-lg border">
            {system.map((field) => (
              <li key={field.id} className="flex items-center justify-between gap-4 px-4 py-2">
                <div className="flex min-w-0 flex-col gap-0.5">
                  <span className="text-sm"><Match text={fieldLabel(field, t)} /></span>
                  <span className="text-muted-fg text-xs">
                    {t(`settings.system.group.${field.group}`)}
                    {field.env?.map((name) => <code key={name} className="ms-2 font-mono"><Match text={name} /></code>)}
                  </span>
                </div>
                <Button onClick={() => onOpenSystem(field)} className="shrink-0"
                  aria-label={t("settings.system.openField", { label: fieldLabel(field, t) })}>
                  {t("settings.openSection", { section: t("settings.tab.system") })}
                </Button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
