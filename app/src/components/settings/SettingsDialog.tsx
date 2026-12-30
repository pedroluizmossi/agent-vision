import { AgentFace } from "@/components/TaskFace";
import { AGENT_LABEL, isAgentKind } from "@/api";
import { AGENT_KINDS, AgentPage, AgentsOverview, DefaultBadge } from "@/components/settings/AgentPage";
import { Match, SettingQuery } from "./SettingTools";
import { Fragment, useEffect, useRef, useState, type ComponentType } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import {
  PanelRightIcon, BotIcon, ShieldCheckIcon, MessagesSquareIcon, CodeXmlIcon, SquareTerminalIcon, BoxesIcon, CalendarDaysIcon, ActivityIcon, NetworkIcon, ChartColumnIcon, WalletIcon,
  BellIcon, ChevronLeftIcon, ChevronRightIcon, ListFilterIcon,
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
  VaultIcon,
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
import { runAction, useDialogAction } from "@/lib/actions";
import { VersionLine } from "@/components/VersionStatus";
import { cx } from "@/lib/cx";
import {
  SECTION_GROUPS,
  SETTINGS,
  SETTINGS_SECTIONS,
  agentView,
  findSetting,
  isModified,
  resetPatch,
  searchSettings,
  settingView,
  type SettingDef,
  type SettingsSection,
} from "@/lib/settings-registry";
import { isOneOf, type UserSettings } from "@/lib/user-settings";
import { fieldLabel, searchSystemFields, systemField, systemTarget, systemTargetId, type SystemField } from "@/lib/system-fields";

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
  comms: NetworkIcon,
  benchmarks: ChartColumnIcon,
  cost: WalletIcon,
  general: SlidersHorizontalIcon,
  appearance: PaletteIcon,
  sidebar: PanelLeftIcon,
  shortcuts: KeyboardIcon,
  notifications: BellIcon,
  tasks: ListTodoIcon,
  bots: BookCheckIcon,
  connections: CableIcon,
  vault: VaultIcon,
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
 * (integrações, contas...) fica nos painéis, cada um com o próprio Salvar.
 *
 * O leiaute segue a largura da janela, que o usuário redimensiona, e não a da tela (`@container/settings`): larga, a lista
 * das seções; média, uma faixa de ícones; estreita, uma página por vez, com voltar (`index` diz se a lista está à
 * vista). `solo` abre só a página de um agent, a partir da conversa.
 */
export function SettingsDialog({ settings, onChange }: { settings: UserSettings; onChange: Update }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [view, setView] = useState<string>("general");
  const [expanded, setExpanded] = useState<string>();
  const [query, setQuery] = useState("");
  const [target, setTarget] = useState<string>();
  const [focus, setFocus] = useState<string | null>(null);
  const [index, setIndex] = useState(false);
  const [solo, setSolo] = useState(false);
  const content = useRef<HTMLDivElement>(null);
  const update: Update = onChange;
  const [section, block] = view.split("/");
  const tab = isOneOf(SETTINGS_SECTIONS, section) ? section : undefined;
  const group = SECTION_GROUPS.find((g) => tab && g.sections.some((key) => key === tab));
  const agentPage = section === "models" && isAgentKind(block) ? block : undefined;
  const searching = !!query.trim();
  const listing = index && !searching && !solo;
  const title = searching ? t("settings.searchResults") : agentPage ? AGENT_LABEL[agentPage] : block ? t(`settings.block.${block}`) : t(`settings.tab.${section}`);
  const found = searching ? searchSettings(query, t)
    : view === "modified" ? SETTINGS.filter((def) => isModified(def, settings))
    : [];

  // As linhas da aba Sistema (só leitura) entram na busca pelo registro delas, com a variável `AV_*`.
  const systemFound = searching ? searchSystemFields(query, t) : [];

  /** Troca a seção sem sair da lista: na janela estreita as setas do teclado passam por ela, e só o clique abre a página. */
  function select(value: string, field?: string) {
    setQuery("");
    setTarget(field);
    setFocus(field ?? null);
    setExpanded(value.split("/")[0]);
    setView(value);
  }

  function navigate(value: string, field?: string) {
    setIndex(false);
    select(value, field);
  }

  const openSystem = (field: SystemField) => navigate(field.agent ? agentView(field.agent) : "system", systemTarget(field.id));

  useDialogAction("app.settings", (payload) => {
    const request = payload as { tab?: unknown; field?: unknown; agent?: unknown; solo?: unknown } | undefined;
    const id = typeof request?.field === "string" ? request.field : undefined;
    const def = id ? findSetting(id) : undefined;
    const line = systemField(systemTargetId(id) ?? "");
    if (line) openSystem(line);
    else if (isAgentKind(request?.agent)) navigate(agentView(request.agent), def?.id);
    else navigate(def ? settingView(def, settings) : isOneOf(SETTINGS_SECTIONS, request?.tab) ? request.tab : view, def?.id);
    setSolo(request?.solo === true);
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

  const showAll = () => {
    // A largura que o usuário arrastou na janela pequena não serve para a completa.
    content.current?.closest<HTMLElement>('[role="dialog"]')?.removeAttribute("style");
    setSolo(false);
  };

  const navClass = cx("me-0 h-8 shrink-0 gap-2 rounded-md border-0 px-2 text-left", RAIL_CENTER,
    "data-selected:bg-muted data-selected:text-fg hover:bg-muted/60",
    searching && "data-selected:bg-transparent data-selected:text-muted-fg");

  return (
    <Dialog open={open} onOpenChange={(next) => {
      setOpen(next);
      setIndex(next);
      setSolo(false);
      setTarget(undefined);
      setQuery("");
      setFocus(null);
    }}>
      <DialogTrigger aria-label={t("settings.title")} title={t("settings.title")} className="text-muted-fg hover:text-fg border-transparent bg-transparent px-2 shadow-none">
        <SettingsIcon aria-hidden="true" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className={cx("max-w-[calc(100vw-1rem)] resize gap-0 overflow-hidden p-0", solo
        ? "h-[min(56rem,calc(100dvh-2rem))] min-h-[min(20rem,90dvh)] w-[min(48rem,calc(100vw-2rem))] min-w-[min(22rem,95vw)]"
        : "h-[min(72rem,calc(100dvh-2rem))] min-h-[min(26rem,90dvh)] w-[min(96rem,calc(100vw-2rem))] min-w-[min(22rem,95vw)]")}>
        <Tabs value={view} onValueChange={(v) => typeof v === "string" && select(v)} orientation="vertical"
          className="@container/settings flex min-h-0 flex-1 flex-col overflow-clip">
          <header className="border-line flex shrink-0 items-center gap-2 border-b py-2 ps-4 pe-3">
            {!solo && !listing && (
              <Button aria-label={t("settings.back")} title={t("settings.back")}
                onClick={() => {
                  if (searching) setQuery("");
                  else if (agentPage) navigate("models");
                  else setIndex(true);
                }}
                className={cx("text-muted-fg -ms-1 border-transparent bg-transparent px-1.5 shadow-none",
                  !agentPage && !searching && "hidden @max-xl/settings:inline-flex")}>
                <ChevronLeftIcon aria-hidden />
              </Button>
            )}
            {agentPage && !searching && !listing && (
              <span className={cx("flex shrink-0", !solo && "@max-xl/settings:hidden")}><AgentFace agent={agentPage} size="md" /></span>
            )}
            <div className="min-w-0 flex-1">
              <div className="text-muted-fg flex min-w-0 gap-1 text-xs whitespace-nowrap">
                <DialogTitle className={cx("text-xs font-normal", listing && "@max-xl/settings:text-fg @max-xl/settings:text-lg @max-xl/settings:font-semibold")}>
                  {t("settings.title")}
                </DialogTitle>
                {!searching && group && (
                  <span className="truncate @max-xl/settings:hidden">
                    / {t(`settings.group.${group.id}`)}{block && ` / ${t(`settings.tab.${tab}`)}`}
                  </span>
                )}
              </div>
              <h2 className={cx("truncate text-lg leading-6 font-semibold", listing && "@max-xl/settings:hidden")}>{title}</h2>
            </div>
            <DialogDescription className="sr-only">{t("settings.description")}</DialogDescription>
            {!searching && agentPage === settings.agent && <span className="flex @max-xl/settings:hidden"><DefaultBadge /></span>}
            <div className="flex shrink-0 items-center gap-1">
              {!searching && tab && !block && (
                <span className={cx("flex", listing && "@max-xl/settings:hidden")}><SectionReset section={tab} settings={settings} update={update} /></span>
              )}
              {solo ? (
                <Button onClick={showAll} className="px-2 py-1 text-xs">{t("settings.showAll")}</Button>
              ) : (
                <div className="relative w-56 @max-3xl/settings:w-44 @max-xl/settings:w-36">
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
              )}
              <DialogClose aria-label={t("settings.close")} title={t("settings.close")}
                className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none">
                <XIcon aria-hidden />
              </DialogClose>
            </div>
          </header>
          <div className="flex min-h-0 flex-1">
            {!solo && <div className={cx("border-line flex w-60 shrink-0 flex-col gap-3 border-e p-3 @max-3xl/settings:w-14 @max-3xl/settings:px-2 @max-xl/settings:w-full @max-xl/settings:border-e-0 @max-xl/settings:px-3",
              !listing && "@max-xl/settings:hidden")}>
              <TabsList aria-label={t("settings.sections")} className="min-h-0 flex-1 gap-2 overflow-hidden border-0">
                <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto">
                  {SECTION_GROUPS.map((group) => (
                    <Fragment key={group.id}>
                      <span aria-hidden="true" className={cx("text-muted-fg px-2 pt-3 pb-1 text-[0.6875rem] font-medium tracking-wide uppercase first:pt-0", RAIL_HIDDEN)}>
                        {t(`settings.group.${group.id}`)}
                      </span>
                      {group.sections.map((key) => {
                        const Icon = SECTION_ICON[key];
                        const pages = subsections(key, t);
                        return (
                          <Fragment key={key}>
                            <TabsTab value={key} title={t(`settings.tab.${key}`)} className={cx(navClass, "justify-start",
                              section === key && block && "@xl/settings:@max-3xl/settings:bg-muted @xl/settings:@max-3xl/settings:text-fg")} onClick={() => {
                              setIndex(false);
                              setQuery("");
                              if (view === key) setExpanded(expanded === key ? undefined : key);
                            }}>
                              <TabsTabIcon><Icon aria-hidden className="size-4" /></TabsTabIcon>
                              <span className={RAIL_SR}>{t(`settings.tab.${key}`)}</span>
                              {pages.length > 1 && <ChevronRightIcon aria-hidden className={cx("ms-auto size-3.5", RAIL_HIDDEN, expanded === key && "rotate-90")} />}
                            </TabsTab>
                            {expanded === key && pages.length > 1 && pages.map(([id, label]) => (
                              <TabsTab key={id} value={`${key}/${id}`} onClick={() => { setIndex(false); setQuery(""); }}
                                className={cx(navClass, "justify-start text-muted-fg h-7 ps-8 text-xs", RAIL_HIDDEN)}>
                                {label}
                              </TabsTab>
                            ))}
                          </Fragment>
                        );
                      })}
                    </Fragment>
                  ))}
                </div>
                <div className="border-line grid shrink-0 gap-1 border-t pt-2">
                  {quickViews.map(([key, Icon]) => (
                    <TabsTab key={key} value={key} aria-label={t(`settings.tab.${key}`)} title={t(`settings.tab.${key}`)}
                      className={cx(navClass, "w-full justify-start")} onClick={() => { setIndex(false); setQuery(""); }}>
                      <Icon aria-hidden className="size-4" /> <span className={RAIL_SR}>{t(`settings.tab.${key}`)}</span>
                    </TabsTab>
                  ))}
                </div>
              </TabsList>
              <div className={cx("flex flex-col", RAIL_HIDDEN)}>
                <VersionLine onOpen={() => {
                  setOpen(false);
                  runAction("help.news");
                }} />
              </div>
            </div>}
            <div ref={content} className={cx("flex min-h-0 min-w-0 flex-1 flex-col", listing && "@max-xl/settings:hidden")}>
              {agentPage && !searching && !solo && (
                <div role="group" aria-label={t("settings.agents.switch")} className="hidden shrink-0 gap-1 overflow-x-auto px-5 pt-3 @max-3xl/settings:flex @max-xl/settings:px-3">
                  {AGENT_KINDS.map((agent) => (
                    <Button key={agent} aria-pressed={agent === agentPage} onClick={() => navigate(agentView(agent))}
                      className={cx("h-7 shrink-0 px-2 text-xs shadow-none", agent === agentPage ? "bg-muted" : "text-muted-fg border-transparent bg-transparent")}>
                      {AGENT_LABEL[agent]}
                    </Button>
                  ))}
                </div>
              )}
            <SettingQuery.Provider value={query}>
              <TabsPanel key={view} value={view} className="min-h-0 flex-1 scroll-pt-20 overflow-y-auto overscroll-y-contain p-5 @max-xl/settings:p-3">
                {searching || view === "modified" ? (
                  <SearchResults found={found} system={systemFound} title={title} query={query} settings={settings} update={update}
                    onOpen={(def) => navigate(settingView(def, settings), def.id)} onOpenSystem={openSystem} />
                ) : agentPage ? (
                  <AgentPage key={`${agentPage}:${target}`} agent={agentPage} settings={settings} update={update} target={target} />
                ) : tab && <SectionView target={target} section={tab} block={block} settings={settings} update={update} onOpen={navigate} />}
              </TabsPanel>
            </SettingQuery.Provider>
            </div>
          </div>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
}

const quickViews = [
  ["modified", ListFilterIcon],
] as const;

// Entre 36rem e 48rem de janela, a lista vira uma faixa de ícones: o nome fica para o leitor de tela e para o `title`.
const RAIL_HIDDEN = "@xl/settings:@max-3xl/settings:hidden";
const RAIL_SR = "@xl/settings:@max-3xl/settings:sr-only";
const RAIL_CENTER = "@xl/settings:@max-3xl/settings:justify-center";

const BLOCKS = new Map(SETTINGS_SECTIONS.map((section) => [
  section, [...new Set(SETTINGS.flatMap((def) => def.section === section && !def.agent && def.block ? [def.block] : []))],
]));

/** O que se abre abaixo da seção na lista: os blocos dela ou, em Agents, a página de cada um. */
function subsections(section: SettingsSection, t: TFunction): (readonly [id: string, label: string])[] {
  if (section === "models") return AGENT_KINDS.map((agent) => [agent, AGENT_LABEL[agent]] as const);
  return BLOCKS.get(section)!.map((id) => [id, t(`settings.block.${id}`)] as const);
}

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
  // O que é de cada agent se desfaz na página dele, e não daqui.
  const defs = SETTINGS.filter((def) => def.section === section && !def.agent);
  if (!defs.some((def) => def.kind !== "panel" && !def.keepOnReset)) return null;
  const modified = defs.filter((def) => isModified(def, settings));
  return (
    <Button
      onClick={() => update(resetPatch(modified))} disabled={modified.length === 0}
      className="text-muted-fg h-auto gap-1.5 border-transparent bg-transparent px-2 py-1 text-xs shadow-none"
    >
      <RotateCcwIcon aria-hidden className="size-3.5" />
      <span className="@max-3xl/settings:sr-only">{t("settings.resetSection")}</span>
    </Button>
  );
}

function SectionView({ section, block, settings, update, target, onOpen }: { onOpen: (view: string) => void; target?: string; block?: string; section: SettingsSection; settings: UserSettings; update: Update }) {
  const { t } = useTranslation();
  const defs = SETTINGS.filter((def) => def.section === section && !def.agent && (!block || def.block === block)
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
      {section === "models" && <AgentsOverview settings={settings} update={update} onOpen={(agent) => onOpen(agentView(agent))} />}
      {/* O agent padrão se escolhe na lista das CLIs. */}
      {chunks(defs.filter((def) => def.id !== "agent")).map((chunk) =>
        chunk.kind === "panel" ? (
          <div key={chunk.def.id} data-setting={chunk.def.id} className="flex flex-col gap-3 rounded-lg data-highlight:bg-primary/10">
            {chunk.def.manualSave && <div className="text-muted-fg text-xs">{t("settings.manualSave")}</div>}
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
                    {field.agent ? AGENT_LABEL[field.agent] : t(`settings.system.group.${field.group}`)}
                    {field.env?.map((name) => <code key={name} className="ms-2 font-mono"><Match text={name} /></code>)}
                  </span>
                </div>
                <Button onClick={() => onOpenSystem(field)} className="shrink-0"
                  aria-label={t("settings.system.openField", { label: fieldLabel(field, t) })}>
                  {t("settings.openSection", { section: field.agent ? AGENT_LABEL[field.agent] : t("settings.tab.system") })}
                </Button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
