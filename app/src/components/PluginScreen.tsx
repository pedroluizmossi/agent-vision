import { lazy, Suspense } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@/api";
import { ANY_ITEM, usePluginPanel } from "@/lib/mcp-apps";
import { usePlugins } from "@/lib/plugins";
import { tauri } from "@/lib/tauri";
import { useUserSettings } from "@/lib/settings-context";
import { useProjectScope } from "@/lib/workspaces";
import { PluginPanel } from "./PluginActions";

const McpAppHost = lazy(() => import("./mcp-apps/McpAppHost"));
const NativeBrowser = lazy(() => import("./NativeBrowser"));
const WebBrowser = lazy(() => import("./NativeBrowser").then((m) => ({ default: m.WebBrowser })));

export function PluginScreen({ pluginId, screenId }: { pluginId: string; screenId: string }) {
  const { t } = useTranslation();
  const plugins = usePlugins();
  const scope = useProjectScope();
  const activeProjectId = scope.startsWith("project:") ? scope.slice(8) : undefined;
  const { nativeBrowser } = useUserSettings();
  const plugin = plugins.data?.find((p) => p.id === pluginId && p.status === "enabled");
  const screen = plugin?.actions?.find((a) => a.location === "screen" && a.id === screenId);
  const isBrowserScreen = !!(plugin?.embedded && screen?.native_browser);
  const native = !!(nativeBrowser && isBrowserScreen && tauri());
  const webBrowser = isBrowserScreen && !native;
  usePluginPanel(isBrowserScreen ? pluginId : undefined, ANY_ITEM);
  const panel = useQuery({
    queryKey: ["plugin-screen", pluginId, screenId],
    enabled: !!screen && !native && !webBrowser,
    queryFn: () => api.pluginAction(pluginId, screenId, undefined, true),
    retry: false,
  });
  if (native) return <Suspense fallback={<p className="p-6">{t("router.loadingScreen")}</p>}><NativeBrowser /></Suspense>;
  if (webBrowser) return <Suspense fallback={<p className="p-6">{t("router.loadingScreen")}</p>}><WebBrowser pluginId={pluginId} /></Suspense>;
  if (plugins.isPending || (screen && panel.isPending)) return <p className="p-6">{t("router.loadingScreen")}</p>;
  if (!screen || !panel.data) return <p className="p-6 text-failed">{panel.error?.message || t("plugins.loadError")}</p>;
  const singleApp =
    !panel.data.text &&
    Object.keys(panel.data.fields).length === 0 &&
    panel.data.blocks?.length === 1 &&
    panel.data.blocks[0].type === "mcp_app" &&
    panel.data.blocks[0].full_bleed
      ? panel.data.blocks[0]
      : null;
  if (singleApp) {
    return (
      <section className="flex h-full min-h-0 flex-col">
        <Suspense fallback={<p className="p-6">{t("router.loadingScreen")}</p>}>
          <McpAppHost
            kind="plugin"
            sourceId={pluginId}
            uri={singleApp.uri}
            title={singleApp.title || screen.label}
            projectId={activeProjectId}
            fullBleed
          />
        </Suspense>
      </section>
    );
  }
  return (
    <section className="h-full overflow-auto p-6">
      <p className="text-muted-fg text-sm">{pluginId}</p>
      <h1 className="mb-5 text-xl font-semibold">{screen.label}</h1>
      <PluginPanel key={pluginId + "/" + screenId} data={panel.data} plugin={pluginId} action={screenId} screen />
    </section>
  );
}
