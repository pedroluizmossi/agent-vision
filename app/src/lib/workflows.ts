// Workflows no app: regras puras (nomes, estados de uma execução) e as chaves das consultas. Quem decide o que vale é
// sempre o daemon; aqui só se evita o pedido que com certeza falha e se conta o que ele mandou.
import type { WorkflowInfo, WorkflowInput, WorkflowProgress, WorkflowRun, WorkflowRunItem, WorkflowRunStatus, WorkflowStepRun, WorkflowStepUsage } from "@/api";

/** A biblioteca (lista, textos e modelos) e as execuções, separadas: gravar um arquivo não relê execução. */
export const WORKFLOWS_KEY = ["workflows"] as const;
export const WORKFLOW_RUNS_KEY = ["workflow-runs"] as const;

/** A consulta das execuções abertas; uma só, para quem a usa dividir a mesma resposta. */
export const OPEN_RUNS = { open: true };

/** A `meta` com que o daemon marca a tarefa de um passo: a execução, o passo e o workflow. */
export const WORKFLOW_RUN_META = "workflow-run.id";
export const WORKFLOW_NAME_META = "workflow-run.name";
export const WORKFLOW_STEP_META = "workflow-run.step";
/** Só na tarefa que guarda o trabalho de um passo feito em outra máquina (ADR 0130). */
const WORKFLOW_REMOTE_META = "workflow-run.remote";

/** A conversa é em outra máquina: o daemon recusa mensagem, reenvio, continuação, bifurcação e terminal. */
export const keepsWork = (task: { meta?: Record<string, string> }) => !!task.meta?.[WORKFLOW_REMOTE_META];

export const workflowTitle = (w: Pick<WorkflowInfo, "name" | "title">) => w.title?.trim() || w.name;
export const runTitle = (run: Pick<WorkflowRun, "workflow" | "title">) => run.title?.trim() || run.workflow;

/** O começo do pedido de uma execução: a primeira entrada com texto. O fim da conversa que um comando leva (`<data>`) não é o pedido. */
export const runRequest = (inputs: Readonly<Record<string, string>>) =>
  Object.values(inputs).map((value) => value.trim()).find((value) => value && !value.startsWith("<data>"))?.split("\n", 1)[0];

const MAX_NAME = 64;

/** O nome do arquivo tirado do título: sem acento, minúsculas e hífen, sem cortar palavra quando dá. */
export function workflowName(title: string): string {
  const full = title.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
  if (full.length <= MAX_NAME) return full;
  const end = full.lastIndexOf("-", MAX_NAME);
  return full.slice(0, end > 0 ? end : MAX_NAME);
}

/** `base`, ou `base 2`, `base 3`..., até o nome do arquivo ainda não existir. */
export function freeTitle(base: string, taken: readonly string[]): string {
  const baseSlug = workflowName(base);
  let title = base;
  for (let n = 2; taken.includes(workflowName(title)); n++) {
    const suffix = ` ${n}`;
    const candidate = `${base}${suffix}`;
    if (workflowName(candidate) !== baseSlug) {
      title = candidate;
    } else {
      const prefix = baseSlug.slice(0, Math.max(1, MAX_NAME - suffix.length)).replace(/-+$/, "");
      title = `${prefix}${suffix}`;
    }
  }
  return title;
}

/** A execução ainda pode andar sozinha ou espera a pessoa. */
export const isOpenRun = (status: WorkflowRunStatus) => status === "running" || status === "waiting_human";

/** O estado para a pessoa: a que roda, mas parou numa pergunta de um agent, também espera por ela. */
export const runStatus = (run: Pick<WorkflowRun, "status" | "waiting_since">): WorkflowRunStatus =>
  run.status === "running" && run.waiting_since ? "waiting_human" : run.status;

/** Retomar só vale para a que não terminou bem; a que terminou com avisos (`error`) também. */
export const canResumeRun = (run: Pick<WorkflowRun, "status" | "error">) =>
  !isOpenRun(run.status) && (run.status !== "succeeded" || Boolean(run.error));

/** Quanto já andou, de 0 a 1 (o passo que falhou também andou). */
export const runRatio = ({ total, done, failed }: WorkflowProgress) => (total > 0 ? Math.min(1, (done + failed) / total) : 0);

/** As que esperam a pessoa primeiro, depois as que rodam, depois as outras; em cada grupo, as mais novas. */
export function sortRuns(runs: readonly WorkflowRunItem[]): WorkflowRunItem[] {
  const rank = (status: WorkflowRunStatus) => (status === "waiting_human" ? 0 : status === "running" ? 1 : 2);
  return [...runs].sort((a, b) => rank(runStatus(a)) - rank(runStatus(b)) || Date.parse(b.started_at) - Date.parse(a.started_at));
}

/** O passo e os itens do laço dele (`passo[0]`, `passo[1]`...), na ordem. */
export type StepGroup = { step: WorkflowStepRun; items: WorkflowStepRun[] };

export function groupSteps(steps: readonly WorkflowStepRun[]): StepGroup[] {
  const groups: StepGroup[] = [];
  const byId = new Map<string, StepGroup>();
  for (const step of steps) {
    const loop = /^(.+)\[(\d+)\]$/.exec(step.step);
    if (loop) continue;
    const group = { step, items: [] };
    groups.push(group);
    byId.set(step.step, group);
  }
  const index = (key: string) => Number(/\[(\d+)\]$/.exec(key)?.[1] ?? 0);
  for (const item of steps) {
    const loop = /^(.+)\[\d+\]$/.exec(item.step);
    if (loop) byId.get(loop[1]!)?.items.push(item);
  }
  for (const group of groups) group.items.sort((a, b) => index(a.step) - index(b.step));
  return groups;
}

/** Os valores de partida do formulário: o padrão de cada entrada (a chave sem padrão começa desligada). */
export const initialInputs = (inputs: readonly WorkflowInput[]): Record<string, string> =>
  Object.fromEntries(inputs.map((input) => [input.id, input.default ?? (input.type === "bool" ? "false" : "")]));

/** As entradas de uma execução anterior no formulário de hoje: a que saiu do workflow some, e a escolha que não existe mais volta ao padrão. */
export function inputsOf(inputs: readonly WorkflowInput[], used: Record<string, string>): Record<string, string> {
  const initial = initialInputs(inputs);
  return Object.fromEntries(inputs.map(({ id, type, choices }) => {
    const value = used[id];
    return [id, value === undefined || (type === "choice" && !choices.includes(value)) ? initial[id]! : value];
  }));
}

/** O que a execução ou os passos `match` gastaram, somado; `null` se ninguém gastou. */
export function runUsage(usage: readonly WorkflowStepUsage[] | undefined, match: (step: string) => boolean = () => true) {
  const mine = (usage ?? []).filter((u) => match(u.step));
  if (mine.length === 0) return null;
  const sum = (of: (u: WorkflowStepUsage) => number | null) =>
    mine.reduce<number | null>((total, u) => (of(u) == null ? total : (total ?? 0) + of(u)!), null);
  return {
    cost: { spent: sum((u) => u.cost_usd), api: sum((u) => u.api_equivalent_usd), estimated: mine.some((u) => u.cost_estimated) },
    tokens: sum((u) => u.tokens.input + u.tokens.output) ?? 0,
  };
}

/** As entradas obrigatórias ainda vazias. */
export const missingInputs = (inputs: readonly WorkflowInput[], values: Record<string, string>) =>
  inputs.filter((input) => input.required && !(values[input.id] ?? "").trim());
