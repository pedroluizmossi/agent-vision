import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { api, type PluginInfo } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { useInstallError } from "@/lib/plugins";

/** O catálogo oficial; instalar é a ação `plugins.install` (`PluginAdminActionHost`), que não liga o plugin. */
export function PluginCatalog({ installed }: { installed: PluginInfo[] }) {
  const [open, setOpen] = useState(false);
  const { t } = useTranslation();
  const catalog = useQuery({
    queryKey: ["official-plugins"], queryFn: api.pluginCatalog, enabled: open, retry: false,
  });
  const installError = useInstallError();
  return <details className="rounded-md border border-line p-3 text-sm" onToggle={(e) => setOpen(e.currentTarget.open)}>
    <summary className="cursor-pointer font-medium">{t("plugins.official")}</summary>
    {catalog.isPending && <p role="status">{t("plugins.loading")}</p>}
    {(catalog.error || installError) && <p role="alert" className="text-failed">{(catalog.error ?? installError)?.message}</p>}
    {catalog.data && <p className="mt-2 text-muted-fg">{t(catalog.data.plugins.length ? "plugins.catalogHelp" : "plugins.noOfficial")}</p>}
    <ul className="divide-y divide-line">
      {catalog.data?.plugins.map((entry) => <li key={entry.id} className="flex items-center gap-3 py-3">
        <div className="min-w-0 flex-1">
          <p className="font-medium">{entry.name} · {entry.version} · {entry.runtime}</p>
          <p className="text-muted-fg">{entry.description}</p>
        </div>
        {installed.some((p) => p.id === entry.id) ?
          <span className="text-muted-fg">{t("plugins.installed")}</span> :
          <ActionButton id="plugins.install" target={{ kind: "official-plugin", entry }} noIcon />}
      </li>)}
    </ul>
  </details>;
}
