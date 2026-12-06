import type { UIMessage } from "@tanstack/ai";
import { expect, test } from "vitest";
import { conversationChanges, fileChanges, inputFiles, workCounts, workKind } from "./work-summary";

test("o tipo da ferramenta vem do nome das três CLIs; nome desconhecido é ferramenta", () => {
  expect(workKind("Bash")).toBe("command");
  expect(workKind("shell")).toBe("command");
  expect(workKind("file_change")).toBe("edit");
  expect(workKind("Grep")).toBe("search");
  expect(workKind("mcp__agent-vision__delegate")).toBe("other");
});

test("edição e leitura contam arquivos diferentes; o resto conta chamadas, na ordem em que aparecem", () => {
  expect(workCounts([
    { kind: "command" },
    { kind: "edit", files: ["a.ts"] },
    { kind: "edit", files: ["a.ts"] },
    { kind: "command" },
    { kind: "edit", files: ["b.ts"] },
  ])).toEqual([{ kind: "command", count: 2 }, { kind: "edit", count: 2 }]);
  // Sem o caminho de alguma chamada, conta as chamadas.
  expect(workCounts([{ kind: "read", files: ["a.ts"] }, { kind: "read" }])).toEqual([{ kind: "read", count: 2 }]);
});

test("os caminhos saem de file_path, path e da lista de mudanças do Codex", () => {
  expect(inputFiles({ file_path: "/r/a.ts", old_string: "x" })).toEqual(["/r/a.ts"]);
  expect(inputFiles([{ path: "/r/README.md", kind: "update" }, { path: "/r/b.md" }])).toEqual(["/r/README.md", "/r/b.md"]);
  expect(inputFiles({ changes: [{ path: "c.rs" }] })).toEqual(["c.rs"]);
  expect(inputFiles("texto")).toEqual([]);
});

test("as mudanças do turno somam linhas por arquivo e ignoram chamadas que falharam", () => {
  expect(fileChanges([
    { name: "Edit", input: { file_path: "a.ts", old_string: "x", new_string: "y\nz" }, failed: false },
    { name: "Edit", input: { file_path: "a.ts", old_string: "p\nq", new_string: "r" }, failed: false },
    { name: "Write", input: { file_path: "b.ts", content: "1\n2\n3" }, failed: false },
    { name: "Edit", input: { file_path: "c.ts", old_string: "x", new_string: "y" }, failed: true },
    { name: "Bash", input: { command: "ls" }, failed: false },
  ])).toEqual([
    { path: "a.ts", added: 3, removed: 3 },
    { path: "b.ts", added: 3, removed: 0 },
  ]);
  // Eventos antigos sem diff no histórico ficam sem contagem.
  expect(fileChanges([{ name: "file_change", input: [{ path: "d.md", kind: "update" }], failed: false }]))
    .toEqual([{ path: "d.md", added: null, removed: null }]);
  expect(fileChanges([
    { name: "file_change", input: [{ path: "d.md", kind: "update", added: 2, removed: 1 }], failed: false },
    { name: "file_change", input: [{ path: "d.md", kind: "update", added: 3, removed: 0 }], failed: false },
  ])).toEqual([{ path: "d.md", added: 5, removed: 1 }]);
  expect(fileChanges([
    { name: "file_change", input: [{ path: "d.md", kind: "update" }], failed: false },
    { name: "file_change", input: [{ path: "d.md", kind: "update", added: 3, removed: 1 }], failed: false },
  ])).toEqual([{ path: "d.md", added: 3, removed: 1, partial: true }]);
});

test("a conversa soma as edições de todos os turnos, sem as que falharam", () => {
  const messages = [
    { id: "a1", role: "assistant", parts: [
      { type: "tool-call", id: "e1", name: "Edit", input: { file_path: "/p/a.ts", old_string: "x", new_string: "y\nz" } },
      { type: "tool-result", toolCallId: "e1", content: "ok", state: "complete" },
    ] },
    { id: "u1", role: "user", parts: [{ type: "text", content: "mais" }] },
    { id: "a2", role: "assistant", parts: [
      { type: "tool-call", id: "e2", name: "Edit", input: { file_path: "/p/a.ts", old_string: "z", new_string: "w" } },
      { type: "tool-result", toolCallId: "e2", content: "ok", state: "complete" },
      { type: "tool-call", id: "e3", name: "Write", input: { file_path: "/p/b.ts", content: "n" } },
      { type: "tool-result", toolCallId: "e3", content: "erro", state: "error" },
    ] },
  ] as unknown as UIMessage[];
  expect(conversationChanges(messages)).toEqual([{ path: "/p/a.ts", added: 3, removed: 2 }]);
});
