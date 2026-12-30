import { queryOptions, useMutation, useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type OrchestrationProfile, type OrchestrationProfileInput, type PlanState } from "@/api";
import { useWorkOverview } from "@/lib/planned-work";
import { useScope } from "@/lib/workspaces";

export const planQuery = (id: string) => queryOptions({
  queryKey: ["planned-work", "plan", id],
  queryFn: ({ signal }) => api.planState(id, signal),
  retry: false,
  staleTime: 2_000,
  refetchInterval: q => ["done", "cancelled"].includes(q.state.data?.next ?? "") ? false : 10_000,
});

export function planSummary(plan: PlanState) {
  const tasks = plan.items.filter(item => item.kind === "task");
  const accepted = tasks.filter(item => item.status === "accepted").length;
  const running = plan.tasks.filter(row => row.status === "running");
  const closed = ["done", "cancelled"].includes(plan.next);
  const attention = ["blocked", "decision", "isolation", "repair", "accept"].includes(plan.next);
  const decisions = plan.decisions?.length ? plan.decisions : [plan.next];
  const recovered = new Set(plan.steps?.filter(step =>
    (step.action === "retry" || step.action === "fallback") && tasks.some(item =>
      item.id === step.item && item.execution_id === step.agent && ["in_review", "accepted"].includes(item.status)))
    .map(step => step.item));
  return { tasks, running, accepted, closed, attention, decisions, recovered };
}

/**
 * A linha do tempo do plano, da mais nova para a mais antiga. Só o que o daemon registrou: comandos do usuário
 * (`history`), delegações e recuperações (`steps`) e desfechos das tarefas (`outcomes`). Nada é resumido por modelo.
 */
export function planTimeline(plan: PlanState) {
  return [
    ...plan.history.map(({ at, detail }) => ({ at, detail, step: null, outcome: null })),
    ...(plan.steps ?? []).map(step => ({ at: step.at, step, detail: null, outcome: null })),
    ...(plan.outcomes ?? []).map(outcome => ({ at: outcome.at, outcome, step: null, detail: null })),
  ].sort((a, b) => Date.parse(b.at) - Date.parse(a.at)).slice(0, 50);
}

type Item = PlanState["items"][number];

/** Uma coisa que o plano espera do usuário, com o que a tela precisa para dizer o que acontece depois. */
export type PlanDecision =
  | { kind: "answer"; key: string; task: string; lead: boolean; question: string | null }
  | { kind: "review"; key: string; item: Item; unlocks: string[] }
  | { kind: "accept" | "repair" | "blocked" | "isolation"; key: string };

const NEEDS = ["isolation", "repair", "blocked", "accept"] as const;

/**
 * As decisões pendentes, na ordem em que destravam o plano: respostas e entregas a revisar primeiro, depois o
 * que o daemon pede sobre o plano inteiro. Vem de `decisions`; o app não decide o que é pendência.
 */
export function planDecisions(plan: PlanState): PlanDecision[] {
  const codes = plan.decisions?.length ? plan.decisions : [plan.next];
  if (["done", "cancelled"].includes(plan.next)) return [];
  const out: PlanDecision[] = [];
  if (codes.includes("decision")) {
    for (const row of plan.tasks.filter(r => r.asking)) {
      const lead = row.id === plan.tasks[0]?.id;
      const item = lead ? plan.lead : plan.items.find(i => i.execution_id === row.id);
      // A pergunta que a tarefa escreveu; a nota do item fica para o daemon antigo, que não a manda.
      out.push({ kind: "answer", key: `answer ${row.id}`, task: row.id, lead, question: row.question ?? item?.note ?? null });
    }
    for (const item of plan.items.filter(i => i.status === "in_review" && i.blocked !== "pending_merge")) {
      const unlocks = plan.items.filter(i => i.status === "open" && i.dependencies.includes(item.id)).map(i => i.title);
      out.push({ kind: "review", key: `review ${item.id}`, item, unlocks });
    }
  }
  for (const kind of NEEDS) if (codes.includes(kind)) out.push({ kind, key: kind });
  return out;
}

