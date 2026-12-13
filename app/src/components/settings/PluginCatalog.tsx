import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { api, type PluginInfo } from "@/api";
import { PLUGINS_KEY } from "@/lib/plugins";
import { defineControl } from "@/lib/control-actions";

const installAction = defineControl("pluginCatalog.install", "plugins.install");


export function PluginCatalog({ installed }: { installed: PluginInfo[] }) {
  const [open, setOpen] = useState(false);
  const { t } = useTranslation();
  const client = useQueryClient();
  const catalog = useQuery({
    queryKey: ["official-plugins"], queryFn: api.pluginCatalog, enabled: open, retry: false,
  });
  const install = useMutation({
    mutationFn: api.installOfficialPlugin,
    onSuccess: async () => { await client.invalidateQueries({ queryKey: PLUGINS_KEY }); },
  });
  return <details className="rounded-md border border-line p-3 text-sm" onToggle={(e) => setOpen(e.currentTarget.open)}>
    <summary className="cursor-pointer font-medium">{t("plugins.official")}</summary>
    {catalog.isPending && <p role="status">{t("plugins.loading")}</p>}
    {(catalog.error || install.error) && <p role="alert" className="text-failed">{(catalog.error ?? install.error)?.message}</p>}
    {catalog.data && <p className="mt-2 text-muted-fg">{t(catalog.data.plugins.length ? "plugins.catalogHelp" : "plugins.noOfficial")}</p>}
    <ul className="divide-y divide-line">
      {catalog.data?.plugins.map((entry) => <li key={entry.id} className="flex items-center gap-3 py-3">
        <div className="min-w-0 flex-1">
          <p className="font-medium">{entry.name} · {entry.version} · {entry.runtime}</p>
          <p className="text-muted-fg">{entry.description}</p>
        </div>
        {installed.some((p) => p.id === entry.id) ?
          <span className="text-muted-fg">{t("plugins.installed")}</span> :
          <Button {...installAction.button(() => install.mutate(entry.id), { disabled: install.isPending })}>{t("plugins.install")}</Button>}
      </li>)}
    </ul>
  </details>;
}
