import { expect, test } from "vitest";
import { isUserChat } from "./chats";

test("só os chats do usuário, sem os da ajuda e do planejamento nem as subtarefas", () => {
  expect(isUserChat({ chat: true, parent_id: null })).toBe(true);
  expect(isUserChat({ chat: true, chat_kind: "panel", parent_id: null })).toBe(true);
  expect(isUserChat({ chat: true, chat_kind: "help", parent_id: null })).toBe(false);
  expect(isUserChat({ chat: true, chat_kind: "planning", parent_id: null })).toBe(false);
  expect(isUserChat({ chat: true, parent_id: "pai" })).toBe(false);
  expect(isUserChat({ chat: false, parent_id: null })).toBe(false);
});
