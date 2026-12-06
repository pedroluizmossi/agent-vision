import { expect, test } from "vitest";
import { AUTONOMIES, askBlock, nextMode } from "@/lib/autonomy";

test("perguntar fica entre pode editar e total", () => {
  expect(AUTONOMIES).toEqual(["read_only", "edit", "ask", "full"]);
});

test("perguntar só vale para o Claude Code, na tarefa do usuário, com alguém para responder e a sessão viva ligada", () => {
  expect(askBlock({ agent: "claude_code" })).toBeNull();
  expect(askBlock({ agent: "claude_code", liveSessions: 4 })).toBeNull();
  expect(askBlock({ agent: "codex" })).toBe("agent");
  expect(askBlock({ agent: "claude_code", subtask: true })).toBe("subtask");
  expect(askBlock({ agent: "claude_code", terminal: true })).toBe("terminal");
  expect(askBlock({ agent: "claude_code", scheduled: true })).toBe("scheduled");
  expect(askBlock({ agent: "claude_code", compareWith: ["claude_code"] })).toBeNull();
  expect(askBlock({ agent: "claude_code", compareWith: ["omp"] })).toBe("compare");
  expect(askBlock({ agent: "claude_code", liveSessions: 0 })).toBe("live_off");
  // Sem a resposta do daemon ainda, não bloqueia: quem decide é ele, no envio.
  expect(askBlock({ agent: "claude_code", liveSessions: undefined })).toBeNull();
});

test("o atalho de modo passa por editar, perguntar e só leitura, nunca por total", () => {
  expect(nextMode("edit", true)).toBe("ask");
  expect(nextMode("ask", true)).toBe("read_only");
  expect(nextMode("read_only", true)).toBe("edit");
  expect(nextMode("edit", false)).toBe("read_only");
  expect(nextMode("ask", false)).toBe("edit");
  expect(nextMode("full", true)).toBe("edit");
});
