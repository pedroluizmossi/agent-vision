// O cartão **Revisar e ligar**: o plugin que o agent instalou pela `av`, à vista na conversa. Nada roda até o usuário ligar, pelo mesmo diálogo
// das Configurações (`PluginAdminActionHost`).
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { CheckIcon, PuzzleIcon } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { api, type PluginInfo } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { CodeBlock } from "@/components/Content";
import { useSystem } from "@/lib/daemon";
import { bytes } from "@/lib/format";
import { languageOf } from "@/lib/permissions";
import { PLUGINS_KEY, scopeLabel, useApiScopes, usePlugins } from "@/lib/plugins";

/** `id`: o plugin que a saída da `av` citou. */
export function PluginReview({ id }: { id: string }) {
  const { t } = useTranslation();
  const plugins = usePlugins();
  const windows = useSystem(true).data?.windows_plugin_trust === true;
  const scopes = useApiScopes().data;
  const [code, setCode] = useState(false);
  // A instalação muda a pasta sem aviso no barramento: o cartão que chega relê a lista.
  const { refetch } = plugins;
  useEffect(() => void refetch(), [refetch]);
  const plugin = plugins.data?.find((p) => p.id === id && !p.embedded);
  const manifest = plugin?.manifest;
  const name = manifest?.name ?? id;
  const asks = manifest && [
    manifest.permissions.network && t("plugins.approve.networkOn"),
    ...manifest.permissions.scopes.map((scope) => scopeLabel(t, scope, scopes)),
  ].filter(Boolean).join(" · ");

  return (
    <section
      aria-label={t("pluginReview.label", { name })}
      className="border-line bg-muted/40 my-1 flex flex-col gap-2 rounded-lg border px-3 py-2 text-sm"
    >
      <div className="flex min-w-0 items-center gap-2">
        <PuzzleIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <span className="min-w-0 flex-1 truncate font-medium">
          {t(plugin?.status === "needs_approval" ? "pluginReview.titleChanged" : "pluginReview.title", { name })}
        </span>
        {plugin?.status === "enabled" && (
          <span className="text-completed flex shrink-0 items-center gap-1 text-xs">
            <CheckIcon aria-hidden className="size-3.5" />
            {t("pluginReview.on")}
          </span>
        )}
      </div>
      {plugins.data && !plugin && <p className="text-muted-fg text-xs">{t("pluginReview.gone")}</p>}
      {plugin?.status === "invalid" && (
        <p role="alert" className="text-failed text-xs break-words whitespace-pre-line">{t("plugins.invalidError", { error: plugin.error ?? "" })}</p>
      )}
      {manifest?.description && <p className="whitespace-pre-line">{manifest.description}</p>}
      {manifest && <p className="text-muted-fg text-xs">{asks ? t("pluginReview.asks", { list: asks }) : t("pluginReview.asksNothing")}</p>}
      {plugin && windows && plugin.status !== "enabled" && <p className="text-failed text-xs">{t("pluginReview.windows")}</p>}
      {plugin && manifest && (
        <div className="flex flex-wrap gap-2">
          {plugin.status !== "enabled" && (
            <ActionButton id="plugins.approve" target={{ kind: "plugin", plugin }} className="bg-primary text-primary-fg border-primary h-7 px-2 text-xs">
              {t("pluginReview.review")}
            </ActionButton>
          )}
          <Button className="h-7 px-2 text-xs" aria-expanded={code} onClick={() => setCode(!code)}>
            {t(code ? "pluginReview.hideCode" : "pluginReview.code")}
          </Button>
        </div>
      )}
      {code && plugin && <PluginCode plugin={plugin} refresh={() => void refetch()} />}
    </section>
  );
}

/** Os arquivos da pasta instalada, que é o que vai rodar, e não os da pasta em que o agent escreveu. */
function PluginCode({ plugin, refresh }: { plugin: PluginInfo; refresh: () => void }) {
  const { t } = useTranslation();
  const source = useQuery({
    queryKey: [...PLUGINS_KEY, plugin.id, "source", plugin.digest ?? ""],
    queryFn: () => api.pluginSource(plugin.id),
    retry: false,
  });
  const [open, setOpen] = useState<string | null>(null);
  // A pasta mudou depois de a lista ser lida: sem reler, o diálogo ofereceria um conteúdo e o código seria de outro.
  const stale = !!source.data && !!plugin.digest && source.data.digest !== plugin.digest;
  useEffect(() => { if (stale) refresh(); }, [stale, refresh]);
  if (source.error) return <p role="alert" className="text-failed text-xs">{source.error.message}</p>;
  if (!source.data) return null;
  return (
    <ul aria-label={t("pluginReview.files")} className="flex flex-col gap-1">
      {source.data.files.map((file) => (
        <li key={file.path} className="flex min-w-0 flex-col gap-1 text-xs">
          {file.text === undefined ? (
            <span className="text-muted-fg flex gap-2 px-1">
              <span className="min-w-0 truncate font-mono">{file.link === undefined ? file.path : `${file.path} → ${file.link}`}</span>
              <span className="shrink-0">{t("pluginReview.notText", { size: bytes(file.bytes) })}</span>
            </span>
          ) : (
            <button type="button" aria-expanded={open === file.path} onClick={() => setOpen(open === file.path ? null : file.path)}
              className="hover:bg-muted flex gap-2 rounded px-1 text-start">
              <span className="min-w-0 truncate font-mono">{file.path}</span>
              <span className="text-muted-fg shrink-0">{bytes(file.bytes)}</span>
            </button>
          )}
          {open === file.path && file.text !== undefined && <CodeBlock value={file.text} language={languageOf(file.path)} label={file.path} />}
        </li>
      ))}
      {source.data.truncated && <li className="text-muted-fg text-xs">{t("pluginReview.truncated")}</li>}
    </ul>
  );
}
