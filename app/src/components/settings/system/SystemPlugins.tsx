import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import type { PluginInfo, SystemInfo } from "@/api";
import { SystemRow, SystemRows } from "@/components/settings/system/SystemRow";
import { runAction } from "@/lib/actions";
import { pluginCounts } from "@/lib/system-diagnostics";

/**
 * O sandbox dos plugins (bubblewrap): ferramenta, versão e origem, ou por que está indisponível, separando
 * o sistema sem sandbox da instalação que falta ou não funciona; e quantos plugins estão ativos, bloqueados
 * e com falha. O daemon confere o sandbox uma vez, ao subir: corrigir pede reiniciar.
 */
export function PluginRows({ info, plugins }: { info: SystemInfo; plugins?: readonly PluginInfo[] }) {
  const { t } = useTranslation();
  const sandbox = info.plugin_sandbox;
  const counts = plugins ? pluginCounts(plugins) : undefined;
  return (
    <SystemRows>
      {sandbox && (sandbox.available ? (
        <SystemRow id="pluginSandbox" mono copy={sandbox.tool}
          detail={info.bwrap_bin ? t("settings.system.sandboxRequested", { path: info.bwrap_bin }) : undefined}>
          {t("plugins.sandbox.value", { tool: sandbox.tool, version: sandbox.version })}
        </SystemRow>
      ) : (
        <SystemRow id="pluginSandbox" tone={sandbox.kind === "unsupported" ? "muted" : "failed"}
          detail={(
            <span className="flex flex-col">
              <span>{t("settings.system.reasonDetail", { detail: sandbox.reason })}</span>
              {sandbox.kind !== "unsupported" && <span>{t("settings.system.sandboxRestart")}</span>}
            </span>
          )}>
          {info.windows_plugin_trust ? t("plugins.windows.notice") : t(`settings.system.sandbox.${sandbox.kind ?? "broken"}`)}
        </SystemRow>
      ))}
      {info.plugins_dir && <SystemRow id="pluginsDir" mono copy={info.plugins_dir}>{info.plugins_dir}</SystemRow>}
      <SystemRow id="pluginCounts" tone={counts && (counts.failed || counts.blocked) ? "failed" : undefined}
        action={(
          <Button onClick={() => runAction("app.settings", { tab: "plugins" })}
            className="text-muted-fg ms-1 h-auto shrink-0 border-transparent bg-transparent px-1 py-0 text-xs shadow-none">
            {t("settings.system.openPlugins")}
          </Button>
        )}>
        {counts
          ? t("settings.system.pluginCountsValue", { active: counts.active, blocked: counts.blocked, failed: counts.failed, total: counts.total })
          : "—"}
      </SystemRow>
    </SystemRows>
  );
}
