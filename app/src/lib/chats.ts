// Quais chats são conversas do usuário: as do painel, da tela de chat e das sessões continuadas (`chat_kind`
// `panel`, o padrão), sem as subtarefas que elas delegam. O bot de ajuda e o assistente do planejamento também
// criam chats, mas ficam nas telas deles. É o mesmo recorte que o app pede ao daemon (`USER_CHATS`).
import type { Task, TaskFilter } from "@/api";

export const USER_CHATS = { chat: true, chat_kind: "panel", roots: true } as const satisfies TaskFilter;

/** O que essas conversas delegaram: a subtarefa herda a marca de chat. */
export const CHAT_SUBTASKS = { chat: true, chat_kind: "panel", roots: false } as const satisfies TaskFilter;

/** Tarefas e conversas do usuário na mesma lista: sem a marca, a origem conta como `panel`. */
export const WITH_CHATS = { chat: "all", chat_kind: "panel" } as const satisfies TaskFilter;

/** Entra na lista que junta as duas: toda tarefa comum e, dos chats, só os do usuário e o que eles delegaram. */
export const isListed = (task: Pick<Task, "chat" | "chat_kind">): boolean => !task.chat || (task.chat_kind ?? "panel") === "panel";

export const isChatSubtask = (task: Pick<Task, "chat" | "chat_kind" | "parent_id">): boolean =>
  !!task.chat && (task.chat_kind ?? "panel") === "panel" && !!task.parent_id;

export const isUserChat = (task: Pick<Task, "chat" | "chat_kind" | "parent_id">): boolean =>
  !!task.chat && (task.chat_kind ?? "panel") === "panel" && !task.parent_id;

/** O endereço da conversa: a do usuário mora em `/chat`, as demais em `/tasks`. A tela é a mesma nas duas. */
export const conversationRoute = (task: Pick<Task, "chat" | "chat_kind" | "parent_id">) =>
  isUserChat(task) ? "/chat/$taskId" as const : "/tasks/$taskId" as const;