/** Os números da entrega, todos de registros do daemon: nada aqui é texto escrito por agent. */
export function planDelivery(plan: PlanState) {
  const tasks = plan.items.filter(item => item.kind === "task");
  const steps = plan.steps ?? [];
  const outcomes = plan.outcomes ?? [];
  const count = (...events: string[]) => outcomes.filter(o => events.includes(o.event)).length;
  return {
    tasks,
    accepted: tasks.filter(item => item.status === "accepted").length,
    executions: plan.tasks.filter(row => !row.review).length,
    agents: [...new Set(plan.tasks.map(row => row.agent))],
    corrections: steps.filter(step => step.action === "correction").length,
    recoveries: steps.filter(step => step.action === "retry" || step.action === "fallback").length,
    reviews: count("review_approved", "review_changes"),
    reviewsApproved: count("review_approved"),
    returned: count("changes"),
  };
}

/**
 * Se a leitura falhou e nada melhor chegou depois. Sem dados, o Query volta a "pendente" a cada nova tentativa do
 * intervalo: o contador de erros evita que a tela alterne entre o erro e "carregando".
 */
const readFailed = (query: { data: unknown; isError: boolean; errorUpdateCount: number }) =>
  query.isError || (query.data === undefined && query.errorUpdateCount > 0);

/**
 * Os planos do escopo com o estado de cada um. A central e o indicador da barra usam a mesma leitura, então o
 * cache do Query é um só.
 */
export function usePlans(closed = false) {
  const scope = useScope();
  const overview = useWorkOverview();
  const leads = (overview.data?.items ?? []).filter(i => i.kind !== "task" && i.execution_id && scope.includes(i.project_id));
  const queried = leads.filter(i => closed || i.status !== "accepted");
  const states = useQueries({ queries: queried.map(i => planQuery(i.execution_id!)) });
  const rows = queried.map((item, i) => {
    const plan = states[i].data;
    const summary = plan && planSummary(plan);
    return {
      item, plan, summary, closed: summary?.closed ?? item.status === "accepted",
      failed: readFailed(states[i]), retry: () => void states[i].refetch(),
    };
  });
  const failed = readFailed(overview);
  const waiting = [overview, ...states].some(q => q.isPending && !readFailed(q));
  return { rows, overview, failed, loading: waiting };
}

export const orchestrationProfilesKey = ["orchestration", "profiles"] as const;

export function useOrchestrationProfiles(enabled = true) {
  return useQuery({
    queryKey: orchestrationProfilesKey,
    queryFn: ({ signal }) => api.orchestrationProfiles(signal),
    enabled,
    staleTime: 30_000,
  });
}

export function useSaveOrchestrationProfile() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (input: OrchestrationProfileInput) => api.saveOrchestrationProfile(input),
    onSuccess: () => void client.invalidateQueries({ queryKey: orchestrationProfilesKey }),
  });
}

export function useDeleteOrchestrationProfile() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteOrchestrationProfile(id),
    onSuccess: () => void client.invalidateQueries({ queryKey: orchestrationProfilesKey }),
  });
}

/** Instrução resumida que vai no pedido da orquestração quando o usuário escolhe um perfil no Chat. */
export function profileInstruction(profile: OrchestrationProfile): string {
  const hasReview = profile.per_task.some((s) => s.kind.type === "review");
  const hasHuman = profile.per_task.some((s) => s.kind.type === "human_review");
  const parts = [
    `Perfil de orquestração escolhido: "${profile.name}" (id: ${profile.id}).`,
    profile.isolated ? "Use worktree isolada." : "Trabalhe direto na pasta do projeto (sem isolamento).",
    hasReview ? "Use revisor técnico nas entregas." : "Fluxo rápido: pule o revisor técnico (não abra subtarefa de revisão).",
    hasHuman ? "Marque review_required=true nas entregas para revisão humana." : "Marque review_required=false nas entregas.",
    `Máximo em paralelo: ${profile.max_parallel}.`,
  ];
  if (profile.on_finish.length > 0) {
    parts.push(`Depois do plano, o agent-vision abre estas etapas: ${profile.on_finish.map((s) => s.label).join(" -> ")}. Não as execute nem as ponha no plano.`);
  }
  return parts.join(" ");
}
