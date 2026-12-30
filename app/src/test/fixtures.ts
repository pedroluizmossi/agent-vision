import type { ActiveSession, IntegrationInfo, Job, SystemInfo, Task, TaskCounts, UsageRow, WorkItem } from "@/api";
import type { LocalSession } from "@/lib/sessions";

// Valores padrão dos campos que o daemon sempre envia (os tipos vêm do Rust, `app/src/bindings/core.ts`).
// As fixtures dos testes espalham estes objetos e definem só o que importa para o caso.

/** Campos de `Task` que a maioria dos testes não usa. */
export const taskDefaults = {
  role: null,
  model: null,
  effort: null,
  isolated: false,
  source: null,
  preset_id: null,
  instructions: null,
  delegates_to: null,
  worktree: null,
  parent_id: null,
  root_id: null,
} satisfies Partial<Task>;

/** Contagens zeradas, uma por estado. */
export const taskCountsDefaults: TaskCounts = {
  queued: 0, running: 0, waiting: 0, blocked: 0, review: 0, completed: 0, failed: 0, cancelled: 0,
};

/** Campos de `WorkItem` que só vêm ao buscar um item. */
export const workItemDefaults = {
  body: null,
  parent: null,
  children: [],
  comments: [],
  attachments: [],
  priority: null,
  blocked: false,
  blocked_reason: null,
  state_changed_at: null,
  due_at: null,
  comment_count: null,
  sprint: null,
  created_by: null,
  created_at: null,
  related: [],
  pulls: [],
} satisfies Partial<WorkItem>;

/** Campos de `IntegrationInfo` que a maioria dos testes não usa. */
export const integrationInfoDefaults = {
  sprint: false, mine: true,
  /** Nome da fonte; as embutidas mostram o traduzido, então o valor só importa numa fonte de plugin. */
  name: "",
} satisfies Partial<IntegrationInfo>;

/** Campos de `UsageRow` que a maioria dos testes não usa. */
export const usageRowDefaults = {
  cancelled: 0,
  tokens_in: 0,
  tokens_out: 0,
  api_equivalent_usd: 0,
  estimated_usd: 0,
  source: "task",
  unpriced_tokens: 0,
} satisfies Partial<UsageRow>;

/** Campos de `ActiveSession` que a maioria dos testes não usa. */
export const activeSessionDefaults = {
  model: null,
  started_at: null,
  recent: [],
  task_id: null,
  children: [],
} satisfies Partial<ActiveSession>;

/** Campos de `LocalSession` que a maioria dos testes não usa. */
export const sessionDefaults = {
  task_id: null,
} satisfies Partial<LocalSession>;

/** Um job como a rota que o inicia devolve, já terminado: o app segue sem esperar o WebSocket. */
export function finishedJob(kind: string, result: unknown, target = ""): Job {
  const now = new Date().toISOString();
  return {
    id: `job-${kind}-${Math.random().toString(36).slice(2)}`,
    kind,
    target,
    status: "done",
    started_at: now,
    finished_at: now,
    result,
    cancellable: false,
    cancel_requested: false,
  };
}

/** O que um `GET /system` sempre traz; cada teste espalha e muda só o que importa. */
export const systemInfoDefaults: SystemInfo = {
  version: "0.1.0",
  addr: "127.0.0.1:7317",
  pid: 4242,
  executable: "/usr/bin/av",
  started_at: "2026-11-24T05:00:00Z",
  db_path: "/dados/agent-vision.db",
  worktrees: "/dados/worktrees",
  mcp_url: "http://127.0.0.1:7317/mcp",
  limits: { max_depth: 2, max_active: 10, max_tree_tasks: 50, max_watches: 5, max_finding_wakes: 3, max_running: null },
  subtask_limits: {
    max_active: { value: 10, saved: null, default: 10, min: 1, max: 100, env_var: "AV_MAX_SUBTASKS", locked: false },
    max_depth: { value: 2, saved: null, default: 2, min: 0, max: 10, env_var: "AV_MAX_DEPTH", locked: false },
    max_tree_tasks: { value: 50, saved: null, default: 50, min: 0, max: 1000, env_var: "AV_MAX_TREE_TASKS", locked: false },
    max_watches: { value: 5, saved: null, default: 5, min: 0, max: 50, env_var: "AV_MAX_WATCHES", locked: false },
    max_finding_wakes: { value: 3, saved: null, default: 3, min: 0, max: 20, env_var: "AV_MAX_FINDING_WAKES", locked: false },
  },
  env_set: [],
};

/** O bloco que o daemon junta à mensagem com o resultado dos comandos (`crates/daemon/src/terminal/report.rs`). */
export const commandBlock = (...commands: string[]) =>
  `<command-results>\nO usuário executou comandos.\n${JSON.stringify(commands.map((command) => (
    { command, cwd: "/p", status: "failed", exit_code: 1, output: "saída do terminal", truncated: false })), null, 2)}\n</command-results>`;
