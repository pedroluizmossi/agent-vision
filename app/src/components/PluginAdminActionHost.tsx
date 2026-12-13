import { useState } from "react";
import type { PluginInfo } from "@/api";
import { ApprovalDialog } from "@/components/settings/PluginsPanel";
import { useBusyKeys, useTargetHandler } from "@/lib/action-host";
import { officialPluginOf, pluginOf } from "@/lib/actions/plugins";
import { useDisablePlugin, useInstallOfficialPlugin, useRestartPlugin } from "@/lib/plugins";

/**
 * Quem executa as ações de plugin instalado e do catálogo oficial (`lib/actions/plugins.ts`), montado uma vez no
 * shell e dono da aprovação das permissões. A recusa do daemon fica no cartão do plugin (`usePluginOpError`) e no
 * catálogo (`useInstallError`), não num aviso solto.
 */
export function PluginAdminActionHost() {
  const disable = useDisablePlugin();
  const restart = useRestartPlugin();
  const install = useInstallOfficialPlugin();
  const { busy, track } = useBusyKeys();
  const [approving, setApproving] = useState<PluginInfo>();
  const quiet = () => undefined;

  useTargetHandler("plugins.approve", pluginOf, ({ plugin }) => setApproving(plugin));
  useTargetHandler("plugins.restart", pluginOf, ({ plugin }) =>
    track(`restart:${plugin.id}`, () => restart.mutateAsync(plugin.id)).catch(quiet),
  ({ plugin }) => !busy.has(`restart:${plugin.id}`));
  useTargetHandler("plugins.disable", pluginOf, ({ plugin }) =>
    track(`disable:${plugin.id}`, () => disable.mutateAsync(plugin.id)).catch(quiet),
  ({ plugin }) => !busy.has(`disable:${plugin.id}`));
  // Uma instalação de cada vez, como antes no catálogo.
  useTargetHandler("plugins.install", officialPluginOf, ({ entry }) =>
    track("install", () => install.mutateAsync(entry.id)).catch(quiet), () => !busy.has("install"));

  return approving && <ApprovalDialog key={approving.id} plugin={approving} onClose={() => setApproving(undefined)} />;
}
