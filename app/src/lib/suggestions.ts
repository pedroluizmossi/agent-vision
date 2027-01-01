// O que o agent deixa para o usuário decidir no fim do trabalho: tarefas sugeridas e o fecho com os próximos passos.
import type { Task, TaskSuggestion, WrapUp } from "@/api";

export const openSuggestions = (task: Pick<Task, "suggestions">): TaskSuggestion[] =>
  (task.suggestions ?? []).filter((suggestion) => suggestion.state === "open");

/** O fecho do último turno, com ele parado. O de um turno anterior já não diz onde a conversa está. */
export const currentWrapUp = (task: Pick<Task, "wrap_up" | "turns">, running: boolean): WrapUp | null =>
  !running && task.wrap_up && task.wrap_up.turn === task.turns ? task.wrap_up : null;
