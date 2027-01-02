// As opções do `@` que moram num serviço (ADR 0128): issues e work items, pull requests e os itens dos plugins com `context_items`. Uma
// fonte fora do ar não mostra nada, e as outras continuam.
import { useQueries, useQuery } from "@tanstack/react-query";
import { api, type IntegrationProvider } from "@/api";
import { useDebounced } from "@/hooks/use-debounced";
import type { ContextOption } from "@/lib/context/registry";
import { keys } from "@/lib/daemon/cache";
import { projectIntegrationsQuery } from "@/lib/daemon/projects";
import { offers, providerOf, useProviders } from "@/lib/providers";
import { textMatcher } from "@/lib/text-search";
import { itemNumber } from "@/lib/work-item-sources";

const MAX_IDLE = 5;
const MAX_FOUND = 8;
const FRESH = 60_000;
const NONE: ContextOption[] = [];
const quiet = { retry: false, staleTime: FRESH } as const;

const itemOption = (provider: IntegrationProvider, item: { id: string; title: string; kind: string | null; state: string | null }): ContextOption => ({
  ref: { kind: "work_item", provider, id: item.id }, label: `${itemNumber(provider, item.id, item.kind)} ${item.title}`, detail: item.state ?? undefined,
});
const pullOption = (pull: { number: number; title: string | null; branch: string }): ContextOption => ({
  ref: { kind: "pull", number: pull.number }, label: `#${pull.number} ${pull.title ?? pull.branch}`, detail: pull.branch,
});

/** `enabled`: com o menu aberto. `loading`: alguma fonte ainda não respondeu. */
export function useRemoteContext(projectId: string | undefined, enabled: boolean, query: string): { options: ContextOption[]; loading: boolean } {
  const id = projectId ?? "";
  const on = enabled && !!projectId;
  const typed = useDebounced(query.trim().replace(/^#/, ""), 300);
  const number = /^\d{1,9}$/.test(typed) ? typed : undefined;
  // Só com o menu aberto: fechado, cada campo montado perguntaria de novo a um daemon fora do ar.
  const providers = useProviders(on).data;
  const origins = useQuery({ ...projectIntegrationsQuery(id), enabled: on });
  const sources = (origins.data ?? []).filter((source) => source.available).map((source) => source.provider);
  const lists = useQueries({
    queries: on ? sources.map((provider) => ({
      queryKey: keys.workItems(id, provider, typed, {}), queryFn: ({ signal }: { signal: AbortSignal }) => api.workItems(id, provider, typed, signal), ...quiet,
    })) : [],
  });
  // O número exato, também o de um item fechado, que a lista não traz.
  const exact = useQueries({
    queries: on && number ? sources.filter((provider) => providerOf(provider)?.work_items.numeric_ids).map((provider) => ({
      queryKey: ["context-item", id, provider, number], queryFn: () => api.workItem(id, provider, number), ...quiet,
    })) : [],
  });
  const hasPulls = on && !!providers?.some((provider) => offers(provider, "pulls"));
  const pulls = useQuery({ queryKey: ["context-pulls", id], queryFn: () => api.projectPulls(id), enabled: hasPulls, ...quiet });
  const listed = pulls.data?.some((pull) => String(pull.number) === number) ?? false;
  const pull = useQuery({
    queryKey: ["context-pull", id, number], queryFn: () => api.projectPull(id, Number(number)), enabled: !!number && pulls.isSuccess && !listed, ...quiet,
  });
  const plugins = on ? (providers ?? []).filter((provider) => offers(provider, "context_items")) : [];
  const offered = useQueries({
    queries: plugins.map((provider) => ({
      queryKey: ["context-items", id, provider.id, typed], queryFn: () => api.contextItems(id, provider.id, typed), ...quiet,
    })),
  });

  const max = typed ? MAX_FOUND : MAX_IDLE;
  const options = () => {
    const matches = textMatcher(query);
    const known = [...(pulls.data ?? []), ...(pull.data ? [pull.data] : [])];
    const items = sources.flatMap((provider, at) => {
      // Há serviço que numera issues e pull requests juntos e responde o pull request como item: ele fica só no grupo dele.
      const isPull = (item: { id: string; title: string }) => known.some((pull) => String(pull.number) === item.id && pull.title === item.title);
      const one = exact.find((reply) => reply.data?.provider === provider)?.data;
      const rest = (lists[at]?.data ?? []).filter((item) => item.id !== one?.id);
      return [...(one ? [one] : []), ...rest].filter((item) => !isPull(item)).slice(0, max).map((item) => itemOption(provider, item));
    });
    const open = (pulls.data ?? []).map(pullOption).filter((option) => matches(option.label, option.detail ?? ""));
    const asked = number && pull.data ? [pullOption(pull.data)] : [];
    const fromPlugins = plugins.flatMap((provider, at) => (offered[at]?.data ?? []).slice(0, max).map((item): ContextOption => ({
      ref: { kind: "plugin_item", provider: provider.id, id: item.id }, label: item.title, detail: item.detail, source: provider.label,
    })));
    return [...items, ...[...asked, ...open].slice(0, max), ...fromPlugins];
  };
  const loading = on && (origins.isLoading || pulls.isLoading || pull.isLoading || [...lists, ...exact, ...offered].some((reply) => reply.isLoading));
  return { options: on ? options() : NONE, loading };
}
