import { createContext, lazy, Suspense, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { CalendarIcon, ListChecksIcon, NotebookIcon, TimerIcon, type LucideIcon, PanelRightOpenIcon, PuzzleIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { api } from "@/api";
import { usePlugins } from "@/lib/plugins";
import { useActionHandler } from "@/lib/actions";
import { toolWindows } from "@/lib/tool-windows";
import { count } from "@/lib/format";
import { defineControl } from "@/lib/control-actions";

const dockAction = defineControl("pluginWindows.dock", "plugins.dock");
const activateAction = defineControl("pluginWindows.activate", "contextMenu.actions");


export const pluginIcons = { list_checks: ListChecksIcon, notebook: NotebookIcon, timer: TimerIcon, calendar: CalendarIcon, puzzle: PuzzleIcon };
export type PluginStripe = { key: string; label: string; icon: LucideIcon; selected: boolean; show: () => void };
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

/** Uma posição do workbench compartilhada pelas telas autorizadas, sem persistir conteúdo de plugins. */
export function usePluginWindows() {
  const { t } = useTranslation();
  const { data } = usePlugins();
  const [active, setActive] = useState("");
  const screens = (data ?? []).flatMap((plugin) => plugin.status !== "enabled" ? [] :
    (plugin.actions ?? []).filter((a) => a.location === "screen")
      .map((a) => ({ ...a, Icon: pluginIcons[a.icon ?? "puzzle"], plugin: plugin.id, key: plugin.id + "/" + a.id, title: plugin.id + " · " + a.label })));
  const links = screens.filter((a) => a.sidebar);
  const windows = screens.filter((a) => a.window);
  const selected = windows.find((a) => a.key === active) ?? windows[0];
  useActionHandler("view.togglePluginWindow", () => toolWindows.toggle("plugins", { focus: true }), () => !!selected);
  return {
    navigation: screens.filter((a) => a.navigation),
    stripes: windows.map((a) => ({
      key: a.key, label: a.title, icon: a.Icon, selected: selected === a,
      show: () => { setActive(a.key); toolWindows.show("plugins", { focus: true }); },
    })),
    links: links.length ? (
      <nav className="max-h-[30%] shrink-0 overflow-auto border-b border-line p-2" aria-label={t("plugins.window")}>
        {links.map((a) => <div key={a.key} className="flex items-center gap-1">
          <Link className="flex min-w-0 flex-1 items-center gap-2 rounded-md p-2 text-sm no-underline hover:bg-muted aria-[current=page]:bg-muted"
            to="/plugins/$pluginId/$screenId" params={{ pluginId: a.plugin, screenId: a.id }} title={a.title}>
            <a.Icon aria-hidden className="size-4 shrink-0 text-muted-fg" />
            <span className="min-w-0 flex-1 truncate">{a.label}</span>
            {a.badge && <Badge plugin={a.plugin} id={a.id} />}
          </Link>
          {a.window && <Button aria-label={t("plugins.dock", { label: a.label })} {...dockAction.button(() => {
            setActive(a.key);
            toolWindows.show("plugins", { focus: true });
          })}><PanelRightOpenIcon aria-hidden className="size-4" /></Button>}
        </div>)}
      </nav>
    ) : null,
    panel: selected ? (
      <div className="flex h-full min-h-0 flex-col">
        {windows.length > 1 && <div className="flex gap-1 overflow-auto border-b border-line p-2">
          {windows.map((a) => <Button key={a.key} title={a.title} aria-pressed={selected.key === a.key}
            className="shrink-0 aria-pressed:bg-muted" {...activateAction.button(() => setActive(a.key))}>{a.label}</Button>)}
        </div>}
        <Suspense fallback={null}><Screen pluginId={selected.plugin} screenId={selected.id} /></Suspense>
      </div>
    ) : null,
  };
}
