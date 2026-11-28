// Plugins (Configurações → Plugins). O aviso `plugins_changed` do WebSocket (estado de execução) invalida a
// lista (`lib/daemon.ts`); mudança na pasta não é avisada: as mutações daqui e o botão Recarregar releem.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type PluginInfo, type PluginManifest, type PluginPermissions } from "@/api";

export const PLUGINS_KEY = ["plugins"] as const;
const KEY = PLUGINS_KEY;

/** De quanto em quanto tempo os logs abertos são relidos (o daemon não os manda pelo barramento). */
const LOGS_REFRESH_MS = 2000;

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
  return useQuery({
    queryKey: [...KEY, id, "logs"],
    queryFn: () => api.pluginLogs(id),
    enabled,
    retry: false,
    refetchInterval: enabled ? LOGS_REFRESH_MS : false,
  });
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
