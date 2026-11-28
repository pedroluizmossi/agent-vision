// Plugins (Configurações → Plugins). O daemon não avisa pelo barramento quando a pasta muda: a lista é
// relida pelas mutações daqui e pelo botão Recarregar.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type PluginInfo, type PluginManifest, type PluginPermissions } from "@/api";

const KEY = ["plugins"] as const;

export function usePlugins() {
  return useQuery({ queryKey: KEY, queryFn: api.plugins, retry: false });
}

/** Troca o plugin devolvido pelo daemon na lista e relê tudo (outro plugin pode ter mudado no disco). */
function useListUpdate() {
  const qc = useQueryClient();
  return (plugin: PluginInfo) => {
    qc.setQueryData<PluginInfo[]>(KEY, (list) => list?.map((p) => (p.id === plugin.id ? plugin : p)));
    void qc.invalidateQueries({ queryKey: KEY });
  };
}

export function useEnablePlugin() {
  const update = useListUpdate();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, manifest }: { id: string; manifest: PluginManifest }) =>
      api.enablePlugin(id, { ...approvalOf(manifest.permissions), command: manifest.command }),
    onSuccess: update,
    // 409: o manifesto mudou entre a tela e o clique; relê para mostrar o atual.
    onError: () => void qc.invalidateQueries({ queryKey: KEY }),
  });
}

export function useDisablePlugin() {
  const update = useListUpdate();
  return useMutation({ mutationFn: (id: string) => api.disablePlugin(id), onSuccess: update });
}

export function usePluginConfig(id: string, enabled: boolean) {
  return useQuery({ queryKey: [...KEY, id, "config"], queryFn: () => api.pluginConfig(id), enabled, retry: false });
}

export function useSavePluginConfig(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (values: Record<string, unknown>) => api.savePluginConfig(id, values),
    onSuccess: (config) => qc.setQueryData([...KEY, id, "config"], config),
  });
}

export function usePluginLogs(id: string, enabled: boolean) {
  return useQuery({ queryKey: [...KEY, id, "logs"], queryFn: () => api.pluginLogs(id), enabled, retry: false });
}

/** As permissões exatamente como o manifesto pede: o que a tela mostrou é o que vai de volta. */
function approvalOf(p: PluginPermissions): PluginPermissions {
  return { network: p.network, scopes: [...p.scopes], max_autonomy: p.max_autonomy ?? null };
}

/** O plugin pode criar tarefas, ou seja, executar código por meio de agents. */
export function runsCode(p: PluginPermissions): boolean {
  return p.scopes.includes("tasks:write");
}

/** Chave do i18n de um escopo (`tasks:read` → `plugins.scope.tasks.read`; o `:` separaria namespace). */
export function scopeKey(scope: string): string {
  return `plugins.scope.${scope.replace(":", ".")}`;
}
