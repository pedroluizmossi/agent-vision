import { describe, expect, test } from "vitest";
import type { JournalEntry, Summary } from "@/api";
import { commitDraft, prDraft, summaryMarkdown, summaryOf, targetQuery } from "./journal";

const titles = {
  requested: "Pedido", done: "Feito", decisions: "Decisões", pending: "Pendências", files: "Arquivos", tests: "Testes", risks: "Riscos",
};

const summary: Summary = {
  requested: [{ text: "Corrigir o login", sources: [1] }],
  done: [{ text: "Troquei a validação do token", sources: [5] }, { text: "Adicionei um teste", sources: [7] }],
  decisions: [],
  pending: [{ text: "Conferir em homologação", sources: [] }],
  files: [{ text: "src/login.rs", sources: [5] }],
  tests: [{ text: "cargo test passou", sources: [7] }],
  risks: [],
};

describe("resumo do diário", () => {
  test("summaryOf confere o JSON e descarta item sem texto", () => {
    const entry = { data: { requested: [{ text: "ok", sources: [1, "x"] }, { text: " " }, 3], done: "nada" } } as unknown as JournalEntry;
    const parsed = summaryOf(entry)!;
    expect(parsed.requested).toEqual([{ text: "ok", sources: [1] }]);
    expect(parsed.done).toEqual([]);
    expect(parsed.risks).toEqual([]);
    expect(summaryOf({ data: null } as unknown as JournalEntry)).toBeNull();
  });

  test("Markdown só com as seções que têm itens", () => {
    const text = summaryMarkdown(summary, titles, "Login");
    expect(text).toContain("# Login");
    expect(text).toContain("## Feito\n\n- Troquei a validação do token\n- Adicionei um teste");
    expect(text).not.toContain("## Decisões");
  });

  test("rascunho de PR deixa os arquivos de fora e põe pendências", () => {
    const text = prDraft(summary, titles, "Corrige o login");
    expect(text.startsWith("# Corrige o login")).toBe(true);
    expect(text).toContain("## Pendências");
    expect(text).not.toContain("## Arquivos");
  });

  test("rascunho de commit tem título curto e o resto do feito no corpo", () => {
    expect(commitDraft(summary, "x")).toBe("Troquei a validação do token\n\n- Adicionei um teste");
    const long = { ...summary, done: [{ text: "a".repeat(100), sources: [] }] };
    expect(commitDraft(long, "x").length).toBe(72);
  });

  test("filtro da origem", () => {
    expect(targetQuery({ kind: "task", task_id: "t1" })).toEqual({ task: "t1" });
    expect(targetQuery({ kind: "session", agent: "codex", session_id: "s1" })).toEqual({ agent: "codex", session: "s1" });
  });
});
