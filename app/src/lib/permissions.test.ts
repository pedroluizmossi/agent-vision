import { describe, expect, test } from "vitest";
import { PREVIEW_LINES, decisionKey, offeredSuggestions, permissionPreview, ruleText, suggestionLabel } from "@/lib/permissions";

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
      .toEqual({ kind: "edit", path: "/p/a.ts", diff: "-a\n+b", edits: 1, cut: false });
    expect(permissionPreview("MultiEdit", { file_path: "/p/a.ts", edits: [{ old_string: "a", new_string: "b" }, { old_string: "", new_string: "c" }] }))
      .toMatchObject({ kind: "edit", diff: "-a\n+b\n…\n+c", edits: 2 });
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
