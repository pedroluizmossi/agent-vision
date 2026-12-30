import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { PuzzleIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { api } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { runAction } from "@/lib/actions";
import { useInstallError, usePlugins } from "@/lib/plugins";

/** Os plugins oficiais, que já vêm com o app. Instalar aqui não liga nada: ligar passa pela aprovação, nas Configurações. */
export function OfficialPlugins({ search }: { search: string }) {
  const { t } = useTranslation();
  const catalog = useQuery({ queryKey: ["official-plugins"], queryFn: api.pluginCatalog, retry: false });
  const installed = new Set(usePlugins().data?.map((plugin) => plugin.id));
  const installError = useInstallError();
  const error = catalog.error ?? installError;
  const words = search.trim().toLowerCase();
  const list = catalog.data?.plugins.filter((entry) => `${entry.name} ${entry.description} ${entry.id}`.toLowerCase().includes(words));
  if (words && list?.length === 0) return null;
  return (
    <section aria-labelledby="store-plugins" className="flex flex-col gap-3">
      <div>
        <h2 id="store-plugins" className="text-sm font-semibold">{t("store.plugins")}</h2>
        <p className="text-muted-fg text-sm">{t("store.pluginsText")}</p>
      </div>
      {error && <p role="alert" className="text-failed text-sm">{error.message}</p>}
      {catalog.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("store.loading")}</p>}
      {list && list.length > 0 && (
        <ul aria-label={t("store.plugins")} className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(min(20rem,100%),1fr))]">
          {list.map((entry) => (
            <li key={entry.id} aria-label={entry.name} className="border-line flex flex-col gap-3 rounded-lg border bg-[var(--av-surface)] p-4">
              <div className="flex min-w-0 flex-col gap-1">
                <h3 className="flex min-w-0 items-center gap-2 text-sm font-semibold"><PuzzleIcon aria-hidden className="text-muted-fg size-4 shrink-0" /> <span className="truncate">{entry.name}</span></h3>
                <p className="text-muted-fg line-clamp-3 text-sm" title={entry.description}>{entry.description}</p>
              </div>
              <div className="mt-auto">
                {installed.has(entry.id)
                  ? <Button onClick={() => runAction("app.settings", { tab: "plugins" })}>{t("store.managePlugin")}</Button>
                  : <ActionButton id="plugins.install" target={{ kind: "official-plugin", entry }} />}
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
