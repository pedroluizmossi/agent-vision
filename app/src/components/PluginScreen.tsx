import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@/api";
import { usePlugins } from "@/lib/plugins";
import { PluginPanel } from "./PluginActions";

export function PluginScreen({ pluginId, screenId }: { pluginId: string; screenId: string }) {
  const { t } = useTranslation();
  const plugins = usePlugins();
  const screen = plugins.data?.find((p) => p.id === pluginId && p.status === "enabled")
    ?.actions?.find((a) => a.location === "screen" && a.id === screenId);
  const panel = useQuery({
    queryKey: ["plugin-screen", pluginId, screenId],
    enabled: !!screen,
    queryFn: () => api.pluginAction(pluginId, screenId, undefined, true),
    retry: false,
  });
  if (plugins.isPending || (screen && panel.isPending)) return <p className="p-6">{t("router.loadingScreen")}</p>;
  if (!screen || !panel.data) return <p className="p-6 text-failed">{panel.error?.message || t("plugins.loadError")}</p>;
  return (
    <section className="h-full overflow-auto p-6">
      <p className="text-muted-fg text-sm">{pluginId}</p>
      <h1 className="mb-5 text-xl font-semibold">{screen.label}</h1>
      <PluginPanel key={pluginId + "/" + screenId} data={panel.data} plugin={pluginId} action={screenId} screen />
    </section>
  );
}
