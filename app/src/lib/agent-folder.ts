import type { Task } from "@/api";

/**
 * Onde o agent está, para mostrar: a worktree em que ele entrou no meio da conversa ou, sem ela, a pasta da tarefa. Só a
 * tela usa: a tarefa, as subtarefas e o terminal continuam na pasta em que ela começou (`Task::agent_folder`, no core).
 */
export const agentDir = (task: Pick<Task, "cwd" | "agent_folder">): string => task.agent_folder?.dir ?? task.cwd;
