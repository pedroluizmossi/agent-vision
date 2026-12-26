import type { AgentKind, Feature, Task } from "@/api";
import { useAgentFeature } from "@/lib/daemon";

type Ended = Pick<Task, "agent" | "chat" | "parent_id" | "worktree">;

/** A worktree da tarefa foi mesclada ou descartada e a conversa segue na pasta do projeto, como o `Task::back_in_project`
 * do daemon: só nos chats, e só na CLI que retoma a sessão em outra pasta. */
export function backInProject(task: Ended, has: (agent: AgentKind, feature: Feature) => boolean): boolean {
  return task.worktree != null && task.worktree.state !== "active" && !!task.chat && !task.parent_id && has(task.agent, "change_folder");
}

/** O estado da pasta da tarefa: `back`, a conversa voltou ao projeto; `ended`, acabou com a worktree. */
export function useWorktreeEnd(task: Ended): { back: boolean; ended: boolean } {
  const has = useAgentFeature();
  const back = backInProject(task, has);
  return { back, ended: task.worktree != null && task.worktree.state !== "active" && !back };
}
