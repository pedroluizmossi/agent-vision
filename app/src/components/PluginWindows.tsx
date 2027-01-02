import { createContext, lazy, Suspense, useEffect, useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { preloadEditor } from "@/lib/preload-editor";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { CalendarIcon, GlobeIcon, ListChecksIcon, NotebookIcon, TimerIcon, type LucideIcon, PencilRulerIcon, PuzzleIcon, FilesIcon, GitBranchIcon, SearchIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { api, type PluginAction } from "@/api";
import { usePlugins } from "@/lib/plugins";
import { useActionHandler } from "@/lib/actions";
import { useUserSettings } from "@/lib/settings-context";
import { PLUGIN_WINDOW, isVisible, screenAnchor, toolWindows, useLayout, type Anchor, type Layout, type PluginHomeId, type PluginWindowId } from "@/lib/tool-windows";
import { subscribePluginWindowOpen } from "@/lib/mcp-apps";
import { count } from "@/lib/format";
import type { UserSettings } from "@/lib/user-settings";
import type { PluginNavItem } from "./PluginNav";
import { PluginStack } from "./PluginStack";

export const pluginIcons = {
  list_checks: ListChecksIcon, notebook: NotebookIcon, timer: TimerIcon, calendar: CalendarIcon, puzzle: PuzzleIcon, globe: GlobeIcon,
  pencil_ruler: PencilRulerIcon, files: FilesIcon, git_branch: GitBranchIcon, search: SearchIcon,
};
/** O lado que a tela pede (`side` no manifesto), onde ela fica até o usuário a mover. */
const homeOf = (a: PluginAction): PluginHomeId => (a.side === "left" ? "pluginsLeft" : "plugins");
/** Lida do layout de agora, e não do último desenho: quem acabou de ser movida já conta no lugar novo. */
const windowOf = (a: PluginScreenEntry, layout: Layout = toolWindows.get()): PluginWindowId => PLUGIN_WINDOW[screenAnchor(layout, { key: a.key, home: homeOf(a) })];
/** Muda a tela de lugar. `stripe` e `index` são os de `toolWindows.move`; `open` a mostra no lugar novo. */
export type PlaceScreen = (anchor: Anchor, options?: { index?: number; stripe?: readonly string[]; open?: boolean }) => void;
export type PluginStripe = { key: string; home: PluginHomeId; window: PluginWindowId; label: string; icon: LucideIcon; selected: boolean; badge: boolean; show: () => void; hide: () => void;
  /** Junta a tela às que já estão abertas na janela; `undefined` quando não há a que juntar. */
  join?: () => void;
  place: PlaceScreen;
  nav: PluginNavItem };
export const PluginStripes = createContext<PluginStripe[]>([]);

const Screen = lazy(() => import("./PluginScreen").then((m) => ({ default: m.PluginScreen })));

/** O contador de uma tela de plugin (`badge` no manifesto), com um pedido só para todos os lugares que o mostram. */
export function usePluginBadge(key: string | undefined): number {
  const [plugin, id] = (key ?? "").split("/");
  const { data } = useQuery({
    queryKey: ["plugin-badge", plugin, id],
    queryFn: async () => (await api.pluginAction(plugin!, id!, undefined, true)).badge ?? null,
    enabled: !!key, refetchInterval: 30_000, retry: false, gcTime: 0,
  });
  return data ?? 0;
}

/** O contador no canto do ícone do menu do topo. */
export function PluginNavBadge({ screen }: { screen: string }) {
  const value = usePluginBadge(screen);
  return value > 0 ? <span className="rounded-pill bg-muted px-1 text-[0.625rem] leading-4 tabular-nums">{badgeText(value)}</span> : null;
}

export const badgeText = (value: number) => (value > 99 ? "99+" : count(value));

/** Sem as barras das janelas, que têm um botão por plugin, a troca entre eles fica na própria janela. */
function WindowSwitch({ windows, isOpen, toggle }: { windows: PluginScreenEntry[]; isOpen: (a: PluginScreenEntry) => boolean; toggle: (a: PluginScreenEntry) => void }) {
  const { toolWindowStripes } = useUserSettings();
  if (toolWindowStripes || windows.length < 2) return null;
  return (
    <div className="flex gap-1 overflow-auto border-b border-line p-2">
      {windows.map((a) => <Button key={a.key} title={a.title} aria-pressed={isOpen(a)}
        className="shrink-0 aria-pressed:bg-muted" onClick={() => toggle(a)}>{a.label}</Button>)}
    </div>
  );
}

/** O que está gravado pode ter sido mexido à mão ou vir de outra versão. */
const chosenAt = (stored: Partial<Record<PluginWindowId, string[]>> | null, id: PluginWindowId) => (Array.isArray(stored?.[id]) ? stored[id] : []);

export type PluginScreenEntry = PluginAction & { Icon: LucideIcon; plugin: string; /** Alcança arquivos: dela se abre o editor. */ files: boolean; key: string; title: string; nav: PluginNavItem };

/**
 * Uma janela por posição do workbench, usada pelas telas que estão nela: o manifesto dá o lado inicial, e o usuário move cada uma. Abrir uma troca a que estava ali; duas só
 * ficam juntas quando o usuário arrasta o botão de uma para cima da outra (`join`), e seguem juntas até ele fechar uma delas.
 * Guarda só quais estão abertas, nunca o conteúdo delas; sem escolha, abre a primeira. `pluginNav` é a escolha do
 * usuário sobre o menu do topo; sem escolha, ficam lá as telas com `navigation` no manifesto e as que não têm botão na faixa das
 * janelas (ou todas, com as faixas desligadas): sem isso, só a paleta as abriria.
 */
export function usePluginWindows({ pluginNav, toolWindowStripes }: UserSettings, updateSettings: (patch: Partial<UserSettings>) => void) {
  const { data } = usePlugins();
  const [stored, setStored] = usePersistentState<Partial<Record<PluginWindowId, string[]>>>("av.layout.pluginWindows", {});
  const screens = useMemo(() => (data ?? []).flatMap((plugin) => plugin.status !== "enabled" ? [] :
    (plugin.actions ?? []).filter((a) => a.location === "screen").map((a): PluginScreenEntry => {
      const key = `${plugin.id}/${a.id}`;
      const Icon = pluginIcons[a.icon ?? "puzzle"] ?? PuzzleIcon;
      const byDefault = !!a.navigation || ((!!a.sidebar || !!a.window) && !(toolWindowStripes && a.window));
      const setOnTop = (on: boolean) => {
        const { [key]: _, ...others } = pluginNav;
        // Igual ao padrão, não é escolha: some da preferência.
        updateSettings({ pluginNav: on === byDefault ? others : { ...others, [key]: on } });
      };
      return { ...a, Icon, plugin: plugin.id, files: !!plugin.approved?.scopes.some((scope) => scope.startsWith("files:")), key, title: plugin.id + " · " + a.label,
        nav: { label: a.label, icon: Icon, onTop: pluginNav[key] ?? byDefault, setOnTop } };
    })), [data, pluginNav, toolWindowStripes, updateSettings]);
  const layout = useLayout();
  const windows = screens.filter((a) => a.window);
  const at = (id: PluginWindowId, where?: Layout) => {
    const own = windows.filter((a) => windowOf(a, where) === id);
    const among = (keys: string[]) => own.filter((a) => keys.includes(a.key));
    const chosen = among(chosenAt(stored, id));
    // Um layout antigo pode ter a escolha guardada na janela de outra posição.
    const open = chosen.length ? chosen : among(Object.values(PLUGIN_WINDOW).flatMap((other) => chosenAt(stored, other)));
    return { own, open: open.length ? open : own.slice(0, 1) };
  };
  const browsing = Object.values(PLUGIN_WINDOW).some((id) => isVisible(layout, id) && at(id).open.some((a) => a.files));
  useEffect(() => { if (browsing) preloadEditor(); }, [browsing]);
  const show = (a: PluginScreenEntry) => {
    const id = windowOf(a);
    // Já escolhida, sozinha ou junto de outra: a janela volta como estava.
    if (!at(id).open.includes(a)) setStored((current) => ({ ...current, [id]: [a.key] }));
    toolWindows.show(id, { focus: true });
  };
  const join = (a: PluginScreenEntry) => {
    const id = windowOf(a);
    const visible = at(id).open.map((o) => o.key);
    setStored((current) => ({ ...current, [id]: [...visible.filter((key) => key !== a.key), a.key] }));
    toolWindows.show(id, { focus: true });
  };
  const hide = (a: PluginScreenEntry) => {
    const id = windowOf(a);
    const visible = at(id).open.map((o) => o.key);
    // A última fecha a janela e continua escolhida: reabrir a traz de volta.
    if (visible.length < 2) return toolWindows.hide(id);
    // Parte do que está à vista: a escolha pode estar gravada na janela de outra posição (layout antigo ou restaurado).
    setStored((current) => ({ ...current, [id]: visible.filter((key) => key !== a.key) }));
  };
  const place = (a: PluginScreenEntry): PlaceScreen => (anchor, { index, stripe, open = false } = {}) => {
    const from = windowOf(a);
    const to = PLUGIN_WINDOW[anchor];
    const keys = (id: PluginWindowId) => at(id).open.map((o) => o.key).filter((key) => key !== a.key);
    const wasOpen = at(from).open.includes(a) && isVisible(toolWindows.get(), from);
    const [left, there] = [keys(from), keys(to)];
    toolWindows.move(a.key, anchor, index, stripe);
    if (from === to) return open ? show(a) : undefined;
    // Aberta, ela continua aberta no lugar novo; as que dividiam a janela com ela ficam onde estavam.
    setStored((current) => ({ ...current, [from]: left, [to]: open || wasOpen ? [a.key] : there }));
    if (wasOpen && !left.length) toolWindows.hide(from);
    if (open || wasOpen) toolWindows.show(to, { focus: open });
  };
  /** Os ícones mudaram de lugar em outra janela: o que estava aberto aqui segue aberto no lado novo, a não ser que ele já esteja ocupado. */
  const follow = (before: Layout) => {
    const moved = windows.filter((a) => windowOf(a, before) !== windowOf(a));
    const open = (id: PluginWindowId) => (isVisible(before, id) ? at(id, before).open : []);
    const arriving = moved.filter((a) => open(windowOf(a, before)).includes(a));
    if (!arriving.length) return;
    const chosen: Partial<Record<PluginWindowId, string[]>> = {};
    const show: PluginWindowId[] = [];
    const hide: PluginWindowId[] = [];
    for (const [anchor, id] of Object.entries(PLUGIN_WINDOW) as [Anchor, PluginWindowId][]) {
      const stayed = open(id).filter((a) => !arriving.includes(a)).map((a) => a.key);
      const came = arriving.filter((a) => windowOf(a) === id).map((a) => a.key);
      const taken = toolWindows.get().visible[anchor];
      if (stayed.length) chosen[id] = stayed;
      else if (came.length && (!taken || taken === id)) {
        chosen[id] = came;
        show.push(id);
      } else if (taken === id) hide.push(id);
    }
    setStored((current) => ({ ...current, ...chosen }));
    for (const id of hide) toolWindows.hide(id);
    for (const id of show) toolWindows.show(id);
  };
  useEffect(() => toolWindows.onArrived(follow));
  useEffect(() => subscribePluginWindowOpen((pluginId) => {
    const target = windows.find((w) => w.plugin === pluginId);
    if (target) show(target);
  }), [windows, stored]);
  useActionHandler("view.togglePluginWindow", () => toolWindows.toggle("plugins", { focus: true }), () => !!at("plugins").own.length);
  useActionHandler("view.togglePluginWindowLeft", () => toolWindows.toggle("pluginsLeft", { focus: true }), () => !!at("pluginsLeft").own.length);
  useActionHandler("view.togglePluginWindowBottom", () => toolWindows.toggle("pluginsBottom", { focus: true }), () => !!at("pluginsBottom").own.length);
  const panel = (id: PluginWindowId) => {
    const { own, open } = at(id);
    const isOpen = (a: PluginScreenEntry) => open.includes(a);
    return open.length ? (
      <div className="flex h-full min-h-0 flex-col">
        <WindowSwitch windows={own} isOpen={isOpen} toggle={(a) => (isOpen(a) && open.length > 1 ? hide(a) : show(a))} />
        <PluginStack id={id} screens={open} hide={hide}
          render={(a) => <Suspense fallback={null}><Screen pluginId={a.plugin} screenId={a.id} /></Suspense>} />
      </div>
    ) : null;
  };
  return {
    navigation: screens.filter((a) => a.nav.onTop),
    stripes: windows.map((a): PluginStripe => ({
      key: a.key, home: homeOf(a), place: place(a), label: a.title, icon: a.Icon, window: windowOf(a), selected: at(windowOf(a)).open.includes(a), badge: !!a.badge, nav: a.nav,
      show: () => show(a), hide: () => hide(a),
      join: isVisible(layout, windowOf(a)) && !at(windowOf(a)).open.includes(a) ? () => join(a) : undefined,
    })),
    panels: { plugins: panel("plugins"), pluginsLeft: panel("pluginsLeft"), pluginsBottom: panel("pluginsBottom") },
  };
}
