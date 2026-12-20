import { expect, test } from "vitest";
import {
  botNameProblem,
  emptyLink,
  linkProblems,
  parseGlobs,
  showsEventText,
  validateGlob,
} from "@/lib/bot-links";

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
  expect(linkProblems(link)).toEqual([{ kind: "glob", pattern: "/abs", error: "absolute" }]);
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

test("o texto do evento (em português) só aparece com o app em português", () => {
  expect(showsEventText("pt-BR")).toBe(true);
  expect(showsEventText("pt")).toBe(true);
  expect(showsEventText("en")).toBe(false);
});
