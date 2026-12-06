import { expect, test } from "vitest";
import type { Analysis } from "@/api";
import {
  botNameProblem,
  canIgnore,
  citationLabel,
  currentAnalysis,
  emptyLink,
  linkProblems,
  parseGlobs,
  parsePullUrl,
  showsEventText,
  validateGlob,
} from "@/lib/docbot";

test("o padrão segue a regra do daemon (validate_glob)", () => {
  // Os mesmos casos do teste de `evidence.rs`.
  expect(validateGlob("/abs/**")).toBe("absolute");
  expect(validateGlob("../fora")).toBe("absolute");
  expect(validateGlob("a**b")).toBe("doubleStar");
  expect(validateGlob("")).toBe("empty");
  expect(validateGlob("content/**/*.md")).toBeNull();
  expect(validateGlob("  ")).toBe("empty");
  expect(validateGlob("docs\\api.md")).toBe("absolute");
  expect(validateGlob("docs/../x")).toBe("absolute");
  expect(validateGlob("src/**.rs")).toBe("doubleStar");
  expect(validateGlob("**/README.md")).toBeNull();
  expect(validateGlob("a".repeat(200))).toBeNull();
  expect(validateGlob("a".repeat(201))).toBe("tooLong");
  // O limite é em bytes, como o `len()` do Rust.
  expect(validateGlob("ç".repeat(101))).toBe("tooLong");
});

test("um padrão por linha, sem as linhas em branco", () => {
  expect(parseGlobs("content/**/*.md\n\n  README.md  \n")).toEqual(["content/**/*.md", "README.md"]);
});

test("o vínculo aponta projetos que faltam, teto e padrões inválidos", () => {
  const link = { ...emptyLink(), from_project: "api", to_project: "docs", read: ["content/**", "/abs"] };
  expect(linkProblems(link)).toEqual([{ kind: "glob", field: "read", pattern: "/abs", error: "absolute" }]);
  expect(linkProblems({ ...link, read: [], ceiling: "full" })).toEqual([{ kind: "linkCeiling" }]);
  expect(linkProblems(emptyLink())).toEqual([{ kind: "linkProjects" }]);
  expect(linkProblems({ ...emptyLink(), from_project: "api", to_project: "api" })).toEqual([]);
});

test("o nome do bot não pode ficar vazio nem repetir outro", () => {
  expect(botNameProblem("Documentação", ["documentação"])).toBe("nameTaken");
  expect(botNameProblem(" ", [])).toBe("name");
  expect(botNameProblem("x".repeat(41), [])).toBe("name");
  expect(botNameProblem("Docs", ["Revisor"])).toBeNull();
});

test("reconhece o endereço de um PR", () => {
  const pull = { owner: "acme", repo: "api", number: 42 };
  expect(parsePullUrl("https://github.com/acme/api/pull/42")).toEqual(pull);
  expect(parsePullUrl("github.com/acme/api/pull/42/files")).toEqual(pull);
  expect(parsePullUrl("acme/api#42")).toEqual(pull);
  expect(parsePullUrl("https://gitlab.com/acme/api/pull/42")).toBeNull();
  expect(parsePullUrl("https://github.com/acme/api/issues/42")).toBeNull();
  expect(parsePullUrl("")).toBeNull();
});

test("a citação mostra caminho, linhas e o SHA curto", () => {
  expect(citationLabel({ path: "content/auth/tokens.md", start_line: 41, end_line: 43, sha: "a17e0c4ffff" })).toBe("content/auth/tokens.md:41-43 @a17e0c4");
  expect(citationLabel({ path: "README.md", start_line: 3, end_line: 3 })).toBe("README.md:3");
});

test("o parecer mostra a análise do commit atual do pedido, não a última concluída", () => {
  const a = (id: string, head: string, status: Analysis["status"], superseded_by: string | null = null) =>
    ({ id, head_sha: head, status, superseded_by }) as Analysis;
  // O commit atual tem uma concluída: ela, mesmo com outra geração rodando.
  expect(currentAnalysis([a("3", "h2", "running"), a("2", "h2", "done"), a("1", "h1", "done", "2")], "h2")?.id).toBe("2");
  // A análise do commit atual falhou: a falha, e não a concluída do commit anterior.
  expect(currentAnalysis([a("2", "h2", "failed"), a("1", "h1", "done")], "h2")?.id).toBe("2");
  // Rodando no commit atual: a que roda.
  expect(currentAnalysis([a("2", "h2", "running"), a("1", "h1", "done")], "h2")?.id).toBe("2");
  // Commit atual sem nenhuma análise: a concluída anterior, com o aviso de commit novo na tela.
  expect(currentAnalysis([a("2", "h1", "failed"), a("1", "h1", "done")], "h3")?.id).toBe("1");
  expect(currentAnalysis([a("2", "h1", "failed"), a("1", "h1", "interrupted")], null)?.id).toBe("2");
  expect(currentAnalysis([], "h1")).toBeUndefined();
});

test("a lacuna publicada também pode ser ignorada", () => {
  expect(canIgnore("published")).toBe(true);
  expect(canIgnore("ready")).toBe(true);
  expect(canIgnore("done")).toBe(false);
  expect(canIgnore("ignored")).toBe(false);
});

test("o texto do evento (em português) só aparece com o app em português", () => {
  expect(showsEventText("pt-BR")).toBe(true);
  expect(showsEventText("pt")).toBe(true);
  expect(showsEventText("en")).toBe(false);
});
