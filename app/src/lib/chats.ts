// Quais chats são conversas do usuário: as do painel, da tela de chat e das sessões continuadas (`chat_kind`
// `panel`, o padrão), sem as subtarefas que elas delegam. O bot de ajuda e o assistente do planejamento também
// criam chats, mas ficam nas telas deles. É o mesmo recorte que o app pede ao daemon (`USER_CHATS`).
import type { Task, TaskFilter } from "@/api";

export const USER_CHATS = { chat: true, chat_kind: "panel", roots: true } as const satisfies TaskFilter;

/** O que essas conversas delegaram: a subtarefa herda a marca de chat e fica fora das listas de tarefas. */
export const CHAT_SUBTASKS = { chat: true, chat_kind: "panel", roots: false } as const satisfies TaskFilter;

export const isChatSubtask = (task: Pick<Task, "chat" | "chat_kind" | "parent_id">): boolean =>
  !!task.chat && (task.chat_kind ?? "panel") === "panel" && !!task.parent_id;

export const isUserChat = (task: Pick<Task, "chat" | "chat_kind" | "parent_id">): boolean =>
  !!task.chat && (task.chat_kind ?? "panel") === "panel" && !task.parent_id;

/** O endereço da conversa: a do usuário mora em `/chat`, as demais em `/tasks`. A tela é a mesma nas duas. */
export const conversationRoute = (task: Pick<Task, "chat" | "chat_kind" | "parent_id">) =>
  isUserChat(task) ? "/chat/$taskId" as const : "/tasks/$taskId" as const;
