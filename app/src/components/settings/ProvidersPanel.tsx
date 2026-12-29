import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { ChevronDownIcon } from "lucide-react";
import type { PluginInfo, Provider } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { PluginConfigForm } from "@/components/settings/PluginConfigForm";
import { PluginHealth } from "@/components/settings/PluginHealth";
import { cx } from "@/lib/cx";
import { runAction } from "@/lib/actions";
import { usePluginOpError, usePlugins } from "@/lib/plugins";
import { useProviders } from "@/lib/providers";
import { sourceBrand } from "@/lib/work-item-sources";

/**
 * Os provedores ligados ao app (`GET /api/providers`): o que cada um atende, o login dele e a configuração, que é a do
 * plugin. Nenhum serviço tem tela própria: um provedor novo aparece aqui com o que declara.
 */
export function ProvidersPanel() {
  const { t } = useTranslation();
  const providers = useProviders();
  const plugins = usePlugins();
  if (!providers.data || !plugins.data) {
    const error = providers.error ?? plugins.error;
    return (
      <p role="status" className={cx("text-sm", error ? "text-failed" : "text-muted-fg")}>
        {error ? error.message : t("integrations.loading")}
      </p>
    );
  }
  return (
    <div className="flex flex-col gap-3">
      <p className="text-muted-fg text-sm">{t("integrations.description")}</p>
      {providers.data.map((provider) => {
        const plugin = plugins.data.find((p) => p.id === provider.plugin);
        return plugin && <ProviderCard key={provider.id} provider={provider} plugin={plugin} />;
      })}
      <p className="text-muted-fg text-sm">
        {t("integrations.pluginSources")}{" "}
        <Button className="h-auto px-2 py-1 text-xs" onClick={() => runAction("app.settings", { tab: "plugins" })}>
          {t("integrations.openPlugins")}
        </Button>
      </p>
    </div>
  );
}

function ProviderCard({ provider, plugin }: { provider: Provider; plugin: PluginInfo }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const error = usePluginOpError(plugin.id);
  const id = `settings-provider-${provider.id}`;
  const target = { kind: "plugin" as const, plugin };
  const { cli } = provider;
  return (
    <section aria-labelledby={id} data-brand={sourceBrand(provider.id)} className="border-line flex flex-col gap-3 rounded-lg border p-3">
      <div className="flex flex-wrap items-center gap-2">
        <h3 id={id} className="text-brand text-sm font-semibold">{provider.label}</h3>
        <span className="text-muted-fg text-xs">{t(provider.enabled ? "plugins.status.enabled" : "plugins.status.disabled")}</span>
        <div className="ms-auto flex flex-wrap gap-2">
          {plugin.has_settings && (
            <Button aria-expanded={open} aria-describedby={id} onClick={() => setOpen(!open)} className="text-xs">
              {t("plugins.settings")}
              <ChevronDownIcon aria-hidden className={cx("size-3.5 transition-transform motion-reduce:transition-none", open && "rotate-180")} />
            </Button>
          )}
          <ActionButton id={plugin.status === "enabled" ? "plugins.disable" : "plugins.approve"} target={target} className="text-xs" />
        </div>
      </div>
      <ul aria-label={t("integrations.offers", { name: provider.label })} className="flex flex-wrap gap-1.5">
        {provider.capabilities.map((capability) => (
          <li key={capability} className="border-line text-muted-fg rounded-pill border px-2 text-xs leading-5">
            {t(`integrations.capability.${capability}`)}
          </li>
        ))}
      </ul>
      {provider.enabled && <PluginHealth id={plugin.id} />}
      {provider.enabled && cli && !cli.found && (
        <p role="alert" className="text-failed text-sm">{t("integrations.cliMissing", { binary: cli.binary, login: cli.login })}</p>
      )}
      {!provider.enabled && <p className="text-muted-fg text-sm">{t("integrations.offHint")}</p>}
      {error && <p role="alert" className="text-failed text-sm">{error.message}</p>}
      {open && (
        <PluginConfigForm id={plugin.id} name={provider.label} active={provider.enabled}
          provider={provider.capabilities.includes("account") ? provider.id : undefined} />
      )}
    </section>
  );
}
