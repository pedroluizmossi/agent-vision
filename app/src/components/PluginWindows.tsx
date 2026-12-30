import { createContext, lazy, Suspense, useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { CalendarIcon, GlobeIcon, ListChecksIcon, NotebookIcon, TimerIcon, type LucideIcon, PanelRightOpenIcon, PencilRulerIcon, PuzzleIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { api, type PluginAction } from "@/api";
import { usePlugins } from "@/lib/plugins";
import { useActionHandler } from "@/lib/actions";
import { useUserSettings } from "@/lib/settings-context";
import { toolWindows } from "@/lib/tool-windows";
import { subscribePluginWindowOpen } from "@/lib/mcp-apps";
import { count } from "@/lib/format";
import type { UserSettings } from "@/lib/user-settings";
import { PluginNavMenu, usePluginNavDrag, type PluginNavItem } from "./PluginNav";

export const pluginIcons = {
  list_checks: ListChecksIcon, notebook: NotebookIcon, timer: TimerIcon, calendar: CalendarIcon, puzzle: PuzzleIcon, globe: GlobeIcon,
  pencil_ruler: PencilRulerIcon,
};
export type PluginStripe = { key: string; label: string; icon: LucideIcon; selected: boolean; show: () => void; nav: PluginNavItem };
export const PluginStripes = createContext<PluginStripe[]>([]);

const Screen = lazy(() => import("./PluginScreen").then((m) => ({ default: m.PluginScreen })));

function Badge({ plugin, id }: { plugin: string; id: string }) {
  const { data } = useQuery({
    queryKey: ["plugin-badge", plugin, id],
    queryFn: async () => (await api.pluginAction(plugin, id, undefined, true)).badge ?? null,
    refetchInterval: 30_000, retry: false, gcTime: 0,
  });
  return data == null ? null : <span className="rounded-pill bg-muted px-2 text-xs tabular-nums">{count(data)}</span>;
}

/** Sem as barras das janelas, que têm um botão por plugin, a troca entre eles fica na própria janela. */
function WindowSwitch({ windows, selected, show }: { windows: { key: string; title: string; label: string }[]; selected: string; show: (key: string) => void }) {
  const { toolWindowStripes } = useUserSettings();
  if (toolWindowStripes || windows.length < 2) return null;
  return (
    <div className="flex gap-1 overflow-auto border-b border-line p-2">
      {windows.map((a) => <Button key={a.key} title={a.title} aria-pressed={selected === a.key}
        className="shrink-0 aria-pressed:bg-muted" onClick={() => show(a.key)}>{a.label}</Button>)}
    </div>
  );
}

type PluginScreenEntry = PluginAction & { Icon: LucideIcon; plugin: string; key: string; title: string; nav: PluginNavItem };

/** Os links da lateral. Arrastar um até o cabeçalho o põe no menu do topo. */
function PluginLinks({ links, dock }: { links: PluginScreenEntry[]; dock: (key: string) => void }) {
  const { t } = useTranslation();
  const drag = usePluginNavDrag((key) => links.find((a) => a.key === key)?.nav);
  return (
    <nav {...drag} className="max-h-[30%] shrink-0 overflow-auto border-b border-line p-2" aria-label={t("plugins.window")}>
      {links.map((a) => <div key={a.key} className="flex items-center gap-1">
        <PluginNavMenu item={a.nav}>
          <Link className="flex min-w-0 flex-1 items-center gap-2 rounded-md p-2 text-sm no-underline hover:bg-muted aria-[current=page]:bg-muted"
            data-plugin-link={a.key} draggable={false}
            to="/plugins/$pluginId/$screenId" params={{ pluginId: a.plugin, screenId: a.id }} title={a.title}>
            <a.Icon aria-hidden className="size-4 shrink-0 text-muted-fg" />
            <span className="min-w-0 flex-1 truncate">{a.label}</span>
            {a.badge && <Badge plugin={a.plugin} id={a.id} />}
          </Link>
        </PluginNavMenu>
        {a.window && <Button aria-label={t("plugins.dock", { label: a.label })} onClick={() => dock(a.key)}><PanelRightOpenIcon aria-hidden className="size-4" /></Button>}
      </div>)}
    </nav>
  );
}

/**
 * Uma posição do workbench compartilhada pelas telas autorizadas, sem persistir conteúdo de plugins. `pluginNav` é a escolha do
 * usuário sobre o menu do topo; sem escolha, vale o `navigation` do manifesto.
 */
export function usePluginWindows(pluginNav: UserSettings["pluginNav"], updateSettings: (patch: Partial<UserSettings>) => void) {
  const { data } = usePlugins();
  const [active, setActive] = useState("");
  const screens = useMemo(() => (data ?? []).flatMap((plugin) => plugin.status !== "enabled" ? [] :
    (plugin.actions ?? []).filter((a) => a.location === "screen").map((a): PluginScreenEntry => {
      const key = `${plugin.id}/${a.id}`;
      const Icon = pluginIcons[a.icon ?? "puzzle"] ?? PuzzleIcon;
      const setOnTop = (on: boolean) => {
        const { [key]: _, ...others } = pluginNav;
        // Igual ao manifesto, não é escolha: some da preferência.
        updateSettings({ pluginNav: on === !!a.navigation ? others : { ...others, [key]: on } });
      };
      return { ...a, Icon, plugin: plugin.id, key, title: plugin.id + " · " + a.label,
        nav: { label: a.label, icon: Icon, onTop: pluginNav[key] ?? !!a.navigation, setOnTop } };
    })), [data, pluginNav, updateSettings]);
  // Memoizado: vai como propriedade para a barra de projetos, que só se redesenha quando ele muda.
  const links = useMemo(() => {
    const links = screens.filter((a) => a.sidebar);
    return links.length ? (
      <PluginLinks links={links} dock={(key) => {
        setActive(key);
        toolWindows.show("plugins", { focus: true });
      }} />
    ) : null;
  }, [screens]);
  const windows = screens.filter((a) => a.window);
  const selected = windows.find((a) => a.key === active) ?? windows[0];
  useEffect(() => subscribePluginWindowOpen((pluginId) => {
    const target = windows.find((w) => w.plugin === pluginId);
    if (!target) return;
    setActive(target.key);
    toolWindows.show("plugins", { focus: true });
  }), [windows]);
  useActionHandler("view.togglePluginWindow", () => toolWindows.toggle("plugins", { focus: true }), () => !!selected);
  return {
    navigation: screens.filter((a) => a.nav.onTop),
    stripes: windows.map((a) => ({
      key: a.key, label: a.title, icon: a.Icon, selected: selected === a, nav: a.nav,
      show: () => { setActive(a.key); toolWindows.show("plugins", { focus: true }); },
    })),
    links,
    panel: selected ? (
      <div className="flex h-full min-h-0 flex-col">
        <WindowSwitch windows={windows} selected={selected.key} show={setActive} />
        <Suspense fallback={null}><Screen pluginId={selected.plugin} screenId={selected.id} /></Suspense>
      </div>
    ) : null,
  };
}
