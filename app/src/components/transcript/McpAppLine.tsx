import { useTranslation } from "react-i18next";
import { PanelRightOpenIcon, PuzzleIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { pluginIcons } from "@/components/PluginWindows";
import { type InlineMcpApp, openMcpAppInSidePanel, resultItem, useItemPlace } from "@/lib/mcp-apps";
import { usePlugins } from "@/lib/plugins";

/** O que o agent fez num item de um plugin, em uma linha: a interface fica no painel dele, que se atualiza sozinho. */
export function McpAppLine({ app, count }: { app: InlineMcpApp; count: number }) {
  const { t } = useTranslation();
  const screen = usePlugins().data?.find((p) => p.id === app.sourceId)?.actions?.find((a) => a.location === "screen" && a.window);
  const place = useItemPlace(app.sourceId, resultItem(app.toolResult));
  const Icon = pluginIcons[screen?.icon ?? "puzzle"] ?? PuzzleIcon;
  const title = app.title || screen?.label || app.sourceId;
  return (
    <div className="border-line bg-muted/30 flex min-h-9 items-center gap-2 rounded-md border px-3 py-1 text-xs">
      <Icon aria-hidden className="text-muted-fg size-4 shrink-0" />
      <span className="min-w-0 truncate font-medium">{title}</span>
      <span className="text-muted-fg shrink-0">
        {t("plugins.mcpApp.actions", { count })}{place === "here" && ` · ${t("plugins.mcpApp.inPanel")}`}
      </span>
      {place !== "here" && (
        <Button className="ms-auto shrink-0" aria-label={`${t(place === "other" ? "plugins.mcpApp.see" : "plugins.mcpApp.open")}: ${title}`}
          onClick={() => openMcpAppInSidePanel(app.sourceId, app.toolResult)}>
          <PanelRightOpenIcon aria-hidden className="size-3.5" />
          {/* Num `span`: com o texto solto, o ui-sdk tomaria o botão por um só de ícone, pelo `aria-label`. */}
          <span>{t(place === "other" ? "plugins.mcpApp.see" : "plugins.mcpApp.open")}</span>
        </Button>
      )}
    </div>
  );
}
