// Com que CLI, conta, modelo e esforço uma tarefa roda (ADR 0065). A regra é do daemon (`crates/core/src/run_choice.rs`):
// aqui só se pergunta o resultado e se mostra. Não repita a ordem das camadas no app.
import { keepPreviousData, queryOptions, useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef } from "react";
import { api, type AccountInfo, type AgentKind, type RunChoice, type RunDefaults, type SavedRunDefaults } from "@/api";
import { useAgents } from "@/lib/daemon/agents";
import { DEFAULT_SETTINGS, dropLegacyRunSettings, legacyRunSettings, type UserSettings } from "@/lib/user-settings";

export const RUN_DEFAULTS_KEY = ["run-defaults"] as const;
export const RUN_CHOICE_KEY = ["run-choice"] as const;

/** Os campos de `UserSettings` que moram no daemon. */
export const RUN_SETTING_KEYS = ["agent", "defaultModels", "claudeAccount"] as const satisfies readonly (keyof UserSettings)[];
type RunSettings = Pick<UserSettings, (typeof RUN_SETTING_KEYS)[number]>;

export const runDefaultsQuery = queryOptions({ queryKey: RUN_DEFAULTS_KEY, queryFn: () => api.runDefaults(), retry: false, staleTime: Infinity });

/** Os padrões do daemon como a tela de Configurações os lê. */
export const toSettings = (defaults: RunDefaults): RunSettings => ({
  agent: defaults.agent ?? DEFAULT_SETTINGS.agent,
  defaultModels: defaults.models,
  claudeAccount: defaults.account ?? "",
});

/** Junta aos padrões gravados o que mudou nas Configurações. */
export function toDefaults(current: RunDefaults, patch: Partial<RunSettings>): RunDefaults {
  return {
    agent: patch.agent ?? current.agent,
    models: patch.defaultModels ?? current.models,
    account: patch.claudeAccount !== undefined ? patch.claudeAccount || null : current.account,
  };
}

/** Separa o que é do daemon do que fica no navegador. */
export function splitSettings(patch: Partial<UserSettings>): { run: Partial<RunSettings> | null; local: Partial<UserSettings> } {
  const local = { ...patch };
  const run: Record<string, unknown> = {};
  for (const key of RUN_SETTING_KEYS) {
    if (key in patch) run[key] = patch[key];
    delete local[key];
  }
  return { run: Object.keys(run).length ? (run as Partial<RunSettings>) : null, local };
}

/** O que muda o resultado: os padrões, os do projeto e do espaço, um preset, a lista de contas. */
export const invalidateRunChoice = (qc: QueryClient) => qc.invalidateQueries({ queryKey: RUN_CHOICE_KEY });

export function useSaveRunDefaults() {
  const qc = useQueryClient();
  return useMutation({
    // Uma de cada vez: a segunda parte do que a primeira gravou.
    scope: { id: "run-defaults" },
    mutationFn: async (patch: Partial<RunSettings>) => {
      const { defaults } = await qc.ensureQueryData(runDefaultsQuery);
      return api.saveRunDefaults(toDefaults(defaults, patch));
    },
    // O controle responde na hora; o daemon confirma ou desfaz.
    onMutate: (patch) => {
      const before = qc.getQueryData<SavedRunDefaults>(RUN_DEFAULTS_KEY);
      if (before) qc.setQueryData<SavedRunDefaults>(RUN_DEFAULTS_KEY, { saved: true, defaults: toDefaults(before.defaults, patch) });
      return { before };
    },
    onError: (_error, _patch, context) => {
      if (context?.before) qc.setQueryData<SavedRunDefaults>(RUN_DEFAULTS_KEY, context.before);
      void qc.invalidateQueries({ queryKey: RUN_DEFAULTS_KEY });
    },
    onSuccess: (saved) => {
      qc.setQueryData<SavedRunDefaults>(RUN_DEFAULTS_KEY, saved);
      void invalidateRunChoice(qc);
    },
  });
}

/**
 * As preferências com os padrões de execução do daemon por cima. Os que uma versão anterior deixou no navegador vão para
 * o daemon uma vez, e só se ele ainda não tiver os dele.
 */
export function useSettingsWithRunDefaults(local: UserSettings): UserSettings {
  const qc = useQueryClient();
  const saved = useQuery(runDefaultsQuery).data;
  const asked = useRef(false);
  useEffect(() => {
    if (!saved || asked.current) return;
    const legacy = legacyRunSettings();
    if (!legacy) return;
    if (saved.saved) return dropLegacyRunSettings();
    asked.current = true;
    api.saveRunDefaults(toDefaults(saved.defaults, legacy), true).then(
      (now) => {
        dropLegacyRunSettings();
        qc.setQueryData<SavedRunDefaults>(RUN_DEFAULTS_KEY, now);
        void invalidateRunChoice(qc);
      },
      // Fica no navegador e tenta de novo na próxima abertura.
      () => undefined,
    );
  }, [saved, qc]);
  return useMemo(() => (saved?.saved ? { ...local, ...toSettings(saved.defaults) } : local), [local, saved]);
}

export interface RunQuestion {
  /** Pasta em que a tarefa rodaria. */
  cwd?: string | null;
  presetId?: string | null;
  /** Só o que o usuário escolheu; o que falta é o daemon que diz. */
  agent?: AgentKind | null;
}

/** Com o que uma tarefa enviada agora rodaria. Sem resposta ainda (ou com o daemon fora), `undefined`. */
export function useRunChoice({ cwd, presetId, agent }: RunQuestion, enabled = true): RunChoice | undefined {
  return useQuery({
    queryKey: [...RUN_CHOICE_KEY, cwd ?? "", presetId ?? "", agent ?? ""],
    queryFn: () => api.runChoice({ cwd, presetId, agent }),
    enabled,
    retry: false,
    // O barramento avisa quando algo que muda a resposta mudou.
    staleTime: 60_000,
    placeholderData: keepPreviousData,
  }).data;
}

const NO_ACCOUNTS: AccountInfo[] = [];

/** As contas de uma CLI, se há o que escolher (duas ou mais); a primeira é a principal. */
export function useAccounts(agent: AgentKind | null | undefined): AccountInfo[] {
  const accounts = useAgents().data?.find((a) => a.kind === agent)?.accounts ?? NO_ACCOUNTS;
  return accounts.length > 1 ? accounts : NO_ACCOUNTS;
}

/**
 * A conta de um envio: a escolhida ali ou a que o daemon usaria. `account` é a que vale (para a lista de modelos e o
 * aviso de limite) e `missing` diz que ela não está mais na lista, e o envio seria recusado. Mesmo com uma só conta na
 * lista, continua visível quando a conta que seria usada sumiu (ou quando o usuário trocou para corrigir).
 */
export function useRunAccount(agent: AgentKind | null | undefined, chosen: string | null, choice: RunChoice | undefined) {
  const agentInfo = useAgents().data?.find((a) => a.kind === agent);
  const known = agentInfo?.accounts ?? NO_ACCOUNTS;
  const settled = choice?.agent === agent ? choice : undefined;
  const candidate = chosen ?? settled?.account ?? null;
  const missing = agentInfo !== undefined && candidate !== null && !known.some((a) => a.name === candidate);
  const show = known.length > 1 || missing || chosen !== null;
  const accounts = show ? known : NO_ACCOUNTS;
  const account = show ? (candidate ?? known[0]?.name ?? null) : null;
  return {
    accounts,
    account,
    from: chosen ? ("request" as const) : (settled?.chosen_by.account ?? null),
    missing,
  };
}
