// Plugins (Configurações → Plugins). O aviso `plugins_changed` do WebSocket (estado de execução) invalida a
// lista (`lib/daemon.ts`); mudança na pasta não é avisada: as mutações daqui e o botão Recarregar releem.
import { useContext } from "react";
import { QueryClient, QueryClientContext, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { TFunction } from "i18next";
import { invalidateProviders } from "@/lib/daemon/projects";
import { useLastError } from "@/lib/mutation-state";
import { api, type ApiScope, type PluginInfo, type PluginManifest, type PluginPermissions } from "@/api";

export const PLUGINS_KEY = ["plugins"] as const;
// Desligar, reiniciar e instalar rodam no `PluginAdminActionHost`; o cartão e o catálogo leem o erro daqui.
const OP_KEY = ["plugin-op"] as const;
const KEY = PLUGINS_KEY;

/** De quanto em quanto tempo os logs abertos são relidos (o daemon não os manda pelo barramento). */
const LOGS_REFRESH_MS = 2000;

// Uma conversa desenhada fora do app (as prévias) não tem o cache: lá não há plugins.
const noClient = new QueryClient();

export function usePlugins(enabled = true) {
  const client = useContext(QueryClientContext);
  return useQuery({ queryKey: KEY, queryFn: api.plugins, retry: false, enabled: !!client && enabled }, client ?? noClient);
}

export const PLUGIN_USAGE_KEY = ["plugin-usage"] as const;
/** As contagens não têm aviso no barramento: a tela aberta relê. */
const USAGE_REFRESH_MS = 15_000;

export function usePluginUsage(enabled = true) {
  return useQuery({ queryKey: PLUGIN_USAGE_KEY, queryFn: api.pluginUsage, retry: false, enabled, refetchInterval: USAGE_REFRESH_MS });
}

export function useSetPluginUsageDays() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (days: number) => api.setPluginUsageDays(days),
    onSuccess: (report) => qc.setQueryData(PLUGIN_USAGE_KEY, report),
  });
}

/** Troca o plugin devolvido pelo daemon na lista e relê tudo (outro plugin pode ter mudado no disco). */
function useListUpdate() {
  const qc = useQueryClient();
  return (plugin: PluginInfo) => {
    qc.setQueryData<PluginInfo[]>(KEY, (list) => list?.map((p) => (p.id === plugin.id ? plugin : p)));
    void qc.invalidateQueries({ queryKey: KEY });
    invalidateProviders(qc);
  };
}

export function useEnablePlugin() {
  const update = useListUpdate();
  const qc = useQueryClient();
  return useMutation({
    // Na chave das operações: ligar com sucesso tira do cartão a recusa de um reiniciar ou desligar anterior.
    mutationKey: [...OP_KEY, "enable"],
    mutationFn: ({ id, manifest, digest, actions = [], toolsWithoutPreset, windowsTrusted }: { id: string; manifest: PluginManifest; windowsTrusted?: boolean; digest?: string; actions?: string[]; toolsWithoutPreset?: boolean }) =>
      api.enablePlugin(id, {
        ...approvalOf(manifest.permissions),
        command: manifest.command,
        ...(windowsTrusted ? { windows_trusted: true } : {}),
        ...(digest ? { digest } : {}),
        ...(actions.length > 0 ? { actions } : {}),
        ...(toolsWithoutPreset ? { tools_without_preset: true } : {}),
      }),
    onSuccess: update,
    // 409: o manifesto mudou entre a tela e o clique; relê para mostrar o atual.
    onError: () => void qc.invalidateQueries({ queryKey: KEY }),
  });
}


export function useDisablePlugin() {
  const update = useListUpdate();
  return useMutation({ mutationKey: [...OP_KEY, "disable"], mutationFn: (id: string) => api.disablePlugin(id), onSuccess: update });
}

/** Reinicia o processo de um plugin ligado (também o tira de "Caiu"); o daemon responde com o antigo encerrado. */
export function useRestartPlugin() {
  const update = useListUpdate();
  return useMutation({ mutationKey: [...OP_KEY, "restart"], mutationFn: (id: string) => api.restartPlugin(id), onSuccess: update });
}

/** A recusa do daemon na última operação pedida para o plugin, se falhou. */
export const usePluginOpError = (id: string) =>
  useLastError(OP_KEY, (variables) => variables === id || (variables as { id?: string } | undefined)?.id === id);

/** O que o plugin mostra (tela, painéis, contadores) depende da configuração e da política: relê tudo. */
export function invalidatePluginSurfaces(qc: ReturnType<typeof useQueryClient>, id: string) {
  for (const name of ["plugin-screen", "plugin-surface", "plugin-badge"]) void qc.invalidateQueries({ queryKey: [name, id] });
}

export function usePluginConfig(id: string, enabled: boolean) {
  return useQuery({ queryKey: [...KEY, id, "config"], queryFn: () => api.pluginConfig(id), enabled, retry: false });
}

export function useSavePluginConfig(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (values: Record<string, unknown>) => api.savePluginConfig(id, values),
    onSuccess: (config) => {
      qc.setQueryData([...KEY, id, "config"], config);
      invalidatePluginSurfaces(qc, id);
      invalidateProviders(qc);
      // Outra configuração da fonte (o plano da API) vence o que está guardado.
      void qc.invalidateQueries({ queryKey: ["benchmarks"] });
    },
  });
}

/** Os segredos obrigatórios que o usuário ainda não preencheu: sem eles o plugin não abre. */
export function missingPluginSecrets(plugin: PluginInfo) {
  return (plugin.manifest?.secrets ?? []).filter((s) => s.required && !plugin.filled_secrets?.includes(s.name));
}

/** Grava (`value`) ou apaga o segredo de um plugin. O valor só vai: a mutação não o guarda depois de terminar. */
export function usePluginSecret(id: string) {
  const update = useListUpdate();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ name, value }: { name: string; value?: string }) =>
      value === undefined ? api.deletePluginSecret(id, name) : api.setPluginSecret(id, name, value),
    gcTime: 0,
    onSuccess: (plugin) => {
      update(plugin);
      invalidatePluginSurfaces(qc, id);
    },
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

/**
 * Os escopos que o daemon conhece (`GET /api/scopes`, a lista de `crates/daemon/src/scopes.rs`), na ordem
 * dele: a fonte da lista dos tokens e da descrição de reserva na tela de plugins. Não muda com o daemon no ar.
 */
export function useApiScopes() {
  return useQuery({ queryKey: ["api-scopes"], queryFn: api.scopes, staleTime: Infinity, retry: false });
}

/**
 * Descrição de um escopo: a tradução do app quando existe, senão a descrição do daemon (um escopo novo
 * aparece antes de o app ganhar o texto), senão o próprio nome.
 */
export function scopeLabel(t: TFunction, scope: string, scopes?: readonly ApiScope[]): string {
  const description = scopes?.find((s) => s.name === scope)?.description;
  return t(scopeKey(scope), { defaultValue: description ?? scope });
}

/** Chave do i18n de um escopo (`tasks:read` → `plugins.scope.tasks.read`; o `:` separaria namespace). */
export function scopeKey(scope: string): string {
  return `plugins.scope.${scope.replace(":", ".")}`;
}
