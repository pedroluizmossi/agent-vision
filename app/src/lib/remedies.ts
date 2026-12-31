// O que resolve uma tarefa que falhou. Quem decide é o core (`problems::for_failure`): a tabela vem gerada em
// `bindings/remedies.json`, para o aviso aparecer junto com a tarefa, sem esperar o daemon.
import type { AgentKind, FailureKind, RemedyAction, Task } from "@/api";
import table from "@/bindings/remedies.json";

const FAILURES = table.failures as Record<FailureKind, RemedyAction[]>;

/** Como entrar em cada CLI, na conta principal. Numa conta do Claude Code, o comando pronto vem em `ClaudeAccount.login`. */
export const LOGIN_COMMANDS = table.login as Record<AgentKind, string>;

/** Os consertos da tarefa, o mais indicado primeiro; sem causa conhecida, reenviar. */
export function remediesOf(task: Pick<Task, "failure" | "session_id" | "worktree">): RemedyAction[] {
  if (!task.failure) return ["retry"];
  // Continuar com outro agent lê a sessão, e a de uma worktree não sai dela.
  return FAILURES[task.failure].filter((action) => action !== "handoff" || (!!task.session_id && !task.worktree));
}
