import { describe, expect, test } from "vitest";
import { PREVIEW_LINES, decisionKey, languageOf, offeredSuggestions, permissionPreview, ruleText, suggestionLabel, toolPreview } from "@/lib/permissions";

describe("permissionPreview", () => {
  test("Bash mostra o comando e a descrição", () => {
    expect(permissionPreview("Bash", { command: "npm test", description: "Roda os testes" }))
      .toEqual({ kind: "command", command: "npm test", description: "Roda os testes" });
  });

  test("Write mostra o arquivo e só o começo do conteúdo", () => {
    const content = Array.from({ length: PREVIEW_LINES + 5 }, (_, i) => `linha ${i + 1}`).join("\n");
    const preview = permissionPreview("Write", { file_path: "/p/a.ts", content });
    expect(preview).toMatchObject({ kind: "write", path: "/p/a.ts", lines: PREVIEW_LINES + 5, cut: true });
    expect(preview.kind === "write" && preview.content.split("\n")).toHaveLength(PREVIEW_LINES);
  });

  test("Edit e MultiEdit viram as linhas trocadas", () => {
    expect(permissionPreview("Edit", { file_path: "/p/a.ts", old_string: "a", new_string: "b" }))
      .toEqual({ kind: "edit", path: "/p/a.ts", diff: "-a\n+b", edits: 1, added: 1, removed: 1, cut: false });
    expect(permissionPreview("MultiEdit", { file_path: "/p/a.ts", edits: [{ old_string: "a", new_string: "b" }, { old_string: "", new_string: "c" }] }))
      .toMatchObject({ kind: "edit", diff: "-a\n+b\n…\n+c", edits: 2, added: 2, removed: 1 });
    // A âncora de uma inserção não conta como mudança.
    expect(permissionPreview("Edit", { file_path: "/p/a.ts", old_string: "a", new_string: "a\nb" }))
      .toMatchObject({ diff: " a\n+b", added: 1, removed: 0 });
  });

  test("as edições do Oh My Pi e a lista do Codex também viram prévia", () => {
    expect(permissionPreview("edit", { path: "/p/a.ts", oldText: "x", newText: "y" }))
      .toMatchObject({ kind: "edit", path: "/p/a.ts", diff: "-x\n+y" });
    expect(permissionPreview("write", { path: "/p/b.ts", content: "z" })).toMatchObject({ kind: "write", path: "/p/b.ts" });
    expect(permissionPreview("file_change", [{ path: "/p/a.ts", kind: "update" }, { path: "/p/c.ts", kind: "add", added: 3, removed: 0 }, { nada: 1 }]))
      .toEqual({ kind: "files", files: [
        { path: "/p/a.ts", change: "update", added: null, removed: null },
        { path: "/p/c.ts", change: "add", added: 3, removed: 0 },
      ] });
  });

  test("o limite de linhas vale para a conversa também", () => {
    const content = Array.from({ length: 50 }, (_, i) => `l${i}`).join("\n");
    expect(permissionPreview("Write", { file_path: "/p/a.ts", content }, 400)).toMatchObject({ cut: false, lines: 50 });
    expect(permissionPreview("Write", { file_path: "/p/a.ts", content: `${content}\n` }, 50)).toMatchObject({ cut: false, lines: 50 });
    // A retenção deixou só o começo do arquivo na conversa: as linhas são as que ele tinha, e o corte aparece.
    expect(toolPreview("Write", { file_path: "/p/a.ts", content }, undefined, { chars: 90_000, lines: 3000 })).toMatchObject({ kind: "write", content, cut: true, lines: 3000, stored: 3000 });
    expect(toolPreview("Write", { file_path: "/p/a.ts", content })).toMatchObject({ cut: false, lines: 50 });
    expect(languageOf("/p/a.rs")).toBe("rust");
    expect(languageOf("/p/LEIAME")).toBe("text");
  });

  test("o resto vai como JSON, com o resumo só quando acha um campo conhecido", () => {
    expect(permissionPreview("WebFetch", { url: "https://docs.rs", prompt: "x" })).toMatchObject({ kind: "other", summary: "https://docs.rs" });
    expect(permissionPreview("Estranha", { a: 1 })).toEqual({ kind: "other", summary: "", json: '{\n  "a": 1\n}' });
    // Entrada fora do formato esperado não quebra.
    expect(permissionPreview("Write", "texto").kind).toBe("other");
    expect(permissionPreview("Bash", null).kind).toBe("other");
  });
});

describe("sugestões", () => {
  test("cada sugestão vira um texto na voz do usuário, sempre nesta sessão", () => {
    expect(ruleText({ tool: "Bash", content: "npm test:*" })).toBe("npm test …");
    expect(ruleText({ tool: "Bash", content: "git status" })).toBe("git status");
    expect(ruleText({ tool: "WebFetch", content: "domain:docs.rs" })).toBe("WebFetch(domain:docs.rs)");
    expect(ruleText({ tool: "Read" })).toBe("Read");
    expect(suggestionLabel({ type: "add_rules", rules: [{ tool: "Bash", content: "npm test" }], behavior: "allow" }))
      .toEqual({ key: "permission.suggest.rules", values: { rules: "npm test" } });
    expect(suggestionLabel({ type: "set_mode", mode: "accept_edits" })?.key).toBe("permission.suggest.mode.accept_edits");
    expect(suggestionLabel({ type: "add_directories", directories: ["/p/docs"] }))
      .toEqual({ key: "permission.suggest.directories", values: { count: 1, directories: "/p/docs" } });
  });

  test("só as que liberam viram botão, com o índice original", () => {
    const offered = offeredSuggestions([
      { type: "add_rules", rules: [{ tool: "Bash", content: "rm" }], behavior: "deny" },
      { type: "set_mode", mode: "accept_edits" },
      { type: "add_directories", directories: [] },
      { type: "add_directories", directories: ["/tmp"] },
    ]);
    expect(offered.map((s) => s.index)).toEqual([1, 3]);
    expect(offeredSuggestions(undefined)).toEqual([]);
  });
});

test("a decisão diz quem decidiu", () => {
  expect(decisionKey({ allow: true, by: "user" })).toBe("permission.decision.allowed");
  expect(decisionKey({ allow: false, by: "user" })).toBe("permission.decision.denied");
  expect(decisionKey({ allow: false, by: "timeout" })).toBe("permission.decision.timeout");
  expect(decisionKey({ allow: false, by: "cancelled" })).toBe("permission.decision.cancelled");
  expect(decisionKey({ allow: false, by: "shutdown" })).toBe("permission.decision.shutdown");
});

describe("toolPreview", () => {
  const patch = { added: 1, removed: 1, diff: "-linha um\n+linha 1\n linha dois" };

  test("o edit do Oh My Pi, um patch próprio na entrada, mostra o diff que a CLI mandou", () => {
    expect(toolPreview("edit", { input: "[a.txt#4877]\nPUT 1.=1:\n+linha 1" }, patch))
      .toEqual({ kind: "edit", path: "a.txt", diff: patch.diff, edits: 1, added: 1, removed: 1, cut: false });
  });

  test("um patch de vários arquivos não diz de quem é cada linha: fica a entrada", () => {
    expect(toolPreview("edit", { input: "[a.txt#1]\nPUT 1.=1:\n+a\n[b.txt#2]\nPUT 1.=1:\n+b" }, patch).kind).toBe("other");
  });
});
