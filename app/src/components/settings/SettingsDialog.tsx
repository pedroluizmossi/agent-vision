import { AgentFace } from "@/components/TaskFace";
import { AGENT_LABEL, isAgentKind, type ProblemSeverity } from "@/api";
import { AGENT_KINDS, AgentPage, AgentsOverview, DefaultBadge } from "@/components/settings/AgentPage";
import { Match, SettingQuery } from "./SettingTools";
import { Fragment, useEffect, useLayoutEffect, useRef, useState, type ComponentType } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import {
  ActivityIcon,
  BellIcon,
  BookCheckIcon,
  BookOpenIcon,
  BotIcon,
  BoxesIcon,
  CableIcon,
  CalendarDaysIcon,
  ChartColumnIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CircleAlertIcon,
  CodeXmlIcon,
  GaugeIcon,
  GlobeIcon,
  KeyRoundIcon,
  KeyboardIcon,
  LayoutDashboardIcon,
  ListFilterIcon,
  ListTodoIcon,
  MessagesSquareIcon,
  MicIcon,
  PaletteIcon,
  PanelLeftIcon,
  PanelRightIcon,
  PlugIcon,
  PuzzleIcon,
  RefreshCwIcon,
  RotateCcwIcon,
  SearchIcon,
  ServerIcon,
  Settings2Icon,
  SettingsIcon,
  ShieldCheckIcon,
  SlidersHorizontalIcon,
  SparklesIcon,
  SquareTerminalIcon,
  TypeIcon,
  VaultIcon,
  WrenchIcon,
  XIcon,
  StoreIcon,
  NetworkIcon,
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
import { BLOCK_ICON } from "@/components/settings/block-icons";
import { useCefRendererStatus } from "@/components/settings/CefRendererPanel";
import { SettingRow } from "@/components/settings/SettingRow";
import { SettingsImpactMap } from "@/components/settings/SettingsImpactMap";
import { PluginSettingsSection, useContributions, type PluginContribution } from "@/components/PluginSurfaces";
import { SETTINGS_PANELS } from "@/components/settings/panels";
import { runAction, useDialogAction } from "@/lib/actions";
import { VersionLine } from "@/components/VersionStatus";
import { useCliLinks } from "@/lib/connections";
import { cx } from "@/lib/cx";
import { useAgents } from "@/lib/daemon";
import { usePlugins } from "@/lib/plugins";
import {
  SETTINGS,
  SETTINGS_AREAS,
  SETTINGS_SECTIONS,
  agentView,
  areaTopics,
  findSetting,
  isModified,
  resetPatch,
  resolveSettingsView,
  searchPlaces,
  searchSettings,
  settingLocation,
  settingView,
  type SettingDef,
  type SettingImpact,
  type SettingsBlock,
  type SettingsPlace,
  type SettingsSection,
  type SettingsTopic,
} from "@/lib/settings-registry";
import { motionReduced } from "@/lib/text-motion";
import { settingsAttention } from "@/lib/problems";
import { useProblems } from "@/lib/use-system-problems";
import { isOneOf, type UserSettings } from "@/lib/user-settings";
import { fieldLabel, searchSystemFields, systemField, systemTarget, systemTargetId, type SystemField } from "@/lib/system-fields";

type IconComponent = ComponentType<{ className?: string; "aria-hidden"?: boolean }>;

const SECTION_ICON: Record<SettingsSection, IconComponent> = {
  models: BotIcon,
  conversation: MessagesSquareIcon,
  work: ListTodoIcon,
  tools: SquareTerminalIcon,
  appearance: PaletteIcon,
  general: SlidersHorizontalIcon,
  extensions: PuzzleIcon,
  security: ShieldCheckIcon,
  system: ServerIcon,
};

const TOPIC_ICON: Record<SettingsTopic, IconComponent> = {
  messages: MessagesSquareIcon,
  voice: MicIcon,
  output: WrenchIcon,
  helpers: SparklesIcon,
  details: PanelRightIcon,
  delegate: ListTodoIcon,
  planning: CalendarDaysIcon,
  monitoring: ActivityIcon,
  bots: BookCheckIcon,
  terminal: SquareTerminalIcon,
  editor: CodeXmlIcon,
  services: BoxesIcon,
  browser: GlobeIcon,
  theme: PaletteIcon,
  fonts: TypeIcon,
  layout: LayoutDashboardIcon,
  sidebar: PanelLeftIcon,
  general: Settings2Icon,
  notifications: BellIcon,
  shortcuts: KeyboardIcon,
  plugins: PuzzleIcon,
  connections: CableIcon,
  skills: BookOpenIcon,
  providers: PlugIcon,
  benchmarks: ChartColumnIcon,
  store: StoreIcon,
  machines: NetworkIcon,
  vault: VaultIcon,
  tokens: KeyRoundIcon,
  assistant: SparklesIcon,
  diagnostics: ServerIcon,
  updates: RefreshCwIcon,
  limits: GaugeIcon,
  maintenance: WrenchIcon,
};

const BLOCK_HINT: Partial<Record<SettingsBlock, string>> = { delegate: "settings.taskDefaults" };
const PREVIEW_VIEWS = new Set(["appearance/theme", "appearance/fonts", "appearance/layout"]);
const IMPACT_TOPIC_DEFAULT: Partial<Record<string, SettingImpact>> = {
  "general/general": "header",
  "appearance/layout": "conversation",
  "appearance/sidebar": "sidebar",
  "conversation/messages": "conversation",
  "conversation/output": "conversation",
  "conversation/helpers": "conversation",
  "conversation/details": "details",
  "work/planning": "board",
  "tools/terminal": "terminal",
  "tools/editor": "editor",
};

type Update = (patch: Partial<UserSettings>) => void;

/**
 * Preferências do app valem e são gravadas na hora (`onChange` no `AppShell`). O que mora no daemon
 * (integrações, contas...) fica nos painéis, cada um com o próprio Salvar.
 *
 * O leiaute segue a largura da janela, que o usuário redimensiona, e não a da tela (`@container/settings`): larga, a lista
 * das nove áreas com tópicos expansíveis; média, uma faixa de ícones com abas de tópico no alto; estreita, uma página por vez,
 * com voltar (`index` diz se a lista está à vista). `solo` abre só a página de um agent, a partir da conversa.
 */
export function SettingsDialog({ settings, onChange }: { settings: UserSettings; onChange: Update }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [view, setView] = useState<string>("models");
  const [query, setQuery] = useState("");
  const [target, setTarget] = useState<string>();
  const [focus, setFocus] = useState<string | null>(null);
  const [index, setIndex] = useState(false);
  const [solo, setSolo] = useState(false);
  const content = useRef<HTMLDivElement>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  const update: Update = onChange;
  const [section, sub] = view.split("/");
  const tab = isOneOf(SETTINGS_SECTIONS, section) ? section : undefined;
  const topics = tab ? areaTopics(tab) : [];
  const topic = tab && sub && (topics as readonly string[]).includes(sub) ? (sub as SettingsTopic) : undefined;
  const agentPage = section === "models" && isAgentKind(sub) ? sub : undefined;
  const pluginSections = useContributions("settings_section", open);
  const pluginSectionId = (item: PluginContribution) => `plugin:${item.plugin}:${item.id}`;
  const pluginPage = section === "extensions" ? pluginSections.find((item) => pluginSectionId(item) === sub) : undefined;
  const searching = !!query.trim();
  const listing = index && !searching && !solo;
  const title = searching
    ? t("settings.searchResults")
    : agentPage
      ? AGENT_LABEL[agentPage]
      : pluginPage
        ? pluginPage.label
        : topic
          ? t(`settings.topic.${topic}`)
          : t(`settings.tab.${section}`);
  const modifiedDefs = SETTINGS.filter((def) => isModified(def, settings));
  const found = searching ? searchSettings(query, t)
    : view === "modified" ? modifiedDefs
    : [];
  const places = searching ? searchPlaces(query, t) : [];

  // As linhas da aba Sistema (só leitura) entram na busca pelo registro delas, com a variável `AV_*`.
  const systemFound = searching ? searchSystemFields(query, t) : [];

  // A lista barata do daemon: ele não abre processo para responder, e as conferências de outras telas já estão nela.
  const agents = useAgents().data;
  const plugins = usePlugins().data;
  const attention = settingsAttention({
    problems: useProblems().data?.problems,
    defaultAgent: settings.agent,
    agents,
    cliLinks: useCliLinks(open).data?.clis,
    plugins,
  });
  const triggerTitle = attention.header
    ? t("settings.attentionTitle", { count: attention.header.count })
    : t("settings.title");

  /** Troca a área ou tópico sem sair da lista: na janela estreita as setas do teclado passam por ela, e só o clique abre a página. */
  function select(value: string, field?: string) {
    if (value === section && topic && !field) return;
    const resolved = resolveSettingsView(value) ?? value;
    setQuery("");
    setTarget(field);
    setFocus(field ?? null);
    setView(resolved);
  }

  function navigate(value: string, field?: string) {
    setIndex(false);
    select(value, field);
  }

  /** Abre a página que a busca achou e, com um bloco, rola até ele. */
  const openPlace = (place: SettingsPlace) => {
    navigate(place.view);
    if (place.block) setFocus(`block:${place.block}`);
  };

  const openSystem = (field: SystemField) =>
    navigate(field.agent ? agentView(field.agent) : field.view ?? "system/diagnostics", systemTarget(field.id));

  useDialogAction("app.settings", (payload) => {
    const request = payload as { tab?: unknown; field?: unknown; agent?: unknown; solo?: unknown } | undefined;
    const id = typeof request?.field === "string" ? request.field : undefined;
    const def = id ? findSetting(id) : undefined;
    const line = systemField(systemTargetId(id) ?? "");
    if (line) openSystem(line);
    else if (isAgentKind(request?.agent)) navigate(agentView(request.agent), def?.id);
    else navigate(def ? settingView(def, settings) : resolveSettingsView(request?.tab) ?? view, def?.id);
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
      if (focus.startsWith("block:")) {
        revealBlock(content.current, focus.slice("block:".length), motionReduced(settings.reduceMotion));
        setFocus(null);
        return;
      }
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
  }, [open, focus, view, settings.reduceMotion]);

  const showAll = () => {
    // A largura que o usuário arrastou na janela pequena não serve para a completa.
    content.current?.closest<HTMLElement>('[role="dialog"]')?.removeAttribute("style");
    setSolo(false);
  };

  const navClass = cx("group me-0 h-8 shrink-0 gap-2 rounded-md border-0 px-2 text-left", RAIL_CENTER,
    "data-selected:bg-primary/10 data-selected:text-fg hover:bg-muted/60",
    searching && "data-selected:bg-transparent data-selected:text-muted-fg");

  const showTopicStrip = !searching && !solo && ((agentPage != null) || (tab != null && topics.length > 1));
  const HeaderIcon: IconComponent | undefined = searching
    ? SearchIcon
    : view === "modified"
      ? ListFilterIcon
      : pluginPage
        ? pluginPage.Icon
        : topic
          ? TOPIC_ICON[topic]
          : tab
            ? SECTION_ICON[tab]
            : undefined;

  return (
    <Dialog open={open} onOpenChange={(next) => {
      setOpen(next);
      setIndex(next);
      setSolo(false);
      setTarget(undefined);
      setQuery("");
      setFocus(null);
    }}>
      <DialogTrigger aria-label={t("settings.title")} title={triggerTitle} className="text-muted-fg hover:text-fg relative border-transparent bg-transparent px-2 shadow-none">
        <SettingsIcon aria-hidden="true" />
        {attention.header && (
          <span
            aria-hidden="true"
            className={cx("ring-bg absolute end-1.5 top-1.5 size-2 rounded-pill ring-2", attentionDot(attention.header.severity))}
          />
        )}
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent
        onKeyDown={(e) => {
          if (e.key !== "/" || e.ctrlKey || e.metaKey || e.altKey || solo) return;
          const el = e.target as HTMLElement | null;
          if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable)) return;
          e.preventDefault();
          searchInput.current?.focus();
          searchInput.current?.select();
        }}
        className={cx("max-w-[calc(100vw-1rem)] resize gap-0 overflow-hidden p-0", solo
          ? "h-[min(56rem,calc(100dvh-2rem))] min-h-[min(20rem,90dvh)] w-[min(48rem,calc(100vw-2rem))] min-w-[min(22rem,95vw)]"
          : "h-[min(72rem,calc(100dvh-2rem))] min-h-[min(26rem,90dvh)] w-[min(96rem,calc(100vw-2rem))] min-w-[min(22rem,95vw)]")}
      >
        <Tabs value={view} onValueChange={(v) => typeof v === "string" && select(v)} orientation="vertical"
          className="@container/settings flex min-h-0 flex-1 flex-col overflow-clip">
          <header data-settings-chrome className="border-line flex shrink-0 items-center gap-2 border-b bg-[var(--av-chrome,var(--ui-background))] py-2.5 ps-4 pe-3">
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
            {agentPage && !searching ? (
              <span className={cx("flex shrink-0", (!solo || listing) && "@max-xl/settings:hidden")}><AgentFace agent={agentPage} size="md" /></span>
            ) : HeaderIcon && (
              <span aria-hidden className={cx("bg-primary/10 border-primary/25 text-primary flex size-8 shrink-0 items-center justify-center rounded-md border", (!solo || listing) && "@max-xl/settings:hidden")}>
                <HeaderIcon aria-hidden className="size-4" />
              </span>
            )}
            <div className="min-w-0 flex-1">
              <div className="text-muted-fg flex min-w-0 gap-1 text-xs whitespace-nowrap">
                <DialogTitle className={cx("text-xs font-normal", listing && "@max-xl/settings:text-fg @max-xl/settings:text-lg @max-xl/settings:font-semibold")}>
                  {t("settings.title")}
                </DialogTitle>
                {!searching && tab && (topic || agentPage || pluginPage) && (
                  <span className="truncate @max-xl/settings:hidden">
                    / {t(`settings.tab.${tab}`)}
                  </span>
                )}
              </div>
              <h2 className={cx("truncate [font-family:var(--av-font-display)] text-lg leading-6 font-semibold tracking-tight", listing && "@max-xl/settings:hidden")}>{title}</h2>
            </div>
            <DialogDescription className="sr-only">{t("settings.description")}</DialogDescription>
            {!searching && agentPage === settings.agent && <span className="flex @max-xl/settings:hidden"><DefaultBadge /></span>}
            <div className="flex shrink-0 items-center gap-1">
              {!searching && view === "modified" && modifiedDefs.length > 0 && (
                <Button
                  onClick={() => update(resetPatch(modifiedDefs))}
                  className="text-muted-fg h-auto gap-1.5 border-transparent bg-transparent px-2 py-1 text-xs shadow-none"
                >
                  <RotateCcwIcon aria-hidden className="size-3.5" />
                  <span className="@max-3xl/settings:sr-only">{t("settings.resetAll")}</span>
                </Button>
              )}
              {!searching && tab && !agentPage && !pluginPage && (
                <span className={cx("flex", listing && "@max-xl/settings:hidden")}>
                  <SectionReset section={tab} topic={topic} settings={settings} update={update} />
                </span>
              )}
              {solo ? (
                <Button onClick={showAll} className="px-2 py-1 text-xs">{t("settings.showAll")}</Button>
              ) : (
                <div className="relative w-56 @max-3xl/settings:w-44 @max-xl/settings:w-36">
                  <SearchIcon aria-hidden className="text-muted-fg pointer-events-none absolute start-2.5 top-1/2 size-3.5 -translate-y-1/2" />
                  <Input ref={searchInput} type="search" aria-label={t("settings.search")} placeholder={t("settings.searchPlaceholder")}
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
            {!solo && <div data-settings-chrome className={cx("border-line flex w-60 shrink-0 flex-col gap-3 border-e bg-[var(--av-chrome,var(--ui-background))] p-3 @max-3xl/settings:w-14 @max-3xl/settings:px-2 @max-xl/settings:w-full @max-xl/settings:border-e-0 @max-xl/settings:px-3",
              !listing && "@max-xl/settings:hidden")}>
              <TabsList aria-label={t("settings.sections")} className="min-h-0 flex-1 gap-2 overflow-hidden border-0">
                <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto">
                  {SETTINGS_AREAS.map(({ id: key }) => {
                    const Icon = SECTION_ICON[key];
                    const pages = subsections(key, t);
                    const activeParent = section === key && !!sub;
                    const areaSeverity = attention.areas[key];
                    return (
                      <Fragment key={key}>
                        <TabsTab value={key} aria-label={t(`settings.tab.${key}`)} title={t(`settings.tab.${key}`)} className={cx(
                          navClass,
                          "justify-start @max-xl/settings:h-auto @max-xl/settings:py-2",
                          activeParent && "text-fg font-medium @xl/settings:@max-3xl/settings:bg-primary/10 @xl/settings:@max-3xl/settings:text-primary",
                        )} onClick={() => {
                          setIndex(false);
                          setQuery("");
                        }}>
                          <TabsTabIcon>
                            <span className={cx("relative flex shrink-0", (section === key) && "text-primary")}>
                              <Icon aria-hidden className="size-4" />
                              {areaSeverity && (
                                <span aria-hidden className={cx("absolute -end-0.5 -top-0.5 hidden size-1.5 rounded-pill @xl/settings:@max-3xl/settings:block", attentionDot(areaSeverity))} />
                              )}
                            </span>
                          </TabsTabIcon>
                          <span className={cx("flex min-w-0 flex-1 flex-col", RAIL_SR)}>
                            <span className="truncate">{t(`settings.tab.${key}`)}</span>
                            <span aria-hidden="true" className="text-muted-fg hidden truncate text-xs font-normal @max-xl/settings:block">
                              {[...pages.map(([, label]) => label), ...(key === "extensions" ? pluginSections.map((item) => item.label) : [])].join(", ")}
                            </span>
                          </span>
                          {areaSeverity && (
                            <CircleAlertIcon aria-hidden className={cx("size-3.5 shrink-0", RAIL_HIDDEN, attentionText(areaSeverity))} />
                          )}
                          {pages.length > 0 && (
                            <ChevronRightIcon aria-hidden className={cx(
                              "text-muted-fg size-3.5 shrink-0 transition-transform",
                              !areaSeverity && "ms-auto",
                              RAIL_HIDDEN,
                              section === key && "@xl/settings:rotate-90",
                            )} />
                          )}
                        </TabsTab>
                        {section === key && (pages.length > 0 || (key === "extensions" && pluginSections.length > 0)) && (
                          <div className={cx("border-primary/30 ms-4 flex flex-col gap-0.5 border-s py-0.5 ps-2 @max-xl/settings:hidden", RAIL_HIDDEN)}>
                            {pages.map(([id, label]) => {
                              const subSeverity = attention.topics[`${key}/${id}`];
                              const SubIcon = key !== "models" ? TOPIC_ICON[id as SettingsTopic] : undefined;
                              return (
                                <TabsTab key={id} value={`${key}/${id}`} onClick={() => { setIndex(false); setQuery(""); }}
                                  className={cx(navClass, "justify-start text-muted-fg h-7 gap-2 px-2 text-xs")}>
                                  {key === "models" && isAgentKind(id) ? (
                                    <AgentFace agent={id} size="xs" />
                                  ) : SubIcon && (
                                    <SubIcon aria-hidden className="group-data-selected:text-primary size-3.5 shrink-0 opacity-80 group-data-selected:opacity-100" />
                                  )}
                                  <span className="min-w-0 flex-1 truncate">{label}</span>
                                  {subSeverity && <CircleAlertIcon aria-hidden className={cx("size-3 shrink-0", attentionText(subSeverity))} />}
                                </TabsTab>
                              );
                            })}
                            {key === "extensions" && pluginSections.map((item) => (
                              <TabsTab key={item.key} value={`extensions/${pluginSectionId(item)}`} onClick={() => { setIndex(false); setQuery(""); }}
                                className={cx(navClass, "justify-start text-muted-fg h-7 gap-2 px-2 text-xs")}>
                                <item.Icon aria-hidden className="group-data-selected:text-primary size-3.5 shrink-0 opacity-80 group-data-selected:opacity-100" />
                                <span className="min-w-0 flex-1 truncate">{item.label}</span>
                              </TabsTab>
                            ))}
                          </div>
                        )}
                      </Fragment>
                    );
                  })}
                </div>
                <div className="border-line grid shrink-0 gap-1 border-t pt-2">
                  <TabsTab value="modified" aria-label={t("settings.tab.modified")} title={t("settings.tab.modified")}
                    className={cx(navClass, "relative w-full justify-start")} onClick={() => { setIndex(false); setQuery(""); }}>
                    <span className={cx("relative flex shrink-0", view === "modified" && "text-primary")}>
                      <ListFilterIcon aria-hidden className="size-4" />
                      {modifiedDefs.length > 0 && (
                        <span aria-hidden className="bg-primary absolute -end-0.5 -top-0.5 hidden size-1.5 rounded-pill @xl/settings:@max-3xl/settings:block" />
                      )}
                    </span>
                    <span className={RAIL_SR}>{t("settings.tab.modified")}</span>
                    {modifiedDefs.length > 0 && (
                      <span className={cx("bg-primary/15 text-primary ms-auto rounded-pill px-1.5 text-[11px] leading-4 font-medium tabular-nums", RAIL_HIDDEN)}>
                        {modifiedDefs.length}
                      </span>
                    )}
                  </TabsTab>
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
              {showTopicStrip && (
                <div
                  role="group"
                  aria-label={t(agentPage ? "settings.agents.switch" : "settings.topicsSwitch")}
                  className="border-line hidden shrink-0 gap-1 overflow-x-auto border-b px-5 py-2 @max-3xl/settings:flex @max-xl/settings:px-3"
                >
                  {agentPage
                    ? AGENT_KINDS.map((agent) => {
                      const sev = attention.topics[`models/${agent}`];
                      return (
                        <Button key={agent} aria-pressed={agent === agentPage} onClick={() => navigate(agentView(agent))}
                          className={cx("h-7 shrink-0 gap-1.5 px-2.5 text-xs shadow-none", agent === agentPage ? "bg-primary/10 border-primary/30 text-fg" : "text-muted-fg border-transparent bg-transparent")}>
                          <AgentFace agent={agent} size="xs" />
                          <span>{AGENT_LABEL[agent]}</span>
                          {sev && <CircleAlertIcon aria-hidden className={cx("size-3 shrink-0", attentionText(sev))} />}
                        </Button>
                      );
                    })
                    : topics.map((id) => {
                      const sev = attention.topics[`${tab}/${id}`];
                      const TopicIcon = TOPIC_ICON[id];
                      return (
                        <Button key={id} aria-pressed={id === topic} onClick={() => navigate(`${tab}/${id}`)}
                          className={cx("h-7 shrink-0 gap-1.5 px-2.5 text-xs shadow-none", id === topic ? "bg-primary/10 border-primary/30 text-fg" : "text-muted-fg border-transparent bg-transparent")}>
                          <TopicIcon aria-hidden className={cx("size-3.5 shrink-0", id === topic ? "text-primary" : "opacity-80")} />
                          <span>{t(`settings.topic.${id}`)}</span>
                          {sev && <CircleAlertIcon aria-hidden className={cx("size-3 shrink-0", attentionText(sev))} />}
                        </Button>
                      );
                    })}
                  {tab === "extensions" && pluginSections.map((item) => (
                    <Button key={item.key} aria-pressed={item === pluginPage} onClick={() => navigate(`extensions/${pluginSectionId(item)}`)}
                      className={cx("h-7 shrink-0 gap-1.5 px-2.5 text-xs shadow-none", item === pluginPage ? "bg-primary/10 border-primary/30 text-fg" : "text-muted-fg border-transparent bg-transparent")}>
                      <item.Icon aria-hidden className={cx("size-3.5 shrink-0", item === pluginPage ? "text-primary" : "opacity-80")} />
                      <span>{item.label}</span>
                    </Button>
                  ))}
                </div>
              )}
              <SettingQuery.Provider value={query}>
                <TabsPanel key={view} value={view} className="min-h-0 flex-1 scroll-pt-36 overflow-y-auto overscroll-y-contain p-5 @max-xl/settings:p-3">
                  {searching || view === "modified" ? (
                    <SearchResults places={places} onOpenPlace={openPlace} found={found} system={systemFound} title={title} query={query} settings={settings} update={update}
                      onOpen={(def) => navigate(settingView(def, settings), def.id)} onOpenSystem={openSystem} />
                  ) : agentPage ? (
                    <AgentPage key={`${agentPage}:${target}`} agent={agentPage} settings={settings} update={update} target={target} />
                  ) : pluginPage ? (
                    <PluginSettingsSection key={pluginPage.key} item={pluginPage} />
                  ) : tab && <SectionView target={target} section={tab} topic={topic} settings={settings} update={update} onOpen={navigate} />}
                </TabsPanel>
              </SettingQuery.Provider>
            </div>
          </div>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
}

// Entre 36rem e 48rem de janela, a lista vira uma faixa de ícones: o nome fica para o leitor de tela e para o `title`.
const RAIL_HIDDEN = "@xl/settings:@max-3xl/settings:hidden";
const RAIL_SR = "@xl/settings:@max-3xl/settings:sr-only";
const RAIL_CENTER = "@xl/settings:@max-3xl/settings:justify-center";
const attentionDot = (severity: ProblemSeverity) => (severity === "error" ? "bg-failed" : "bg-cancelled");
const attentionText = (severity: ProblemSeverity) => (severity === "error" ? "text-failed" : "text-cancelled");

/** O que se abre abaixo da área na lista: em CLIs, cada agent; nas outras, os tópicos dela. */
function subsections(section: SettingsSection, t: TFunction): (readonly [id: string, label: string])[] {
  if (section === "models") return AGENT_KINDS.map((agent) => [agent, AGENT_LABEL[agent]] as const);
  return areaTopics(section).map((id) => [id, t(`settings.topic.${id}`)] as const);
}

type PanelDef = Extract<SettingDef, { kind: "panel" }>;
type Group = { key: string; block?: SettingsBlock; defs: SettingDef[] };

/** Os blocos da página, na ordem da primeira opção de cada um. Painel sem bloco fica sozinho. */
function blockGroups(defs: readonly SettingDef[]): Group[] {
  const out: Group[] = [];
  for (const def of defs) {
    const group = def.block && out.find((item) => item.block === def.block);
    if (group) group.defs.push(def);
    else out.push({ key: def.block ?? def.id, block: def.block, defs: [def] });
  }
  return out;
}

/** As partes de um bloco: linhas seguidas dividem uma caixa, e cada painel tem a própria. */
function blockParts(defs: readonly SettingDef[]): (PanelDef | SettingDef[])[] {
  const out: (PanelDef | SettingDef[])[] = [];
  for (const def of defs) {
    const last = out.at(-1);
    if (def.kind === "panel") out.push(def);
    else if (Array.isArray(last)) last.push(def);
    else out.push([def]);
  }
  return out;
}

/** Leva a página e o foco ao título do bloco. O recuo do alto fixo vem do `scroll-padding` da página. */
function revealBlock(root: HTMLElement | null | undefined, block: string, reduced: boolean) {
  const section = root?.querySelector<HTMLElement>(`[data-settings-block="${block}"]`);
  if (!section) return;
  // O bloco de um painel só usa o título do próprio painel.
  const title = section.querySelector<HTMLElement>("h3") ?? section;
  title.tabIndex = -1;
  section.scrollIntoView({ block: "start", behavior: reduced ? "auto" : "smooth" });
  title.focus({ preventScroll: true });
}

function SectionReset({ section, topic, settings, update }: {
  section: SettingsSection;
  topic?: SettingsTopic;
  settings: UserSettings;
  update: Update;
}) {
  const { t } = useTranslation();
  // O que é de cada agent se desfaz na página dele, e não daqui.
  const defs = SETTINGS.filter((def) => def.section === section && !def.agent && (!topic || def.topic === topic));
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

function SectionView({ section, topic, settings, update, target, onOpen }: {
  onOpen: (view: string) => void;
  target?: string;
  topic?: SettingsTopic;
  section: SettingsSection;
  settings: UserSettings;
  update: Update;
}) {
  const { t } = useTranslation();
  const cefSupported = useCefRendererStatus().data?.supported ?? false;
  // O agent padrão se escolhe na lista das CLIs, e o painel do CEF só existe no app do Linux.
  const defs = SETTINGS.filter((def) => def.section === section && !def.agent && (!topic || def.topic === topic)
    && (def.id === target || !def.disabledWhen?.(settings)) && def.id !== "agent" && (def.id !== "cefRenderer" || cefSupported));
  const topicKey = topic ? `${section}/${topic}` : section;
  const showPreview = topic != null && PREVIEW_VIEWS.has(topicKey);
  const impactFallback = topic != null ? IMPACT_TOPIC_DEFAULT[topicKey] : undefined;
  const [hovered, setHovered] = useState<SettingDef | null>(null);
  useEffect(() => { setHovered(null); }, [topicKey]);
  const groups = blockGroups(defs);
  const shortcuts = groups.flatMap(({ block, defs }) => (block ? [{ block, count: defs.length }] : []));
  const showShortcuts = shortcuts.length > 1;
  const pinned = showPreview || impactFallback != null || showShortcuts;
  const page = useRef<HTMLDivElement>(null);
  const pinnedBar = useRef<HTMLDivElement>(null);
  // O alto fixo muda de altura com a largura da janela: a rolagem até uma opção ou um bloco para logo abaixo dele.
  useLayoutEffect(() => {
    const bar = pinnedBar.current;
    const scroller = bar?.closest<HTMLElement>('[role="tabpanel"]');
    if (!bar || !scroller) return;
    const fit = () => { scroller.style.scrollPaddingTop = `${bar.offsetHeight + 8}px`; };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(bar);
    return () => {
      observer.disconnect();
      scroller.style.scrollPaddingTop = "";
    };
  }, [pinned]);
  const inspect = (def: SettingDef) => (impactFallback && def.impact ? () => setHovered(def) : undefined);
  const previewCard = (
    <div className={cx(
      "bg-muted border-line flex items-center gap-3 rounded-lg border p-3 shadow-sm",
      impactFallback && "min-w-0 flex-1",
    )}>
      <AgentFace agent={settings.agent} size="md" />
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2 text-xs">
          <strong className="text-primary [font-family:var(--av-font-display)]">{AGENT_LABEL[settings.agent]}</strong>
          <span className="text-muted-fg">{t("settings.preview")}</span>
        </div>
        <p key={settings.textAnimation} className="av-text-enter av-markdown text-sm">{t("settings.sample")}</p>
      </div>
      <code className="bg-bg rounded-md px-2 py-1 font-mono text-[length:var(--av-code-font-size)] @max-3xl/settings:hidden">pnpm test</code>
    </div>
  );
  return (
    <div ref={page} className="flex flex-col gap-5">
      {pinned && (
        <div ref={pinnedBar} className="bg-bg/95 sticky -top-5 z-10 -mx-5 -mt-5 -mb-2 flex flex-col gap-2 px-5 pt-5 pb-2 backdrop-blur-sm @max-xl/settings:-top-3 @max-xl/settings:-mx-3 @max-xl/settings:-mt-3 @max-xl/settings:px-3 @max-xl/settings:pt-3">
          {showPreview && impactFallback ? (
            <div className="flex flex-col gap-3 @2xl/settings:flex-row">
              {previewCard}
              <SettingsImpactMap active={hovered} fallback={impactFallback} settings={settings} compact />
            </div>
          ) : showPreview ? previewCard : impactFallback ? (
            <SettingsImpactMap active={hovered} fallback={impactFallback} settings={settings} compact={showShortcuts} />
          ) : null}
          {showShortcuts && (
            <nav aria-label={t("settings.blockNav")} className="flex flex-wrap gap-1.5">
              {shortcuts.map(({ block, count }) => {
                const Icon = BLOCK_ICON[block];
                return (
                  <Button key={block} onClick={() => revealBlock(page.current, block, motionReduced(settings.reduceMotion))}
                    className="h-7 gap-1.5 px-2.5 text-xs shadow-none">
                    <Icon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                    <span>{t(`settings.block.${block}`)}</span>
                    <span className="text-muted-fg tabular-nums">{count}</span>
                  </Button>
                );
              })}
            </nav>
          )}
        </div>
      )}
      {section === "models" && <AgentsOverview settings={settings} update={update} onOpen={(agent) => onOpen(agentView(agent))} />}
      <div
        className="flex flex-col gap-5"
        onMouseLeave={impactFallback ? () => setHovered(null) : undefined}
      >
        {groups.map(({ key, block, defs }) => {
          // Um painel sozinho já traz o título dele; a página de um bloco só já diz do que ele trata no alto.
          const heading = block && (defs.length > 1 || defs[0]!.kind !== "panel") ? block : undefined;
          const hint = heading && BLOCK_HINT[heading];
          const headingId = `settings-block-${key}`;
          return (
            <section key={key} data-settings-block={block} aria-labelledby={heading ? headingId : undefined} className="flex flex-col gap-2">
              {heading && (
                <div className="flex flex-col gap-0.5">
                  <BlockTitle id={headingId} icon={BLOCK_ICON[heading]} title={t(`settings.block.${heading}`)}
                    hidden={groups.length === 1 && defs.every((def) => def.kind !== "panel")} />
                  {hint && <p className="text-muted-fg text-[13px]">{t(hint)}</p>}
                </div>
              )}
              <div className="flex flex-col gap-4">
                {blockParts(defs).map((part) => Array.isArray(part) ? (
                  <RowBox key={part[0]!.id} defs={part} settings={settings} update={update} onInspect={impactFallback ? setHovered : undefined} />
                ) : (
                  <div
                    key={part.id}
                    data-setting={part.id}
                    onMouseEnter={inspect(part)}
                    onFocusCapture={inspect(part)}
                    className="flex flex-col gap-3 rounded-lg data-highlight:bg-primary/10"
                  >
                    {part.manualSave && <div className="text-muted-fg text-xs">{t("settings.manualSave")}</div>}
                    {SETTINGS_PANELS[part.id]?.({ target })}
                  </div>
                ))}
              </div>
            </section>
          );
        })}
      </div>
    </div>
  );
}

function BlockTitle({ id, icon: Icon, title, hidden }: { id: string; icon?: IconComponent; title: string; hidden?: boolean }) {
  return (
    <h3 id={id} tabIndex={-1} className={hidden ? "sr-only" : "flex items-center gap-2 text-sm font-medium"}>
      {Icon && <Icon aria-hidden className="text-muted-fg size-4 shrink-0" />}
      <span><Match text={title} /></span>
    </h3>
  );
}

function RowBox({ defs, settings, update, onInspect }: {
  defs: SettingDef[];
  settings: UserSettings;
  update: Update;
  onInspect?: (def: SettingDef) => void;
}) {
  return (
    <div className="border-line divide-line flex flex-col divide-y rounded-lg border">
      {defs.map((def) => <SettingRow key={def.id} def={def} settings={settings} update={update} onInspect={onInspect} />)}
    </div>
  );
}

function SearchResults({ places, found, system, title, query, settings, update, onOpen, onOpenPlace, onOpenSystem }: {
  places: SettingsPlace[];
  onOpenPlace: (place: SettingsPlace) => void;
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

  if (places.length === 0 && found.length === 0 && system.length === 0) {
    return (
      <p role="status" className="text-muted-fg p-6 text-sm">
        {query.trim() ? t("settings.searchEmpty", { query: query.trim() }) : t("settings.emptyList")}
      </p>
    );
  }

  // Agrupa resultados na ordem das áreas e tópicos, preservando a localização legível.
  const groups: { key: string; title: string; icon: IconComponent; targetLabel: string; defs: SettingDef[] }[] = [];
  for (const area of SETTINGS_AREAS) {
    const areaDefs = found.filter((def) => def.section === area.id);
    if (areaDefs.length === 0) continue;
    if (area.topics.length === 0) {
      const label = t(`settings.tab.${area.id}`);
      groups.push({ key: area.id, title: label, icon: SECTION_ICON[area.id], targetLabel: label, defs: areaDefs });
      continue;
    }
    for (const topicId of area.topics) {
      const topicDefs = areaDefs.filter((def) => def.topic === topicId);
      if (topicDefs.length === 0) continue;
      const topicLabel = t(`settings.topic.${topicId}`);
      groups.push({
        key: `${area.id}/${topicId}`,
        title: `${t(`settings.tab.${area.id}`)} › ${topicLabel}`,
        icon: TOPIC_ICON[topicId],
        targetLabel: topicLabel,
        defs: topicDefs,
      });
    }
  }

  return (
    <div role="region" aria-label={title} className="flex flex-col gap-6">
      {places.length > 0 && (
        <section aria-labelledby="settings-search-places" className="flex flex-col gap-2">
          <h3 id="settings-search-places" className="text-sm font-medium">{t("settings.goTo")}</h3>
          <ul aria-labelledby="settings-search-places" className="border-line divide-line flex flex-col divide-y overflow-hidden rounded-lg border">
            {places.map((place) => {
              const Icon = place.block ? BLOCK_ICON[place.block] : place.topic ? TOPIC_ICON[place.topic] : SECTION_ICON[place.section];
              return (
                <li key={`${place.view}:${place.block ?? ""}`}>
                  <Button onClick={() => onOpenPlace(place)}
                    className="hover:bg-muted h-auto w-full justify-start gap-3 rounded-none border-0 bg-transparent px-4 py-2 text-left font-normal whitespace-normal shadow-none">
                    <Icon aria-hidden className="text-muted-fg size-4 shrink-0" />
                    <span className="flex min-w-0 flex-col">
                      <span className="text-sm font-medium"><Match text={place.label} /></span>
                      {place.location && <> <span className="text-muted-fg text-xs">{place.location}</span></>}
                    </span>
                  </Button>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {groups.map((group) => {
        const rows = group.defs.filter((def) => def.kind !== "panel");
        const panels = group.defs.filter((def) => def.kind === "panel");
        return (
          <div key={group.key} className="flex flex-col gap-2">
            {rows.length > 0 && (
              <section aria-labelledby={`settings-search-${group.key}`} className="flex flex-col gap-2">
                <BlockTitle id={`settings-search-${group.key}`} icon={group.icon} title={group.title} />
                <RowBox defs={rows} settings={settings} update={update} />
              </section>
            )}
            {panels.map((def) => (
              <div key={def.id} className="border-line flex items-center justify-between gap-4 rounded-lg border px-4 py-3">
                <div className="flex min-w-0 flex-col gap-0.5">
                  <span className="text-sm font-medium"><Match text={t(def.label)} /></span>
                  <span className="text-muted-fg line-clamp-2 text-[13px]">
                    {t("settings.inSection", { section: settingLocation(def, t) })}
                    {def.description && <> · <Match text={t(def.description)} /></>}
                  </span>
                </div>
                <Button onClick={() => onOpen(def)} className="shrink-0">
                  {t("settings.openSection", { section: group.targetLabel })}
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
                  {t("settings.openSection", { section: field.agent ? AGENT_LABEL[field.agent] : field.view === "system/limits" ? t("settings.topic.limits") : t("settings.topic.diagnostics") })}
                </Button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
